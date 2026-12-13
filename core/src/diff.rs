use serde::{Deserialize, Serialize};

use crate::session::ScanSession;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SizeDelta {
    pub path: String,
    pub rule_id: String,
    pub before: u64,
    pub after: u64,
}

impl SizeDelta {
    pub fn change(&self) -> i64 {
        self.after as i64 - self.before as i64
    }

    pub fn grew(&self) -> bool {
        self.after > self.before
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanDiff {
    pub previous_session: String,
    pub current_session: String,
    /// Present in both scans with a changed size.
    pub resized: Vec<SizeDelta>,
    /// Newly appeared items.
    pub added: Vec<SizeDelta>,
    /// Items that vanished since the previous scan.
    pub removed: Vec<SizeDelta>,
    pub before_bytes: u64,
    pub after_bytes: u64,
}

impl ScanDiff {
    pub fn change(&self) -> i64 {
        self.after_bytes as i64 - self.before_bytes as i64
    }

    pub fn is_empty(&self) -> bool {
        self.resized.is_empty() && self.added.is_empty() && self.removed.is_empty()
    }
}

/// Compares two scans by path.
///
/// Items are matched on their path rather than their identifier: a scan assigns a
/// fresh set of identifiers, and the point of the diff is to show what changed on
/// disk, not what changed in the report.
pub fn diff(previous: &ScanSession, current: &ScanSession) -> ScanDiff {
    let before: std::collections::HashMap<&str, (&str, u64)> = previous
        .items
        .iter()
        .map(|item| (item.path.as_str(), (item.rule_id.as_str(), item.size_bytes)))
        .collect();
    let after: std::collections::HashMap<&str, (&str, u64)> = current
        .items
        .iter()
        .map(|item| (item.path.as_str(), (item.rule_id.as_str(), item.size_bytes)))
        .collect();

    let mut resized = Vec::new();
    let mut added = Vec::new();
    let mut removed = Vec::new();

    for (path, (rule_id, size)) in &after {
        match before.get(path) {
            Some((_, previous_size)) if previous_size != size => resized.push(SizeDelta {
                path: path.to_string(),
                rule_id: rule_id.to_string(),
                before: *previous_size,
                after: *size,
            }),
            Some(_) => {}
            None => added.push(SizeDelta {
                path: path.to_string(),
                rule_id: rule_id.to_string(),
                before: 0,
                after: *size,
            }),
        }
    }
    for (path, (rule_id, size)) in &before {
        if !after.contains_key(path) {
            removed.push(SizeDelta {
                path: path.to_string(),
                rule_id: rule_id.to_string(),
                before: *size,
                after: 0,
            });
        }
    }

    resized.sort_by_key(|delta| -delta.change().abs());
    added.sort_by_key(|delta| -(delta.after as i64));
    removed.sort_by_key(|delta| -(delta.before as i64));

    ScanDiff {
        previous_session: previous.session_id.clone(),
        current_session: current.session_id.clone(),
        resized,
        added,
        removed,
        before_bytes: previous.items.iter().map(|item| item.size_bytes).sum(),
        after_bytes: current.items.iter().map(|item| item.size_bytes).sum(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Category;

    fn session(id: &str, created: i64, items: &[(&str, u64)]) -> ScanSession {
        ScanSession {
            session_id: id.to_string(),
            created_at: created,
            created_at_nanos: 0,
            workspace_signatures: Default::default(),
            roots: Vec::new(),
            items: items
                .iter()
                .map(|(path, size)| crate::session::SessionItem {
                    id: path.to_string(),
                    path: path.to_string(),
                    rule_id: "project-node_modules".to_string(),
                    category: Category::DevTools,
                    size_bytes: *size,
                    identity: None,
                })
                .collect(),
        }
    }

    #[test]
    fn detects_growth_shrink_and_removal() {
        let before = session("a", 1, &[("/p/one", 100), ("/p/two", 200)]);
        let after = session("b", 2, &[("/p/one", 150), ("/p/three", 50)]);
        let diff = diff(&before, &after);

        assert_eq!(diff.resized.len(), 1);
        assert_eq!(diff.resized[0].path, "/p/one");
        assert_eq!(diff.resized[0].change(), 50);
        assert!(diff.resized[0].grew());

        assert_eq!(diff.added.len(), 1);
        assert_eq!(diff.added[0].path, "/p/three");

        assert_eq!(diff.removed.len(), 1);
        assert_eq!(diff.removed[0].path, "/p/two");
        assert_eq!(diff.removed[0].change(), -200);
    }

    #[test]
    fn identical_scans_produce_no_changes() {
        let items = &[("/p/one", 100)];
        let diff = diff(&session("a", 1, items), &session("b", 2, items));
        assert!(diff.is_empty());
        assert_eq!(diff.change(), 0);
    }

    #[test]
    fn totals_reflect_both_scans() {
        let before = session("a", 1, &[("/p/one", 100), ("/p/two", 200)]);
        let after = session("b", 2, &[("/p/one", 150)]);
        let diff = diff(&before, &after);
        assert_eq!(diff.before_bytes, 300);
        assert_eq!(diff.after_bytes, 150);
        assert_eq!(diff.change(), -150);
    }
}

#[cfg(test)]
mod ordering {
    use super::*;

    #[test]
    fn biggest_changes_come_first() {
        let report = |id: &str, created: i64, items: &[(&str, u64)]| ScanSession {
            session_id: id.to_string(),
            created_at: created,
            created_at_nanos: 0,
            workspace_signatures: Default::default(),
            roots: Vec::new(),
            items: items
                .iter()
                .map(|(path, size)| crate::session::SessionItem {
                    id: path.to_string(),
                    path: path.to_string(),
                    rule_id: "project-node_modules".to_string(),
                    category: crate::model::Category::DevTools,
                    size_bytes: *size,
                    identity: None,
                })
                .collect(),
        };

        let before = report("a", 1, &[("/p/one", 100), ("/p/two", 100), ("/p/gone", 10)]);
        let after = report("b", 2, &[("/p/one", 110), ("/p/two", 900), ("/p/new", 5)]);
        let diff = diff(&before, &after);

        assert_eq!(diff.resized[0].path, "/p/two", "变化最大的排在前面");
        assert_eq!(diff.resized[1].path, "/p/one");
        assert_eq!(diff.removed[0].path, "/p/gone");
    }
}
