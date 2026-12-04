//! Provider-independent three-way merge decisions for cloud synchronization.
//!
//! `base` is the last common version, not the most recently observed version.
//! A conflict must be presented to the user before the base can be advanced.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub(crate) enum Version<T> {
    Deleted,
    Present(T),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Decision<T> {
    Resolved(Version<T>),
    Conflict { base: Option<Version<T>>, local: Version<T>, remote: Version<T> },
}

/// Merge one identity. Missing base represents an identity never synchronized.
/// Deletions are explicit tombstones, so absence in an incomplete listing cannot
/// accidentally erase a record.
pub(crate) fn merge_version<T: Clone + Eq>(
    base: Option<&Version<T>>,
    local: &Version<T>,
    remote: &Version<T>,
) -> Decision<T> {
    if local == remote {
        return Decision::Resolved(local.clone());
    }
    if base == Some(local) {
        return Decision::Resolved(remote.clone());
    }
    if base == Some(remote) {
        return Decision::Resolved(local.clone());
    }
    Decision::Conflict { base: base.cloned(), local: local.clone(), remote: remote.clone() }
}

/// Every side must explicitly represent each known identity, including tombstones.
/// Missing entries are rejected rather than interpreted as deletions.
pub(crate) fn merge_collection<T: Clone + Eq>(
    base: &BTreeMap<String, Version<T>>,
    local: &BTreeMap<String, Version<T>>,
    remote: &BTreeMap<String, Version<T>>,
) -> Result<BTreeMap<String, Decision<T>>, String> {
    let keys: BTreeSet<_> = base.keys().chain(local.keys()).chain(remote.keys()).collect();
    let mut result = BTreeMap::new();
    for key in keys {
        let l = local.get(key).ok_or_else(|| format!("本地缺少同步记录：{key}"))?;
        let r = remote.get(key).ok_or_else(|| format!("云端缺少同步记录：{key}"))?;
        result.insert(key.clone(), merge_version(base.get(key), l, r));
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Version::{Deleted, Present};

    #[test]
    fn merges_one_sided_changes_and_deletions() {
        assert_eq!(merge_version(Some(&Present(1)), &Present(2), &Present(1)), Decision::Resolved(Present(2)));
        assert_eq!(merge_version(Some(&Present(1)), &Present(1), &Deleted), Decision::Resolved(Deleted));
        assert_eq!(merge_version(None, &Present(1), &Present(1)), Decision::Resolved(Present(1)));
    }

    #[test]
    fn preserves_both_sides_of_concurrent_edits_and_delete_edit() {
        assert!(matches!(merge_version(Some(&Present(1)), &Present(2), &Present(3)), Decision::Conflict { local: Present(2), remote: Present(3), .. }));
        assert!(matches!(merge_version(Some(&Present(1)), &Deleted, &Present(2)), Decision::Conflict { local: Deleted, remote: Present(2), .. }));
        assert!(matches!(merge_version(None, &Present(1), &Present(2)), Decision::Conflict { .. }));
    }

    #[test]
    fn rejects_missing_entries_instead_of_assuming_deletion() {
        let base = BTreeMap::from([("id".into(), Present(1))]);
        assert!(merge_collection(&base, &base, &BTreeMap::new()).is_err());
    }
}
