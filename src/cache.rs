use crate::config::{get_appdata_dir, write_atomic};
use crate::models::{CacheInfo, SnapshotMeta};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const SUPPORTED_SNAPSHOT_SCHEMA: u32 = 1;

pub struct CacheManager {
    root: PathBuf,
}

pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn write_bytes_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp_path = path.with_extension("tmp");
    if fs::write(&tmp_path, bytes).is_ok() {
        if fs::rename(&tmp_path, path).is_ok() {
            return Ok(());
        }
        let _ = fs::remove_file(&tmp_path);
    }
    fs::write(path, bytes).map_err(|e| e.to_string())
}

impl CacheManager {
    pub fn new() -> Self {
        let root = get_appdata_dir().join("cache");
        let _ = fs::create_dir_all(&root);
        Self { root }
    }

    #[cfg(test)]
    pub fn with_root(root: PathBuf) -> Self {
        let _ = fs::create_dir_all(&root);
        Self { root }
    }

    pub fn snapshot_meta_path(&self) -> PathBuf {
        self.root.join("snapshot_meta.json")
    }

    pub fn snapshot_bundle_path(&self) -> PathBuf {
        self.root.join("snapshot_bundle.json.gz")
    }

    pub fn read_snapshot_meta(&self) -> Option<SnapshotMeta> {
        let content = fs::read_to_string(self.snapshot_meta_path()).ok()?;
        let meta: SnapshotMeta = serde_json::from_str(&content).ok()?;
        if meta.schema_version != SUPPORTED_SNAPSHOT_SCHEMA {
            return None;
        }
        Some(meta)
    }

    pub fn read_snapshot_bundle_bytes(&self) -> Option<Vec<u8>> {
        fs::read(self.snapshot_bundle_path()).ok()
    }

    #[cfg(test)]
    pub fn has_local_snapshot(&self) -> bool {
        self.read_snapshot_meta().is_some() && self.snapshot_bundle_path().exists()
    }

    pub fn write_snapshot(&self, meta: &SnapshotMeta, gz_bytes: &[u8]) -> Result<(), String> {
        write_bytes_atomic(&self.snapshot_bundle_path(), gz_bytes)?;
        let meta_json = serde_json::to_string_pretty(meta).map_err(|e| e.to_string())?;
        write_atomic(&self.snapshot_meta_path(), &meta_json)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn build_cache_info(
        &self,
        patch: &str,
        previous_patch: Option<String>,
        blended_with_previous: bool,
        generated_at: u64,
        details_count: usize,
        emerald_analysed: u64,
        master_analysed: u64,
        emerald_avg_wr: f64,
        master_avg_wr: f64,
    ) -> CacheInfo {
        let now = now_unix();
        let completed_at = if generated_at > 0 {
            Some(generated_at)
        } else {
            None
        };
        let age_seconds = completed_at.map(|ts| now.saturating_sub(ts));
        CacheInfo {
            patch: patch.to_string(),
            previous_patch,
            blended_with_previous,
            status: "complete".to_string(),
            completed_at,
            age_seconds,
            cached_champions_count: details_count,
            emerald_analysed,
            master_analysed,
            emerald_avg_wr,
            master_avg_wr,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_meta() -> SnapshotMeta {
        SnapshotMeta {
            schema_version: SUPPORTED_SNAPSHOT_SCHEMA,
            snapshot_id: "16.23-1700000000".to_string(),
            generated_at: 1_700_000_000,
            version: "16.23.1".to_string(),
            patch: "16.23".to_string(),
            previous_patch: Some("16.22".to_string()),
            blended_with_previous: false,
            champions_count: 173,
            details_count: 800,
            sha256: "abc123".to_string(),
            size_bytes: 12,
        }
    }

    #[test]
    fn test_snapshot_cache_roundtrip() {
        let root = std::env::temp_dir().join("foidy_drafter_snap_cache_test");
        let _ = fs::remove_dir_all(&root);
        let cm = CacheManager::with_root(root.clone());

        assert!(!cm.has_local_snapshot());
        let meta = sample_meta();
        cm.write_snapshot(&meta, b"gzip-payload").expect("write");
        assert!(cm.has_local_snapshot());
        let loaded = cm.read_snapshot_meta().expect("meta");
        assert_eq!(loaded.snapshot_id, meta.snapshot_id);
        assert_eq!(
            cm.read_snapshot_bundle_bytes().expect("bytes"),
            b"gzip-payload"
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_corrupted_meta_returns_none() {
        let root = std::env::temp_dir().join("foidy_drafter_snap_corrupt_test");
        let _ = fs::remove_dir_all(&root);
        let cm = CacheManager::with_root(root.clone());

        fs::write(cm.snapshot_meta_path(), "{broken json").expect("write");
        assert!(cm.read_snapshot_meta().is_none());
        assert!(!cm.has_local_snapshot());

        let _ = fs::remove_dir_all(&root);
    }
}
