use crate::models::{BuildSite, PoolBonusMode, PoolTier, RankTier};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default = "default_rank")]
    pub default_rank: RankTier,

    #[serde(default = "default_true")]
    pub pool_comfort_bonus: bool,

    #[serde(default = "default_pool_bonus_mode")]
    pub pool_bonus_mode: PoolBonusMode,

    #[serde(default)]
    pub show_off_meta: bool,

    #[serde(default)]
    pub show_detailed_stats: bool,

    #[serde(default)]
    pub consider_pick_order: bool,

    #[serde(default)]
    pub flex_only: bool,

    #[serde(default)]
    pub pool_only: bool,

    #[serde(default = "default_sort_by")]
    pub sort_by: String,

    #[serde(default)]
    pub fearless_mode: bool,

    #[serde(default = "default_all_lane")]
    pub ban_role_filter: String,

    #[serde(default = "default_all_lane")]
    pub pool_lane_filter: String,

    #[serde(default)]
    pub build_site: BuildSite,

    #[serde(default)]
    pub champion_pool: Vec<u32>,

    #[serde(default)]
    pub pool_tiers: HashMap<u32, PoolTier>,

    #[serde(default = "default_theme")]
    pub theme: String,

    #[serde(default = "default_theme_mode")]
    pub theme_mode: String,

    #[serde(default = "default_language")]
    pub language: String,
}

fn default_rank() -> RankTier {
    RankTier::EmeraldPlus
}

fn default_pool_bonus_mode() -> PoolBonusMode {
    PoolBonusMode::Tiered
}

fn default_true() -> bool {
    true
}

fn default_sort_by() -> String {
    "score".to_string()
}

fn default_all_lane() -> String {
    "all".to_string()
}

fn default_theme() -> String {
    "monochrome".to_string()
}

fn default_theme_mode() -> String {
    "dark".to_string()
}

pub fn detect_system_language() -> String {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetUserDefaultUILanguage() -> u16;
        }
        let lang_id = unsafe { GetUserDefaultUILanguage() };
        let primary_lang = lang_id & 0x03FF;
        if primary_lang == 0x19 {
            return "ru".to_string();
        }
        "en".to_string()
    }
    #[cfg(not(windows))]
    {
        for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
            if let Ok(val) = std::env::var(var) {
                let lower = val.to_ascii_lowercase();
                if lower.starts_with("ru") {
                    return "ru".to_string();
                }
                if !lower.is_empty() && lower != "c" && lower != "posix" {
                    return "en".to_string();
                }
            }
        }
        "en".to_string()
    }
}

fn default_language() -> String {
    detect_system_language()
}

pub fn normalize_sort_by(sort: &str) -> String {
    match sort.trim().to_lowercase().as_str() {
        "tier" => "tier".to_string(),
        "wr" => "wr".to_string(),
        "pr" => "pr".to_string(),
        "impact" => "impact".to_string(),
        _ => "score".to_string(),
    }
}

pub fn normalize_lane_filter(lane: &str) -> String {
    match lane.trim().to_lowercase().as_str() {
        "top" => "top".to_string(),
        "jungle" => "jungle".to_string(),
        "middle" => "middle".to_string(),
        "bottom" => "bottom".to_string(),
        "support" => "support".to_string(),
        _ => "all".to_string(),
    }
}

pub fn normalize_language(lang: &str) -> String {
    let lower = lang.trim().to_lowercase();
    if lower == "en" || lower == "english" || lower.starts_with("en-") || lower.starts_with("en_") {
        return "en".to_string();
    }
    if lower == "ru" || lower == "russian" || lower.starts_with("ru-") || lower.starts_with("ru_") {
        return "ru".to_string();
    }
    detect_system_language()
}

pub fn normalize_theme(theme: &str) -> String {
    match theme.trim().to_lowercase().as_str() {
        "monochrome" => "monochrome".to_string(),
        "foidy" | "purple" => "purple".to_string(),
        "midnight" | "oled" => "oled".to_string(),
        _ => "monochrome".to_string(),
    }
}

pub fn normalize_theme_mode(mode: &str) -> String {
    match mode.trim().to_lowercase().as_str() {
        "light" => "light".to_string(),
        "system" => "system".to_string(),
        _ => "dark".to_string(),
    }
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            default_rank: default_rank(),
            pool_comfort_bonus: true,
            pool_bonus_mode: default_pool_bonus_mode(),
            show_off_meta: false,
            show_detailed_stats: false,
            consider_pick_order: false,
            flex_only: false,
            pool_only: false,
            sort_by: default_sort_by(),
            fearless_mode: false,
            ban_role_filter: default_all_lane(),
            pool_lane_filter: default_all_lane(),
            build_site: BuildSite::Lolalytics,
            champion_pool: Vec::new(),
            pool_tiers: HashMap::new(),
            theme: default_theme(),
            theme_mode: default_theme_mode(),
            language: default_language(),
        }
    }
}

pub fn get_appdata_dir() -> PathBuf {
    let dir = dirs::data_dir()
        .map(|p| p.join("FoidyTechnologies").join("FoidyDrafter"))
        .unwrap_or_else(|| PathBuf::from("."));
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn get_config_file_path() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            let exe_settings = parent.join("settings.json");
            if exe_settings.exists() {
                return exe_settings;
            }
        }
    }
    get_appdata_dir().join("settings.json")
}

pub fn write_atomic(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp_path = path.with_extension("json.tmp");
    if fs::write(&tmp_path, content).is_ok() {
        if fs::rename(&tmp_path, path).is_ok() {
            return Ok(());
        }
        let _ = fs::remove_file(&tmp_path);
    }
    fs::write(path, content).map_err(|e| e.to_string())
}

pub fn load_config() -> AppConfig {
    let mut config = AppConfig::default();
    let path = get_config_file_path();
    if path.exists() {
        if let Ok(content) = fs::read_to_string(&path) {
            let has_pool_tiers_key = serde_json::from_str::<serde_json::Value>(&content)
                .ok()
                .and_then(|v| v.as_object().map(|o| o.contains_key("pool_tiers")))
                .unwrap_or(false);
            if let Ok(mut loaded) = serde_json::from_str::<AppConfig>(&content) {
                loaded.theme = normalize_theme(&loaded.theme);
                loaded.theme_mode = normalize_theme_mode(&loaded.theme_mode);
                loaded.language = normalize_language(&loaded.language);
                loaded.sort_by = normalize_sort_by(&loaded.sort_by);
                loaded.ban_role_filter = normalize_lane_filter(&loaded.ban_role_filter);
                loaded.pool_lane_filter = normalize_lane_filter(&loaded.pool_lane_filter);
                if !has_pool_tiers_key && !loaded.champion_pool.is_empty() {
                    for &cid in &loaded.champion_pool {
                        loaded.pool_tiers.entry(cid).or_insert(PoolTier::Core);
                    }
                }
                let mut synced: Vec<u32> = loaded.pool_tiers.keys().copied().collect();
                synced.sort_unstable();
                loaded.champion_pool = synced;
                config = loaded;
            }
        }
    } else {
        let _ = save_config(&config);
    }
    config
}

pub fn save_config(config: &AppConfig) -> Result<(), String> {
    let path = get_config_file_path();
    let json = serde_json::to_string_pretty(config).map_err(|e| e.to_string())?;
    write_atomic(&path, &json)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_theme_and_language_normalization() {
        assert_eq!(normalize_theme("foidy"), "purple");
        assert_eq!(normalize_theme("midnight"), "oled");
        assert_eq!(normalize_theme("monochrome"), "monochrome");
        assert_eq!(normalize_theme("unknown"), "monochrome");

        assert_eq!(normalize_language("en-US"), "en");
        assert_eq!(normalize_language("English"), "en");
        assert_eq!(normalize_language("ru"), "ru");
        assert_eq!(normalize_language("de"), detect_system_language());

        assert_eq!(normalize_theme_mode("system"), "system");
        assert_eq!(normalize_theme_mode("LIGHT"), "light");
        assert_eq!(normalize_theme_mode("other"), "dark");
    }

    #[test]
    fn test_write_atomic_roundtrip() {
        let dir = std::env::temp_dir().join("foidy_drafter_cfg_test");
        let _ = fs::create_dir_all(&dir);
        let file = dir.join("test_cfg.json");
        write_atomic(&file, r#"{"ok":true}"#).expect("atomic write should succeed");
        let content = fs::read_to_string(&file).expect("read should succeed");
        assert_eq!(content, r#"{"ok":true}"#);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_default_pick_order_off_and_filter_persistence() {
        let def = AppConfig::default();
        assert!(def.pool_comfort_bonus);
        assert!(def.champion_pool.is_empty());
        assert!(def.pool_tiers.is_empty());
        assert!(!def.consider_pick_order);
        assert!(!def.show_off_meta);
        assert!(!def.flex_only);
        assert!(!def.pool_only);
        assert!(!def.fearless_mode);
        assert_eq!(def.sort_by, "score");
        assert_eq!(def.ban_role_filter, "all");
        assert_eq!(def.pool_lane_filter, "all");

        let mut custom = def;
        custom.consider_pick_order = true;
        custom.flex_only = true;
        custom.pool_only = true;
        custom.fearless_mode = true;
        custom.sort_by = "tier".to_string();
        custom.ban_role_filter = "jungle".to_string();
        custom.pool_lane_filter = "middle".to_string();
        let json = serde_json::to_string(&custom).unwrap();
        let restored: AppConfig = serde_json::from_str(&json).unwrap();
        assert!(restored.consider_pick_order);
        assert!(restored.flex_only);
        assert!(restored.pool_only);
        assert!(restored.fearless_mode);
        assert_eq!(restored.sort_by, "tier");
        assert_eq!(restored.ban_role_filter, "jungle");
        assert_eq!(restored.pool_lane_filter, "middle");
    }
}
