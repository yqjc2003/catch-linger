//! Decision rules for synchronizing one local database with one cloud database.

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SyncDecision { Upload, Download, Unchanged }

/// Timestamps are UTC milliseconds. A missing cloud file is distinct from a
/// missing timestamp on an existing file: the latter must stop synchronization.
pub(crate) fn decide(local: i64, remote: Option<i64>, cloud_file_exists: bool) -> Result<SyncDecision, &'static str> {
    if local < 0 { return Err("本地更新时间无效"); }
    match (cloud_file_exists, remote) {
        (false, None) => Ok(SyncDecision::Upload),
        (false, Some(_)) => Err("云端时间记录与数据库文件不一致"),
        (true, None) => Err("云端数据库缺少更新时间"),
        (true, Some(value)) if value < 0 => Err("云端更新时间无效"),
        (true, Some(value)) if local > value => Ok(SyncDecision::Upload),
        (true, Some(value)) if local < value => Ok(SyncDecision::Download),
        (true, Some(_)) => Ok(SyncDecision::Unchanged),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chooses_newer_side() {
        assert_eq!(decide(2, Some(1), true), Ok(SyncDecision::Upload));
        assert_eq!(decide(1, Some(2), true), Ok(SyncDecision::Download));
        assert_eq!(decide(2, Some(2), true), Ok(SyncDecision::Unchanged));
        assert_eq!(decide(2, None, false), Ok(SyncDecision::Upload));
    }
    #[test]
    fn rejects_inconsistent_metadata() {
        assert!(decide(1, None, true).is_err());
        assert!(decide(1, Some(2), false).is_err());
        assert!(decide(-1, Some(2), true).is_err());
        assert!(decide(1, Some(-2), true).is_err());
    }
}
