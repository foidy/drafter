use crate::cache::CacheManager;
use crate::config::{
    normalize_language, normalize_theme, normalize_theme_mode, save_config, AppConfig,
};
use crate::engine::analyze_draft_with_options;
use crate::models::{
    BootstrapPayload, ChampionDetail, DatasetBundle, DraftAnalysisResult, DraftState, Lane,
    PoolTier, RankTier, SlotTarget,
};
use crate::provider::DataProvider;
use crate::updater::{
    apply_update_and_relaunch, check_app_update as query_app_update, download_update_file,
    AppUpdateInfo, UpdateProgressEvent,
};
use std::collections::HashMap;
use std::sync::Arc;
use tauri::{AppHandle, Emitter};
use tokio::sync::{Mutex, RwLock};

pub type DetailCacheMap = Arc<RwLock<HashMap<(RankTier, u32, Lane), ChampionDetail>>>;

pub struct AppState {
    pub config: Arc<Mutex<AppConfig>>,
    pub dataset: Arc<RwLock<Option<DatasetBundle>>>,
    pub details: DetailCacheMap,
    pub provider: Arc<DataProvider>,
    pub cache: Arc<CacheManager>,
}

#[tauri::command]
pub async fn get_config(state: tauri::State<'_, AppState>) -> Result<AppConfig, String> {
    let cfg = state.config.lock().await;
    Ok(cfg.clone())
}

#[tauri::command]
pub async fn save_app_config(
    state: tauri::State<'_, AppState>,
    config: AppConfig,
) -> Result<(), String> {
    let mut cfg = state.config.lock().await;
    let mut to_save = config;
    to_save.theme = normalize_theme(&to_save.theme);
    to_save.theme_mode = normalize_theme_mode(&to_save.theme_mode);
    to_save.language = normalize_language(&to_save.language);
    let mut synced: Vec<u32> = to_save.pool_tiers.keys().copied().collect();
    synced.sort_unstable();
    to_save.champion_pool = synced;
    *cfg = to_save.clone();
    save_config(&to_save)
}

#[tauri::command]
pub async fn reset_app_config(state: tauri::State<'_, AppState>) -> Result<AppConfig, String> {
    let mut cfg = state.config.lock().await;
    let fresh = AppConfig::default();
    *cfg = fresh.clone();
    save_config(&fresh)?;
    Ok(fresh)
}

#[tauri::command]
pub async fn toggle_pool_champion(
    state: tauri::State<'_, AppState>,
    cid: u32,
) -> Result<HashMap<u32, PoolTier>, String> {
    let mut cfg = state.config.lock().await;
    if let std::collections::hash_map::Entry::Vacant(entry) = cfg.pool_tiers.entry(cid) {
        entry.insert(PoolTier::Core);
    } else {
        cfg.pool_tiers.remove(&cid);
    }
    let mut synced: Vec<u32> = cfg.pool_tiers.keys().copied().collect();
    synced.sort_unstable();
    cfg.champion_pool = synced;

    save_config(&cfg)?;
    Ok(cfg.pool_tiers.clone())
}

#[tauri::command]
pub async fn set_pool_champion_tier(
    state: tauri::State<'_, AppState>,
    cid: u32,
    tier: Option<PoolTier>,
) -> Result<HashMap<u32, PoolTier>, String> {
    let mut cfg = state.config.lock().await;
    match tier {
        Some(t) => {
            cfg.pool_tiers.insert(cid, t);
        }
        None => {
            cfg.pool_tiers.remove(&cid);
        }
    }
    let mut synced: Vec<u32> = cfg.pool_tiers.keys().copied().collect();
    synced.sort_unstable();
    cfg.champion_pool = synced;

    save_config(&cfg)?;
    Ok(cfg.pool_tiers.clone())
}

fn build_champion_lanes_map(bundle: &DatasetBundle) -> HashMap<u32, Vec<Lane>> {
    let mut map: HashMap<u32, Vec<Lane>> = HashMap::new();
    for lane in Lane::ALL {
        if let Some(snap) = bundle.tier_lanes.get(&(RankTier::EmeraldPlus, lane)) {
            for e in &snap.entries {
                if e.pr >= 0.45 && e.games >= 80 {
                    let list = map.entry(e.cid).or_default();
                    if !list.contains(&lane) {
                        list.push(lane);
                    }
                }
            }
        }
    }
    map
}

#[tauri::command]
pub async fn bootstrap_data(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
    force: bool,
) -> Result<BootstrapPayload, String> {
    let app_clone = app.clone();
    let (bundle, details) = state
        .provider
        .bootstrap_sync(&state.cache, force, move |ev| {
            let _ = app_clone.emit("sync-progress", &ev);
        })
        .await?;

    let payload = BootstrapPayload {
        version: bundle.version.clone(),
        patch: bundle.patch.clone(),
        champions: bundle.champions.clone(),
        champion_lanes: build_champion_lanes_map(&bundle),
        cache_info: bundle.cache_info.clone(),
        from_cache: bundle.from_cache,
    };

    {
        let mut ds_lock = state.dataset.write().await;
        *ds_lock = Some(bundle);
    }
    {
        let mut det_lock = state.details.write().await;
        *det_lock = details;
    }

    Ok(payload)
}

#[tauri::command]
pub async fn bootstrap_offline_fallback(
    state: tauri::State<'_, AppState>,
) -> Result<BootstrapPayload, String> {
    let (bundle, details) = DataProvider::load_offline_fallback(&state.cache)?;
    let payload = BootstrapPayload {
        version: bundle.version.clone(),
        patch: bundle.patch.clone(),
        champions: bundle.champions.clone(),
        champion_lanes: build_champion_lanes_map(&bundle),
        cache_info: bundle.cache_info.clone(),
        from_cache: true,
    };
    {
        let mut ds_lock = state.dataset.write().await;
        *ds_lock = Some(bundle);
    }
    {
        let mut det_lock = state.details.write().await;
        *det_lock = details;
    }
    Ok(payload)
}

#[tauri::command]
pub async fn fetch_champion_detail(
    state: tauri::State<'_, AppState>,
    tier: RankTier,
    cid: u32,
    lane: Lane,
) -> Result<bool, String> {
    let det_lock = state.details.read().await;
    Ok(det_lock.contains_key(&(tier, cid, lane)))
}

#[tauri::command]
pub async fn analyze_draft_cmd(
    state: tauri::State<'_, AppState>,
    draft: DraftState,
    tier: RankTier,
    target: SlotTarget,
    show_off_meta: bool,
    consider_pick_order: bool,
    all_lanes: Option<bool>,
) -> Result<DraftAnalysisResult, String> {
    let (pool_tiers, pool_bonus, pool_bonus_mode) = {
        let cfg = state.config.lock().await;
        (
            cfg.pool_tiers.clone(),
            cfg.pool_comfort_bonus,
            cfg.pool_bonus_mode,
        )
    };

    let ds_lock = state.dataset.read().await;
    let ds = ds_lock
        .as_ref()
        .ok_or_else(|| "Dataset not initialized".to_string())?;
    let det_lock = state.details.read().await;

    Ok(analyze_draft_with_options(
        ds,
        &det_lock,
        &draft,
        tier,
        target,
        &pool_tiers,
        pool_bonus,
        pool_bonus_mode,
        show_off_meta,
        consider_pick_order,
        all_lanes.unwrap_or(false),
    ))
}

#[tauri::command]
pub async fn check_app_update() -> Result<AppUpdateInfo, String> {
    query_app_update().await
}

#[tauri::command]
pub async fn install_app_update(
    app: AppHandle,
    download_url: String,
    is_installer: bool,
) -> Result<(), String> {
    let progress_app = app.clone();
    let downloaded_path = download_update_file(&download_url, is_installer, move |ev| {
        let _ = progress_app.emit("update-progress", ev);
    })
    .await?;

    apply_update_and_relaunch(&downloaded_path, is_installer)?;

    let _ = app.emit(
        "update-progress",
        UpdateProgressEvent {
            stage: "restarting".to_string(),
            percent: 100,
            speed: None,
        },
    );

    let exit_app = app.clone();
    tokio::spawn(async move {
        tokio::time::sleep(tokio::time::Duration::from_millis(350)).await;
        exit_app.exit(0);
    });

    Ok(())
}

#[tauri::command]
pub fn open_external_url(url: String) -> Result<(), String> {
    let trimmed = url.trim();
    if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        open::that(trimmed).map_err(|e| format!("Failed to open URL: {e}"))?;
        Ok(())
    } else {
        Err("Unsupported URL scheme".to_string())
    }
}

#[tauri::command]
pub fn window_start_dragging(window: tauri::WebviewWindow) {
    let _ = window.start_dragging();
}

#[tauri::command]
pub fn window_show(window: tauri::WebviewWindow) {
    let _ = window.show();
    let _ = window.set_focus();
}

#[tauri::command]
pub fn window_minimize(window: tauri::WebviewWindow) {
    let _ = window.minimize();
}

#[tauri::command]
pub fn window_toggle_maximize(window: tauri::WebviewWindow) -> bool {
    if window.is_maximized().unwrap_or(false) {
        let _ = window.unmaximize();
        false
    } else {
        let _ = window.maximize();
        true
    }
}

#[tauri::command]
pub fn is_window_maximized(window: tauri::WebviewWindow) -> bool {
    window.is_maximized().unwrap_or(false)
}

#[tauri::command]
pub fn window_close(app: AppHandle) {
    app.exit(0);
}

#[tauri::command]
pub fn check_is_windows_11() -> bool {
    crate::is_windows_11()
}

#[tauri::command]
pub fn update_window_theme(window: tauri::WebviewWindow, is_dark: bool) {
    crate::apply_window_effects(&window, is_dark);
}

#[cfg(test)]
mod tests {
    use super::open_external_url;

    #[test]
    fn test_open_external_url_rejects_unsafe_schemes() {
        assert!(open_external_url("cmd.exe".to_string()).is_err());
        assert!(open_external_url("file:///C:/Windows/win.ini".to_string()).is_err());
        assert!(open_external_url("javascript:alert(1)".to_string()).is_err());
    }
}
