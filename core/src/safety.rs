use anyhow::{bail, Context, Result};
use std::fs;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::{Path, PathBuf};

use crate::model::Category;
use crate::paths::{depth, is_strictly_within, is_within, normalize_lexical, resolve_existing};
use crate::rules::Ruleset;
use crate::safe_fs::rejected_directory;
use crate::session::{ScanSession, SessionItem};

const MAX_DEPTH: usize = 64;

/// Where cleanup is allowed to reach.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CleanupScope {
    /// Only the home directory. The default, and what every caller gets unless it
    /// opts in explicitly.
    #[default]
    Home,
    /// Home plus removable volumes mounted under /Volumes.
    HomeAndRemovableVolumes,
}

impl CleanupScope {
    /// Accepts a path at most two levels below the mount point, such as
    /// `/Volumes/Backup/proj`, and never the mount point itself.
    ///
    /// A volume can hold any tree; allowing an arbitrary depth inside someone else's
    /// disk is a much larger surface than enabling this option implies.
    pub fn permits_volume_path(real: &Path) -> bool {
        let Ok(rest) = real.strip_prefix("/Volumes") else {
            return false;
        };
        let mut parts = rest.iter();
        let Some(volume) = parts.next() else {
            return false;
        };
        // `/Volumes/<vol>` is the mount point itself; never a target.
        if parts.next().is_none() {
            return false;
        }
        if parts.count() > 1 {
            return false;
        }
        // System volumes must never be targets.
        let name = volume.to_string_lossy();
        !["Macintosh HD", "Recovery", "VM", "Preboot", "Update"].contains(&name.as_ref())
    }
}

pub struct ValidatedTarget {
    pub item: SessionItem,
    pub real_path: PathBuf,
    pub size_bytes: u64,
}

pub fn validate_target(
    item: &SessionItem,
    session: &ScanSession,
    home: &Path,
    ruleset: &Ruleset,
) -> Result<ValidatedTarget> {
    validate_target_in(item, session, home, ruleset, CleanupScope::Home)
}

pub fn validate_target_in(
    item: &SessionItem,
    session: &ScanSession,
    home: &Path,
    ruleset: &Ruleset,
    scope: CleanupScope,
) -> Result<ValidatedTarget> {
    let real_path = validate_target_path(item, session, home, ruleset, scope)?;
    let size_bytes = crate::size::dir_size(&real_path);
    Ok(ValidatedTarget {
        item: item.clone(),
        real_path,
        size_bytes,
    })
}

/// Preflight checks the same path policy as execution. Only execution measures
/// the tree, immediately before identity verification and the audit record.
pub fn validate_target_path(
    item: &SessionItem,
    session: &ScanSession,
    home: &Path,
    ruleset: &Ruleset,
    scope: CleanupScope,
) -> Result<PathBuf> {
    let lexical = normalize_lexical(Path::new(&item.path));
    if let Some(reason) = rejected_directory(&lexical, home) {
        bail!("{reason}: {}", item.path);
    }
    if depth(&lexical) > MAX_DEPTH {
        bail!("路径层级异常，已拒绝: {}", item.path);
    }
    if !lexical.exists() {
        bail!("目标已不存在: {}", item.path);
    }
    let metadata = fs::symlink_metadata(&lexical)
        .with_context(|| format!("无法读取目标信息 {}", item.path))?;
    if metadata.file_type().is_symlink() {
        bail!("拒绝清理符号链接本身: {}", item.path);
    }
    if metadata.file_type().is_socket() || metadata.file_type().is_fifo() {
        bail!("拒绝清理特殊文件: {}", item.path);
    }

    let real_path = resolve_existing(&lexical)?;
    let real_home = resolve_existing(home)?;
    let inside_home = is_strictly_within(&real_path, &real_home);
    let inside_volume = scope == CleanupScope::HomeAndRemovableVolumes
        && CleanupScope::permits_volume_path(&real_path);
    if !inside_home && !inside_volume {
        bail!(
            "目标解析后不在允许清理的范围内，已拒绝: {}",
            real_path.display()
        );
    }
    if let Some(reason) = rejected_directory(&real_path, &real_home) {
        bail!("{reason}: {}", real_path.display());
    }

    if let Some(parent) = real_path.parent() {
        let real_parent = resolve_existing(parent)
            .with_context(|| format!("无法解析上级目录 {}", parent.display()))?;
        if real_parent != parent {
            bail!("目标所在目录是符号链接，已拒绝: {}", item.path);
        }
    }

    match item.category {
        Category::Projects => {
            validate_project_artifact(item, session, &real_home, ruleset, &real_path)?;
        }
        _ => {
            if !ruleset.rule_owns_path(&item.rule_id, &real_home, &real_path) {
                bail!(
                    "目标不属于规则 {} 的受控路径，已拒绝: {}",
                    item.rule_id,
                    item.path
                );
            }
        }
    }

    if is_mount_point(&real_path) {
        bail!("目标是挂载点，已拒绝: {}", item.path);
    }

    Ok(real_path)
}

fn validate_project_artifact(
    item: &SessionItem,
    session: &ScanSession,
    home: &Path,
    ruleset: &Ruleset,
    real_path: &Path,
) -> Result<()> {
    let artifact = item
        .rule_id
        .strip_prefix("project-")
        .context("项目规则标识损坏，已拒绝")?;
    let Some(target) = ruleset.match_target(artifact) else {
        bail!("未知的项目清理目标 {}，已拒绝", artifact);
    };
    let file_name = real_path
        .file_name()
        .and_then(|name| name.to_str())
        .context("项目路径缺少目录名，已拒绝")?;
    if file_name != artifact {
        bail!("目标目录名与规则不匹配，已拒绝: {}", item.path);
    }
    let project = real_path.parent().context("项目路径缺少上级目录，已拒绝")?;
    let marker = project.join(&target.marker_file);
    let marker_ok = marker.is_file() || (target.ecosystem == "Workspace copy" && marker.is_dir());
    if !marker_ok {
        bail!(
            "缺少 {} 项目特征，已拒绝: {}",
            target.marker_file,
            item.path
        );
    }

    let inside_scan_root = session
        .roots
        .iter()
        .filter_map(|root| resolve_existing(Path::new(root)).ok())
        .any(|root| is_within(real_path, &root));
    if !inside_scan_root {
        bail!("目标不在本次扫描目录内，已拒绝: {}", item.path);
    }
    if is_within(home, real_path) {
        bail!("目标覆盖用户主目录，已拒绝");
    }
    if target.ecosystem == "Workspace copy" {
        let expected = session
            .workspace_signatures
            .get(&item.path)
            .context("缺少工作区副本核验记录，请重新扫描并确认")?;
        let (_, current) = crate::workspace::inspect(real_path, project)
            .context("无法重新核验工作区副本，请手动检查")?;
        if &current != expected {
            bail!("工作区副本或父项目的重要文件已变化，请重新扫描并确认");
        }
    }
    Ok(())
}

fn is_mount_point(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    let Some(parent) = path.parent() else {
        return true;
    };
    let Ok(parent_meta) = fs::metadata(parent) else {
        return false;
    };
    meta.dev() != parent_meta.dev()
}

pub fn ensure_writable_state(home: &Path) -> Result<()> {
    let dir = crate::audit::state_dir(home);
    if dir.exists() {
        let meta =
            fs::metadata(&dir).with_context(|| format!("无法读取状态目录 {}", dir.display()))?;
        if !meta.is_dir() {
            bail!("状态目录被占用，已停止清理: {}", dir.display());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::SessionItem;
    use std::io::Write;

    fn ruleset() -> Ruleset {
        Ruleset::embedded().unwrap()
    }

    #[test]
    fn rejects_home_itself() {
        let home = tempfile::tempdir().unwrap();
        let session = ScanSession {
            session_id: "x".into(),
            created_at: 0,
            created_at_nanos: 0,
            workspace_signatures: Default::default(),
            roots: vec![home.path().display().to_string()],
            items: vec![],
        };
        let item = SessionItem {
            id: "1".into(),
            path: home.path().display().to_string(),
            rule_id: "xcode-derived-data".into(),
            category: Category::DevTools,
            size_bytes: 1,
            identity: None,
        };
        assert!(validate_target(&item, &session, home.path(), &ruleset()).is_err());
    }

    #[test]
    fn rejects_symlink_target() {
        let home = tempfile::tempdir().unwrap();
        let real = home.path().join("real.cache");
        fs::create_dir(&real).unwrap();
        let link = home.path().join("link.cache");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let session = ScanSession {
            session_id: "x".into(),
            created_at: 0,
            created_at_nanos: 0,
            workspace_signatures: Default::default(),
            roots: vec![home.path().display().to_string()],
            items: vec![],
        };
        let item = SessionItem {
            id: "1".into(),
            path: link.display().to_string(),
            rule_id: "xcode-derived-data".into(),
            category: Category::DevTools,
            size_bytes: 1,
            identity: None,
        };
        assert!(validate_target(&item, &session, home.path(), &ruleset()).is_err());
    }

    #[test]
    fn accepts_artifact_with_marker() {
        let home = tempfile::tempdir().unwrap();
        let project = home.path().join("proj");
        fs::create_dir(&project).unwrap();
        let mut marker = fs::File::create(project.join("package.json")).unwrap();
        marker.write_all(b"{}").unwrap();
        let artifact = project.join("node_modules");
        fs::create_dir(&artifact).unwrap();
        let session = ScanSession {
            session_id: "x".into(),
            created_at: 0,
            created_at_nanos: 0,
            workspace_signatures: Default::default(),
            roots: vec![home.path().display().to_string()],
            items: vec![],
        };
        let item = SessionItem {
            id: "1".into(),
            path: artifact.display().to_string(),
            rule_id: "project-node_modules".into(),
            category: Category::Projects,
            size_bytes: 1,
            identity: None,
        };
        let validated = validate_target(&item, &session, home.path(), &ruleset()).unwrap();
        assert_eq!(validated.real_path, artifact.canonicalize().unwrap());
    }

    #[test]
    fn rejects_artifact_without_marker() {
        let home = tempfile::tempdir().unwrap();
        let project = home.path().join("proj");
        fs::create_dir(&project).unwrap();
        let mut marker = fs::File::create(project.join("Cargo.toml")).unwrap();
        marker.write_all(b"").unwrap();
        let artifact = project.join("node_modules");
        fs::create_dir(&artifact).unwrap();
        let session = ScanSession {
            session_id: "x".into(),
            created_at: 0,
            created_at_nanos: 0,
            workspace_signatures: Default::default(),
            roots: vec![home.path().display().to_string()],
            items: vec![],
        };
        let item = SessionItem {
            id: "1".into(),
            path: artifact.display().to_string(),
            rule_id: "project-node_modules".into(),
            category: Category::Projects,
            size_bytes: 1,
            identity: None,
        };
        assert!(validate_target(&item, &session, home.path(), &ruleset()).is_err());
    }

    #[test]
    fn rejects_artifact_outside_scan_roots() {
        let home = tempfile::tempdir().unwrap();
        let project = home.path().join("proj");
        fs::create_dir(&project).unwrap();
        let mut marker = fs::File::create(project.join("package.json")).unwrap();
        marker.write_all(b"{}").unwrap();
        let artifact = project.join("node_modules");
        fs::create_dir(&artifact).unwrap();
        let session = ScanSession {
            session_id: "x".into(),
            created_at: 0,
            created_at_nanos: 0,
            workspace_signatures: Default::default(),
            roots: vec![home.path().join("elsewhere").display().to_string()],
            items: vec![],
        };
        let item = SessionItem {
            id: "1".into(),
            path: artifact.display().to_string(),
            rule_id: "project-node_modules".into(),
            category: Category::Projects,
            size_bytes: 1,
            identity: None,
        };
        assert!(validate_target(&item, &session, home.path(), &ruleset()).is_err());
    }

    #[test]
    fn rejects_global_path_outside_rule() {
        let home = tempfile::tempdir().unwrap();
        let stray = home.path().join("stray");
        fs::create_dir(&stray).unwrap();
        let session = ScanSession {
            session_id: "x".into(),
            created_at: 0,
            created_at_nanos: 0,
            workspace_signatures: Default::default(),
            roots: vec![],
            items: vec![],
        };
        let item = SessionItem {
            id: "1".into(),
            path: stray.display().to_string(),
            rule_id: "xcode-derived-data".into(),
            category: Category::DevTools,
            size_bytes: 1,
            identity: None,
        };
        assert!(validate_target(&item, &session, home.path(), &ruleset()).is_err());
    }
}

#[cfg(test)]
mod cleanup_scope {
    use super::*;

    #[test]
    fn home_scope_is_the_default() {
        assert_eq!(CleanupScope::default(), CleanupScope::Home);
    }

    #[test]
    fn volume_paths_are_limited_to_two_levels() {
        for (path, allowed) in [
            ("/Volumes/XV", false),
            ("/Volumes/XV/proj", true),
            ("/Volumes/XV/proj/node_modules", true),
            ("/Volumes/XV/a/b/c", false),
            ("/Volumes", false),
            ("/Users/ray/Library", false),
        ] {
            assert_eq!(
                CleanupScope::permits_volume_path(Path::new(path)),
                allowed,
                "{path}"
            );
        }
    }

    #[test]
    fn system_volumes_are_never_targets() {
        for path in [
            "/Volumes/Macintosh HD/Users",
            "/Volumes/Recovery/data",
            "/Volumes/VM/x",
            "/Volumes/Preboot/x",
            "/Volumes/Update/x",
        ] {
            assert!(
                !CleanupScope::permits_volume_path(Path::new(path)),
                "{path} 不能作为清理目标"
            );
        }
    }
}
