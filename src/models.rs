use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[allow(clippy::enum_variant_names)]
pub enum RankTier {
    GoldPlus,
    EmeraldPlus,
    MasterPlus,
}

#[cfg(test)]
impl RankTier {
    pub const ALL: [RankTier; 3] = [
        RankTier::GoldPlus,
        RankTier::EmeraldPlus,
        RankTier::MasterPlus,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lane {
    Top,
    Jungle,
    Middle,
    Bottom,
    Support,
}

impl Lane {
    pub const ALL: [Lane; 5] = [
        Lane::Top,
        Lane::Jungle,
        Lane::Middle,
        Lane::Bottom,
        Lane::Support,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Lane::Top => "top",
            Lane::Jungle => "jungle",
            Lane::Middle => "middle",
            Lane::Bottom => "bottom",
            Lane::Support => "support",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TeamSide {
    Blue,
    Red,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PoolTier {
    Signature,
    Core,
    Situational,
    Learning,
}

impl PoolTier {
    pub fn bonus_ev(self) -> f64 {
        match self {
            PoolTier::Signature => 1.35,
            PoolTier::Core => 0.90,
            PoolTier::Situational => 0.50,
            PoolTier::Learning => 0.20,
        }
    }

    pub fn reason_code(self) -> &'static str {
        match self {
            PoolTier::Signature => "pool_tier_signature",
            PoolTier::Core => "pool_tier_core",
            PoolTier::Situational => "pool_tier_situational",
            PoolTier::Learning => "pool_tier_learning",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PoolBonusMode {
    Tiered,
    Equal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BuildSite {
    #[default]
    Lolalytics,
    Opgg,
    Dpmlol,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChampionMeta {
    pub cid: u32,
    pub id: String,
    pub slug: String,
    pub name_en: String,
    pub name_ru: String,
    pub tags: Vec<String>,
    pub attack: u8,
    pub defense: u8,
    pub magic: u8,
    #[serde(default)]
    pub icon_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BundledChampionsFile {
    pub version: String,
    pub patch: String,
    pub champions: Vec<ChampionMeta>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TierEntry {
    pub cid: u32,
    pub lane: Lane,
    pub rank: u32,
    pub tier: String,
    pub wr: f64,
    pub avg_wr_delta: f64,
    pub pr: f64,
    pub br: f64,
    pub pbi: f64,
    pub games: u64,
    pub pct_lane: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TierLaneSnapshot {
    pub patch: String,
    pub tier: RankTier,
    pub lane: Lane,
    pub avg_wr: f64,
    pub analysed: u64,
    pub fetched_at: u64,
    pub entries: Vec<TierEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchupRow {
    pub opponent_cid: u32,
    pub wr: f64,
    pub delta1: f64,
    pub delta2: f64,
    pub pct: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SynergyRow {
    pub ally_cid: u32,
    pub wr: f64,
    pub delta1: f64,
    pub delta2: f64,
    pub pct: f64,
    pub games: u64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct DamageProfile {
    pub physical: f64,
    pub magic: f64,
    pub true_dmg: f64,
}

impl DamageProfile {
    pub fn normalized(self) -> (f64, f64, f64) {
        let sum = (self.physical + self.magic + self.true_dmg).max(1.0);
        (
            self.physical / sum * 100.0,
            self.magic / sum * 100.0,
            self.true_dmg / sum * 100.0,
        )
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct PhaseCurve {
    pub early: f64,
    pub mid: f64,
    pub late: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChampionDetail {
    pub cid: u32,
    pub lane: Lane,
    pub tier: RankTier,
    pub patch: String,
    pub wr: f64,
    pub avg_wr: f64,
    pub total_games: u64,
    pub damage: Option<DamageProfile>,
    pub phase_curve: Option<PhaseCurve>,
    pub enemy_by_lane: HashMap<Lane, Vec<MatchupRow>>,
    pub ally_by_lane: HashMap<Lane, Vec<SynergyRow>>,
    pub fetched_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DatasetBundle {
    pub version: String,
    pub patch: String,
    pub champions: Vec<ChampionMeta>,
    pub tier_lanes: HashMap<(RankTier, Lane), TierLaneSnapshot>,
    pub from_cache: bool,
    pub cache_info: CacheInfo,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DraftSlot {
    pub lane: Lane,
    pub cid: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DraftState {
    pub blue_picks: Vec<DraftSlot>,
    pub red_picks: Vec<DraftSlot>,
    pub blue_bans: Vec<Option<u32>>,
    pub red_bans: Vec<Option<u32>>,
    #[serde(default)]
    pub fearless_used: Vec<u32>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct SlotTarget {
    pub side: TeamSide,
    pub lane: Lane,
    pub is_ban: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReasonSentiment {
    Positive,
    Negative,
    Neutral,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScoreReason {
    pub code: String,
    pub sentiment: ReasonSentiment,
    pub impact: f64,
    pub champ_cid: Option<u32>,
    pub lane: Option<Lane>,
    pub value: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CandidateScore {
    pub cid: u32,
    pub lane: Lane,
    pub score: f64,
    pub grade: String,
    pub tier_label: String,
    pub wr: f64,
    pub pr: f64,
    pub br: f64,
    pub games: u64,
    pub off_meta: bool,
    pub in_pool: bool,
    pub pool_tier: Option<PoolTier>,
    pub blind_safety: f64,
    pub flex_lanes: Vec<Lane>,
    pub win_prob_delta: f64,
    pub meta_contrib: f64,
    pub lane_contrib: f64,
    pub cross_contrib: f64,
    pub synergy_contrib: f64,
    pub comp_contrib: f64,
    pub reasons: Vec<ScoreReason>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BanScore {
    pub cid: u32,
    pub primary_lane: Lane,
    pub lanes: Vec<Lane>,
    pub score: f64,
    pub grade: String,
    pub pbi: f64,
    pub br: f64,
    pub wr: f64,
    pub reasons: Vec<ScoreReason>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchetypeSummary {
    pub frontline: u8,
    pub hard_cc: u8,
    pub engage: u8,
    pub peel: u8,
    pub dps: u8,
    pub burst: u8,
    pub poke: u8,
    pub waveclear: u8,
    pub sustain: u8,
    pub splitpush: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeamAnalysis {
    pub side: TeamSide,
    pub picked_count: usize,
    pub damage_ad_pct: f64,
    pub damage_ap_pct: f64,
    pub damage_true_pct: f64,
    pub damage_warning: Option<String>,
    pub phase_curve: PhaseCurve,
    pub archetypes: ArchetypeSummary,
    pub difficulty: String,
    pub off_role_lanes: Vec<Lane>,
    pub missing_needs: Vec<String>,
    pub item_hints: Vec<String>,
    pub slot_ratings: HashMap<Lane, f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LaneMatchupBreakdown {
    pub lane: Lane,
    pub blue_cid: Option<u32>,
    pub red_cid: Option<u32>,
    pub blue_delta: Option<f64>,
    pub sample_games: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlexAlert {
    pub cid: u32,
    pub side: TeamSide,
    pub current_lane: Lane,
    pub other_lanes: Vec<Lane>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WinConditionSummary {
    pub identity: String,
    pub power_window: String,
    pub tips: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DraftAnalysisResult {
    pub tier: RankTier,
    pub target: SlotTarget,
    pub blue_win_prob: f64,
    pub red_win_prob: f64,
    pub factor_meta: f64,
    pub factor_lane: f64,
    pub factor_cross: f64,
    pub factor_synergy: f64,
    pub factor_comp: f64,
    pub blue_team: TeamAnalysis,
    pub red_team: TeamAnalysis,
    pub blue_win_con: Option<WinConditionSummary>,
    pub red_win_con: Option<WinConditionSummary>,
    pub flex_alerts: Vec<FlexAlert>,
    pub lane_matchups: Vec<LaneMatchupBreakdown>,
    pub recommendations: Vec<CandidateScore>,
    pub ban_recommendations: Vec<BanScore>,
    pub cached_detail_keys: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncProgressEvent {
    pub stage: String,
    pub detail: String,
    pub completed: usize,
    pub total: usize,
    pub percent: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CacheInfo {
    pub patch: String,
    pub previous_patch: Option<String>,
    pub blended_with_previous: bool,
    pub status: String,
    pub completed_at: Option<u64>,
    pub age_seconds: Option<u64>,
    pub cached_champions_count: usize,
    pub emerald_analysed: u64,
    pub master_analysed: u64,
    pub emerald_avg_wr: f64,
    pub master_avg_wr: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotMeta {
    pub schema_version: u32,
    pub snapshot_id: String,
    pub generated_at: u64,
    pub version: String,
    pub patch: String,
    #[serde(default)]
    pub previous_patch: Option<String>,
    #[serde(default)]
    pub blended_with_previous: bool,
    pub champions_count: usize,
    pub details_count: usize,
    pub sha256: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteSnapshotBundle {
    pub schema_version: u32,
    pub snapshot_id: String,
    pub generated_at: u64,
    pub version: String,
    pub patch: String,
    #[serde(default)]
    pub previous_patch: Option<String>,
    #[serde(default)]
    pub blended_with_previous: bool,
    pub champions: Vec<ChampionMeta>,
    pub tier_lanes: Vec<TierLaneSnapshot>,
    #[serde(default)]
    pub details: Vec<ChampionDetail>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BootstrapPayload {
    pub version: String,
    pub patch: String,
    pub champions: Vec<ChampionMeta>,
    pub champion_lanes: HashMap<u32, Vec<Lane>>,
    pub cache_info: CacheInfo,
    pub from_cache: bool,
}
