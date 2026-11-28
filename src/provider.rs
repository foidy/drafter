use crate::cache::{CacheManager, SUPPORTED_SNAPSHOT_SCHEMA};
use crate::models::{
    BundledChampionsFile, ChampionDetail, DatasetBundle, Lane, RankTier, RemoteSnapshotBundle,
    SnapshotMeta, SyncProgressEvent,
};
use flate2::read::GzDecoder;
use futures_util::StreamExt;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::time::Duration;

pub const DATA_GITHUB_REPO: &str = "foidy/drafter-data";
const BUNDLED_CHAMPIONS_JSON: &str = include_str!("../ui/assets/champions_base.json");

pub type LoadedDataset = (DatasetBundle, HashMap<(RankTier, u32, Lane), ChampionDetail>);

pub struct DataProvider {
    client: reqwest::Client,
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn release_asset_url(tag: &str, filename: &str) -> String {
    format!(
        "https://github.com/{}/releases/download/{}/{}",
        DATA_GITHUB_REPO, tag, filename
    )
}

impl DataProvider {
    pub fn new() -> Result<Self, String> {
        let client = reqwest::Client::builder()
            .user_agent(format!("FoidyDrafter/{}", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(35))
            .build()
            .map_err(|e| format!("HTTP client error: {e}"))?;
        Ok(Self { client })
    }

    pub fn load_bundled_champions() -> Result<BundledChampionsFile, String> {
        serde_json::from_str(BUNDLED_CHAMPIONS_JSON)
            .map_err(|e| format!("Invalid bundled champions JSON: {e}"))
    }

    async fn fetch_remote_meta(&self) -> Result<(&'static str, SnapshotMeta), String> {
        let mut last_err = String::new();
        for tag in ["latest", "backup"] {
            let url = release_asset_url(tag, "meta.json");
            match self.client.get(&url).timeout(Duration::from_secs(10)).send().await {
                Ok(resp) if resp.status().is_success() => {
                    let meta: SnapshotMeta = resp
                        .json()
                        .await
                        .map_err(|e| format!("Invalid snapshot meta.json ({tag}): {e}"))?;
                    if meta.schema_version != SUPPORTED_SNAPSHOT_SCHEMA {
                        last_err = format!(
                            "Unsupported snapshot schema {} ({tag})",
                            meta.schema_version
                        );
                        continue;
                    }
                    return Ok((tag, meta));
                }
                Ok(resp) => {
                    last_err = format!("HTTP {} for {tag}/meta.json", resp.status());
                }
                Err(e) => {
                    last_err = format!("Network error ({tag}): {e}");
                }
            }
        }
        Err(last_err)
    }

    async fn download_bundle_gz<F>(
        &self,
        tag: &str,
        expected_size: u64,
        on_progress: &F,
    ) -> Result<Vec<u8>, String>
    where
        F: Fn(SyncProgressEvent),
    {
        let url = release_asset_url(tag, "bundle.json.gz");
        let resp = self
            .client
            .get(&url)
            .send()
            .await
            .map_err(|e| format!("Download error: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("HTTP {} downloading {tag}/bundle.json.gz", resp.status()));
        }

        let total = resp.content_length().unwrap_or(expected_size).max(1);
        let mut buf = Vec::with_capacity(total.min(16 * 1024 * 1024) as usize);
        let mut stream = resp.bytes_stream();
        let mut downloaded: u64 = 0;
        let mut last_pct: u8 = 0;

        while let Some(chunk_res) = stream.next().await {
            let chunk = chunk_res.map_err(|e| format!("Stream read error: {e}"))?;
            buf.extend_from_slice(&chunk);
            downloaded = downloaded.saturating_add(chunk.len() as u64);
            let pct = (18.0 + (downloaded as f64 / total as f64).min(1.0) * 70.0).round() as u8;
            if pct > last_pct {
                last_pct = pct;
                on_progress(SyncProgressEvent {
                    stage: "download".to_string(),
                    detail: format!(
                        "{:.1} / {:.1} MB",
                        downloaded as f64 / (1024.0 * 1024.0),
                        total as f64 / (1024.0 * 1024.0)
                    ),
                    completed: downloaded as usize,
                    total: total as usize,
                    percent: pct.min(88),
                });
            }
        }
        Ok(buf)
    }

    pub fn parse_snapshot_gz(
        cache: &CacheManager,
        gz_bytes: &[u8],
        expected_sha256: Option<&str>,
        from_cache: bool,
    ) -> Result<LoadedDataset, String> {
        if let Some(expected) = expected_sha256 {
            if !expected.is_empty() {
                let actual = sha256_hex(gz_bytes);
                if !actual.eq_ignore_ascii_case(expected) {
                    return Err("Snapshot integrity check (SHA-256) failed".to_string());
                }
            }
        }

        let mut decoder = GzDecoder::new(gz_bytes);
        let mut raw_json = String::new();
        decoder
            .read_to_string(&mut raw_json)
            .map_err(|e| format!("Failed to decompress snapshot: {e}"))?;

        let snap: RemoteSnapshotBundle = serde_json::from_str(&raw_json)
            .map_err(|e| format!("Failed to parse snapshot JSON: {e}"))?;

        if snap.tier_lanes.is_empty() || snap.champions.is_empty() {
            return Err("Snapshot contains empty dataset".to_string());
        }

        let bundled = Self::load_bundled_champions()?;
        let bundled_ids: HashSet<&str> = bundled.champions.iter().map(|c| c.id.as_str()).collect();

        let mut champions = snap.champions;
        for c in &mut champions {
            if !bundled_ids.contains(c.id.as_str()) && c.icon_url.is_none() {
                c.icon_url = Some(format!(
                    "https://ddragon.leagueoflegends.com/cdn/{}/img/champion/{}.png",
                    snap.version, c.id
                ));
            }
        }

        let mut tier_lanes = HashMap::with_capacity(snap.tier_lanes.len());
        for tl in snap.tier_lanes {
            tier_lanes.insert((tl.tier, tl.lane), tl);
        }

        let mut details = HashMap::with_capacity(snap.details.len());
        for d in snap.details {
            details.insert((d.tier, d.cid, d.lane), d);
        }

        let (e_analysed, e_avg) = tier_lanes
            .get(&(RankTier::EmeraldPlus, Lane::Top))
            .map(|s| (s.analysed, s.avg_wr))
            .unwrap_or((0, 51.5));
        let (m_analysed, m_avg) = tier_lanes
            .get(&(RankTier::MasterPlus, Lane::Top))
            .map(|s| (s.analysed, s.avg_wr))
            .unwrap_or((0, 52.0));

        let cache_info = cache.build_cache_info(
            &snap.patch,
            snap.previous_patch,
            snap.blended_with_previous,
            snap.generated_at,
            details.len(),
            e_analysed,
            m_analysed,
            e_avg,
            m_avg,
        );

        let dataset = DatasetBundle {
            version: snap.version,
            patch: snap.patch,
            champions,
            tier_lanes,
            from_cache,
            cache_info,
        };
        Ok((dataset, details))
    }

    pub fn load_offline_fallback(cache: &CacheManager) -> Result<LoadedDataset, String> {
        let meta = cache
            .read_snapshot_meta()
            .ok_or_else(|| "No local snapshot cache found".to_string())?;
        let gz_bytes = cache
            .read_snapshot_bundle_bytes()
            .ok_or_else(|| "Local snapshot bundle is missing".to_string())?;
        Self::parse_snapshot_gz(cache, &gz_bytes, Some(&meta.sha256), true)
    }

    pub async fn bootstrap_sync<F>(
        &self,
        cache: &CacheManager,
        force: bool,
        on_progress: F,
    ) -> Result<LoadedDataset, String>
    where
        F: Fn(SyncProgressEvent),
    {
        on_progress(SyncProgressEvent {
            stage: "check_cache".to_string(),
            detail: String::new(),
            completed: 0,
            total: 100,
            percent: 6,
        });

        let local_meta = cache.read_snapshot_meta();

        on_progress(SyncProgressEvent {
            stage: "check_remote".to_string(),
            detail: String::new(),
            completed: 12,
            total: 100,
            percent: 12,
        });

        match self.fetch_remote_meta().await {
            Ok((tag, remote_meta)) => {
                let up_to_date = !force
                    && local_meta
                        .as_ref()
                        .map(|lm| {
                            lm.snapshot_id == remote_meta.snapshot_id
                                && lm.sha256.eq_ignore_ascii_case(&remote_meta.sha256)
                        })
                        .unwrap_or(false);

                if up_to_date {
                    if let Ok(loaded) = Self::load_offline_fallback(cache) {
                        on_progress(SyncProgressEvent {
                            stage: "ready".to_string(),
                            detail: format!("Patch {}", loaded.0.patch),
                            completed: 100,
                            total: 100,
                            percent: 100,
                        });
                        return Ok(loaded);
                    }
                }

                match self
                    .download_bundle_gz(tag, remote_meta.size_bytes, &on_progress)
                    .await
                {
                    Ok(gz_bytes) => {
                        on_progress(SyncProgressEvent {
                            stage: "unpack".to_string(),
                            detail: remote_meta.patch.clone(),
                            completed: 92,
                            total: 100,
                            percent: 92,
                        });
                        let loaded = Self::parse_snapshot_gz(
                            cache,
                            &gz_bytes,
                            Some(&remote_meta.sha256),
                            false,
                        )?;
                        let _ = cache.write_snapshot(&remote_meta, &gz_bytes);
                        on_progress(SyncProgressEvent {
                            stage: "ready".to_string(),
                            detail: format!("Patch {}", loaded.0.patch),
                            completed: 100,
                            total: 100,
                            percent: 100,
                        });
                        Ok(loaded)
                    }
                    Err(dl_err) => {
                        if !force {
                            if let Ok(loaded) = Self::load_offline_fallback(cache) {
                                on_progress(SyncProgressEvent {
                                    stage: "ready".to_string(),
                                    detail: format!("Offline ({})", loaded.0.patch),
                                    completed: 100,
                                    total: 100,
                                    percent: 100,
                                });
                                return Ok(loaded);
                            }
                        }
                        Err(dl_err)
                    }
                }
            }
            Err(remote_err) => {
                if !force {
                    if let Ok(loaded) = Self::load_offline_fallback(cache) {
                        on_progress(SyncProgressEvent {
                            stage: "ready".to_string(),
                            detail: format!("Offline ({})", loaded.0.patch),
                            completed: 100,
                            total: 100,
                            percent: 100,
                        });
                        return Ok(loaded);
                    }
                }
                Err(format!("Failed to check statistics snapshot: {remote_err}"))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{ChampionMeta, TierEntry, TierLaneSnapshot};
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use std::io::Write;

    #[test]
    fn test_snapshot_gzip_roundtrip_and_sha256_verification() {
        let root = std::env::temp_dir().join("foidy_drafter_provider_snap_test");
        let _ = std::fs::remove_dir_all(&root);
        let cm = CacheManager::with_root(root.clone());

        let snap = RemoteSnapshotBundle {
            schema_version: SUPPORTED_SNAPSHOT_SCHEMA,
            snapshot_id: "16.23-1700000000".to_string(),
            generated_at: 1_700_000_000,
            version: "16.23.1".to_string(),
            patch: "16.23".to_string(),
            previous_patch: Some("16.22".to_string()),
            blended_with_previous: false,
            champions: vec![ChampionMeta {
                cid: 103,
                id: "Ahri".to_string(),
                slug: "ahri".to_string(),
                name_en: "Ahri".to_string(),
                name_ru: "Ари".to_string(),
                tags: vec!["Mage".to_string()],
                attack: 3,
                defense: 4,
                magic: 8,
                icon_url: None,
            }],
            tier_lanes: vec![TierLaneSnapshot {
                patch: "16.23".to_string(),
                tier: RankTier::EmeraldPlus,
                lane: Lane::Middle,
                avg_wr: 51.5,
                analysed: 100_000,
                fetched_at: 1_700_000_000,
                entries: vec![TierEntry {
                    cid: 103,
                    lane: Lane::Middle,
                    rank: 1,
                    tier: "S".to_string(),
                    wr: 52.4,
                    avg_wr_delta: 0.9,
                    pr: 8.2,
                    br: 4.1,
                    pbi: 18.0,
                    games: 15_000,
                    pct_lane: 96.0,
                }],
            }],
            details: Vec::new(),
        };

        let raw = serde_json::to_vec(&snap).expect("serialize");
        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        enc.write_all(&raw).expect("gz write");
        let gz_bytes = enc.finish().expect("gz finish");
        let hash = sha256_hex(&gz_bytes);

        let (ds, details) =
            DataProvider::parse_snapshot_gz(&cm, &gz_bytes, Some(&hash), false).expect("parse ok");
        assert_eq!(ds.patch, "16.23");
        assert_eq!(ds.champions.len(), 1);
        assert!(details.is_empty());

        let bad = DataProvider::parse_snapshot_gz(&cm, &gz_bytes, Some("0000badhash"), false);
        assert!(bad.is_err());

        let _ = std::fs::remove_dir_all(&root);
    }
}
