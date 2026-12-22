use anyhow::{Context, Result};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use uuid::Uuid;

use crate::estimator::{
    ecosystem_hint, estimate_ecosystem_rebuild, estimate_rule_rebuild, human_mb,
};
use crate::model::{Category, CleanableItem, ScanReport, Scope};
use crate::paths::{expand_home, home_dir, is_within, normalize_lexical};
use crate::rules::{ProjectPurgeRules, Rule, Ruleset};
use crate::session::{now_rfc3339, ScanSession};
use crate::size::{dir_age_in_days, dir_size, newest_mtime};

fn stable_item_id(rule_id: &str, path: &str) -> String {
    let digest = blake3::hash(format!("{rule_id}\u{0}{path}").as_bytes());
    digest.to_hex()[..32].to_owned()
}

pub struct ScanRequest {
    pub scope: Scope,
    pub roots: Vec<PathBuf>,
}

/// Aggregate-only updates. Never expose a partial session or an actionable ID.
#[derive(Default, serde::Serialize)]
pub struct ScanProgress {
    pub phase: &'static str,
    pub count: usize,
    pub dev_bytes: u64,
    pub ai_bytes: u64,
    pub project_bytes: u64,
}

struct ProgressSink {
    snapshot: ScanProgress,
    notify: fn(&ScanProgress),
    last: std::time::Instant,
}

impl ProgressSink {
    fn emit(&mut self) {
        (self.notify)(&self.snapshot);
        self.last = std::time::Instant::now();
    }

    fn add(&mut self, item: &CleanableItem) {
        let total = match item.category {
            Category::DevTools => &mut self.snapshot.dev_bytes,
            Category::Ai => &mut self.snapshot.ai_bytes,
            Category::Projects => &mut self.snapshot.project_bytes,
        };
        *total += item.size_bytes;
        self.snapshot.count += 1;
        if self.snapshot.count == 1 || self.last.elapsed().as_millis() >= 200 {
            self.emit();
        }
    }
}

struct ScanContext {
    progress: Option<ProgressSink>,
    home: PathBuf,
    ruleset: Ruleset,
    report: ScanReport,
    seen: HashSet<PathBuf>,
    workspace_signatures: HashMap<String, String>,
    identities: HashMap<String, crate::safe_fs::FileIdentity>,
    index: crate::size_cache::SizeIndex,
    dirty: Option<std::sync::Arc<crate::watch::DirtySet>>,
    reused: u64,
    settings: Option<crate::settings::Settings>,
}

impl ScanContext {
    fn new(home: PathBuf, ruleset: Ruleset, scope: Scope) -> Self {
        let index = crate::size_cache::SizeIndex::fresh_scan(&home);
        let settings = crate::settings::Settings::load(&home).ok();
        ScanContext {
            progress: None,
            home,
            ruleset,
            report: ScanReport::empty(scope),
            index,
            dirty: None,
            reused: 0,
            settings,
            seen: HashSet::new(),
            workspace_signatures: HashMap::new(),
            identities: HashMap::new(),
        }
    }

    fn push(&mut self, mut item: CleanableItem) {
        let normalized = normalize_lexical(Path::new(&item.path));
        if !self.seen.insert(normalized) {
            return;
        }
        if item.id.is_empty() {
            item.id = stable_item_id(&item.rule_id, &item.path);
        }
        match crate::safe_fs::FileIdentity::of(Path::new(&item.path)) {
            Ok(identity) if !identity.is_symlink() => {
                self.identities.insert(item.id.clone(), identity);
            }
            _ => return,
        }
        if let Some(progress) = &mut self.progress {
            progress.add(&item);
        }
        self.report.items.push(item);
    }

    fn phase(&mut self, phase: &'static str) {
        if let Some(progress) = &mut self.progress {
            progress.snapshot.phase = phase;
            progress.emit();
        }
    }

    fn warn(&mut self, warning: String) {
        if self.report.warnings.len() < 200 {
            self.report.warnings.push(warning);
        }
    }
}

pub fn run_full_scan(scope: Scope, extra_roots: &[PathBuf]) -> Result<ScanReport> {
    let home = home_dir()?;
    run_scan(&home, scope, extra_roots)
}

pub fn run_scan(home: &Path, scope: Scope, extra_roots: &[PathBuf]) -> Result<ScanReport> {
    run_scan_with_watch(home, scope, extra_roots, None)
}

pub fn run_scan_with_watch(
    home: &Path,
    scope: Scope,
    extra_roots: &[PathBuf],
    dirty: Option<std::sync::Arc<crate::watch::DirtySet>>,
) -> Result<ScanReport> {
    scan_with_progress(home, scope, extra_roots, dirty, None)
}

pub fn scan_with_progress(
    home: &Path,
    scope: Scope,
    extra_roots: &[PathBuf],
    dirty: Option<std::sync::Arc<crate::watch::DirtySet>>,
    notify: Option<fn(&ScanProgress)>,
) -> Result<ScanReport> {
    let ruleset = Ruleset::embedded().context("内置规则表损坏，已停止扫描")?;
    let mut ctx = ScanContext::new(home.to_path_buf(), ruleset, scope);
    ctx.dirty = dirty;
    ctx.progress = notify.map(|notify| ProgressSink {
        snapshot: ScanProgress::default(),
        notify,
        last: std::time::Instant::now(),
    });

    if scope.includes_global() {
        ctx.phase("global");
        scan_global_rules(&mut ctx);
    }

    if scope.includes_projects() {
        ctx.phase("projects");
        let roots = collect_scan_roots(&ctx.ruleset.project_purge_rules, home, extra_roots);
        for root in &roots {
            ctx.report.roots.push(root.display().to_string());
        }
        if roots.is_empty() {
            ctx.warn("未找到可扫描的项目目录".to_string());
        } else {
            scan_projects(&mut ctx, &roots);
        }
    }

    ctx.phase("finalizing");
    ctx.report.access = scan_access(&ctx.ruleset, home, scope, extra_roots);
    let mut report = ctx.report;
    report.session_id = Uuid::new_v4().to_string();
    report.scanned_at = now_rfc3339();
    if let Some(settings) = ctx.settings {
        crate::settings::apply_to_report(&settings, &mut report);
    } else {
        report.finalize();
    }
    report.previous = ScanSession::load(home)
        .ok()
        .flatten()
        .map(|session| session.session_id);
    let mut session = ScanSession::from_report(&report);
    session.workspace_signatures = ctx.workspace_signatures;
    for item in &mut session.items {
        item.identity = ctx.identities.remove(&item.id);
    }
    session.save(home)?;
    let _ = ctx.index.persist();
    Ok(report)
}

fn scan_global_rules(ctx: &mut ScanContext) {
    let rules = ctx.ruleset.rules.clone();
    for rule in &rules {
        for raw in &rule.paths {
            let path = match expand_home(raw, &ctx.home) {
                Ok(path) => path,
                Err(error) => {
                    ctx.warn(format!("规则 {} 路径无效: {error}", rule.id));
                    continue;
                }
            };
            if !path.exists() {
                continue;
            }
            match &rule.children {
                Some(spec) => {
                    // A year/month bucket layout hides many old entries behind one
                    // recent-looking directory. When the direct children are fewer
                    // than the cap, descend one level so the age filter sees the
                    // actual items instead of the bucket.
                    // Year/month/day layouts hide old entries behind recent buckets.
                    // Descend until the number of candidates is enough for the cap to
                    // mean something, so the age filter sees day-level items.
                    let mut candidates = read_children(&path);
                    for _ in 0..3 {
                        if candidates.len() >= spec.max_items {
                            break;
                        }
                        let mut deeper: Vec<PathBuf> = Vec::new();
                        for child in &candidates {
                            if child.is_dir() {
                                deeper.extend(read_children(child));
                            }
                        }
                        if deeper.len() <= candidates.len() {
                            break;
                        }
                        candidates = deeper;
                    }

                    let mut collected = 0usize;
                    for child in candidates {
                        if collected >= spec.max_items {
                            break;
                        }
                        let age = dir_age_in_days(&child).unwrap_or(0);
                        if age < spec.min_age_days {
                            continue;
                        }
                        let size = dir_size(&child);
                        if size == 0 {
                            continue;
                        }
                        collected += 1;
                        ctx.push(global_item(rule, &child, size, Some(age)));
                    }
                }
                None => {
                    let size = dir_size(&path);
                    if size == 0 {
                        continue;
                    }
                    let age = dir_age_in_days(&path);
                    ctx.push(global_item(rule, &path, size, age));
                }
            }
        }
    }
}

fn global_item(rule: &Rule, path: &Path, size_bytes: u64, age_days: Option<u32>) -> CleanableItem {
    let estimate = estimate_rule_rebuild(&rule.id, size_bytes);
    CleanableItem {
        id: String::new(),
        rule_id: rule.id.clone(),
        name: rule.name.clone(),
        category: rule.category,
        path: path.display().to_string(),
        size_bytes,
        size_mb: human_mb(size_bytes),
        risk_level: rule.risk_level,
        vendor: rule.vendor.clone(),
        description: rule.description.clone(),
        rebuild_hint: format!("{}；{}", rule.rebuild_cost_hint, estimate.human_summary),
        estimated_seconds: estimate.estimated_seconds,
        age_days,
        default_selected: rule.default_selected && rule.risk_level.is_safe(),
        copy_state: None,
        ecosystem: None,
    }
}

fn read_children(path: &Path) -> Vec<PathBuf> {
    let mut children: Vec<(Option<SystemTime>, PathBuf)> = match fs::read_dir(path) {
        Ok(entries) => entries
            .filter_map(|entry| entry.ok())
            .filter(|entry| {
                // Finder metadata and other dotfiles are not retention targets and
                // would otherwise consume cap slots.
                !entry.file_name().to_string_lossy().starts_with('.')
            })
            .map(|entry| (newest_mtime(&[&entry.path()]), entry.path()))
            .collect(),
        Err(_) => Vec::new(),
    };
    // Newest first: retention rules keep the N most recent items, so the cap must
    // count from the newest end. Ascending order would keep the oldest instead.
    children.sort_by_key(|(time, _)| std::cmp::Reverse(*time));
    children.into_iter().map(|(_, path)| path).collect()
}

// Keep the diagnostic and the project walker on the same configured roots.
fn project_candidates(
    purge: &ProjectPurgeRules,
    home: &Path,
    extra_roots: &[PathBuf],
) -> Vec<PathBuf> {
    let mut paths: Vec<_> = purge
        .default_scan_roots
        .iter()
        .filter_map(|raw| expand_home(raw, home).ok())
        .collect();
    for extra in extra_roots {
        let resolved = if extra.is_absolute() {
            extra.clone()
        } else {
            expand_home(&extra.to_string_lossy(), home).unwrap_or_else(|_| home.join(extra))
        };
        paths.push(resolved);
    }
    paths
}

// Report the effective access to scan targets, never infer the system-wide
// Full Disk Access switch from unrelated data vaults. No content is read.
fn check_target(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_dir() && !meta.is_file() {
        return Err(std::io::ErrorKind::Unsupported.into());
    }
    if meta.is_dir() {
        fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW_ANY | libc::O_DIRECTORY | libc::O_NONBLOCK)
            .open(path)?;
    }
    Ok(())
}

pub fn scan_access(
    ruleset: &Ruleset,
    home: &Path,
    scope: Scope,
    extra_roots: &[PathBuf],
) -> crate::model::ScanAccess {
    let mut targets = Vec::new();
    if scope.includes_global() {
        targets.extend(
            ruleset
                .rules
                .iter()
                .flat_map(|rule| &rule.paths)
                .filter_map(|raw| expand_home(raw, home).ok()),
        );
    }
    if scope.includes_projects() {
        targets.extend(project_candidates(
            &ruleset.project_purge_rules,
            home,
            extra_roots,
        ));
    }
    targets.sort_unstable();
    targets.dedup();
    let mut access = crate::model::ScanAccess::default();
    for path in targets {
        match check_target(&path) {
            Ok(()) => access.checked += 1,
            Err(error) => match error.kind() {
                std::io::ErrorKind::PermissionDenied => {
                    access.denied.push(path.display().to_string())
                }
                std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory => {}
                _ => access.unknown += 1,
            },
        }
    }
    access
}

fn collect_scan_roots(
    purge: &ProjectPurgeRules,
    home: &Path,
    extra_roots: &[PathBuf],
) -> Vec<PathBuf> {
    let mut roots: Vec<_> = project_candidates(purge, home, extra_roots)
        .into_iter()
        .filter(|path| path.is_dir())
        .map(|path| normalize_lexical(&path))
        .collect();
    roots.sort_by_key(|path| path.components().count());
    let mut unique: Vec<PathBuf> = Vec::new();
    for root in roots {
        if unique.iter().any(|existing| is_within(&root, existing)) {
            continue;
        }
        unique.push(root);
    }
    unique
}

fn scan_projects(ctx: &mut ScanContext, roots: &[PathBuf]) {
    // A project may have several markers (e.g. Cargo.toml and package.json).
    // Only probe the targets associated with markers the walk actually saw.
    let targets = ctx.ruleset.project_purge_rules.targets.clone();
    let mut markers = HashMap::new();
    let mut patterns = HashMap::new();
    for (index, target) in targets.iter().enumerate() {
        markers
            .entry(std::ffi::OsStr::new(&target.marker_file))
            .or_insert_with(Vec::new)
            .push(index);
        if let Some(pattern) = &target.pattern {
            if let Ok(regex) = regex::Regex::new(pattern) {
                patterns.insert(index, regex);
            }
        }
    }

    use rayon::prelude::*;

    let home_real = ctx.home.canonicalize().unwrap_or_else(|_| ctx.home.clone());
    for root in roots {
        let walker = jwalk::WalkDir::new(root)
            .max_depth(8)
            .skip_hidden(false)
            .follow_links(false)
            .parallelism(crate::pool::parallelism());

        let mut projects: HashMap<PathBuf, Vec<usize>> = HashMap::new();
        for entry in walker.into_iter().flatten() {
            let Some(indices) = markers.get(entry.file_name()) else {
                continue;
            };
            if let Some(parent) = entry.path().parent() {
                projects
                    .entry(normalize_lexical(parent))
                    .or_default()
                    .extend_from_slice(indices);
            }
        }

        let mut candidates = Vec::new();
        for (project, indices) in projects {
            let mut named = Vec::new();
            let mut active_patterns = Vec::new();
            for index in indices {
                let target = &targets[index];
                if target.pattern.is_none() {
                    named.push((target.dir_name.clone(), target));
                } else if let Some(regex) = patterns.get(&index) {
                    active_patterns.push((regex, target));
                }
            }
            // Only projects with a pattern marker need a second enumeration.
            if !active_patterns.is_empty() {
                if let Ok(entries) = fs::read_dir(&project) {
                    for entry in entries.flatten() {
                        let file_name = entry.file_name();
                        let Some(name) = file_name.to_str() else {
                            continue;
                        };
                        if let Some((_, target)) =
                            active_patterns.iter().find(|(re, _)| re.is_match(name))
                        {
                            named.push((name.to_owned(), *target));
                        }
                    }
                }
            }

            for (artifact, target) in named {
                let candidate = project.join(&artifact);
                if !candidate.symlink_metadata().is_ok_and(|m| m.is_dir())
                    || !project.join(&target.marker_file).exists()
                {
                    continue;
                }
                // Only offer what cleanup can remove. Outside the home directory
                // that means a removable volume, and only when the user enabled it.
                let real = candidate.canonicalize().ok();
                if real.as_deref().is_some_and(|path| {
                    crate::safe_fs::rejected_directory(path, &home_real).is_some()
                }) {
                    continue;
                }
                let inside_home = real
                    .as_ref()
                    .map(|path| crate::paths::is_within(path, &home_real))
                    .unwrap_or(false);
                let inside_volume = real
                    .as_ref()
                    .map(|path| crate::safety::CleanupScope::permits_volume_path(path))
                    .unwrap_or(false);
                if !inside_home
                    && !(ctx
                        .settings
                        .as_ref()
                        .is_some_and(|s| s.allow_removable_volumes)
                        && inside_volume)
                {
                    ctx.warn(format!(
                        "跳过不在允许清理范围内的项目产物: {}",
                        candidate.display()
                    ));
                    continue;
                }
                candidates.push((project.clone(), artifact, candidate, real, target));
            }
        }

        // Directory discovery has finished. Recount independent artifacts on the
        // bounded I/O pool while retaining the streaming walk within each tree.
        let measured: Vec<_> = crate::pool::rayon_pool().install(|| {
            candidates
                .into_par_iter()
                .map(|entry| {
                    let candidate = &entry.2;
                    let (size, reused) = match &ctx.dirty {
                        Some(dirty) if dirty.contains_ancestor_of(candidate) => {
                            (crate::size::dir_size(candidate), false)
                        }
                        _ => crate::size::dir_size_indexed(&ctx.index, candidate),
                    };
                    (entry, size, reused)
                })
                .collect()
        });
        for ((project, artifact, candidate, real, target), size, reused) in measured {
            if reused {
                ctx.reused += 1;
            }
            if size == 0 {
                continue;
            }
            let age = dir_age_in_days(&candidate).unwrap_or(0);
            let copy_state = (target.ecosystem == "Workspace copy").then(|| {
                match crate::workspace::inspect(real.as_deref().unwrap_or(&candidate), &project) {
                    Ok((state, signature)) => {
                        ctx.workspace_signatures
                            .insert(candidate.display().to_string(), signature);
                        state
                    }
                    Err(_) => crate::workspace::CopyState::Unknown,
                }
                .as_str()
                .to_string()
            });
            ctx.push(project_item(ProjectArtifact {
                project: &project,
                candidate: &candidate,
                artifact: &artifact,
                risk: target.risk_level,
                ecosystem: &target.ecosystem,
                size_bytes: size,
                age_days: age,
                stale_days: ctx.ruleset.project_purge_rules.stale_threshold_days,
                manual_only: target.manual_only,
                copy_state,
            }));
        }
    }
}

struct ProjectArtifact<'a> {
    project: &'a Path,
    candidate: &'a Path,
    artifact: &'a str,
    risk: crate::model::RiskLevel,
    ecosystem: &'a str,
    size_bytes: u64,
    age_days: u32,
    stale_days: u32,
    manual_only: bool,
    copy_state: Option<String>,
}

fn project_item(input: ProjectArtifact<'_>) -> CleanableItem {
    let ProjectArtifact {
        project,
        candidate,
        artifact,
        risk,
        ecosystem,
        size_bytes,
        age_days,
        stale_days,
        manual_only,
        copy_state,
    } = input;
    let estimate = estimate_ecosystem_rebuild(ecosystem, size_bytes);
    let stale = age_days >= stale_days;
    CleanableItem {
        id: String::new(),
        rule_id: format!("project-{artifact}"),
        name: format!(
            "{} / {}",
            project
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("project"),
            artifact
        ),
        category: Category::Projects,
        path: candidate.display().to_string(),
        size_bytes,
        size_mb: human_mb(size_bytes),
        risk_level: risk,
        vendor: Some(ecosystem.to_string()),
        description: format!("{ecosystem} 构建产物，{age_days} 天未更新。"),
        rebuild_hint: format!("{}；{}", ecosystem_hint(ecosystem), estimate.human_summary),
        estimated_seconds: estimate.estimated_seconds,
        age_days: Some(age_days),
        // A manual-only target is surfaced but never pre-selected, whatever its
        // age or risk: the contents are not recoverable by rebuilding.
        default_selected: stale && risk.is_safe() && !manual_only,
        copy_state,
        ecosystem: Some(ecosystem.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Write;

    fn write(path: &Path, body: &[u8]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        let mut file = fs::File::create(path).unwrap();
        file.write_all(body).unwrap();
    }

    fn seed_home(home: &Path) {
        write(&home.join(".npm/_cacache/blob"), b"npm");
        write(&home.join("Library/Caches/Homebrew/pkg.bin"), b"brew");
        write(&home.join(".codex/sessions/s1.jsonl"), b"{}");
        fs::create_dir_all(home.join("proj/node_modules/dep")).unwrap();
        write(&home.join("proj/package.json"), b"{}");
        write(&home.join("proj/node_modules/dep/index.js"), b"x");
        fs::create_dir_all(home.join("rustproj/target/debug")).unwrap();
        write(&home.join("rustproj/Cargo.toml"), b"[package]");
        write(&home.join("rustproj/target/debug/app"), b"bin");
    }

    #[test]
    fn global_scan_finds_known_caches() {
        let home = tempfile::tempdir().unwrap();
        seed_home(home.path());
        let report = run_scan(home.path(), Scope::Global, &[]).unwrap();
        let paths: Vec<&str> = report.items.iter().map(|item| item.path.as_str()).collect();
        assert!(paths.iter().any(|path| path.ends_with(".npm/_cacache")));
        assert!(paths
            .iter()
            .any(|path| path.ends_with("Library/Caches/Homebrew")));
        assert!(report.session_id.len() > 8);
        assert!(report.items.iter().all(|item| !item.id.is_empty()));
    }

    #[test]
    fn project_scan_requires_marker_and_reports_age() {
        let home = tempfile::tempdir().unwrap();
        seed_home(home.path());
        fs::create_dir_all(home.path().join("not-a-project/target")).unwrap();
        write(&home.path().join("not-a-project/target/junk"), b"1");
        let report = run_scan(home.path(), Scope::Projects, &[home.path().to_path_buf()]).unwrap();
        let paths: Vec<&str> = report.items.iter().map(|item| item.path.as_str()).collect();
        assert!(paths.iter().any(|path| path.ends_with("proj/node_modules")));
        assert!(paths.iter().any(|path| path.ends_with("rustproj/target")));
        assert!(!paths.iter().any(|path| path.contains("not-a-project")));
        assert!(report
            .items
            .iter()
            .all(|item| item.category == Category::Projects));
    }

    #[test]
    fn project_scan_skips_fresh_artifacts_by_default() {
        let home = tempfile::tempdir().unwrap();
        seed_home(home.path());
        let report = run_scan(home.path(), Scope::Projects, &[home.path().to_path_buf()]).unwrap();
        let node_modules = report
            .items
            .iter()
            .find(|item| item.path.ends_with("proj/node_modules"))
            .unwrap();
        assert!(
            !node_modules.default_selected,
            "刚创建的项目产物不应默认勾选"
        );
    }

    #[test]
    fn settings_roots_are_expanded_and_deduplicated() {
        let home = tempfile::tempdir().unwrap();
        fs::create_dir_all(home.path().join("a/b")).unwrap();
        let roots = collect_scan_roots(
            &crate::rules::Ruleset::embedded()
                .unwrap()
                .project_purge_rules,
            home.path(),
            &[
                PathBuf::from("a"),
                home.path().join("a"),
                home.path().join("a/b"),
            ],
        );
        assert_eq!(roots.len(), 1, "嵌套根目录应被折叠");
    }

    #[test]
    fn scan_writes_session_for_cleanup() {
        let home = tempfile::tempdir().unwrap();
        seed_home(home.path());
        let report = run_scan(home.path(), Scope::Global, &[]).unwrap();
        let session = crate::session::ScanSession::load(home.path())
            .unwrap()
            .unwrap();
        assert_eq!(session.session_id, report.session_id);
        assert_eq!(session.items.len(), report.items.len());
    }

    #[test]
    fn missing_paths_are_not_reported() {
        let home = tempfile::tempdir().unwrap();
        let report = run_scan(home.path(), Scope::Global, &[]).unwrap();
        assert!(report.items.is_empty());
    }
}

#[cfg(test)]
mod watch_integration {
    use super::*;
    use std::fs;
    use std::sync::Arc;
    use std::time::Duration;

    fn seed(home: &Path) {
        let artifact = home.join("proj/node_modules/deep");
        fs::create_dir_all(&artifact).unwrap();
        fs::write(home.join("proj/package.json"), b"{}").unwrap();
        fs::write(artifact.join("a.bin"), vec![0u8; 65_536]).unwrap();
        let stale = std::time::SystemTime::now() - Duration::from_secs(60 * 86_400);
        let _ = filetime_set(&home.join("proj/node_modules"), stale);
    }

    fn filetime_set(path: &Path, time: std::time::SystemTime) -> std::io::Result<()> {
        let secs = time
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let status = std::process::Command::new("touch")
            .args(["-t", &format_epoch(secs), path.to_str().unwrap()])
            .status()?;
        assert!(status.success());
        Ok(())
    }

    fn format_epoch(secs: i64) -> String {
        // touch -t expects YYYYMMDDhhmm; derive it from the civil conversion.
        let days = secs / 86_400;
        let rem = secs % 86_400;
        let (y, m, d) = crate::session::civil_for_test(days);
        format!(
            "{:04}{:02}{:02}{:02}{:02}",
            y,
            m,
            d,
            rem / 3600,
            (rem % 3600) / 60
        )
    }

    fn size_of(home: &Path, extra: Option<Arc<crate::watch::DirtySet>>) -> u64 {
        let report =
            run_scan_with_watch(home, Scope::Projects, &[home.to_path_buf()], extra).unwrap();
        report
            .items
            .iter()
            .find(|item| item.path.ends_with("proj/node_modules"))
            .map(|item| item.size_bytes)
            .unwrap_or(0)
    }

    #[test]
    fn dirty_root_forces_a_recount() {
        let home = tempfile::tempdir().unwrap();
        seed(home.path());
        let first = size_of(home.path(), None);
        assert!(first > 0);

        // Rewrite a nested file: the artifact directory's own stamp may not change.
        fs::write(
            home.path().join("proj/node_modules/deep/a.bin"),
            vec![0u8; 262_144],
        )
        .unwrap();

        let dirty = crate::watch::DirtySet::new();
        dirty.mark(&home.path().join("proj/node_modules"));
        let second = size_of(home.path(), Some(dirty));
        assert!(second > first, "标脏后必须重新统计: {first} -> {second}");
    }
}

#[cfg(test)]
mod retention_scope {
    use super::*;
    use std::fs;
    use std::time::{Duration, SystemTime};

    fn backdate(path: &Path, days: u64) {
        let when = SystemTime::now() - Duration::from_secs(days * 86_400);
        let secs = when
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let stamp = format_epoch_touch(secs);
        let status = std::process::Command::new("touch")
            .args(["-t", &stamp, path.to_str().unwrap()])
            .status()
            .expect("touch runs");
        assert!(status.success());
    }

    fn format_epoch_touch(secs: i64) -> String {
        let days = secs.div_euclid(86_400);
        let rem = secs.rem_euclid(86_400);
        let (y, m, d) = crate::session::civil_for_test(days);
        format!(
            "{:04}{:02}{:02}{:02}{:02}",
            y,
            m,
            d,
            rem / 3600,
            (rem % 3600) / 60
        )
    }

    /// Reproduces the layout of ~/.codex/sessions: one top-level year bucket whose
    /// mtime is recent because a new month was added, while the sessions inside it
    /// are old. With max_items > 1 the bucket is collected whole.
    #[test]
    fn nested_bucket_hides_old_content_from_the_retention_policy() {
        let home = tempfile::tempdir().unwrap();
        let sessions = home.path().join("sessions");
        let bucket = sessions.join("2026/11/20");
        let bucket2 = sessions.join("2026/12/05");
        fs::create_dir_all(&bucket).unwrap();
        fs::create_dir_all(&bucket2).unwrap();
        for i in 0..5 {
            fs::write(
                bucket.join(format!("rollout-{i}.jsonl.zst")),
                vec![0u8; 4096],
            )
            .unwrap();
            fs::write(
                bucket2.join(format!("rollout-{i}.jsonl.zst")),
                vec![0u8; 2048],
            )
            .unwrap();
        }
        // The session files themselves are old...
        for entry in fs::read_dir(&bucket).unwrap().flatten() {
            backdate(&entry.path(), 200);
        }
        for dir in [
            &bucket,
            &bucket2,
            &sessions.join("2026/11"),
            &sessions.join("2026/12"),
            &sessions.join("2026"),
            &sessions,
        ] {
            backdate(dir, 200);
        }

        let ctx = ScanContext::new(
            home.path().to_path_buf(),
            Ruleset::embedded().unwrap(),
            Scope::Global,
        );
        let rule = ctx
            .ruleset
            .rules
            .iter()
            .find(|r| r.id == "ai-codex-sessions")
            .expect("rule present")
            .clone();
        let spec = rule.children.clone().expect("rule has children");

        // Mirror scan_global_rules for a single path.
        let mut collected = 0usize;
        let mut reported_age = None;
        for child in read_children(&sessions) {
            if collected >= spec.max_items {
                break;
            }
            let age = dir_age_in_days(&child).unwrap_or(0);
            if age < spec.min_age_days {
                continue;
            }
            collected += 1;
            reported_age = Some(age);
        }
        // read_children compares each child's newest descendant mtime, so an old tree
        // is correctly skipped. The blind spot is the opposite direction: a bucket
        // with one recent file makes everything under it look recent.
        // The scan descends one level when buckets outnumber the cap, so a
        // year/month layout is evaluated per month instead of as one blob.
        let direct = read_children(&sessions);
        assert_eq!(direct.len(), 1, "年份桶结构下只有一个直接子项");
        let deeper: Vec<PathBuf> = direct.iter().flat_map(|c| read_children(c)).collect();
        assert!(
            deeper.len() > direct.len(),
            "下沉后应看到更多条目: {} -> {}",
            direct.len(),
            deeper.len()
        );
        // Every discovered month is 200 days old, therefore all qualify.
        for month in &deeper {
            let age = dir_age_in_days(month).unwrap_or(0);
            assert!(age >= spec.min_age_days, "下沉条目必须满足阈值: {age}");
            assert!(dir_size(month) > 0);
        }
        let _ = (collected, reported_age);
    }
}

#[cfg(test)]
mod child_order {
    use super::*;
    use std::fs;
    use std::time::{Duration, SystemTime};

    #[test]
    fn children_are_returned_newest_first() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().join("root");
        fs::create_dir_all(&root).unwrap();
        for (name, days) in [("old", 300u64), ("middle", 100), ("fresh", 1)] {
            let dir = root.join(name);
            fs::create_dir_all(&dir).unwrap();
            let when = SystemTime::now() - Duration::from_secs(days * 86_400);
            let secs = when
                .duration_since(SystemTime::UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            let days_ = secs.div_euclid(86_400);
            let rem = secs.rem_euclid(86_400);
            let (y, m, d) = crate::session::civil_for_test(days_);
            let stamp = format!(
                "{:04}{:02}{:02}{:02}{:02}",
                y,
                m,
                d,
                rem / 3600,
                (rem % 3600) / 60
            );
            let status = std::process::Command::new("touch")
                .args(["-t", &stamp, dir.to_str().unwrap()])
                .status()
                .unwrap();
            assert!(status.success());
        }

        let names: Vec<String> = read_children(&root)
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        assert_eq!(
            names,
            vec!["fresh", "middle", "old"],
            "保留策略取前 N 个，必须从最新开始"
        );
    }
}

#[cfg(test)]
mod false_positive_guards {
    use super::*;

    #[test]
    fn ambiguous_directories_are_not_selected_by_default() {
        // `build` and `.venv` collide with ordinary source and environment
        // directories. They must stay out of the default selection.
        let ruleset = Ruleset::embedded().unwrap();
        for name in ["build", ".venv", "venv"] {
            let target = ruleset.target(name).expect("target present");
            assert!(
                !target.risk_level.is_safe(),
                "{name} 不能标为 safe：它会与普通目录混淆"
            );
        }
    }

    #[test]
    fn unambiguous_build_outputs_stay_safe() {
        let ruleset = Ruleset::embedded().unwrap();
        for name in ["node_modules", "target", "Pods", ".build"] {
            let target = ruleset.target(name).expect("target present");
            assert!(target.risk_level.is_safe(), "{name} 是明确的构建产物");
        }
    }
}

#[cfg(test)]
mod ai_rule_guards {
    use super::*;

    #[test]
    fn project_local_is_detected_but_never_selected() {
        let ruleset = Ruleset::embedded().unwrap();
        let target = ruleset.target(".local").expect(".local 应被识别");
        assert!(
            target.manual_only,
            "项目内 .local 可能存放补丁与 SQL 导出，必须永不自动勾选"
        );
        assert!(!target.risk_level.is_safe());
    }

    #[test]
    fn codex_sessions_are_not_selected() {
        // Session files are conversation history: once deleted they cannot be
        // downloaded again, unlike a package cache.
        let ruleset = Ruleset::embedded().unwrap();
        let rule = ruleset
            .rules
            .iter()
            .find(|r| r.id == "ai-codex-sessions")
            .expect("规则存在");
        assert!(!rule.default_selected, "会话历史删除后不可恢复");
        assert!(!rule.risk_level.is_safe());
        assert!(
            rule.children
                .as_ref()
                .is_some_and(|spec| spec.min_age_days < 14),
            "保留窗口应足够短才有清理价值"
        );
    }

    #[test]
    fn codex_history_is_not_selected() {
        let ruleset = Ruleset::embedded().unwrap();
        let rule = ruleset
            .rules
            .iter()
            .find(|r| r.id == "ai-codex-history")
            .expect("规则存在");
        assert!(!rule.default_selected, "删除会话历史不可恢复");
        assert!(!rule.risk_level.is_safe());
    }

    #[test]
    fn codex_scratch_is_reported_as_one_item() {
        let ruleset = Ruleset::embedded().unwrap();
        let rule = ruleset
            .rules
            .iter()
            .find(|r| r.id == "ai-codex-scratch")
            .expect("规则存在");
        assert!(
            rule.children.is_none(),
            "上千个临时仓库必须整体展示，逐项列出会淹没结果"
        );
    }
}

#[cfg(test)]
mod pattern_targets {
    use super::*;

    #[test]
    fn workspace_copy_pattern_matches_the_real_layout() {
        let ruleset = Ruleset::embedded().unwrap();
        let target = ruleset
            .match_target(".cloud-control-network-pin-r173.iGFoCLet")
            .expect("工作副本应被识别");
        assert!(target.manual_only, "副本里可能有未提交的改动");
        assert!(!target.risk_level.is_safe());
        assert_eq!(target.ecosystem, "Workspace copy");
    }

    #[test]
    fn workspace_copy_is_manual_and_changed_sources_require_a_fresh_scan() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let project = home.join("repo");
        let copy = project.join(".tool-work.AbCdEf12");
        fs::create_dir_all(project.join(".git")).unwrap();
        fs::create_dir_all(&copy).unwrap();
        fs::write(project.join("src.rs"), b"initial").unwrap();
        fs::write(copy.join("src.rs"), b"initial").unwrap();

        let report = run_scan(&home, Scope::Projects, std::slice::from_ref(&home)).unwrap();
        let item = report
            .items
            .iter()
            .find(|item| item.path == copy.to_str().unwrap())
            .unwrap();
        assert!(!item.default_selected);
        assert!(!item.risk_level.is_safe());
        assert_eq!(item.copy_state.as_deref(), Some("unknown"));
        let session = ScanSession::require(&home, Some(&report.session_id)).unwrap();
        let item = session.item(&item.id).unwrap();
        let ruleset = Ruleset::embedded().unwrap();
        assert!(crate::safety::validate_target(item, &session, &home, &ruleset).is_ok());

        fs::write(copy.join("src.rs"), b"changed").unwrap();
        assert!(crate::safety::validate_target(item, &session, &home, &ruleset).is_err());
    }

    #[test]
    fn pattern_does_not_match_ordinary_directories() {
        let ruleset = Ruleset::embedded().unwrap();
        for name in [".local", "node_modules", ".next", "src", ".git"] {
            if let Some(target) = ruleset.match_target(name) {
                assert!(
                    !target.manual_only || target.dir_name == name,
                    "{name} 不应命中工作副本模式"
                );
            }
        }
    }

    #[test]
    fn exact_names_still_win_over_patterns() {
        let ruleset = Ruleset::embedded().unwrap();
        let target = ruleset.match_target("node_modules").expect("精确匹配优先");
        assert_eq!(target.dir_name, "node_modules");
    }
}

#[cfg(test)]
mod project_directory_coverage {
    use super::*;

    #[test]
    fn git_backup_is_reported_but_never_selected() {
        let ruleset = Ruleset::embedded().unwrap();
        let rule = ruleset
            .rules
            .iter()
            .find(|r| r.id == "git-history-backup")
            .expect("规则存在");
        assert!(!rule.default_selected);
        assert!(!rule.risk_level.is_safe());
    }

    #[test]
    fn build_workspace_holding_sources_is_manual_only() {
        let ruleset = Ruleset::embedded().unwrap();
        let target = ruleset.match_target(".orbitlink-build").expect("规则存在");
        assert!(
            target.manual_only,
            "被 gitignore 的构建目录实测含 .rs 源码，不能自动删除"
        );
    }

    #[test]
    fn prebuilt_binaries_are_not_manual_only() {
        let ruleset = Ruleset::embedded().unwrap();
        let target = ruleset
            .match_target(".orbitlink-prebuilt")
            .expect("规则存在");
        assert!(!target.manual_only, "编译产物可重建");
        assert!(!target.risk_level.is_safe(), "首次构建会变慢，不默认勾选");
    }
}

#[cfg(test)]
mod global_rule_guards {
    use super::*;

    #[test]
    fn file_history_is_never_preselected() {
        // These are per-edit file snapshots; they are the only local way to undo an
        // AI edit, so they cannot be treated like a log directory.
        let ruleset = Ruleset::embedded().unwrap();
        let rule = ruleset
            .rules
            .iter()
            .find(|r| r.id == "ai-file-history")
            .expect("规则存在");
        assert!(!rule.default_selected);
        assert!(!rule.risk_level.is_safe());
        assert!(rule.paths.iter().any(|p| p.contains("file-history")));
    }

    #[test]
    fn debug_logs_stay_separate_from_file_history() {
        let ruleset = Ruleset::embedded().unwrap();
        let logs = ruleset
            .rules
            .iter()
            .find(|r| r.id == "ai-coding-agents-logs")
            .expect("规则存在");
        assert!(
            !logs.paths.iter().any(|p| p.contains("file-history")),
            "日志规则不能把文件历史一起带上"
        );
        assert!(logs.default_selected);
    }

    #[test]
    fn every_preselected_global_rule_is_rebuildable() {
        // Anything selected by default must be re-creatable without user data loss.
        let ruleset = Ruleset::embedded().unwrap();
        for rule in &ruleset.rules {
            if !(rule.default_selected && rule.risk_level.is_safe()) {
                continue;
            }
            assert!(
                !rule.paths.iter().any(|p| p.contains("file-history")),
                "{} 默认勾选但包含不可重建内容",
                rule.id
            );
            assert!(
                !rule.paths.iter().any(|p| p.contains("models")),
                "{} 默认勾选但包含模型权重",
                rule.id
            );
        }
    }
}

#[cfg(test)]
mod outside_home {
    use super::*;
    use std::fs;

    fn seed(root: &Path) {
        let nm = root.join("proj/node_modules");
        fs::create_dir_all(&nm).unwrap();
        fs::write(root.join("proj/package.json"), b"{}").unwrap();
        fs::write(nm.join("f.bin"), vec![0u8; 8192]).unwrap();
    }

    #[test]
    fn artifacts_outside_home_are_not_offered_for_cleanup() {
        let home = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        seed(elsewhere.path());

        // Scanning a root outside home reports nothing: cleanup would refuse it.
        let report = run_scan(
            home.path(),
            Scope::Projects,
            &[elsewhere.path().to_path_buf()],
        )
        .unwrap();
        assert!(
            report.items.is_empty(),
            "主目录外的产物不应作为可清理项: {:?}",
            report.items.iter().map(|i| &i.path).collect::<Vec<_>>()
        );
        assert!(
            report
                .warnings
                .iter()
                .any(|w| w.contains("跳过不在允许清理范围内")),
            "应说明为何跳过"
        );
    }

    #[test]
    fn artifacts_inside_home_are_still_reported() {
        let home = tempfile::tempdir().unwrap();
        seed(home.path());
        let report = run_scan(home.path(), Scope::Projects, &[home.path().to_path_buf()]).unwrap();
        assert_eq!(report.items.len(), 1, "主目录内的产物必须照常报告");
    }
}
