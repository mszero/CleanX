use anyhow::{bail, Context, Result};
use std::path::{Component, Path, PathBuf};

pub fn home_dir() -> Result<PathBuf> {
    dirs::home_dir().context("无法定位用户主目录")
}

pub fn expand_home(raw: &str, home: &Path) -> Result<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        bail!("规则中包含空路径");
    }
    let expanded = if trimmed == "~" {
        home.to_path_buf()
    } else if let Some(rest) = trimmed.strip_prefix("~/") {
        home.join(rest)
    } else if trimmed.starts_with('~') {
        bail!("不支持的路径展开: {trimmed}");
    } else {
        PathBuf::from(trimmed)
    };
    if !expanded.is_absolute() {
        bail!("规则中的路径必须是绝对路径或 ~ 展开路径: {trimmed}");
    }
    Ok(normalize_lexical(&expanded))
}

pub fn normalize_lexical(path: &Path) -> PathBuf {
    let mut stack: Vec<Component> = Vec::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(stack.last(), Some(Component::Normal(_))) {
                    stack.pop();
                } else if !matches!(stack.last(), Some(Component::RootDir)) {
                    stack.push(component);
                }
            }
            other => stack.push(other),
        }
    }
    let mut normalized = PathBuf::new();
    for component in stack {
        normalized.push(component.as_os_str());
    }
    if normalized.as_os_str().is_empty() {
        PathBuf::from("/")
    } else {
        normalized
    }
}

pub fn is_within(candidate: &Path, root: &Path) -> bool {
    let candidate = normalize_lexical(candidate);
    let root = normalize_lexical(root);
    candidate == root || candidate.starts_with(&root)
}

pub fn is_strictly_within(candidate: &Path, root: &Path) -> bool {
    let candidate = normalize_lexical(candidate);
    let root = normalize_lexical(root);
    candidate != root && candidate.starts_with(&root)
}

pub fn protected_roots(home: &Path) -> Vec<PathBuf> {
    [
        home.to_path_buf(),
        home.join("Desktop"),
        home.join("Documents"),
        home.join("Downloads"),
        home.join("Library"),
        home.join("Movies"),
        home.join("Music"),
        home.join("Pictures"),
        home.join("Public"),
        home.join(".ssh"),
        home.join(".gnupg"),
    ]
    .into_iter()
    .map(|path| normalize_lexical(&path))
    .collect()
}

pub fn refused_path(path: &Path, home: &Path) -> Option<&'static str> {
    let normalized = normalize_lexical(path);
    if normalized == Path::new("/") {
        return Some("拒绝操作文件系统根目录");
    }
    if normalized == normalize_lexical(home) {
        return Some("拒绝操作用户主目录");
    }
    for root in protected_roots(home) {
        if normalized == root {
            return Some("该路径属于受保护的系统目录");
        }
    }
    None
}

pub fn resolve_existing(path: &Path) -> Result<PathBuf> {
    path.canonicalize()
        .with_context(|| format!("无法解析路径: {}", path.display()))
}

pub fn depth(path: &Path) -> usize {
    normalize_lexical(path).components().count()
}

pub fn parent_is_symlinked(path: &Path) -> bool {
    let Some(parent) = path.parent() else {
        return true;
    };
    match parent.canonicalize() {
        Ok(real) => normalize_lexical(&real) != normalize_lexical(parent),
        Err(_) => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_resolves_dot_segments() {
        let path = normalize_lexical(Path::new("/a/./b/../c"));
        assert_eq!(path, PathBuf::from("/a/c"));
    }

    #[test]
    fn containment_is_component_aware() {
        assert!(is_within(
            Path::new("/Users/ray/Code/x"),
            Path::new("/Users/ray/Code")
        ));
        assert!(!is_within(
            Path::new("/Users/ray/Code Evil"),
            Path::new("/Users/ray/Code")
        ));
    }

    #[test]
    fn expand_home_requires_absolute() {
        let home = Path::new("/Users/tester");
        assert_eq!(
            expand_home("~/Code", home).unwrap(),
            PathBuf::from("/Users/tester/Code")
        );
        assert!(expand_home("relative/dir", home).is_err());
    }
}
