use crate::models::{
    ArchetypeSummary, BanScore, CandidateScore, ChampionDetail, ChampionMeta, DatasetBundle,
    DraftAnalysisResult, DraftSlot, DraftState, FlexAlert, Lane, LaneMatchupBreakdown,
    PhaseCurve, PoolBonusMode, PoolTier, RankTier, ReasonSentiment, ScoreReason, SlotTarget,
    TeamAnalysis, TeamSide, TierEntry, WinConditionSummary,
};
use crate::traits::{
    combo_synergy_bonus, get_traits, iconic_duo_weight, ChampionSubclass, ChampionTraits,
    JungleStyle,
};
use std::collections::{HashMap, HashSet};

const K_META_GAMES: f64 = 400.0;
const K_LANE_MATCHUP: f64 = 150.0;
const K_BOT_2V2_MATCHUP: f64 = 190.0;
const K_CROSS_MATCHUP: f64 = 260.0;
const K_BOT_DUO_SYNERGY: f64 = 145.0;
const K_ALLY_SYNERGY: f64 = 220.0;
const SCORE_LOGISTIC_SCALE: f64 = 2.65;

#[derive(Debug, Clone, Copy)]
struct RankWeights {
    w_meta: f64,
    w_lane: f64,
    w_cross: f64,
    w_synergy: f64,
    w_comp: f64,
    jg_macro: f64,
    exec_easy_bonus: f64,
    exec_hard_penalty: f64,
}

fn rank_weights(tier: RankTier) -> RankWeights {
    match tier {
        RankTier::GoldPlus => RankWeights {
            w_meta: 1.08,
            w_lane: 0.90,
            w_cross: 0.92,
            w_synergy: 0.92,
            w_comp: 1.12,
            jg_macro: 0.72,
            exec_easy_bonus: 0.28,
            exec_hard_penalty: -0.36,
        },
        RankTier::EmeraldPlus => RankWeights {
            w_meta: 1.00,
            w_lane: 1.00,
            w_cross: 1.00,
            w_synergy: 1.00,
            w_comp: 1.00,
            jg_macro: 1.00,
            exec_easy_bonus: 0.08,
            exec_hard_penalty: -0.10,
        },
        RankTier::MasterPlus => RankWeights {
            w_meta: 0.92,
            w_lane: 1.16,
            w_cross: 1.06,
            w_synergy: 1.12,
            w_comp: 0.96,
            jg_macro: 1.25,
            exec_easy_bonus: 0.0,
            exec_hard_penalty: 0.0,
        },
    }
}

fn soft_compress(val: f64, limit: f64) -> f64 {
    if !val.is_finite() || limit <= 0.0 {
        return 0.0;
    }
    limit * (val / limit).tanh()
}

fn sigmoid(x: f64) -> f64 {
    1.0 / (1.0 + (-x).exp())
}

fn delta_to_logit_points(delta_pct: f64) -> f64 {
    if !delta_pct.is_finite() {
        return 0.0;
    }
    let p = ((50.0 + delta_pct) / 100.0).clamp(0.05, 0.95);
    (p / (1.0 - p)).ln() * 25.0
}

fn ally_pair_weight(l1: Lane, l2: Lane) -> f64 {
    use Lane::*;
    match (l1, l2) {
        (Bottom, Support) | (Support, Bottom) => 1.55,
        (Jungle, Middle) | (Middle, Jungle) => 1.22,
        (Jungle, Support) | (Support, Jungle) => 1.18,
        (Jungle, Top) | (Top, Jungle) => 1.10,
        (Middle, Support) | (Support, Middle) => 1.05,
        (Jungle, Bottom) | (Bottom, Jungle) => 1.00,
        (Top, Support) | (Support, Top) => 0.85,
        (Top, Middle) | (Middle, Top) => 0.85,
        (Top, Bottom) | (Bottom, Top) => 0.72,
        _ => 1.0,
    }
}

fn enemy_pair_weight(l1: Lane, l2: Lane) -> (f64, bool) {
    use Lane::*;
    if l1 == l2 {
        return (1.28, true);
    }
    match (l1, l2) {
        (Bottom, Support) | (Support, Bottom) => (0.92, true),
        (Jungle, Middle) | (Middle, Jungle) => (0.62, false),
        (Jungle, Support) | (Support, Jungle) => (0.58, false),
        (Jungle, Top) | (Top, Jungle) => (0.55, false),
        (Jungle, Bottom) | (Bottom, Jungle) => (0.52, false),
        (Top, Bottom) | (Bottom, Top) => (0.40, false),
        _ => (0.48, false),
    }
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

pub fn score_from_ev(ev: f64) -> f64 {
    if !ev.is_finite() {
        return 50.0;
    }
    round2((100.0 * sigmoid(ev / SCORE_LOGISTIC_SCALE)).clamp(0.0, 100.0))
}

pub fn grade_from_score(score: f64) -> &'static str {
    if score >= 80.0 {
        "S+"
    } else if score >= 65.0 {
        "A"
    } else if score >= 50.0 {
        "B"
    } else if score >= 35.0 {
        "C"
    } else {
        "D"
    }
}

fn bayesian_shrink(delta: f64, games: f64, k: f64) -> f64 {
    if !delta.is_finite() || !games.is_finite() || games <= 0.0 {
        return 0.0;
    }
    delta * (games / (games + k))
}

struct EvalContext<'a> {
    details: &'a HashMap<(RankTier, u32, Lane), ChampionDetail>,
    tier: RankTier,
    champ_map: HashMap<u32, &'a ChampionMeta>,
    traits_map: HashMap<u32, ChampionTraits>,
    entry_map: HashMap<(u32, Lane), &'a TierEntry>,
    best_entry_map: HashMap<u32, &'a TierEntry>,
    viable_lanes_map: HashMap<u32, Vec<Lane>>,
    lane_total_games: HashMap<Lane, u64>,
    tier_avg_wr: f64,
}

impl<'a> EvalContext<'a> {
    fn new(
        dataset: &'a DatasetBundle,
        details: &'a HashMap<(RankTier, u32, Lane), ChampionDetail>,
        tier: RankTier,
    ) -> Self {
        let mut champ_map = HashMap::with_capacity(dataset.champions.len());
        let mut traits_map = HashMap::with_capacity(dataset.champions.len());
        for c in &dataset.champions {
            champ_map.insert(c.cid, c);
            traits_map.insert(c.cid, get_traits(&c.id, &c.tags, c.attack, c.magic));
        }

        let mut entry_map: HashMap<(u32, Lane), &'a TierEntry> = HashMap::new();
        let mut best_entry_map: HashMap<u32, &'a TierEntry> = HashMap::new();
        let mut lane_total_games: HashMap<Lane, u64> = HashMap::new();
        let mut avg_wr_sum = 0.0;
        let mut avg_wr_cnt = 0.0;

        for lane in Lane::ALL {
            if let Some(snap) = dataset.tier_lanes.get(&(tier, lane)) {
                if snap.avg_wr > 40.0 {
                    avg_wr_sum += snap.avg_wr;
                    avg_wr_cnt += 1.0;
                }
                let mut sum_g = 0u64;
                for e in &snap.entries {
                    sum_g = sum_g.saturating_add(e.games);
                    entry_map.insert((e.cid, lane), e);
                    best_entry_map
                        .entry(e.cid)
                        .and_modify(|prev| {
                            if e.games > prev.games {
                                *prev = e;
                            }
                        })
                        .or_insert(e);
                }
                lane_total_games.insert(lane, sum_g);
            }
        }

        let tier_avg_wr = if avg_wr_cnt > 0.0 {
            avg_wr_sum / avg_wr_cnt
        } else {
            51.5
        };

        let min_flex_games: u64 = match tier {
            RankTier::GoldPlus => 200,
            RankTier::EmeraldPlus => 120,
            RankTier::MasterPlus => 45,
        };
        let mut viable_lanes_map: HashMap<u32, Vec<Lane>> = HashMap::new();
        for c in &dataset.champions {
            let mut lanes_pr: Vec<(Lane, f64)> = Lane::ALL
                .iter()
                .filter_map(|&lane| {
                    entry_map.get(&(c.cid, lane)).and_then(|e| {
                        if e.pr >= 0.65 && e.games >= min_flex_games {
                            Some((lane, e.pr))
                        } else {
                            None
                        }
                    })
                })
                .collect();
            lanes_pr.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
            if !lanes_pr.is_empty() {
                viable_lanes_map.insert(c.cid, lanes_pr.into_iter().map(|(l, _)| l).collect());
            }
        }

        Self {
            details,
            tier,
            champ_map,
            traits_map,
            entry_map,
            best_entry_map,
            viable_lanes_map,
            lane_total_games,
            tier_avg_wr,
        }
    }

    fn viable_lanes_of(&self, cid: u32) -> Vec<Lane> {
        self.viable_lanes_map.get(&cid).cloned().unwrap_or_default()
    }

    fn blind_pick_safety(
        &self,
        cid: u32,
        lane: Lane,
        entry_opt: Option<&TierEntry>,
        flex_count: usize,
    ) -> f64 {
        let champ_id = self.champ_map.get(&cid).map(|m| m.id.as_str()).unwrap_or("");
        let tr = self.traits_of(cid);

        let mut structural = 56.0;
        if flex_count >= 3 {
            structural += 17.0;
        } else if flex_count == 2 {
            structural += 11.0;
        }

        if matches!(
            champ_id,
            "Orianna"
                | "Ahri"
                | "Syndra"
                | "Azir"
                | "Viktor"
                | "Hwei"
                | "Gragas"
                | "Aatrox"
                | "Renekton"
                | "Gnar"
                | "Ornn"
                | "KSante"
                | "Ambessa"
                | "LeeSin"
                | "Vi"
                | "JarvanIV"
                | "Sejuani"
                | "Viego"
                | "Jinx"
                | "Caitlyn"
                | "Ezreal"
                | "Varus"
                | "Kaisa"
                | "Ashe"
                | "Xayah"
                | "Corki"
                | "Thresh"
                | "Nautilus"
                | "Rakan"
                | "Lulu"
                | "Karma"
                | "Nami"
                | "Braum"
                | "Poppy"
                | "Aurora"
                | "Jayce"
                | "Rumble"
                | "Jhin"
                | "Taliyah"
                | "XinZhao"
        ) {
            structural += 13.0;
        } else if matches!(
            champ_id,
            "Malphite"
                | "Rammus"
                | "Kassadin"
                | "Kayle"
                | "Nasus"
                | "Sylas"
                | "Yasuo"
                | "Katarina"
                | "DrMundo"
                | "Illaoi"
                | "Yorick"
                | "Tryndamere"
                | "MasterYi"
                | "Veigar"
                | "Vladimir"
                | "Karthus"
                | "Sona"
                | "Blitzcrank"
                | "Teemo"
                | "Singed"
                | "Irelia"
                | "Gwen"
                | "Vayne"
                | "Fizz"
        ) {
            structural -= 17.0;
        }

        if tr.poke >= 2 || tr.peel >= 2 {
            structural += 5.0;
        }
        if lane == Lane::Top && tr.frontline == 0 && tr.poke == 0 && tr.hard_cc == 0 {
            structural -= 7.0;
        }
        if let Some(e) = entry_opt {
            if e.pr >= 6.5 {
                structural += 6.0;
            } else if e.pr < 1.5 {
                structural -= 5.0;
            }
            structural += ((e.wr - self.tier_avg_wr) * 2.0).clamp(-6.0, 6.0);
        }
        let structural = structural.clamp(18.0, 94.0);

        if let Some(detail) = self.details.get(&(self.tier, cid, lane)) {
            if let Some(rows) = detail.enemy_by_lane.get(&lane) {
                let mut meaningful: Vec<f64> = rows
                    .iter()
                    .filter(|r| r.pct >= 0.35)
                    .map(|r| r.delta2)
                    .collect();
                if meaningful.len() >= 5 {
                    meaningful.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                    let worst_n = meaningful.len().min(3);
                    let worst_avg: f64 =
                        meaningful.iter().take(worst_n).sum::<f64>() / worst_n as f64;
                    let stat_safety = (84.0 + worst_avg * 14.0).clamp(15.0, 96.0);
                    return round2((stat_safety * 0.65 + structural * 0.35).clamp(15.0, 96.0));
                }
            }
        }

        round2(structural)
    }

    fn build_win_condition(
        &self,
        team: &[(Lane, u32)],
        enemies: &[(Lane, u32)],
        ta: &TeamAnalysis,
        ea: &TeamAnalysis,
    ) -> Option<WinConditionSummary> {
        if team.len() < 2 {
            return None;
        }
        let arch = &ta.archetypes;
        let has_hypercarry = team.iter().any(|&(_, cid)| self.traits_of(cid).hypercarry);
        let has_wombo = team.iter().filter(|&&(_, cid)| self.traits_of(cid).aoe_wombo).count() >= 2;
        let team_max_split = team
            .iter()
            .map(|&(_, cid)| self.traits_of(cid).splitpush)
            .max()
            .unwrap_or(0);
        let enemy_premier_split = enemies
            .iter()
            .any(|&(_, cid)| self.traits_of(cid).splitpush >= 3);

        let identity = if has_wombo || (arch.engage >= 4 && arch.hard_cc >= 5) {
            "teamfight_wombo"
        } else if team_max_split >= 3 && arch.splitpush >= 4 && arch.waveclear >= 2 {
            "splitpush_131"
        } else if has_hypercarry && arch.peel >= 3 {
            "protect_carry"
        } else if arch.poke >= 5 && arch.engage <= 2 {
            "poke_siege"
        } else if arch.burst >= 5 && arch.engage >= 3 {
            "dive_pick"
        } else if arch.frontline >= 3 && arch.dps >= 3 {
            "front_to_back"
        } else if ta.phase_curve.early >= 51.0 {
            "skirmish_tempo"
        } else if ta.phase_curve.late >= 51.3 {
            "scaling_late"
        } else {
            "balanced_flex"
        };

        let power_window = if enemies.len() >= 2 {
            let d_early = ta.phase_curve.early - ea.phase_curve.early;
            let d_mid = ta.phase_curve.mid - ea.phase_curve.mid;
            let d_late = ta.phase_curve.late - ea.phase_curve.late;
            if d_early >= d_mid && d_early >= d_late && d_early >= 0.45 {
                "early"
            } else if d_late >= d_early && d_late >= d_mid && d_late >= 0.45 {
                "late"
            } else if d_mid >= 0.35 {
                "mid"
            } else {
                "even"
            }
        } else if ta.phase_curve.early >= ta.phase_curve.late + 0.8 {
            "early"
        } else if ta.phase_curve.late >= ta.phase_curve.early + 0.8 {
            "late"
        } else {
            "mid"
        };

        let mut tips: Vec<String> = Vec::new();
        match power_window {
            "early" => tips.push("tip_force_early_objectives".to_string()),
            "late" => tips.push("tip_scale_avoid_coinflips".to_string()),
            "mid" => tips.push("tip_play_midgame_spikes".to_string()),
            _ => {}
        }

        match identity {
            "teamfight_wombo" => tips.push("tip_engage_fights".to_string()),
            "splitpush_131" => tips.push("tip_play_sidelane_pressure".to_string()),
            "protect_carry" => tips.push("tip_protect_backline".to_string()),
            "poke_siege" => tips.push("tip_poke_before_fight".to_string()),
            "dive_pick" => tips.push("tip_flank_and_pick".to_string()),
            "front_to_back" => tips.push("tip_shred_frontline".to_string()),
            _ => {
                if arch.engage >= 3 && arch.hard_cc >= 4 {
                    tips.push("tip_engage_fights".to_string());
                } else if arch.poke >= 4 {
                    tips.push("tip_poke_before_fight".to_string());
                } else if arch.peel >= 3 {
                    tips.push("tip_protect_backline".to_string());
                } else {
                    tips.push("tip_flank_and_pick".to_string());
                }
            }
        }

        if enemy_premier_split && team_max_split < 2 {
            tips.push("tip_answer_enemy_splitpush".to_string());
        } else if enemies.len() >= 3 && ea.damage_warning.is_some() {
            tips.push("tip_punish_damage_skew".to_string());
        } else if team.len() >= 3 && ta.damage_warning.is_some() {
            tips.push("tip_watch_own_skew".to_string());
        } else if enemies.len() >= 2 && ea.archetypes.frontline >= 3 && arch.dps >= 2 {
            tips.push("tip_shred_frontline".to_string());
        }

        if team.len() >= 3 && ta.damage_warning.is_none() {
            let total_obj_shred: u8 = team
                .iter()
                .map(|&(_, cid)| self.traits_of(cid).objective_shred)
                .sum();
            if total_obj_shred >= 5 && tips.len() < 3 {
                tips.push("tip_fast_baron_control".to_string());
            }
        }
        tips.truncate(3);

        Some(WinConditionSummary {
            identity: identity.to_string(),
            power_window: power_window.to_string(),
            tips,
        })
    }

    fn traits_of(&self, cid: u32) -> ChampionTraits {
        self.traits_map.get(&cid).copied().unwrap_or_else(|| {
            get_traits("", &[], 5, 5)
        })
    }

    fn adaptive_lane_thresholds(&self, lane: Lane) -> (u64, f64) {
        let total = self.lane_total_games.get(&lane).copied().unwrap_or(0) as f64;
        match self.tier {
            RankTier::GoldPlus => {
                if total < 250_000.0 {
                    let min_g = (total * 0.0007).clamp(45.0, 150.0) as u64;
                    (min_g, 0.55)
                } else {
                    let min_g = (total * 0.0005).clamp(150.0, 650.0) as u64;
                    (min_g, 0.65)
                }
            }
            RankTier::EmeraldPlus => {
                if total < 150_000.0 {
                    let min_g = (total * 0.0008).clamp(30.0, 100.0) as u64;
                    (min_g, 0.55)
                } else {
                    let min_g = (total * 0.00055).clamp(100.0, 450.0) as u64;
                    (min_g, 0.70)
                }
            }
            RankTier::MasterPlus => {
                if total < 40_000.0 {
                    let min_g = (total * 0.001).clamp(25.0, 60.0) as u64;
                    (min_g, 0.50)
                } else {
                    let min_g = (total * 0.00075).clamp(60.0, 220.0) as u64;
                    (min_g, 0.60)
                }
            }
        }
    }

    fn has_real_lane_presence(&self, cid: u32, lane: Lane) -> bool {
        self.entry_map
            .get(&(cid, lane))
            .map(|e| e.lane == lane && e.pr >= 0.05 && e.games > 0)
            .unwrap_or(false)
    }

    fn meta_delta(&self, cid: u32, lane: Lane) -> (f64, bool, Option<&'a TierEntry>) {
        let (min_games, min_pr) = self.adaptive_lane_thresholds(lane);
        if let Some(&entry) = self.entry_map.get(&(cid, lane)) {
            if entry.pr < 0.05 || entry.games == 0 {
                return (-4.5, true, Some(entry));
            }
            let raw = entry.wr - self.tier_avg_wr;
            let shrunk = bayesian_shrink(raw, entry.games as f64, K_META_GAMES);
            let off_meta = entry.games < min_games || entry.pr < min_pr;
            (shrunk, off_meta, Some(entry))
        } else if let Some(&best) = self.best_entry_map.get(&cid) {
            (-4.5, true, Some(best))
        } else {
            (-4.5, true, None)
        }
    }

    fn matchup_delta_for_cand_vs_enemy(
        &self,
        cand_cid: u32,
        cand_lane: Lane,
        enemy_cid: u32,
        enemy_lane: Lane,
        is_direct_lane: bool,
    ) -> Option<(f64, u64)> {
        let is_bot_2v2 = matches!(
            (cand_lane, enemy_lane),
            (Lane::Bottom, Lane::Support) | (Lane::Support, Lane::Bottom)
        );
        let k = if is_direct_lane {
            K_LANE_MATCHUP
        } else if is_bot_2v2 {
            K_BOT_2V2_MATCHUP
        } else {
            K_CROSS_MATCHUP
        };

        let from_enemy = self
            .details
            .get(&(self.tier, enemy_cid, enemy_lane))
            .and_then(|d| {
                d.enemy_by_lane
                    .get(&cand_lane)
                    .and_then(|rows| rows.iter().find(|r| r.opponent_cid == cand_cid))
                    .map(|row| {
                        let g = ((d.total_games as f64) * (row.pct / 100.0)).max(1.0);
                        (-row.delta2, g)
                    })
            });

        let from_cand = self
            .details
            .get(&(self.tier, cand_cid, cand_lane))
            .and_then(|d| {
                d.enemy_by_lane
                    .get(&enemy_lane)
                    .and_then(|rows| rows.iter().find(|r| r.opponent_cid == enemy_cid))
                    .map(|row| {
                        let g = ((d.total_games as f64) * (row.pct / 100.0)).max(1.0);
                        (row.delta2, g)
                    })
            });

        match (from_enemy, from_cand) {
            (Some((de, ge)), Some((dc, gc))) => {
                let g_sum = ge + gc;
                let raw_delta = (de * ge + dc * gc) / g_sum;
                let eff_games = 0.5 * g_sum;
                let logit_pts = delta_to_logit_points(raw_delta);
                Some((bayesian_shrink(logit_pts, eff_games, k), eff_games.round() as u64))
            }
            (Some((d, g)), None) | (None, Some((d, g))) => {
                let logit_pts = delta_to_logit_points(d);
                Some((bayesian_shrink(logit_pts, g, k), g.round() as u64))
            }
            (None, None) => None,
        }
    }

    fn stat_synergy_for_cand_with_ally(
        &self,
        cand_cid: u32,
        cand_lane: Lane,
        ally_cid: u32,
        ally_lane: Lane,
    ) -> Option<(f64, u64)> {
        let is_bot_duo = matches!(
            (cand_lane, ally_lane),
            (Lane::Bottom, Lane::Support) | (Lane::Support, Lane::Bottom)
        );
        let k = if is_bot_duo {
            K_BOT_DUO_SYNERGY
        } else {
            K_ALLY_SYNERGY
        };

        let from_ally = self
            .details
            .get(&(self.tier, ally_cid, ally_lane))
            .and_then(|d| {
                d.ally_by_lane
                    .get(&cand_lane)
                    .and_then(|rows| rows.iter().find(|r| r.ally_cid == cand_cid))
                    .map(|row| (row.delta2, row.games.max(1) as f64))
            });

        let from_cand = self
            .details
            .get(&(self.tier, cand_cid, cand_lane))
            .and_then(|d| {
                d.ally_by_lane
                    .get(&ally_lane)
                    .and_then(|rows| rows.iter().find(|r| r.ally_cid == ally_cid))
                    .map(|row| (row.delta2, row.games.max(1) as f64))
            });

        match (from_ally, from_cand) {
            (Some((da, ga)), Some((dc, gc))) => {
                let g_sum = ga + gc;
                let raw_delta = (da * ga + dc * gc) / g_sum;
                let eff_games = 0.5 * g_sum;
                let logit_pts = delta_to_logit_points(raw_delta);
                Some((bayesian_shrink(logit_pts, eff_games, k), eff_games.round() as u64))
            }
            (Some((d, g)), None) | (None, Some((d, g))) => {
                let logit_pts = delta_to_logit_points(d);
                Some((bayesian_shrink(logit_pts, g, k), g.round() as u64))
            }
            (None, None) => None,
        }
    }

    fn team_damage_split(
        &self,
        picks: &[(Lane, u32)],
        use_live_details: bool,
    ) -> (f64, f64, f64) {
        if picks.is_empty() {
            return (50.0, 45.0, 5.0);
        }
        let mut ad = 0.0;
        let mut ap = 0.0;
        let mut tr = 0.0;
        for &(lane, cid) in picks {
            let dmg = if use_live_details {
                self.details
                    .get(&(self.tier, cid, lane))
                    .and_then(|d| d.damage)
                    .unwrap_or_else(|| self.traits_of(cid).damage_profile())
            } else {
                self.traits_of(cid).damage_profile()
            };
            let (p_ad, p_ap, p_tr) = dmg.normalized();
            let w = if lane == Lane::Support { 0.55 } else { 1.0 };
            ad += p_ad * w;
            ap += p_ap * w;
            tr += p_tr * w;
        }
        let total = (ad + ap + tr).max(1.0);
        (ad / total * 100.0, ap / total * 100.0, tr / total * 100.0)
    }

    fn team_phase_curve(&self, picks: &[(Lane, u32)], use_live_details: bool) -> PhaseCurve {
        if picks.is_empty() {
            return PhaseCurve {
                early: 50.0,
                mid: 50.0,
                late: 50.0,
            };
        }
        let mut early = 0.0;
        let mut mid = 0.0;
        let mut late = 0.0;
        let n = picks.len() as f64;
        for &(lane, cid) in picks {
            let curve = if use_live_details {
                self.details
                    .get(&(self.tier, cid, lane))
                    .and_then(|d| d.phase_curve)
                    .map(|c| {
                        let shift = 50.0 - self.tier_avg_wr;
                        PhaseCurve {
                            early: (c.early + shift).clamp(40.0, 62.0),
                            mid: (c.mid + shift).clamp(40.0, 62.0),
                            late: (c.late + shift).clamp(40.0, 62.0),
                        }
                    })
                    .unwrap_or_else(|| self.traits_of(cid).phase_curve())
            } else {
                self.traits_of(cid).phase_curve()
            };
            early += curve.early;
            mid += curve.mid;
            late += curve.late;
        }
        PhaseCurve {
            early: round2(early / n),
            mid: round2(mid / n),
            late: round2(late / n),
        }
    }

    fn archetype_summary(&self, picks: &[(Lane, u32)]) -> ArchetypeSummary {
        let mut sum = ArchetypeSummary {
            frontline: 0,
            hard_cc: 0,
            engage: 0,
            peel: 0,
            dps: 0,
            burst: 0,
            poke: 0,
            waveclear: 0,
            sustain: 0,
            splitpush: 0,
        };
        for &(_, cid) in picks {
            let tr = self.traits_of(cid);
            sum.frontline = sum.frontline.saturating_add(tr.frontline);
            sum.hard_cc = sum.hard_cc.saturating_add(tr.hard_cc);
            sum.engage = sum.engage.saturating_add(tr.engage);
            sum.peel = sum.peel.saturating_add(tr.peel);
            sum.dps = sum.dps.saturating_add(tr.dps);
            sum.burst = sum.burst.saturating_add(tr.burst);
            sum.poke = sum.poke.saturating_add(tr.poke);
            sum.waveclear = sum.waveclear.saturating_add(tr.waveclear);
            sum.sustain = sum.sustain.saturating_add(tr.sustain);
            sum.splitpush = sum.splitpush.saturating_add(tr.splitpush);
        }
        sum
    }

    fn team_comp_quality(&self, team: &[(Lane, u32)], enemies: &[(Lane, u32)]) -> f64 {
        if team.len() < 2 {
            return 0.0;
        }
        let mut q = 0.0;
        let (ad, ap, _) = self.team_damage_split(team, false);
        let enemy_arch = self.archetype_summary(enemies);
        let team_arch = self.archetype_summary(team);
        let has_tank_shred = team.iter().any(|&(_, cid)| self.traits_of(cid).tank_shred);

        if team.len() >= 3 {
            let enemy_armor_scalers: u8 = enemies
                .iter()
                .map(|&(_, cid)| self.traits_of(cid).armor_scaler)
                .sum();
            let enemy_mr_scalers: u8 = enemies
                .iter()
                .map(|&(_, cid)| self.traits_of(cid).mr_scaler)
                .sum();
            let ad_skew_mult = (1.0
                + 0.12 * enemy_arch.frontline as f64
                + 0.22 * enemy_armor_scalers as f64)
                .clamp(1.0, 1.85);
            let ap_skew_mult = (1.0
                + 0.10 * enemy_arch.frontline as f64
                + 0.22 * enemy_mr_scalers as f64)
                .clamp(1.0, 1.85);
            if ad > 74.0 {
                let excess = ((ad - 74.0) / 14.0).clamp(0.0, 1.5);
                q -= (0.65 + excess * 1.35) * ad_skew_mult;
            } else if ap > 72.0 {
                let excess = ((ap - 72.0) / 14.0).clamp(0.0, 1.5);
                q -= (0.60 + excess * 1.25) * ap_skew_mult;
            } else if (32.0..=68.0).contains(&ad) && (26.0..=64.0).contains(&ap) {
                q += 0.60;
            }
        }

        if team.len() >= 4 {
            if team_arch.frontline == 0 {
                q -= 1.15;
            } else if team_arch.frontline >= 2 {
                q += 0.45;
            }
            if team_arch.hard_cc <= 1 {
                q -= 1.00;
            } else if team_arch.hard_cc >= 5 {
                q += 0.45;
            } else if team_arch.hard_cc >= 3 {
                q += 0.20;
            }
            if team_arch.engage == 0 {
                q -= 0.70;
            }
            if team_arch.waveclear <= 1 {
                q -= 0.65;
            } else if team_arch.waveclear >= 4 {
                q += 0.25;
            }
            if enemy_arch.frontline >= 3 {
                if team_arch.dps < 2 && !has_tank_shred {
                    q -= 0.95;
                } else if has_tank_shred && team_arch.dps >= 2 {
                    q += 0.40;
                }
            }

            let avg_diff = team
                .iter()
                .map(|&(_, cid)| self.traits_of(cid).difficulty as f64)
                .sum::<f64>()
                / team.len() as f64;
            let exec_scale = match self.tier {
                RankTier::GoldPlus => 1.35,
                RankTier::EmeraldPlus => 1.0,
                RankTier::MasterPlus => 0.45,
            };
            if avg_diff >= 1.55 && team_arch.hard_cc <= 2 {
                q -= 0.45 * exec_scale;
            } else if avg_diff <= 0.75 && team_arch.hard_cc >= 4 && team_arch.frontline >= 2 {
                q += 0.35 * exec_scale;
            }

            let greedy_cnt = team
                .iter()
                .filter(|&&(_, cid)| self.traits_of(cid).is_greedy_scaler())
                .count();
            if greedy_cnt >= 3 {
                let enemy_early = self.team_phase_curve(enemies, false).early;
                let tempo_mult = 1.0 + ((enemy_early - 50.0).max(0.0) * 0.22).min(0.45);
                q -= (0.65 + 0.35 * (greedy_cnt - 3) as f64) * tempo_mult;
            }

            let pure_tanks = team
                .iter()
                .filter(|&&(_, cid)| {
                    let tr = self.traits_of(cid);
                    tr.frontline >= 2 && tr.dps <= 1 && tr.burst <= 1
                })
                .count();
            let carries = team
                .iter()
                .filter(|&&(_, cid)| {
                    let tr = self.traits_of(cid);
                    tr.dps >= 2 || tr.burst >= 2
                })
                .count();
            if pure_tanks >= 3 && carries <= 1 {
                q -= 0.75;
            }
            let enchanters = team
                .iter()
                .filter(|&&(_, cid)| self.traits_of(cid).enchanter)
                .count();
            if enchanters >= 3 {
                q -= 0.85;
            }

            let total_obj_shred: u8 = team
                .iter()
                .map(|&(_, cid)| self.traits_of(cid).objective_shred)
                .sum();
            if total_obj_shred <= 1 {
                q -= 0.42;
            }
            let total_siege: u8 = team
                .iter()
                .map(|&(_, cid)| self.traits_of(cid).siege)
                .sum();
            if team_arch.poke >= 4 && team_arch.waveclear >= 4 && total_siege >= 4 {
                q += 0.38;
            }
        }

        if let Some(&(_, jg_cid)) = team.iter().find(|&&(l, _)| l == Lane::Jungle) {
            let jg_style = self.traits_of(jg_cid).jungle_style;
            let solo_laners: Vec<ChampionTraits> = team
                .iter()
                .filter(|&&(l, _)| matches!(l, Lane::Top | Lane::Middle))
                .map(|&(_, cid)| self.traits_of(cid))
                .collect();
            if !solo_laners.is_empty() && jg_style != JungleStyle::Neutral {
                let jg_w = rank_weights(self.tier).jg_macro;
                match jg_style {
                    JungleStyle::Invader => {
                        let avg_prio = solo_laners.iter().map(|t| t.lane_prio_index()).sum::<f64>()
                            / solo_laners.len() as f64;
                        if avg_prio >= 0.68 {
                            q += 0.40 * jg_w;
                        } else if avg_prio <= 0.30 {
                            q -= 0.38 * jg_w;
                        }
                    }
                    JungleStyle::Farmer => {
                        let avg_safe = solo_laners.iter().map(|t| t.lane_safety_index()).sum::<f64>()
                            / solo_laners.len() as f64;
                        if avg_safe >= 0.68 {
                            q += 0.34 * jg_w;
                        }
                    }
                    JungleStyle::Neutral => {}
                }
            }
        }

        if team.len() >= 3 && enemies.len() >= 3 {
            if team_arch.engage >= 5 && team_arch.hard_cc >= 5 && enemy_arch.poke >= 5 && enemy_arch.peel <= 2 {
                q += 0.75;
            }
            if team_arch.peel >= 4 && (enemy_arch.engage >= 5 || enemy_arch.burst >= 6) {
                q += 0.70;
            }
            if team_arch.poke >= 5 && team_arch.waveclear >= 4 && enemy_arch.engage <= 2 {
                q += 0.65;
            }
            let enemy_high_mob = enemies
                .iter()
                .filter(|&&(_, cid)| self.traits_of(cid).mobility >= 2)
                .count();
            let team_anti_dash = team.iter().any(|&(_, cid)| self.traits_of(cid).anti_dash);
            let team_suppression = team.iter().any(|&(_, cid)| self.traits_of(cid).suppression);
            if enemy_high_mob >= 3 && team_anti_dash {
                q += 0.60;
            }
            if enemy_high_mob >= 2 && team_suppression {
                q += 0.35;
            }

            let team_max_split = team
                .iter()
                .map(|&(_, cid)| self.traits_of(cid).splitpush)
                .max()
                .unwrap_or(0);
            let enemy_premier_split = enemies
                .iter()
                .any(|&(_, cid)| self.traits_of(cid).splitpush >= 3);
            if enemy_premier_split {
                if team_max_split < 2 && team_arch.engage < 4 {
                    q -= 0.75;
                } else if team_max_split >= 2 {
                    q += 0.25;
                }
            }
            if team_max_split >= 3
                && team_arch.waveclear >= 3
                && team_arch.peel >= 2
                && enemy_arch.engage <= 3
            {
                q += 0.50;
            }

            let enemy_shields: u8 = enemies
                .iter()
                .map(|&(_, cid)| self.traits_of(cid).heavy_shields)
                .sum();
            let team_anti_shield = team.iter().any(|&(_, cid)| self.traits_of(cid).anti_shield);
            if enemy_shields >= 3 && team_anti_shield {
                q += 0.55;
            }
            let team_spell_shield = team.iter().any(|&(_, cid)| self.traits_of(cid).spell_shield);
            if (enemy_arch.hard_cc >= 5 || enemy_arch.engage >= 4) && team_spell_shield {
                q += 0.35;
            }
            let enemy_proj_count = enemies
                .iter()
                .filter(|&&(_, cid)| self.traits_of(cid).projectile_heavy)
                .count();
            let team_proj_block = team
                .iter()
                .any(|&(_, cid)| self.traits_of(cid).projectile_block);
            if enemy_proj_count >= 3 && team_proj_block {
                q += 0.48;
            }

            let enemy_divers_assassins = enemies
                .iter()
                .filter(|&&(_, cid)| {
                    matches!(
                        self.traits_of(cid).subclass,
                        ChampionSubclass::Diver | ChampionSubclass::Assassin
                    )
                })
                .count();
            let team_has_warden = team
                .iter()
                .any(|&(_, cid)| self.traits_of(cid).subclass == ChampionSubclass::Warden);
            if enemy_divers_assassins >= 2 && team_has_warden {
                q += 0.48;
            }

            let enemy_juggernauts = enemies
                .iter()
                .filter(|&&(_, cid)| self.traits_of(cid).subclass == ChampionSubclass::Juggernaut)
                .count();
            let team_has_artillery = team
                .iter()
                .any(|&(_, cid)| self.traits_of(cid).subclass == ChampionSubclass::Artillery);
            if enemy_juggernauts >= 2 && team_has_artillery {
                q += 0.42;
            }

            let enemy_combat_heal: u8 = enemies
                .iter()
                .map(|&(_, cid)| self.traits_of(cid).combat_heal)
                .sum();
            let team_anti_heal = team.iter().any(|&(_, cid)| self.traits_of(cid).anti_heal);
            if enemy_combat_heal >= 4 && team_anti_heal {
                q += 0.38;
            }

            let enemy_aa_count = enemies
                .iter()
                .filter(|&&(_, cid)| self.traits_of(cid).auto_attacker)
                .count();
            let team_anti_aa = team.iter().any(|&(_, cid)| self.traits_of(cid).anti_auto_attack);
            if enemy_aa_count >= 3 && team_anti_aa {
                q += 0.48;
            }
            let (enemy_ad_pct, enemy_ap_pct, _) = self.team_damage_split(enemies, false);
            let team_magic_shield = team.iter().any(|&(_, cid)| self.traits_of(cid).magic_shield);
            if enemy_ap_pct >= 64.0 && team_magic_shield {
                q += 0.42;
            }
            let team_armor_scalers = team
                .iter()
                .filter(|&&(_, cid)| self.traits_of(cid).armor_scaler >= 2)
                .count();
            if enemy_ad_pct >= 68.0 && team_armor_scalers >= 1 {
                q += 0.45 + ((enemy_ad_pct - 68.0) / 22.0).clamp(0.0, 1.0) * 0.30;
            }
            let team_mr_scalers = team
                .iter()
                .filter(|&&(_, cid)| {
                    let tr = self.traits_of(cid);
                    tr.mr_scaler >= 2 && !tr.magic_shield
                })
                .count();
            if enemy_ap_pct >= 64.0 && team_mr_scalers >= 1 {
                q += 0.42 + ((enemy_ap_pct - 64.0) / 24.0).clamp(0.0, 1.0) * 0.28;
            }
        }

        soft_compress(q, 5.5)
    }

    fn compute_win_prob(
        &self,
        blue: &[(Lane, u32)],
        red: &[(Lane, u32)],
    ) -> (f64, f64, f64, f64, f64, f64) {
        let rw = rank_weights(self.tier);
        let mut f_meta = 0.0;
        let mut f_lane = 0.0;
        let mut f_cross = 0.0;
        let mut f_syn = 0.0;

        for &(lane, cid) in blue {
            let (md, _, _) = self.meta_delta(cid, lane);
            f_meta += md * (0.55 * rw.w_meta);
        }
        for &(lane, cid) in red {
            let (md, _, _) = self.meta_delta(cid, lane);
            f_meta -= md * (0.55 * rw.w_meta);
        }

        for &(b_lane, b_cid) in blue {
            for &(r_lane, r_cid) in red {
                let is_direct = b_lane == r_lane;
                let (pair_w, counts_as_lane) = enemy_pair_weight(b_lane, r_lane);
                if let Some((d, _)) =
                    self.matchup_delta_for_cand_vs_enemy(b_cid, b_lane, r_cid, r_lane, is_direct)
                {
                    if counts_as_lane {
                        f_lane += d * (pair_w * 0.74 * rw.w_lane);
                    } else {
                        f_cross += d * (pair_w * 0.56 * rw.w_cross);
                    }
                }
            }
        }

        let calc_team_syn = |team: &[(Lane, u32)]| -> f64 {
            let mut s = 0.0;
            for i in 0..team.len() {
                for j in (i + 1)..team.len() {
                    let (l1, c1) = team[i];
                    let (l2, c2) = team[j];
                    let w = ally_pair_weight(l1, l2);
                    if let Some((sd, _)) = self.stat_synergy_for_cand_with_ally(c1, l1, c2, l2) {
                        s += sd * (0.42 * w);
                    }
                }
                let (l_i, c_i) = team[i];
                let id_i = self.champ_map.get(&c_i).map(|m| m.id.as_str()).unwrap_or("");
                let others: Vec<(u32, Lane, &str, ChampionTraits)> = team
                    .iter()
                    .enumerate()
                    .filter(|(idx, _)| *idx != i)
                    .map(|(_, &(l_j, c_j))| {
                        let id_j = self.champ_map.get(&c_j).map(|m| m.id.as_str()).unwrap_or("");
                        (c_j, l_j, id_j, self.traits_of(c_j))
                    })
                    .collect();
                let (cb, _) = combo_synergy_bonus(id_i, l_i, self.traits_of(c_i), &others);
                s += cb * 0.25;
            }
            s
        };

        f_syn += (calc_team_syn(blue) - calc_team_syn(red)) * rw.w_synergy;
        let f_comp = (self.team_comp_quality(blue, red) - self.team_comp_quality(red, blue)) * rw.w_comp;

        let total_adv = f_meta + f_lane + f_cross + f_syn + f_comp;
        let blue_prob = (100.0 * sigmoid(total_adv / 6.8)).clamp(1.0, 99.0);
        (
            round2(blue_prob),
            round2(f_meta),
            round2(f_lane),
            round2(f_cross),
            round2(f_syn),
            round2(f_comp),
        )
    }

    fn build_team_analysis(
        &self,
        side: TeamSide,
        team: &[(Lane, u32)],
        enemies: &[(Lane, u32)],
    ) -> TeamAnalysis {
        let (ad, ap, tr) = self.team_damage_split(team, true);
        let phase_curve = self.team_phase_curve(team, true);
        let archetypes = self.archetype_summary(team);

        let damage_warning = if team.len() >= 3 {
            if ad > 80.0 {
                Some("heavy_ad".to_string())
            } else if ap > 78.0 {
                Some("heavy_ap".to_string())
            } else {
                None
            }
        } else {
            None
        };

        let mut missing_needs = Vec::new();
        let enemy_arch = self.archetype_summary(enemies);
        let (enemy_ad, enemy_ap, _) = self.team_damage_split(enemies, true);

        if team.len() >= 2 {
            if archetypes.frontline == 0 {
                missing_needs.push("need_frontline".to_string());
            }
            if archetypes.hard_cc <= 1 {
                missing_needs.push("need_cc".to_string());
            }
            if archetypes.engage == 0 {
                missing_needs.push("need_engage".to_string());
            }
            if ad > 74.0 {
                missing_needs.push("need_ap".to_string());
            } else if ap > 72.0 {
                missing_needs.push("need_ad".to_string());
            }
            if enemy_arch.frontline >= 3 && archetypes.dps < 2 {
                missing_needs.push("need_dps".to_string());
            }
            if team.len() >= 4 && archetypes.waveclear <= 1 {
                missing_needs.push("need_waveclear".to_string());
            }
            let team_max_split = team
                .iter()
                .map(|&(_, cid)| self.traits_of(cid).splitpush)
                .max()
                .unwrap_or(0);
            let enemy_premier_split = enemies
                .iter()
                .any(|&(_, cid)| self.traits_of(cid).splitpush >= 3);
            if enemy_premier_split && team_max_split < 2 {
                missing_needs.push("need_sidelane_answer".to_string());
            }
            let total_obj_shred: u8 = team
                .iter()
                .map(|&(_, cid)| self.traits_of(cid).objective_shred)
                .sum();
            if team.len() >= 4 && total_obj_shred <= 1 {
                missing_needs.push("need_objective_dps".to_string());
            }
        }

        let difficulty = if team.is_empty() {
            "none".to_string()
        } else {
            let avg_diff = team
                .iter()
                .map(|&(_, cid)| self.traits_of(cid).difficulty as f64)
                .sum::<f64>()
                / team.len() as f64;
            if avg_diff >= 1.35 {
                "hard".to_string()
            } else if avg_diff >= 0.75 {
                "medium".to_string()
            } else {
                "easy".to_string()
            }
        };

        let mut item_hints = Vec::new();
        if enemies.len() >= 2 {
            let mut cleansable_cc: u8 = 0;
            let mut knockup_sources: u8 = 0;
            let mut heavy_slow_sources: u8 = 0;
            let mut enemy_shields: u8 = 0;
            let mut enemy_combat_heal: u8 = 0;
            let mut has_suppression = false;
            let mut has_spell_shield = false;
            for &(_, e_cid) in enemies {
                let e_tr = self.traits_of(e_cid);
                if e_tr.suppression {
                    has_suppression = true;
                }
                if e_tr.spell_shield {
                    has_spell_shield = true;
                }
                if e_tr.knockup {
                    knockup_sources = knockup_sources.saturating_add(1);
                }
                if e_tr.heavy_slow {
                    heavy_slow_sources = heavy_slow_sources.saturating_add(1);
                }
                enemy_shields = enemy_shields.saturating_add(e_tr.heavy_shields);
                enemy_combat_heal = enemy_combat_heal.saturating_add(e_tr.combat_heal);
                if !e_tr.pure_knockup && !e_tr.suppression {
                    cleansable_cc = cleansable_cc.saturating_add(e_tr.hard_cc);
                }
            }

            if enemy_combat_heal >= 3 {
                item_hints.push("hint_antiheal".to_string());
            }
            if enemy_shields >= 3 {
                item_hints.push("hint_antishield".to_string());
            }
            if enemy_arch.frontline >= 3 {
                item_hints.push("hint_tank_shred".to_string());
            }
            if has_suppression {
                item_hints.push("hint_vs_suppression".to_string());
            }
            if cleansable_cc >= 4 {
                item_hints.push("hint_tenacity_cleanse".to_string());
            } else if knockup_sources >= 3 {
                item_hints.push("hint_vs_knockups".to_string());
            }
            if heavy_slow_sources >= 3 {
                item_hints.push("hint_slow_resist".to_string());
            }
            if enemies.len() >= 3 && enemy_ad > 76.0 {
                item_hints.push("hint_stack_armor".to_string());
            } else if enemies.len() >= 3 && enemy_ap > 74.0 {
                item_hints.push("hint_stack_mr".to_string());
            }
            if enemy_arch.burst >= 5 {
                item_hints.push("hint_anti_burst".to_string());
            }
            if enemy_arch.poke >= 5 {
                item_hints.push("hint_vs_poke".to_string());
            }
            if enemies
                .iter()
                .any(|&(_, e_cid)| self.traits_of(e_cid).splitpush >= 3)
            {
                item_hints.push("hint_vs_splitpush".to_string());
            }
            if has_spell_shield && archetypes.engage >= 3 {
                item_hints.push("hint_break_spell_shield".to_string());
            }
        }
        item_hints.truncate(4);

        let mut slot_ratings = HashMap::new();
        let mut off_role_lanes = Vec::new();
        for &(lane, cid) in team {
            if !self.has_real_lane_presence(cid, lane) {
                slot_ratings.insert(lane, 0.0);
                off_role_lanes.push(lane);
                continue;
            }
            let (meta_d, _, _) = self.meta_delta(cid, lane);
            let mut ev = meta_d * 0.75;
            for &(e_lane, e_cid) in enemies {
                let is_direct = e_lane == lane;
                if let Some((md, _)) =
                    self.matchup_delta_for_cand_vs_enemy(cid, lane, e_cid, e_lane, is_direct)
                {
                    let (pair_w, _) = enemy_pair_weight(lane, e_lane);
                    ev += md * pair_w;
                }
            }
            for &(a_lane, a_cid) in team {
                if a_cid == cid {
                    continue;
                }
                if let Some((sd, _)) = self.stat_synergy_for_cand_with_ally(cid, lane, a_cid, a_lane)
                {
                    ev += sd * (0.52 * ally_pair_weight(lane, a_lane));
                }
            }
            slot_ratings.insert(lane, score_from_ev(ev));
        }

        TeamAnalysis {
            side,
            picked_count: team.len(),
            damage_ad_pct: round2(ad),
            damage_ap_pct: round2(ap),
            damage_true_pct: round2(tr),
            damage_warning,
            phase_curve,
            archetypes,
            difficulty,
            off_role_lanes,
            missing_needs,
            item_hints,
            slot_ratings,
        }
    }
}

fn collect_picks(slots: &[DraftSlot]) -> Vec<(Lane, u32)> {
    slots
        .iter()
        .filter_map(|s| s.cid.map(|cid| (s.lane, cid)))
        .collect()
}

#[allow(clippy::too_many_arguments)]
#[cfg(test)]
pub fn analyze_draft(
    dataset: &DatasetBundle,
    details: &HashMap<(RankTier, u32, Lane), ChampionDetail>,
    draft: &DraftState,
    tier: RankTier,
    target: SlotTarget,
    pool_tiers: &HashMap<u32, PoolTier>,
    pool_bonus_enabled: bool,
    pool_bonus_mode: PoolBonusMode,
    show_off_meta: bool,
    consider_pick_order: bool,
) -> DraftAnalysisResult {
    analyze_draft_with_options(
        dataset,
        details,
        draft,
        tier,
        target,
        pool_tiers,
        pool_bonus_enabled,
        pool_bonus_mode,
        show_off_meta,
        consider_pick_order,
        false,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn analyze_draft_with_options(
    dataset: &DatasetBundle,
    details: &HashMap<(RankTier, u32, Lane), ChampionDetail>,
    draft: &DraftState,
    tier: RankTier,
    target: SlotTarget,
    pool_tiers: &HashMap<u32, PoolTier>,
    pool_bonus_enabled: bool,
    pool_bonus_mode: PoolBonusMode,
    show_off_meta: bool,
    consider_pick_order: bool,
    all_lanes: bool,
) -> DraftAnalysisResult {
    let ctx = EvalContext::new(dataset, details, tier);
    let rw = rank_weights(tier);
    let blue_picks = collect_picks(&draft.blue_picks);
    let red_picks = collect_picks(&draft.red_picks);

    let mut unavailable: HashSet<u32> = HashSet::new();
    for &(_, cid) in &blue_picks {
        unavailable.insert(cid);
    }
    for &(_, cid) in &red_picks {
        unavailable.insert(cid);
    }
    for cid in draft.blue_bans.iter().flatten() {
        unavailable.insert(*cid);
    }
    for cid in draft.red_bans.iter().flatten() {
        unavailable.insert(*cid);
    }
    for &cid in &draft.fearless_used {
        unavailable.insert(cid);
    }

    let (base_blue_prob, f_meta, f_lane, f_cross, f_syn, f_comp) =
        ctx.compute_win_prob(&blue_picks, &red_picks);
    let base_side_prob = match target.side {
        TeamSide::Blue => base_blue_prob,
        TeamSide::Red => round2(100.0 - base_blue_prob),
    };

    let (ally_picks, enemy_picks) = match target.side {
        TeamSide::Blue => (&blue_picks, &red_picks),
        TeamSide::Red => (&red_picks, &blue_picks),
    };

    let enemy_arch = ctx.archetype_summary(enemy_picks);
    let enemy_curve = ctx.team_phase_curve(enemy_picks, false);

    let eval_lanes: Vec<Lane> = if all_lanes {
        Lane::ALL.to_vec()
    } else {
        vec![target.lane]
    };
    let ally_filled_lanes: HashSet<Lane> = ally_picks.iter().map(|(l, _)| *l).collect();

    let mut raw_recommendations = Vec::with_capacity(dataset.champions.len() * eval_lanes.len());

    for eval_lane in eval_lanes {
        let other_allies: Vec<(Lane, u32)> = ally_picks
            .iter()
            .copied()
            .filter(|(l, _)| *l != eval_lane)
            .collect();

        let ally_traits_tuples: Vec<(u32, Lane, &str, ChampionTraits)> = other_allies
            .iter()
            .map(|&(lane, cid)| {
                let id = ctx.champ_map.get(&cid).map(|m| m.id.as_str()).unwrap_or("");
                (cid, lane, id, ctx.traits_of(cid))
            })
            .collect();

        let (base_ad, base_ap, _) = ctx.team_damage_split(&other_allies, false);
        let ally_arch_before = ctx.archetype_summary(&other_allies);

        for champ in &dataset.champions {
        if unavailable.contains(&champ.cid) {
            continue;
        }
        let (meta_delta, off_meta, entry_opt) = ctx.meta_delta(champ.cid, eval_lane);
        let has_real_lane_presence = entry_opt
            .map(|e| e.lane == eval_lane && e.pr >= 0.05 && e.games > 0)
            .unwrap_or(false);
        if !has_real_lane_presence {
            continue;
        }
        if off_meta && !show_off_meta {
            continue;
        }

        let mut reasons: Vec<ScoreReason> = Vec::new();
        let meta_contrib = meta_delta * (0.78 * rw.w_meta);
        if meta_delta >= 1.15 && !off_meta {
            reasons.push(ScoreReason {
                code: "strong_meta".to_string(),
                sentiment: ReasonSentiment::Positive,
                impact: meta_contrib,
                champ_cid: None,
                lane: Some(eval_lane),
                value: entry_opt.map(|e| round2(e.wr)),
            });
        } else if meta_delta <= -1.35 && !off_meta {
            reasons.push(ScoreReason {
                code: "weak_meta".to_string(),
                sentiment: ReasonSentiment::Negative,
                impact: meta_contrib,
                champ_cid: None,
                lane: Some(eval_lane),
                value: entry_opt.map(|e| round2(e.wr)),
            });
        }

        let mut lane_contrib = 0.0;
        let mut cross_contrib = 0.0;
        for &(e_lane, e_cid) in enemy_picks {
            let is_direct = e_lane == eval_lane;
            let (pair_w, counts_as_lane) = enemy_pair_weight(eval_lane, e_lane);
            if let Some((delta, _games)) =
                ctx.matchup_delta_for_cand_vs_enemy(champ.cid, eval_lane, e_cid, e_lane, is_direct)
            {
                let c = delta * pair_w;
                if counts_as_lane {
                    lane_contrib += c;
                    if delta >= 0.72 {
                        reasons.push(ScoreReason {
                            code: if is_direct { "counter_lane" } else { "counter_enemy" }.to_string(),
                            sentiment: ReasonSentiment::Positive,
                            impact: c,
                            champ_cid: Some(e_cid),
                            lane: Some(e_lane),
                            value: Some(round2(delta)),
                        });
                    } else if delta <= -0.72 {
                        reasons.push(ScoreReason {
                            code: if is_direct { "weak_lane" } else { "weak_enemy" }.to_string(),
                            sentiment: ReasonSentiment::Negative,
                            impact: c,
                            champ_cid: Some(e_cid),
                            lane: Some(e_lane),
                            value: Some(round2(delta)),
                        });
                    }
                } else {
                    cross_contrib += c;
                    if delta >= 0.85 {
                        reasons.push(ScoreReason {
                            code: "counter_enemy".to_string(),
                            sentiment: ReasonSentiment::Positive,
                            impact: c,
                            champ_cid: Some(e_cid),
                            lane: Some(e_lane),
                            value: Some(round2(delta)),
                        });
                    } else if delta <= -0.85 {
                        reasons.push(ScoreReason {
                            code: "weak_enemy".to_string(),
                            sentiment: ReasonSentiment::Negative,
                            impact: c,
                            champ_cid: Some(e_cid),
                            lane: Some(e_lane),
                            value: Some(round2(delta)),
                        });
                    }
                }
            }
        }
        cross_contrib = cross_contrib.clamp(-4.8, 4.8);

        let mut synergy_contrib = 0.0;
        for &(a_lane, a_cid) in &other_allies {
            let pair_w = ally_pair_weight(eval_lane, a_lane);
            if let Some((s_delta, _games)) =
                ctx.stat_synergy_for_cand_with_ally(champ.cid, eval_lane, a_cid, a_lane)
            {
                let c = s_delta * (0.62 * pair_w);
                synergy_contrib += c;
                if s_delta >= 0.65 {
                    reasons.push(ScoreReason {
                        code: "synergy_stat".to_string(),
                        sentiment: ReasonSentiment::Positive,
                        impact: c,
                        champ_cid: Some(a_cid),
                        lane: Some(a_lane),
                        value: Some(round2(s_delta)),
                    });
                } else if s_delta <= -0.75 {
                    reasons.push(ScoreReason {
                        code: "anti_synergy_stat".to_string(),
                        sentiment: ReasonSentiment::Negative,
                        impact: c,
                        champ_cid: Some(a_cid),
                        lane: Some(a_lane),
                        value: Some(round2(s_delta)),
                    });
                }
            }
        }
        let cand_traits = ctx.traits_of(champ.cid);
        let (combo_val, mut combo_reasons) =
            combo_synergy_bonus(&champ.id, eval_lane, cand_traits, &ally_traits_tuples);
        for r in &mut combo_reasons {
            r.impact *= 0.78;
        }
        synergy_contrib = (synergy_contrib + combo_val * 0.78).clamp(-3.8, 4.8);
        reasons.extend(combo_reasons);

        let mut comp_contrib = 0.0;
        let enemy_armor_scalers: u8 = enemy_picks
            .iter()
            .map(|&(_, cid)| ctx.traits_of(cid).armor_scaler)
            .sum();
        let enemy_mr_scalers: u8 = enemy_picks
            .iter()
            .map(|&(_, cid)| ctx.traits_of(cid).mr_scaler)
            .sum();
        if !other_allies.is_empty() {
            let mut sim_allies = other_allies.clone();
            sim_allies.push((eval_lane, champ.cid));
            let (new_ad, new_ap, _) = ctx.team_damage_split(&sim_allies, false);
            let ad_skew_mult = (1.0
                + 0.12 * enemy_arch.frontline as f64
                + 0.22 * enemy_armor_scalers as f64)
                .clamp(1.0, 1.85);
            let ap_skew_mult = (1.0
                + 0.10 * enemy_arch.frontline as f64
                + 0.22 * enemy_mr_scalers as f64)
                .clamp(1.0, 1.85);

            if other_allies.len() >= 2 && base_ad > 71.0 && cand_traits.ap_pct >= 55.0 {
                let b = 1.35 * ad_skew_mult.min(1.45);
                comp_contrib += b;
                reasons.push(ScoreReason {
                    code: "fixes_ap".to_string(),
                    sentiment: ReasonSentiment::Positive,
                    impact: b,
                    champ_cid: None,
                    lane: None,
                    value: Some(round2(new_ap)),
                });
            } else if other_allies.len() >= 2 && base_ap > 69.0 && cand_traits.ad_pct >= 60.0 {
                let b = 1.25 * ap_skew_mult.min(1.45);
                comp_contrib += b;
                reasons.push(ScoreReason {
                    code: "fixes_ad".to_string(),
                    sentiment: ReasonSentiment::Positive,
                    impact: b,
                    champ_cid: None,
                    lane: None,
                    value: Some(round2(new_ad)),
                });
            } else if sim_allies.len() >= 4 && new_ad > 81.0 && cand_traits.ad_pct >= 65.0 {
                let p = -1.95 * ad_skew_mult;
                comp_contrib += p;
                reasons.push(ScoreReason {
                    code: "skew_full_ad".to_string(),
                    sentiment: ReasonSentiment::Negative,
                    impact: p,
                    champ_cid: None,
                    lane: None,
                    value: Some(round2(new_ad)),
                });
            } else if sim_allies.len() >= 4 && new_ap > 79.0 && cand_traits.ap_pct >= 65.0 {
                let p = -1.75 * ap_skew_mult;
                comp_contrib += p;
                reasons.push(ScoreReason {
                    code: "skew_full_ap".to_string(),
                    sentiment: ReasonSentiment::Negative,
                    impact: p,
                    champ_cid: None,
                    lane: None,
                    value: Some(round2(new_ap)),
                });
            }

            let stage_w = if other_allies.len() >= 3 { 1.0 } else { 0.65 };
            if ally_arch_before.frontline == 0 && cand_traits.frontline >= 2 {
                let b = 1.15 * stage_w;
                comp_contrib += b;
                reasons.push(ScoreReason {
                    code: "adds_frontline".to_string(),
                    sentiment: ReasonSentiment::Positive,
                    impact: b,
                    champ_cid: None,
                    lane: None,
                    value: None,
                });
            }
            if ally_arch_before.hard_cc <= 1 && cand_traits.hard_cc >= 2 {
                let b = 0.90 * stage_w;
                comp_contrib += b;
                reasons.push(ScoreReason {
                    code: "adds_cc".to_string(),
                    sentiment: ReasonSentiment::Positive,
                    impact: b,
                    champ_cid: None,
                    lane: None,
                    value: None,
                });
            }
            if ally_arch_before.engage == 0 && cand_traits.engage >= 2 {
                let b = 0.75 * stage_w;
                comp_contrib += b;
                reasons.push(ScoreReason {
                    code: "adds_engage".to_string(),
                    sentiment: ReasonSentiment::Positive,
                    impact: b,
                    champ_cid: None,
                    lane: None,
                    value: None,
                });
            }
            if enemy_arch.frontline >= 3 && (cand_traits.tank_shred || cand_traits.dps >= 2) {
                let b = 0.95 * stage_w;
                comp_contrib += b;
                reasons.push(ScoreReason {
                    code: "adds_tank_shred".to_string(),
                    sentiment: ReasonSentiment::Positive,
                    impact: b,
                    champ_cid: None,
                    lane: None,
                    value: None,
                });
            }
            if enemy_arch.burst >= 4 && cand_traits.peel >= 2 {
                let b = 0.85 * stage_w;
                comp_contrib += b;
                reasons.push(ScoreReason {
                    code: "adds_peel".to_string(),
                    sentiment: ReasonSentiment::Positive,
                    impact: b,
                    champ_cid: None,
                    lane: None,
                    value: None,
                });
            }
            if enemy_arch.poke >= 5 && cand_traits.engage >= 2 {
                let b = 0.80 * stage_w;
                comp_contrib += b;
                reasons.push(ScoreReason {
                    code: "counters_poke_engage".to_string(),
                    sentiment: ReasonSentiment::Positive,
                    impact: b,
                    champ_cid: None,
                    lane: None,
                    value: None,
                });
            }
        }

        let enemy_high_mob = enemy_picks
            .iter()
            .filter(|&&(_, cid)| ctx.traits_of(cid).mobility >= 2)
            .count();
        if enemy_high_mob >= 2 && (cand_traits.anti_dash || cand_traits.suppression) {
            let b = if cand_traits.anti_dash {
                0.78 + ((enemy_high_mob - 2) as f64 * 0.22).min(0.45)
            } else {
                0.55
            };
            comp_contrib += b;
            reasons.push(ScoreReason {
                code: "counters_mobility".to_string(),
                sentiment: ReasonSentiment::Positive,
                impact: b,
                champ_cid: None,
                lane: None,
                value: None,
            });
        }

        let enemy_premier_split = enemy_picks
            .iter()
            .any(|&(_, cid)| ctx.traits_of(cid).splitpush >= 3);
        let ally_max_split = other_allies
            .iter()
            .map(|&(_, cid)| ctx.traits_of(cid).splitpush)
            .max()
            .unwrap_or(0);
        if enemy_premier_split
            && ally_max_split < 2
            && cand_traits.splitpush >= 2
            && matches!(eval_lane, Lane::Top | Lane::Middle | Lane::Jungle)
        {
            let b = if matches!(eval_lane, Lane::Top | Lane::Middle) {
                if cand_traits.splitpush >= 3 { 0.95 } else { 0.72 }
            } else {
                0.45
            };
            comp_contrib += b;
            reasons.push(ScoreReason {
                code: "answers_splitpush".to_string(),
                sentiment: ReasonSentiment::Positive,
                impact: b,
                champ_cid: None,
                lane: None,
                value: None,
            });
        } else if ally_max_split >= 3
            && cand_traits.waveclear >= 2
            && (cand_traits.peel >= 1 || cand_traits.poke >= 2)
        {
            let b = 0.48;
            comp_contrib += b;
            reasons.push(ScoreReason {
                code: "enables_splitpush".to_string(),
                sentiment: ReasonSentiment::Positive,
                impact: b,
                champ_cid: None,
                lane: None,
                value: None,
            });
        }

        let enemy_shields: u8 = enemy_picks
            .iter()
            .map(|&(_, cid)| ctx.traits_of(cid).heavy_shields)
            .sum();
        if enemy_shields >= 3 && cand_traits.anti_shield {
            let b = 0.82;
            comp_contrib += b;
            reasons.push(ScoreReason {
                code: "counters_shields".to_string(),
                sentiment: ReasonSentiment::Positive,
                impact: b,
                champ_cid: None,
                lane: None,
                value: None,
            });
        }

        if (enemy_arch.hard_cc >= 5 || enemy_arch.engage >= 4) && cand_traits.spell_shield {
            let b = 0.62;
            comp_contrib += b;
            reasons.push(ScoreReason {
                code: "spell_shield_value".to_string(),
                sentiment: ReasonSentiment::Positive,
                impact: b,
                champ_cid: None,
                lane: None,
                value: None,
            });
        }

        let enemy_proj_count = enemy_picks
            .iter()
            .filter(|&&(_, cid)| ctx.traits_of(cid).projectile_heavy)
            .count();
        if enemy_proj_count >= 3 && cand_traits.projectile_block {
            let b = (0.72 + ((enemy_proj_count - 3) as f64 * 0.16)).min(0.98);
            comp_contrib += b;
            reasons.push(ScoreReason {
                code: "blocks_projectiles".to_string(),
                sentiment: ReasonSentiment::Positive,
                impact: b,
                champ_cid: None,
                lane: None,
                value: None,
            });
        }

        let enemy_divers_assassins = enemy_picks
            .iter()
            .filter(|&&(_, cid)| {
                matches!(
                    ctx.traits_of(cid).subclass,
                    ChampionSubclass::Diver | ChampionSubclass::Assassin
                )
            })
            .count();
        if enemy_divers_assassins >= 2 && cand_traits.subclass == ChampionSubclass::Warden {
            let b = 0.72;
            comp_contrib += b;
            reasons.push(ScoreReason {
                code: "subclass_warden_vs_dive".to_string(),
                sentiment: ReasonSentiment::Positive,
                impact: b,
                champ_cid: None,
                lane: None,
                value: None,
            });
        }

        let enemy_juggernauts = enemy_picks
            .iter()
            .filter(|&&(_, cid)| ctx.traits_of(cid).subclass == ChampionSubclass::Juggernaut)
            .count();
        if enemy_juggernauts >= 2 && cand_traits.subclass == ChampionSubclass::Artillery {
            let b = 0.62;
            comp_contrib += b;
            reasons.push(ScoreReason {
                code: "subclass_kites_juggernaut".to_string(),
                sentiment: ReasonSentiment::Positive,
                impact: b,
                champ_cid: None,
                lane: None,
                value: None,
            });
        }

        let enemy_combat_heal: u8 = enemy_picks
            .iter()
            .map(|&(_, cid)| ctx.traits_of(cid).combat_heal)
            .sum();
        if enemy_combat_heal >= 4 && cand_traits.anti_heal {
            let b = 0.55;
            comp_contrib += b;
            reasons.push(ScoreReason {
                code: "counters_healing".to_string(),
                sentiment: ReasonSentiment::Positive,
                impact: b,
                champ_cid: None,
                lane: None,
                value: None,
            });
        }

        let enemy_aa_count = enemy_picks
            .iter()
            .filter(|&&(_, cid)| ctx.traits_of(cid).auto_attacker)
            .count();
        if enemy_aa_count >= 3 && cand_traits.anti_auto_attack {
            let b = (0.72 + ((enemy_aa_count - 3) as f64 * 0.16)).min(0.98);
            comp_contrib += b;
            reasons.push(ScoreReason {
                code: "counters_auto_attackers".to_string(),
                sentiment: ReasonSentiment::Positive,
                impact: b,
                champ_cid: None,
                lane: None,
                value: None,
            });
        }

        if enemy_picks.len() >= 3 {
            let (enemy_ad_pct, enemy_ap_pct, _) = ctx.team_damage_split(enemy_picks, false);
            if enemy_ad_pct >= 68.0 && cand_traits.armor_scaler >= 2 {
                let b = 0.72 + ((enemy_ad_pct - 68.0) / 22.0).clamp(0.0, 1.0) * 0.48;
                comp_contrib += b;
                reasons.push(ScoreReason {
                    code: "armor_scaler_vs_ad".to_string(),
                    sentiment: ReasonSentiment::Positive,
                    impact: b,
                    champ_cid: None,
                    lane: None,
                    value: None,
                });
            } else if enemy_ad_pct >= 74.0 && cand_traits.armor_scaler == 1 {
                let b = 0.42;
                comp_contrib += b;
                reasons.push(ScoreReason {
                    code: "armor_scaler_vs_ad".to_string(),
                    sentiment: ReasonSentiment::Positive,
                    impact: b,
                    champ_cid: None,
                    lane: None,
                    value: None,
                });
            }

            if enemy_ap_pct >= 64.0 && cand_traits.magic_shield {
                let mr_extra = if cand_traits.mr_scaler >= 2 { 0.30 } else { 0.0 };
                let b = 0.65 + mr_extra;
                comp_contrib += b;
                reasons.push(ScoreReason {
                    code: "magic_shield_vs_ap".to_string(),
                    sentiment: ReasonSentiment::Positive,
                    impact: b,
                    champ_cid: None,
                    lane: None,
                    value: None,
                });
            } else if enemy_ap_pct >= 64.0 && cand_traits.mr_scaler >= 2 {
                let b = 0.68 + ((enemy_ap_pct - 64.0) / 24.0).clamp(0.0, 1.0) * 0.45;
                comp_contrib += b;
                reasons.push(ScoreReason {
                    code: "mr_scaler_vs_ap".to_string(),
                    sentiment: ReasonSentiment::Positive,
                    impact: b,
                    champ_cid: None,
                    lane: None,
                    value: None,
                });
            } else if enemy_ap_pct >= 72.0 && cand_traits.mr_scaler == 1 {
                let b = 0.38;
                comp_contrib += b;
                reasons.push(ScoreReason {
                    code: "mr_scaler_vs_ap".to_string(),
                    sentiment: ReasonSentiment::Positive,
                    impact: b,
                    champ_cid: None,
                    lane: None,
                    value: None,
                });
            }
        }

        if !other_allies.is_empty() {
            let ally_obj_shred: u8 = other_allies
                .iter()
                .map(|&(_, cid)| ctx.traits_of(cid).objective_shred)
                .sum();
            if other_allies.len() >= 3 && ally_obj_shred <= 1 && cand_traits.objective_shred >= 2 {
                let b = 0.52;
                comp_contrib += b;
                reasons.push(ScoreReason {
                    code: "adds_objective_dps".to_string(),
                    sentiment: ReasonSentiment::Positive,
                    impact: b,
                    champ_cid: None,
                    lane: None,
                    value: None,
                });
            }
            let ally_siege: u8 = other_allies
                .iter()
                .map(|&(_, cid)| ctx.traits_of(cid).siege)
                .sum();
            if ally_arch_before.poke >= 3 && ally_siege <= 2 && cand_traits.siege >= 2 {
                let b = 0.42;
                comp_contrib += b;
                reasons.push(ScoreReason {
                    code: "adds_siege_power".to_string(),
                    sentiment: ReasonSentiment::Positive,
                    impact: b,
                    champ_cid: None,
                    lane: None,
                    value: None,
                });
            }
        }

        let ally_greedy_count = other_allies
            .iter()
            .filter(|&&(_, cid)| ctx.traits_of(cid).is_greedy_scaler())
            .count();
        let cand_is_greedy = cand_traits.is_greedy_scaler();
        let cand_stabilizes_early = cand_traits.early >= 51.2
            || (cand_traits.waveclear >= 2 && cand_traits.early >= 50.0 && cand_traits.peel >= 1);
        let enemy_tempo_mult =
            1.0 + ((enemy_curve.early - 50.0).max(0.0) * 0.22).min(0.45);

        if ally_greedy_count >= 2 && cand_is_greedy {
            let p = -((0.65 + 0.45 * (ally_greedy_count - 2) as f64) * enemy_tempo_mult).min(1.65);
            comp_contrib += p;
            reasons.push(ScoreReason {
                code: "greedy_draft_risk".to_string(),
                sentiment: ReasonSentiment::Negative,
                impact: p,
                champ_cid: None,
                lane: None,
                value: None,
            });
        } else if ally_greedy_count >= 2 && cand_stabilizes_early {
            let b = (0.55 + 0.20 * (ally_greedy_count - 2) as f64).min(0.90)
                * enemy_tempo_mult.min(1.25);
            comp_contrib += b;
            reasons.push(ScoreReason {
                code: "stabilizes_early".to_string(),
                sentiment: ReasonSentiment::Positive,
                impact: b,
                champ_cid: None,
                lane: None,
                value: None,
            });
        } else if enemy_picks.len() >= 2 && enemy_curve.late >= 51.4 && cand_traits.late >= 52.2 {
            let b = 0.55;
            comp_contrib += b;
            reasons.push(ScoreReason {
                code: "matches_late".to_string(),
                sentiment: ReasonSentiment::Positive,
                impact: b,
                champ_cid: None,
                lane: None,
                value: None,
            });
        } else if cand_traits.early >= 52.0 && enemy_curve.early <= 49.0 && !enemy_picks.is_empty() {
            let b = 0.50;
            comp_contrib += b;
            reasons.push(ScoreReason {
                code: "punishes_early".to_string(),
                sentiment: ReasonSentiment::Positive,
                impact: b,
                champ_cid: None,
                lane: None,
                value: None,
            });
        }

        if !other_allies.is_empty() {
            let ally_pure_tanks = other_allies
                .iter()
                .filter(|&&(_, cid)| {
                    let tr = ctx.traits_of(cid);
                    tr.frontline >= 2 && tr.dps <= 1 && tr.burst <= 1
                })
                .count();
            let ally_carries = other_allies
                .iter()
                .filter(|&&(_, cid)| {
                    let tr = ctx.traits_of(cid);
                    tr.dps >= 2 || tr.burst >= 2
                })
                .count();
            let cand_pure_tank =
                cand_traits.frontline >= 2 && cand_traits.dps <= 1 && cand_traits.burst <= 1;
            let ally_enchanters = other_allies
                .iter()
                .filter(|&&(_, cid)| ctx.traits_of(cid).enchanter)
                .count();

            if other_allies.len() >= 3
                && ally_pure_tanks >= 2
                && cand_pure_tank
                && ally_carries <= 1
            {
                let p = -(0.70 + 0.35 * (ally_pure_tanks - 2) as f64).min(1.35);
                comp_contrib += p;
                reasons.push(ScoreReason {
                    code: "oversaturated_low_dmg".to_string(),
                    sentiment: ReasonSentiment::Negative,
                    impact: p,
                    champ_cid: None,
                    lane: None,
                    value: None,
                });
            } else if ally_enchanters >= 2 && cand_traits.enchanter {
                let p = -1.15;
                comp_contrib += p;
                reasons.push(ScoreReason {
                    code: "oversaturated_low_dmg".to_string(),
                    sentiment: ReasonSentiment::Negative,
                    impact: p,
                    champ_cid: None,
                    lane: None,
                    value: None,
                });
            } else if ally_enchanters >= 1
                && cand_traits.enchanter
                && other_allies.len() >= 3
                && ally_arch_before.frontline == 0
            {
                comp_contrib -= 0.50;
            }

            if other_allies.len() >= 3
                && ally_arch_before.frontline == 0
                && ally_arch_before.hard_cc <= 1
                && cand_traits.frontline == 0
                && cand_traits.hard_cc == 0
                && cand_traits.peel == 0
            {
                let p = -0.55;
                comp_contrib += p;
                reasons.push(ScoreReason {
                    code: "no_frontline_cc_risk".to_string(),
                    sentiment: ReasonSentiment::Negative,
                    impact: p,
                    champ_cid: None,
                    lane: None,
                    value: None,
                });
            }

            if ally_arch_before.engage >= 2
                && ally_arch_before.frontline >= 2
                && cand_traits.aoe_wombo
                && (cand_traits.dps >= 2 || cand_traits.burst >= 2)
            {
                let b = 0.48;
                comp_contrib += b;
                reasons.push(ScoreReason {
                    code: "followup_engage".to_string(),
                    sentiment: ReasonSentiment::Positive,
                    impact: b,
                    champ_cid: None,
                    lane: None,
                    value: None,
                });
            }
        }

        if matches!(eval_lane, Lane::Top | Lane::Middle) {
            if let Some(&(_, jg_cid)) = other_allies.iter().find(|&&(l, _)| l == Lane::Jungle) {
                match ctx.traits_of(jg_cid).jungle_style {
                    JungleStyle::Invader => {
                        let prio = cand_traits.lane_prio_index();
                        if prio >= 0.72 {
                            let b = 0.58 * rw.jg_macro;
                            comp_contrib += b;
                            reasons.push(ScoreReason {
                                code: "jg_invade_prio".to_string(),
                                sentiment: ReasonSentiment::Positive,
                                impact: b,
                                champ_cid: Some(jg_cid),
                                lane: Some(Lane::Jungle),
                                value: None,
                            });
                        } else if prio <= 0.25 {
                            let p = -0.45 * rw.jg_macro;
                            comp_contrib += p;
                            reasons.push(ScoreReason {
                                code: "jg_no_prio_mismatch".to_string(),
                                sentiment: ReasonSentiment::Negative,
                                impact: p,
                                champ_cid: Some(jg_cid),
                                lane: Some(Lane::Jungle),
                                value: None,
                            });
                        }
                    }
                    JungleStyle::Farmer => {
                        let safety = cand_traits.lane_safety_index();
                        if safety >= 0.70 {
                            let b = 0.48 * rw.jg_macro;
                            comp_contrib += b;
                            reasons.push(ScoreReason {
                                code: "jg_farm_safe_lane".to_string(),
                                sentiment: ReasonSentiment::Positive,
                                impact: b,
                                champ_cid: Some(jg_cid),
                                lane: Some(Lane::Jungle),
                                value: None,
                            });
                        }
                    }
                    JungleStyle::Neutral => {}
                }
            }
        } else if eval_lane == Lane::Jungle && cand_traits.jungle_style != JungleStyle::Neutral {
            let solo_allies: Vec<ChampionTraits> = other_allies
                .iter()
                .filter(|&&(l, _)| matches!(l, Lane::Top | Lane::Middle))
                .map(|&(_, cid)| ctx.traits_of(cid))
                .collect();
            if !solo_allies.is_empty() {
                match cand_traits.jungle_style {
                    JungleStyle::Invader => {
                        let avg_prio = solo_allies.iter().map(|t| t.lane_prio_index()).sum::<f64>()
                            / solo_allies.len() as f64;
                        if avg_prio >= 0.68 {
                            let b = 0.55 * rw.jg_macro;
                            comp_contrib += b;
                            reasons.push(ScoreReason {
                                code: "jg_supported_by_prio".to_string(),
                                sentiment: ReasonSentiment::Positive,
                                impact: b,
                                champ_cid: None,
                                lane: None,
                                value: None,
                            });
                        } else if avg_prio <= 0.30 {
                            let p = -0.48 * rw.jg_macro;
                            comp_contrib += p;
                            reasons.push(ScoreReason {
                                code: "jg_lacks_lane_prio".to_string(),
                                sentiment: ReasonSentiment::Negative,
                                impact: p,
                                champ_cid: None,
                                lane: None,
                                value: None,
                            });
                        }
                    }
                    JungleStyle::Farmer => {
                        let avg_safe = solo_allies.iter().map(|t| t.lane_safety_index()).sum::<f64>()
                            / solo_allies.len() as f64;
                        if avg_safe >= 0.68 {
                            let b = 0.45 * rw.jg_macro;
                            comp_contrib += b;
                            reasons.push(ScoreReason {
                                code: "jg_farm_supported".to_string(),
                                sentiment: ReasonSentiment::Positive,
                                impact: b,
                                champ_cid: None,
                                lane: None,
                                value: None,
                            });
                        }
                    }
                    JungleStyle::Neutral => {}
                }
            }
        }

        let comp_contrib = soft_compress(comp_contrib, 4.2) * rw.w_comp;
        let lane_contrib = lane_contrib * rw.w_lane;
        let cross_contrib = cross_contrib * rw.w_cross;
        let synergy_contrib = synergy_contrib * rw.w_synergy;

        let pool_tier = pool_tiers.get(&champ.cid).copied();
        let in_pool = pool_tier.is_some();
        let exec_nudge = match cand_traits.difficulty {
            0 => rw.exec_easy_bonus,
            2 if !in_pool => rw.exec_hard_penalty,
            _ => 0.0,
        };

        let flex_lanes = ctx.viable_lanes_of(champ.cid);
        let blind_safety = ctx.blind_pick_safety(champ.cid, eval_lane, entry_opt, flex_lanes.len());
        let enemy_lane_open = !enemy_picks.iter().any(|(l, _)| *l == eval_lane);

        let mut pick_order_contrib = 0.0;
        if consider_pick_order && enemy_lane_open {
            let early_stage = if enemy_picks.len() <= 2 { 1.0 } else { 0.7 };
            if blind_safety >= 70.0 {
                let b = ((blind_safety - 62.0) / 38.0) * 0.95 * early_stage;
                pick_order_contrib += b;
                reasons.push(ScoreReason {
                    code: "safe_blind_pick".to_string(),
                    sentiment: ReasonSentiment::Positive,
                    impact: b,
                    champ_cid: None,
                    lane: Some(eval_lane),
                    value: Some(blind_safety),
                });
            } else if blind_safety <= 44.0 {
                let p = -((48.0 - blind_safety) / 35.0) * 1.15 * early_stage;
                pick_order_contrib += p;
                reasons.push(ScoreReason {
                    code: "risky_blind_pick".to_string(),
                    sentiment: ReasonSentiment::Negative,
                    impact: p,
                    champ_cid: None,
                    lane: Some(eval_lane),
                    value: Some(blind_safety),
                });
            }
            if flex_lanes.len() >= 2 && enemy_picks.len() <= 2 {
                let fb = if flex_lanes.len() >= 3 { 0.48 } else { 0.32 };
                pick_order_contrib += fb;
                reasons.push(ScoreReason {
                    code: "flex_ambiguity".to_string(),
                    sentiment: ReasonSentiment::Positive,
                    impact: fb,
                    champ_cid: None,
                    lane: None,
                    value: Some(flex_lanes.len() as f64),
                });
            }
        }

        let draft_ev = meta_contrib
            + lane_contrib
            + cross_contrib
            + synergy_contrib
            + comp_contrib
            + pick_order_contrib
            + exec_nudge;

        let pool_boost = match (pool_tier, pool_bonus_enabled) {
            (Some(pt), true) => {
                let (base_ev, code) = match pool_bonus_mode {
                    PoolBonusMode::Tiered => (pt.bonus_ev(), pt.reason_code()),
                    PoolBonusMode::Equal => (0.80, "comfort_pool"),
                };
                let diff_mult = match pool_bonus_mode {
                    PoolBonusMode::Equal => 1.0,
                    PoolBonusMode::Tiered => match cand_traits.difficulty {
                        2 => 1.18,
                        0 => 0.88,
                        _ => 1.0,
                    },
                };
                let context_mult = if draft_ev < -1.8 {
                    let floor = if matches!(pt, PoolTier::Signature) && matches!(pool_bonus_mode, PoolBonusMode::Tiered) {
                        0.72
                    } else {
                        0.55
                    };
                    (1.0 + (draft_ev + 1.8) * 0.12).clamp(floor, 1.0)
                } else if draft_ev >= 0.4 {
                    1.06
                } else {
                    1.0
                };
                let off_meta_mult = if off_meta { 0.50 } else { 1.0 };
                let ev = round2(base_ev * diff_mult * context_mult * off_meta_mult);
                reasons.push(ScoreReason {
                    code: code.to_string(),
                    sentiment: ReasonSentiment::Positive,
                    impact: ev,
                    champ_cid: None,
                    lane: None,
                    value: None,
                });
                ev
            }
            _ => 0.0,
        };

        let total_ev = draft_ev + pool_boost;
        let score = score_from_ev(total_ev);
        let grade = grade_from_score(score).to_string();

        reasons.sort_by(|a, b| {
            b.impact
                .abs()
                .partial_cmp(&a.impact.abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let mut seen_codes: HashSet<String> = HashSet::new();
        let mut top_reasons = Vec::with_capacity(4);
        for r in reasons {
            let dedup_key = format!("{}:{:?}", r.code, r.champ_cid);
            if seen_codes.insert(dedup_key) {
                top_reasons.push(r);
                if top_reasons.len() >= 4 {
                    break;
                }
            }
        }

        let mut sim_team = other_allies.clone();
        sim_team.push((eval_lane, champ.cid));
        let (sim_blue, _, _, _, _, _) = match target.side {
            TeamSide::Blue => ctx.compute_win_prob(&sim_team, enemy_picks),
            TeamSide::Red => ctx.compute_win_prob(enemy_picks, &sim_team),
        };
        let sim_side_prob = match target.side {
            TeamSide::Blue => sim_blue,
            TeamSide::Red => round2(100.0 - sim_blue),
        };
        let win_prob_delta = round2(sim_side_prob - base_side_prob);

        raw_recommendations.push(CandidateScore {
            cid: champ.cid,
            lane: eval_lane,
            score,
            grade,
            tier_label: entry_opt
                .map(|e| e.tier.clone())
                .unwrap_or_else(|| "—".to_string()),
            wr: round2(entry_opt.map(|e| e.wr).unwrap_or(50.0)),
            pr: round2(entry_opt.map(|e| e.pr).unwrap_or(0.0)),
            br: round2(entry_opt.map(|e| e.br).unwrap_or(0.0)),
            games: entry_opt.map(|e| e.games).unwrap_or(0),
            off_meta,
            in_pool,
            pool_tier,
            blind_safety,
            flex_lanes,
            win_prob_delta,
            meta_contrib: round2(meta_contrib),
            lane_contrib: round2(lane_contrib),
            cross_contrib: round2(cross_contrib),
            synergy_contrib: round2(synergy_contrib),
            comp_contrib: round2(comp_contrib),
            reasons: top_reasons,
        });
        }
    }

    let mut recommendations = if all_lanes {
        let mut best_by_cid: HashMap<u32, CandidateScore> =
            HashMap::with_capacity(dataset.champions.len());
        for cand in raw_recommendations {
            let cand_open = !ally_filled_lanes.contains(&cand.lane);
            match best_by_cid.get(&cand.cid) {
                None => {
                    best_by_cid.insert(cand.cid, cand);
                }
                Some(prev) => {
                    let prev_open = !ally_filled_lanes.contains(&prev.lane);
                    let better = (cand_open, !cand.off_meta, cand.score, cand.games)
                        > (prev_open, !prev.off_meta, prev.score, prev.games);
                    if better {
                        best_by_cid.insert(cand.cid, cand);
                    }
                }
            }
        }
        best_by_cid.into_values().collect()
    } else {
        raw_recommendations
    };

    recommendations.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.games.cmp(&a.games))
    });

    let enemy_filled_lanes: HashSet<Lane> = enemy_picks.iter().map(|(l, _)| *l).collect();
    let mut ban_recommendations = Vec::with_capacity(dataset.champions.len());
    for champ in &dataset.champions {
        if unavailable.contains(&champ.cid) {
            continue;
        }
        let Some(&best_entry) = ctx.best_entry_map.get(&champ.cid) else {
            continue;
        };

        let mut champ_lanes: Vec<Lane> = Lane::ALL
            .iter()
            .copied()
            .filter(|&lane| {
                ctx.entry_map
                    .get(&(champ.cid, lane))
                    .map(|e| e.pr >= 0.35 && e.games >= 50)
                    .unwrap_or(false)
            })
            .collect();
        if !champ_lanes.contains(&best_entry.lane) {
            champ_lanes.push(best_entry.lane);
        }

        let open_enemy_lanes: Vec<Lane> = champ_lanes
            .iter()
            .copied()
            .filter(|l| !enemy_filled_lanes.contains(l))
            .collect();

        let mut ban_ev = (best_entry.pbi / 21.0).clamp(-1.5, 3.2)
            + ((best_entry.br - 6.0) * 0.06).clamp(-0.5, 1.5)
            + ((best_entry.wr - ctx.tier_avg_wr) * 0.22).clamp(-0.6, 0.9);
        let mut ban_reasons = Vec::new();

        if best_entry.pbi >= 22.0 {
            ban_reasons.push(ScoreReason {
                code: "ban_meta_threat".to_string(),
                sentiment: ReasonSentiment::Positive,
                impact: best_entry.pbi / 21.0,
                champ_cid: None,
                lane: Some(best_entry.lane),
                value: Some(round2(best_entry.wr)),
            });
        }

        for &(a_lane, a_cid) in ally_picks {
            if let Some(ally_detail) = details.get(&(tier, a_cid, a_lane)) {
                let mut worst_threat = 0.0f64;
                let mut is_direct_counter = false;
                for (&e_lane, lane_rows) in &ally_detail.enemy_by_lane {
                    if !open_enemy_lanes.is_empty() && !open_enemy_lanes.contains(&e_lane) {
                        continue;
                    }
                    if let Some(row) = lane_rows.iter().find(|r| r.opponent_cid == champ.cid) {
                        let est_games =
                            ((ally_detail.total_games as f64) * (row.pct / 100.0)).max(1.0);
                        let threat = bayesian_shrink(-row.delta2, est_games, K_LANE_MATCHUP);
                        let mult = if e_lane == a_lane { 1.25 } else { 0.72 };
                        let weighted = threat * mult;
                        if weighted > worst_threat {
                            worst_threat = weighted;
                            is_direct_counter = e_lane == a_lane;
                        }
                    }
                }
                if worst_threat >= 0.85 {
                    let contrib = worst_threat * if is_direct_counter { 1.05 } else { 0.85 };
                    ban_ev += contrib;
                    ban_reasons.push(ScoreReason {
                        code: "ban_counters_ally".to_string(),
                        sentiment: ReasonSentiment::Positive,
                        impact: contrib,
                        champ_cid: Some(a_cid),
                        lane: Some(a_lane),
                        value: Some(round2(worst_threat)),
                    });
                }
            }
        }

        if !open_enemy_lanes.is_empty() {
            for &(e_lane, e_cid) in enemy_picks {
                let e_id = ctx.champ_map.get(&e_cid).map(|m| m.id.as_str()).unwrap_or("");
                let mut deny_ev = 0.0f64;
                if let Some(duo_w) = iconic_duo_weight(&champ.id, e_id) {
                    deny_ev += duo_w * 0.95;
                }
                for &cand_lane in &open_enemy_lanes {
                    if cand_lane == e_lane {
                        continue;
                    }
                    if let Some((sd, _)) =
                        ctx.stat_synergy_for_cand_with_ally(champ.cid, cand_lane, e_cid, e_lane)
                    {
                        if sd >= 0.90 {
                            deny_ev += sd * 0.55 * ally_pair_weight(cand_lane, e_lane);
                            break;
                        }
                    }
                }
                if deny_ev >= 0.75 {
                    let capped = deny_ev.min(1.75);
                    ban_ev += capped;
                    ban_reasons.push(ScoreReason {
                        code: "ban_denies_synergy".to_string(),
                        sentiment: ReasonSentiment::Positive,
                        impact: capped,
                        champ_cid: Some(e_cid),
                        lane: Some(e_lane),
                        value: Some(round2(capped)),
                    });
                }
            }
        } else if !enemy_picks.is_empty() {
            ban_ev -= 2.4;
        }

        ban_reasons.sort_by(|a, b| {
            b.impact
                .abs()
                .partial_cmp(&a.impact.abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        ban_reasons.truncate(3);

        let b_score = score_from_ev(ban_ev);
        ban_recommendations.push(BanScore {
            cid: champ.cid,
            primary_lane: best_entry.lane,
            lanes: champ_lanes,
            score: b_score,
            grade: grade_from_score(b_score).to_string(),
            pbi: round2(best_entry.pbi),
            br: round2(best_entry.br),
            wr: round2(best_entry.wr),
            reasons: ban_reasons,
        });
    }
    ban_recommendations.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.pbi.partial_cmp(&a.pbi).unwrap_or(std::cmp::Ordering::Equal))
    });

    let mut lane_matchups = Vec::with_capacity(5);
    for lane in Lane::ALL {
        let b_cid = blue_picks.iter().find(|(l, _)| *l == lane).map(|(_, c)| *c);
        let r_cid = red_picks.iter().find(|(l, _)| *l == lane).map(|(_, c)| *c);
        let (blue_delta, sample_games) = match (b_cid, r_cid) {
            (Some(b), Some(r)) => match ctx.matchup_delta_for_cand_vs_enemy(b, lane, r, lane, true)
            {
                Some((d, g)) => (Some(round2(d)), Some(g)),
                None => (None, None),
            },
            _ => (None, None),
        };
        lane_matchups.push(LaneMatchupBreakdown {
            lane,
            blue_cid: b_cid,
            red_cid: r_cid,
            blue_delta,
            sample_games,
        });
    }

    let blue_team = ctx.build_team_analysis(TeamSide::Blue, &blue_picks, &red_picks);
    let red_team = ctx.build_team_analysis(TeamSide::Red, &red_picks, &blue_picks);
    let blue_win_con = ctx.build_win_condition(&blue_picks, &red_picks, &blue_team, &red_team);
    let red_win_con = ctx.build_win_condition(&red_picks, &blue_picks, &red_team, &blue_team);

    let mut flex_alerts = Vec::new();
    for (side, picks) in [(TeamSide::Blue, &blue_picks), (TeamSide::Red, &red_picks)] {
        let filled_lanes: HashSet<Lane> = picks.iter().map(|(l, _)| *l).collect();
        for &(cur_lane, cid) in picks {
            let viable = ctx.viable_lanes_of(cid);
            if viable.len() >= 2 {
                let other_lanes: Vec<Lane> = viable
                    .into_iter()
                    .filter(|l| *l != cur_lane && !filled_lanes.contains(l))
                    .collect();
                if !other_lanes.is_empty() {
                    flex_alerts.push(FlexAlert {
                        cid,
                        side,
                        current_lane: cur_lane,
                        other_lanes,
                    });
                }
            }
        }
    }

    let cached_detail_keys: Vec<String> = details
        .keys()
        .filter(|(t, _, _)| *t == tier)
        .map(|(_, cid, lane)| format!("{cid}:{}", lane.as_str()))
        .collect();

    DraftAnalysisResult {
        tier,
        target,
        blue_win_prob: base_blue_prob,
        red_win_prob: round2(100.0 - base_blue_prob),
        factor_meta: f_meta,
        factor_lane: f_lane,
        factor_cross: f_cross,
        factor_synergy: f_syn,
        factor_comp: f_comp,
        blue_team,
        red_team,
        blue_win_con,
        red_win_con,
        flex_alerts,
        lane_matchups,
        recommendations,
        ban_recommendations,
        cached_detail_keys,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{CacheInfo, MatchupRow, SynergyRow, TierLaneSnapshot};

    fn make_champ(cid: u32, id: &str, tags: &[&str], attack: u8, magic: u8) -> ChampionMeta {
        ChampionMeta {
            cid,
            id: id.to_string(),
            slug: id.to_lowercase(),
            name_en: id.to_string(),
            name_ru: id.to_string(),
            tags: tags.iter().map(|s| s.to_string()).collect(),
            attack,
            defense: 5,
            magic,
            icon_url: None,
        }
    }

    fn empty_draft() -> DraftState {
        DraftState {
            blue_picks: Lane::ALL
                .iter()
                .map(|&lane| DraftSlot { lane, cid: None })
                .collect(),
            red_picks: Lane::ALL
                .iter()
                .map(|&lane| DraftSlot { lane, cid: None })
                .collect(),
            blue_bans: vec![None; 5],
            red_bans: vec![None; 5],
            fearless_used: Vec::new(),
        }
    }

    fn base_dataset() -> DatasetBundle {
        let champions = vec![
            make_champ(266, "Aatrox", &["Fighter"], 8, 3),
            make_champ(54, "Malphite", &["Tank"], 5, 7),
            make_champ(157, "Yasuo", &["Fighter", "Assassin"], 8, 4),
            make_champ(238, "Zed", &["Assassin"], 9, 2),
            make_champ(103, "Ahri", &["Mage", "Assassin"], 3, 8),
            make_champ(64, "LeeSin", &["Fighter"], 8, 3),
            make_champ(222, "Jinx", &["Marksman"], 9, 2),
            make_champ(117, "Lulu", &["Support", "Mage"], 4, 7),
            make_champ(999, "OffMetaChamp", &["Mage"], 2, 9),
        ];

        let mut tier_lanes = HashMap::new();
        for lane in Lane::ALL {
            let mut entries = Vec::new();
            for (idx, c) in champions.iter().enumerate() {
                if c.cid == 999 {
                    continue;
                }
                entries.push(TierEntry {
                    cid: c.cid,
                    lane,
                    rank: (idx + 1) as u32,
                    tier: "A".to_string(),
                    wr: 51.5,
                    avg_wr_delta: 0.0,
                    pr: 5.0,
                    br: 4.0,
                    pbi: 10.0,
                    games: 10_000,
                    pct_lane: 80.0,
                });
            }
            tier_lanes.insert(
                (RankTier::EmeraldPlus, lane),
                TierLaneSnapshot {
                    patch: "16.23".to_string(),
                    tier: RankTier::EmeraldPlus,
                    lane,
                    avg_wr: 51.5,
                    analysed: 500_000,
                    fetched_at: 1_000,
                    entries,
                },
            );
        }

        DatasetBundle {
            version: "16.23.1".to_string(),
            patch: "16.23".to_string(),
            champions,
            tier_lanes,
            from_cache: true,
            cache_info: CacheInfo {
                patch: "16.23".to_string(),
                previous_patch: None,
                blended_with_previous: false,
                status: "complete".to_string(),
                completed_at: Some(1_000),
                age_seconds: Some(0),
                cached_champions_count: 0,
                emerald_analysed: 500_000,
                master_analysed: 0,
                emerald_avg_wr: 51.5,
                master_avg_wr: 52.0,
            },
        }
    }

    #[test]
    fn test_score_clamped_0_to_100() {
        assert_eq!(score_from_ev(0.0), 50.0);
        assert!(score_from_ev(100.0) <= 100.0 && score_from_ev(100.0) >= 99.0);
        assert!(score_from_ev(-100.0) >= 0.0 && score_from_ev(-100.0) <= 1.0);
        assert_eq!(score_from_ev(f64::NAN), 50.0);
    }

    #[test]
    fn test_enemy_delta_sign_polarity_counters_rank_higher() {
        let ds = base_dataset();
        let mut draft = empty_draft();
        draft.red_picks[0].cid = Some(266);

        let mut enemy_by_lane = HashMap::new();
        enemy_by_lane.insert(
            Lane::Top,
            vec![
                MatchupRow { opponent_cid: 54, wr: 47.0, delta1: -3.5, delta2: -3.5, pct: 6.0 },
                MatchupRow { opponent_cid: 157, wr: 54.5, delta1: 3.2, delta2: 3.2, pct: 6.0 },
            ],
        );
        let mut details = HashMap::new();
        details.insert(
            (RankTier::EmeraldPlus, 266, Lane::Top),
            ChampionDetail {
                cid: 266,
                lane: Lane::Top,
                tier: RankTier::EmeraldPlus,
                patch: "16.23".to_string(),
                wr: 51.5,
                avg_wr: 51.5,
                total_games: 100_000,
                damage: None,
                phase_curve: None,
                enemy_by_lane,
                ally_by_lane: HashMap::new(),
                fetched_at: 1_000,
            },
        );

        let res = analyze_draft(
            &ds,
            &details,
            &draft,
            RankTier::EmeraldPlus,
            SlotTarget { side: TeamSide::Blue, lane: Lane::Top, is_ban: false },
            &HashMap::new(),
            false,
            PoolBonusMode::Tiered,
            false,
            false,
        );

        let malph = res.recommendations.iter().find(|r| r.cid == 54).expect("malph");
        let yasuo = res.recommendations.iter().find(|r| r.cid == 157).expect("yasuo");
        assert!(malph.score > yasuo.score + 20.0, "malph={} yasuo={}", malph.score, yasuo.score);
        assert!(malph.lane_contrib > 2.0);
        assert!(yasuo.lane_contrib < -2.0);
    }

    #[test]
    fn test_bayesian_shrinkage_dampens_tiny_samples() {
        let ds = base_dataset();
        let mut draft = empty_draft();
        draft.red_picks[0].cid = Some(266);

        let mut enemy_by_lane = HashMap::new();
        enemy_by_lane.insert(
            Lane::Top,
            vec![
                MatchupRow { opponent_cid: 54, wr: 35.0, delta1: -15.0, delta2: -15.0, pct: 0.002 },
                MatchupRow { opponent_cid: 103, wr: 48.0, delta1: -3.0, delta2: -3.0, pct: 5.0 },
            ],
        );
        let mut details = HashMap::new();
        details.insert(
            (RankTier::EmeraldPlus, 266, Lane::Top),
            ChampionDetail {
                cid: 266,
                lane: Lane::Top,
                tier: RankTier::EmeraldPlus,
                patch: "16.23".to_string(),
                wr: 51.5,
                avg_wr: 51.5,
                total_games: 100_000,
                damage: None,
                phase_curve: None,
                enemy_by_lane,
                ally_by_lane: HashMap::new(),
                fetched_at: 1_000,
            },
        );

        let res = analyze_draft(
            &ds,
            &details,
            &draft,
            RankTier::EmeraldPlus,
            SlotTarget { side: TeamSide::Blue, lane: Lane::Top, is_ban: false },
            &HashMap::new(),
            false,
            PoolBonusMode::Tiered,
            false,
            false,
        );
        let malph = res.recommendations.iter().find(|r| r.cid == 54).expect("malph");
        let ahri = res.recommendations.iter().find(|r| r.cid == 103).expect("ahri");
        assert!(ahri.lane_contrib > malph.lane_contrib);
    }

    #[test]
    fn test_full_ad_skew_penalized_and_ap_pick_rewarded() {
        let ds = base_dataset();
        let mut draft = empty_draft();
        draft.blue_picks[0].cid = Some(266);
        draft.blue_picks[1].cid = Some(64);
        draft.blue_picks[3].cid = Some(222);
        draft.red_picks[0].cid = Some(54);

        let res = analyze_draft(
            &ds,
            &HashMap::new(),
            &draft,
            RankTier::EmeraldPlus,
            SlotTarget { side: TeamSide::Blue, lane: Lane::Middle, is_ban: false },
            &HashMap::new(),
            false,
            PoolBonusMode::Tiered,
            false,
            false,
        );

        let ahri = res.recommendations.iter().find(|r| r.cid == 103).expect("ahri");
        let zed = res.recommendations.iter().find(|r| r.cid == 238).expect("zed");
        assert!(ahri.score > zed.score + 15.0, "ahri={} zed={}", ahri.score, zed.score);
        assert!(ahri.reasons.iter().any(|r| r.code == "fixes_ap"));
        assert!(zed.reasons.iter().any(|r| r.code == "skew_full_ad"));
    }

    #[test]
    fn test_statistical_and_combo_ally_synergy_boost() {
        let ds = base_dataset();
        let mut draft = empty_draft();
        draft.blue_picks[0].cid = Some(54);

        let mut ally_by_lane = HashMap::new();
        ally_by_lane.insert(
            Lane::Middle,
            vec![SynergyRow {
                ally_cid: 157,
                wr: 55.5,
                delta1: 3.1,
                delta2: 2.2,
                pct: 5.0,
                games: 2400,
            }],
        );
        let mut details = HashMap::new();
        details.insert(
            (RankTier::EmeraldPlus, 54, Lane::Top),
            ChampionDetail {
                cid: 54,
                lane: Lane::Top,
                tier: RankTier::EmeraldPlus,
                patch: "16.23".to_string(),
                wr: 51.5,
                avg_wr: 51.5,
                total_games: 60_000,
                damage: None,
                phase_curve: None,
                enemy_by_lane: HashMap::new(),
                ally_by_lane,
                fetched_at: 1_000,
            },
        );

        let res = analyze_draft(
            &ds,
            &details,
            &draft,
            RankTier::EmeraldPlus,
            SlotTarget { side: TeamSide::Blue, lane: Lane::Middle, is_ban: false },
            &HashMap::new(),
            false,
            PoolBonusMode::Tiered,
            false,
            false,
        );

        let yasuo = res.recommendations.iter().find(|r| r.cid == 157).expect("yasuo");
        assert!(yasuo.synergy_contrib > 1.8, "synergy={}", yasuo.synergy_contrib);
        assert!(yasuo.reasons.iter().any(|r| r.code == "synergy_stat"));
        assert!(yasuo.reasons.iter().any(|r| r.code == "combo_duo"));
    }

    #[test]
    fn test_symmetric_blue_and_red_no_duplicates_and_off_meta_no_nan() {
        let ds = base_dataset();
        let mut draft = empty_draft();
        draft.blue_picks[0].cid = Some(266);
        draft.red_bans[0] = Some(54);

        let res_red = analyze_draft(
            &ds,
            &HashMap::new(),
            &draft,
            RankTier::EmeraldPlus,
            SlotTarget { side: TeamSide::Red, lane: Lane::Top, is_ban: false },
            &HashMap::new(),
            false,
            PoolBonusMode::Tiered,
            true,
            false,
        );

        assert!(!res_red.recommendations.iter().any(|r| r.cid == 266));
        assert!(!res_red.recommendations.iter().any(|r| r.cid == 54));
        assert!(!res_red.recommendations.iter().any(|r| r.cid == 999));
        assert!(res_red.blue_win_prob.is_finite());
        assert!((res_red.blue_win_prob + res_red.red_win_prob - 100.0).abs() < 0.02);
    }

    #[test]
    fn test_zero_pr_off_meta_never_shown() {
        let mut ds = base_dataset();
        if let Some(snap) = ds.tier_lanes.get_mut(&(RankTier::EmeraldPlus, Lane::Top)) {
            snap.entries.push(TierEntry {
                cid: 999,
                lane: Lane::Top,
                rank: 170,
                tier: "D".to_string(),
                wr: 60.0,
                avg_wr_delta: 8.5,
                pr: 0.02,
                br: 0.0,
                pbi: 0.0,
                games: 15,
                pct_lane: 0.5,
            });
        }
        let res = analyze_draft(
            &ds,
            &HashMap::new(),
            &empty_draft(),
            RankTier::EmeraldPlus,
            SlotTarget { side: TeamSide::Blue, lane: Lane::Top, is_ban: false },
            &HashMap::new(),
            false,
            PoolBonusMode::Tiered,
            true,
            false,
        );
        assert!(!res.recommendations.iter().any(|r| r.cid == 999));
    }

    #[test]
    fn test_off_meta_strictly_hidden_by_default() {
        let mut ds = base_dataset();
        if let Some(snap) = ds.tier_lanes.get_mut(&(RankTier::EmeraldPlus, Lane::Top)) {
            snap.entries.push(TierEntry {
                cid: 999,
                lane: Lane::Top,
                rank: 99,
                tier: "D".to_string(),
                wr: 55.0,
                avg_wr_delta: 3.5,
                pr: 0.1,
                br: 0.1,
                pbi: 0.5,
                games: 45,
                pct_lane: 2.0,
            });
        }
        let draft = empty_draft();
        let hidden = analyze_draft(
            &ds,
            &HashMap::new(),
            &draft,
            RankTier::EmeraldPlus,
            SlotTarget { side: TeamSide::Blue, lane: Lane::Top, is_ban: false },
            &HashMap::new(),
            false,
            PoolBonusMode::Tiered,
            false,
            false,
        );
        assert!(!hidden.recommendations.iter().any(|r| r.cid == 999));

        let shown = analyze_draft(
            &ds,
            &HashMap::new(),
            &draft,
            RankTier::EmeraldPlus,
            SlotTarget { side: TeamSide::Blue, lane: Lane::Top, is_ban: false },
            &HashMap::new(),
            false,
            PoolBonusMode::Tiered,
            true,
            false,
        );
        assert!(shown.recommendations.iter().any(|r| r.cid == 999 && r.off_meta));
    }

    #[test]
    fn test_tiered_and_equal_pool_bonuses() {
        let ds = base_dataset();
        let draft = empty_draft();
        let mut pool = HashMap::new();
        pool.insert(266, PoolTier::Signature);
        pool.insert(103, PoolTier::Learning);

        let tiered = analyze_draft(
            &ds,
            &HashMap::new(),
            &draft,
            RankTier::EmeraldPlus,
            SlotTarget { side: TeamSide::Blue, lane: Lane::Top, is_ban: false },
            &pool,
            true,
            PoolBonusMode::Tiered,
            false,
            false,
        );
        let aatrox_t = tiered.recommendations.iter().find(|r| r.cid == 266).expect("aatrox");
        let ahri_t = tiered.recommendations.iter().find(|r| r.cid == 103).expect("ahri");
        assert!(aatrox_t.score > ahri_t.score + 5.0);
        assert!(aatrox_t.reasons.iter().any(|r| r.code == "pool_tier_signature"));

        let equal = analyze_draft(
            &ds,
            &HashMap::new(),
            &draft,
            RankTier::EmeraldPlus,
            SlotTarget { side: TeamSide::Blue, lane: Lane::Top, is_ban: false },
            &pool,
            true,
            PoolBonusMode::Equal,
            false,
            false,
        );
        let aatrox_e = equal.recommendations.iter().find(|r| r.cid == 266).expect("aatrox");
        let ahri_e = equal.recommendations.iter().find(|r| r.cid == 103).expect("ahri");
        assert!((aatrox_e.score - ahri_e.score).abs() < 0.01);
        assert!(aatrox_e.reasons.iter().any(|r| r.code == "comfort_pool"));
    }

    #[test]
    fn test_fearless_used_excluded_from_picks_and_bans() {
        let ds = base_dataset();
        let mut draft = empty_draft();
        draft.fearless_used = vec![266, 103];
        let res = analyze_draft(
            &ds,
            &HashMap::new(),
            &draft,
            RankTier::EmeraldPlus,
            SlotTarget { side: TeamSide::Blue, lane: Lane::Top, is_ban: false },
            &HashMap::new(),
            false,
            PoolBonusMode::Tiered,
            false,
            true,
        );
        assert!(!res.recommendations.iter().any(|r| r.cid == 266 || r.cid == 103));
        assert!(!res.ban_recommendations.iter().any(|b| b.cid == 266 || b.cid == 103));
    }

    #[test]
    fn test_pick_order_blind_safety_and_win_condition() {
        let ds = base_dataset();
        let mut draft = empty_draft();
        draft.blue_picks[2].cid = Some(103);
        draft.blue_picks[3].cid = Some(222);

        let res_order = analyze_draft(
            &ds,
            &HashMap::new(),
            &draft,
            RankTier::EmeraldPlus,
            SlotTarget { side: TeamSide::Blue, lane: Lane::Top, is_ban: false },
            &HashMap::new(),
            false,
            PoolBonusMode::Tiered,
            false,
            true,
        );
        let aatrox = res_order.recommendations.iter().find(|r| r.cid == 266).expect("aatrox");
        let malph = res_order.recommendations.iter().find(|r| r.cid == 54).expect("malph");
        assert!(aatrox.blind_safety > malph.blind_safety + 15.0);
        assert!(aatrox.flex_lanes.len() >= 2);
        assert!(res_order.blue_win_con.is_some());
        assert!(res_order.red_win_con.is_none());
        assert!(!res_order.flex_alerts.is_empty());
    }

    #[test]
    fn test_side_swap_exact_symmetry_for_all_factors() {
        let ds = base_dataset();
        let mut draft_a = empty_draft();
        draft_a.blue_picks[0].cid = Some(266);
        draft_a.blue_picks[3].cid = Some(222);
        draft_a.red_picks[0].cid = Some(54);
        draft_a.red_picks[4].cid = Some(117);

        let mut details = HashMap::new();
        let mut aatrox_enemies = HashMap::new();
        aatrox_enemies.insert(
            Lane::Top,
            vec![MatchupRow { opponent_cid: 54, wr: 47.0, delta1: -3.2, delta2: -3.2, pct: 5.0 }],
        );
        aatrox_enemies.insert(
            Lane::Support,
            vec![MatchupRow { opponent_cid: 117, wr: 49.0, delta1: -1.4, delta2: -1.4, pct: 4.0 }],
        );
        details.insert(
            (RankTier::EmeraldPlus, 266, Lane::Top),
            ChampionDetail {
                cid: 266,
                lane: Lane::Top,
                tier: RankTier::EmeraldPlus,
                patch: "16.23".to_string(),
                wr: 51.5,
                avg_wr: 51.5,
                total_games: 90_000,
                damage: None,
                phase_curve: None,
                enemy_by_lane: aatrox_enemies,
                ally_by_lane: HashMap::new(),
                fetched_at: 1_000,
            },
        );
        let mut malph_enemies = HashMap::new();
        malph_enemies.insert(
            Lane::Top,
            vec![MatchupRow { opponent_cid: 266, wr: 54.0, delta1: 2.1, delta2: 2.1, pct: 7.0 }],
        );
        details.insert(
            (RankTier::EmeraldPlus, 54, Lane::Top),
            ChampionDetail {
                cid: 54,
                lane: Lane::Top,
                tier: RankTier::EmeraldPlus,
                patch: "16.23".to_string(),
                wr: 51.5,
                avg_wr: 51.5,
                total_games: 60_000,
                damage: None,
                phase_curve: None,
                enemy_by_lane: malph_enemies,
                ally_by_lane: HashMap::new(),
                fetched_at: 1_000,
            },
        );

        let mut draft_b = empty_draft();
        draft_b.blue_picks = draft_a.red_picks.clone();
        draft_b.red_picks = draft_a.blue_picks.clone();

        let res_a = analyze_draft(
            &ds,
            &details,
            &draft_a,
            RankTier::EmeraldPlus,
            SlotTarget { side: TeamSide::Blue, lane: Lane::Middle, is_ban: false },
            &HashMap::new(),
            false,
            PoolBonusMode::Tiered,
            false,
            false,
        );
        let res_b = analyze_draft(
            &ds,
            &details,
            &draft_b,
            RankTier::EmeraldPlus,
            SlotTarget { side: TeamSide::Blue, lane: Lane::Middle, is_ban: false },
            &HashMap::new(),
            false,
            PoolBonusMode::Tiered,
            false,
            false,
        );

        assert!((res_a.factor_meta + res_b.factor_meta).abs() < 0.02);
        assert!((res_a.factor_lane + res_b.factor_lane).abs() < 0.02);
        assert!((res_a.factor_cross + res_b.factor_cross).abs() < 0.02);
        assert!((res_a.factor_synergy + res_b.factor_synergy).abs() < 0.02);
        assert!((res_a.factor_comp + res_b.factor_comp).abs() < 0.02);
        assert!((res_a.blue_win_prob - res_b.red_win_prob).abs() < 0.02);
    }

    #[test]
    fn test_smart_ban_denies_enemy_iconic_synergy() {
        let ds = base_dataset();
        let mut draft = empty_draft();
        draft.red_picks[3].cid = Some(222);

        let res = analyze_draft(
            &ds,
            &HashMap::new(),
            &draft,
            RankTier::EmeraldPlus,
            SlotTarget { side: TeamSide::Blue, lane: Lane::Top, is_ban: true },
            &HashMap::new(),
            false,
            PoolBonusMode::Tiered,
            false,
            false,
        );
        let lulu_ban = res.ban_recommendations.iter().find(|b| b.cid == 117).expect("lulu");
        assert!(lulu_ban.reasons.iter().any(|r| r.code == "ban_denies_synergy"));
    }

    #[test]
    fn test_unviable_off_role_gets_zero_rating_and_unclamped_win_prob() {
        let ds = base_dataset();
        let mut draft = empty_draft();
        draft.blue_picks[1].cid = Some(999);
        draft.red_picks[0].cid = Some(266);
        draft.red_picks[1].cid = Some(64);
        draft.red_picks[2].cid = Some(103);
        draft.red_picks[3].cid = Some(222);
        draft.red_picks[4].cid = Some(117);

        let res = analyze_draft(
            &ds,
            &HashMap::new(),
            &draft,
            RankTier::EmeraldPlus,
            SlotTarget { side: TeamSide::Blue, lane: Lane::Top, is_ban: false },
            &HashMap::new(),
            false,
            PoolBonusMode::Tiered,
            false,
            false,
        );
        assert_eq!(res.blue_team.slot_ratings.get(&Lane::Jungle).copied(), Some(0.0));
        assert!(res.blue_team.off_role_lanes.contains(&Lane::Jungle));
        assert!(res.blue_win_prob < 50.0);
    }

    #[test]
    fn test_knockups_do_not_suggest_tenacity_cleanse() {
        let ds = base_dataset();
        let mut draft = empty_draft();
        draft.red_picks[0].cid = Some(54);
        draft.red_picks[1].cid = Some(64);
        draft.red_picks[2].cid = Some(157);

        let res = analyze_draft(
            &ds,
            &HashMap::new(),
            &draft,
            RankTier::EmeraldPlus,
            SlotTarget { side: TeamSide::Blue, lane: Lane::Top, is_ban: false },
            &HashMap::new(),
            false,
            PoolBonusMode::Tiered,
            false,
            false,
        );
        assert!(!res.blue_team.item_hints.iter().any(|h| h == "hint_tenacity_cleanse"));
        assert!(res.blue_team.item_hints.iter().any(|h| h == "hint_vs_knockups"));
    }

    #[test]
    fn test_anti_shield_spell_shield_and_projectile_block_scoring() {
        let mut ds = base_dataset();
        let extras = [
            make_champ(526, "Rell", &["Tank", "Support"], 4, 6),
            make_champ(15, "Sivir", &["Marksman"], 9, 1),
            make_champ(43, "Karma", &["Mage", "Support"], 3, 8),
            make_champ(81, "Ezreal", &["Marksman", "Mage"], 7, 6),
            make_champ(99, "Lux", &["Mage", "Support"], 2, 9),
        ];
        for c in extras {
            let cid = c.cid;
            ds.champions.push(c);
            for lane in Lane::ALL {
                if let Some(snap) = ds.tier_lanes.get_mut(&(RankTier::EmeraldPlus, lane)) {
                    snap.entries.push(TierEntry {
                        cid,
                        lane,
                        rank: 12,
                        tier: "A".to_string(),
                        wr: 51.5,
                        avg_wr_delta: 0.0,
                        pr: 5.0,
                        br: 4.0,
                        pbi: 10.0,
                        games: 10_000,
                        pct_lane: 90.0,
                    });
                }
            }
        }

        let mut draft = empty_draft();
        draft.red_picks[0].cid = Some(54);
        draft.red_picks[1].cid = Some(43);
        draft.red_picks[2].cid = Some(99);
        draft.red_picks[3].cid = Some(81);
        draft.red_picks[4].cid = Some(117);
        draft.blue_picks[2].cid = Some(103);

        let res = analyze_draft(
            &ds,
            &HashMap::new(),
            &draft,
            RankTier::EmeraldPlus,
            SlotTarget { side: TeamSide::Blue, lane: Lane::Support, is_ban: false },
            &HashMap::new(),
            false,
            PoolBonusMode::Tiered,
            false,
            false,
        );
        assert!(res.blue_team.item_hints.iter().any(|h| h == "hint_antishield"));
        let rell = res.recommendations.iter().find(|r| r.cid == 526).expect("Rell");
        assert!(rell.reasons.iter().any(|r| r.code == "counters_shields"));
        let sivir = res.recommendations.iter().find(|r| r.cid == 15).expect("Sivir");
        assert!(sivir.reasons.iter().any(|r| r.code == "spell_shield_value"));
        let yasuo = res.recommendations.iter().find(|r| r.cid == 157).expect("Yasuo");
        assert!(yasuo.reasons.iter().any(|r| r.code == "blocks_projectiles"));
    }

    #[test]
    fn test_subclass_counter_matrix_and_combat_healing() {
        let mut ds = base_dataset();
        let extras = [
            make_champ(201, "Braum", &["Support", "Tank"], 3, 4),
            make_champ(9, "Fiddlesticks", &["Mage", "Support"], 2, 9),
            make_champ(233, "Briar", &["Fighter", "Assassin"], 9, 1),
            make_champ(110, "Varus", &["Marksman", "Mage"], 7, 4),
            make_champ(101, "Xerath", &["Mage"], 1, 10),
            make_champ(122, "Darius", &["Fighter", "Tank"], 9, 1),
        ];
        for c in extras {
            let cid = c.cid;
            ds.champions.push(c);
            for lane in Lane::ALL {
                if let Some(snap) = ds.tier_lanes.get_mut(&(RankTier::EmeraldPlus, lane)) {
                    snap.entries.push(TierEntry {
                        cid,
                        lane,
                        rank: 15,
                        tier: "A".to_string(),
                        wr: 51.5,
                        avg_wr_delta: 0.0,
                        pr: 5.0,
                        br: 4.0,
                        pbi: 10.0,
                        games: 10_000,
                        pct_lane: 90.0,
                    });
                }
            }
        }

        let mut draft = empty_draft();
        draft.red_picks[0].cid = Some(122);
        draft.red_picks[1].cid = Some(233);
        draft.red_picks[2].cid = Some(238);
        draft.red_picks[3].cid = Some(266);
        draft.red_picks[4].cid = Some(9);
        draft.blue_picks[3].cid = Some(222);

        let res = analyze_draft(
            &ds,
            &HashMap::new(),
            &draft,
            RankTier::EmeraldPlus,
            SlotTarget { side: TeamSide::Blue, lane: Lane::Support, is_ban: false },
            &HashMap::new(),
            false,
            PoolBonusMode::Tiered,
            false,
            false,
        );
        assert!(res.blue_team.item_hints.iter().any(|h| h == "hint_antiheal"));
        let braum = res.recommendations.iter().find(|r| r.cid == 201).expect("Braum");
        assert!(braum.reasons.iter().any(|r| r.code == "subclass_warden_vs_dive"));
        let xerath = res.recommendations.iter().find(|r| r.cid == 101).expect("Xerath");
        assert!(xerath.reasons.iter().any(|r| r.code == "subclass_kites_juggernaut"));
        let varus = res.recommendations.iter().find(|r| r.cid == 110).expect("Varus");
        assert!(varus.reasons.iter().any(|r| r.code == "counters_healing"));
    }

    #[test]
    fn test_anti_auto_attack_and_magic_shield_scoring() {
        let mut ds = base_dataset();
        let extras = [
            make_champ(24, "Jax", &["Fighter", "Assassin"], 7, 7),
            make_champ(3, "Galio", &["Tank", "Mage"], 1, 10),
            make_champ(11, "MasterYi", &["Assassin", "Fighter"], 10, 2),
            make_champ(18, "Tristana", &["Marksman", "Assassin"], 9, 5),
            make_champ(99, "Lux", &["Mage", "Support"], 2, 9),
            make_champ(134, "Syndra", &["Mage"], 2, 9),
        ];
        for c in extras {
            let cid = c.cid;
            ds.champions.push(c);
            for lane in Lane::ALL {
                if let Some(snap) = ds.tier_lanes.get_mut(&(RankTier::EmeraldPlus, lane)) {
                    snap.entries.push(TierEntry {
                        cid,
                        lane,
                        rank: 16,
                        tier: "A".to_string(),
                        wr: 51.5,
                        avg_wr_delta: 0.0,
                        pr: 5.0,
                        br: 4.0,
                        pbi: 10.0,
                        games: 10_000,
                        pct_lane: 90.0,
                    });
                }
            }
        }

        let mut draft_aa = empty_draft();
        draft_aa.red_picks[0].cid = Some(157);
        draft_aa.red_picks[1].cid = Some(11);
        draft_aa.red_picks[2].cid = Some(18);
        draft_aa.red_picks[3].cid = Some(222);
        let res_aa = analyze_draft(
            &ds,
            &HashMap::new(),
            &draft_aa,
            RankTier::EmeraldPlus,
            SlotTarget { side: TeamSide::Blue, lane: Lane::Top, is_ban: false },
            &HashMap::new(),
            false,
            PoolBonusMode::Tiered,
            false,
            false,
        );
        let jax = res_aa.recommendations.iter().find(|r| r.cid == 24).expect("Jax");
        assert!(jax.reasons.iter().any(|r| r.code == "counters_auto_attackers"));

        let mut draft_ap = empty_draft();
        draft_ap.red_picks[0].cid = Some(54);
        draft_ap.red_picks[2].cid = Some(103);
        draft_ap.red_picks[3].cid = Some(134);
        draft_ap.red_picks[4].cid = Some(99);
        let res_ap = analyze_draft(
            &ds,
            &HashMap::new(),
            &draft_ap,
            RankTier::EmeraldPlus,
            SlotTarget { side: TeamSide::Blue, lane: Lane::Middle, is_ban: false },
            &HashMap::new(),
            false,
            PoolBonusMode::Tiered,
            false,
            false,
        );
        let galio = res_ap.recommendations.iter().find(|r| r.cid == 3).expect("Galio");
        assert!(galio.reasons.iter().any(|r| r.code == "magic_shield_vs_ap"));
    }

    #[test]
    fn test_splitpush_threat_triggers_sidelane_need_and_answer_bonus() {
        let mut ds = base_dataset();
        ds.champions.push(make_champ(114, "Fiora", &["Fighter", "Assassin"], 9, 2));
        for lane in Lane::ALL {
            if let Some(snap) = ds.tier_lanes.get_mut(&(RankTier::EmeraldPlus, lane)) {
                snap.entries.push(TierEntry {
                    cid: 114,
                    lane,
                    rank: 10,
                    tier: "A".to_string(),
                    wr: 51.5,
                    avg_wr_delta: 0.0,
                    pr: 5.0,
                    br: 4.0,
                    pbi: 10.0,
                    games: 10_000,
                    pct_lane: 95.0,
                });
            }
        }

        let mut draft = empty_draft();
        draft.red_picks[0].cid = Some(114);
        draft.red_picks[2].cid = Some(103);
        draft.blue_picks[3].cid = Some(222);
        draft.blue_picks[4].cid = Some(117);

        let res = analyze_draft(
            &ds,
            &HashMap::new(),
            &draft,
            RankTier::EmeraldPlus,
            SlotTarget { side: TeamSide::Blue, lane: Lane::Top, is_ban: false },
            &HashMap::new(),
            false,
            PoolBonusMode::Tiered,
            false,
            false,
        );
        assert!(res.blue_team.missing_needs.iter().any(|n| n == "need_sidelane_answer"));
        assert!(res.blue_team.item_hints.iter().any(|h| h == "hint_vs_splitpush"));
        let aatrox_rec = res.recommendations.iter().find(|r| r.cid == 266).expect("Aatrox");
        assert!(aatrox_rec.reasons.iter().any(|r| r.code == "answers_splitpush"));
    }

    #[test]
    fn test_all_lanes_mode_deduplicates_and_prefers_open_lanes() {
        let ds = base_dataset();
        let mut draft = empty_draft();
        draft.blue_picks[0].cid = Some(266);

        let res = analyze_draft_with_options(
            &ds,
            &HashMap::new(),
            &draft,
            RankTier::EmeraldPlus,
            SlotTarget { side: TeamSide::Blue, lane: Lane::Top, is_ban: false },
            &HashMap::new(),
            false,
            PoolBonusMode::Tiered,
            false,
            false,
            true,
        );

        let mut seen = HashSet::new();
        for rec in &res.recommendations {
            assert!(seen.insert(rec.cid), "duplicate cid {} in all_lanes mode", rec.cid);
        }
        assert!(!seen.contains(&266));
        let ahri = res.recommendations.iter().find(|r| r.cid == 103).expect("Ahri");
        assert_ne!(ahri.lane, Lane::Top, "should prefer open lane over filled Top");
    }

    #[test]
    fn test_greedy_guard_diminishing_returns_rank_weights_and_jg_prio() {
        let mut ds = base_dataset();
        let extras = [
            make_champ(10, "Kayle", &["Fighter", "Support"], 6, 6),
            make_champ(38, "Kassadin", &["Assassin", "Mage"], 3, 8),
            make_champ(901, "Smolder", &["Marksman", "Mage"], 8, 5),
            make_champ(64, "LeeSin", &["Fighter", "Assassin"], 8, 3),
            make_champ(30, "Karthus", &["Mage"], 2, 10),
            make_champ(61, "Orianna", &["Mage", "Support"], 4, 9),
            make_champ(111, "Nautilus", &["Tank", "Support"], 4, 6),
            make_champ(89, "Leona", &["Tank", "Support"], 4, 6),
            make_champ(201, "Braum", &["Tank", "Support"], 3, 4),
            make_champ(21, "MissFortune", &["Marksman"], 8, 2),
        ];
        for c in extras {
            ds.champions.push(c);
        }
        for tier in RankTier::ALL {
            for lane in Lane::ALL {
                let entries: Vec<TierEntry> = ds
                    .champions
                    .iter()
                    .enumerate()
                    .map(|(i, c)| TierEntry {
                        cid: c.cid,
                        lane,
                        rank: (i + 1) as u32,
                        tier: "A".to_string(),
                        wr: 51.0,
                        avg_wr_delta: 0.0,
                        pr: 5.0,
                        br: 4.0,
                        pbi: 10.0,
                        games: 10_000,
                        pct_lane: 80.0,
                    })
                    .collect();
                ds.tier_lanes.insert(
                    (tier, lane),
                    TierLaneSnapshot {
                        patch: "16.23".to_string(),
                        tier,
                        lane,
                        avg_wr: 51.0,
                        analysed: 500_000,
                        fetched_at: 1000,
                        entries,
                    },
                );
            }
        }

        let mut greedy_draft = empty_draft();
        greedy_draft.blue_picks[0].cid = Some(10);
        greedy_draft.blue_picks[2].cid = Some(38);
        let res_greedy = analyze_draft(
            &ds,
            &HashMap::new(),
            &greedy_draft,
            RankTier::EmeraldPlus,
            SlotTarget { side: TeamSide::Blue, lane: Lane::Bottom, is_ban: false },
            &HashMap::new(),
            false,
            PoolBonusMode::Tiered,
            false,
            false,
        );
        let smolder = res_greedy.recommendations.iter().find(|r| r.cid == 901).expect("Smolder");
        assert!(smolder.reasons.iter().any(|r| r.code == "greedy_draft_risk"));
        let lee_stab = analyze_draft(
            &ds,
            &HashMap::new(),
            &greedy_draft,
            RankTier::EmeraldPlus,
            SlotTarget { side: TeamSide::Blue, lane: Lane::Jungle, is_ban: false },
            &HashMap::new(),
            false,
            PoolBonusMode::Tiered,
            false,
            false,
        );
        let lee = lee_stab.recommendations.iter().find(|r| r.cid == 64).expect("LeeSin");
        assert!(lee.reasons.iter().any(|r| r.code == "stabilizes_early"));

        let mut tank_draft = empty_draft();
        tank_draft.blue_picks[0].cid = Some(54);
        tank_draft.blue_picks[1].cid = Some(111);
        tank_draft.blue_picks[4].cid = Some(89);
        let res_tank = analyze_draft(
            &ds,
            &HashMap::new(),
            &tank_draft,
            RankTier::EmeraldPlus,
            SlotTarget { side: TeamSide::Blue, lane: Lane::Bottom, is_ban: false },
            &HashMap::new(),
            false,
            PoolBonusMode::Tiered,
            false,
            false,
        );
        let braum = res_tank.recommendations.iter().find(|r| r.cid == 201).expect("Braum");
        let mf = res_tank.recommendations.iter().find(|r| r.cid == 21).expect("MissFortune");
        assert!(braum.reasons.iter().any(|r| r.code == "oversaturated_low_dmg"));
        assert!(mf.reasons.iter().any(|r| r.code == "followup_engage"));
        assert!(mf.score > braum.score);

        let mut jg_draft = empty_draft();
        jg_draft.blue_picks[1].cid = Some(64);
        let res_jg = analyze_draft(
            &ds,
            &HashMap::new(),
            &jg_draft,
            RankTier::MasterPlus,
            SlotTarget { side: TeamSide::Blue, lane: Lane::Middle, is_ban: false },
            &HashMap::new(),
            false,
            PoolBonusMode::Tiered,
            false,
            false,
        );
        let ori = res_jg.recommendations.iter().find(|r| r.cid == 61).expect("Orianna");
        let kass = res_jg.recommendations.iter().find(|r| r.cid == 38).expect("Kassadin");
        assert!(ori.reasons.iter().any(|r| r.code == "jg_invade_prio"));
        assert!(kass.reasons.iter().any(|r| r.code == "jg_no_prio_mismatch"));
        assert!(ori.score > kass.score);

        let mut farm_draft = empty_draft();
        farm_draft.blue_picks[1].cid = Some(30);
        let res_farm = analyze_draft(
            &ds,
            &HashMap::new(),
            &farm_draft,
            RankTier::EmeraldPlus,
            SlotTarget { side: TeamSide::Blue, lane: Lane::Middle, is_ban: false },
            &HashMap::new(),
            false,
            PoolBonusMode::Tiered,
            false,
            false,
        );
        let ori_f = res_farm.recommendations.iter().find(|r| r.cid == 61).expect("Orianna");
        assert!(ori_f.reasons.iter().any(|r| r.code == "jg_farm_safe_lane"));

        let res_gold = analyze_draft(
            &ds,
            &HashMap::new(),
            &empty_draft(),
            RankTier::GoldPlus,
            SlotTarget { side: TeamSide::Blue, lane: Lane::Top, is_ban: false },
            &HashMap::new(),
            false,
            PoolBonusMode::Tiered,
            false,
            false,
        );
        let malph_g = res_gold.recommendations.iter().find(|r| r.cid == 54).expect("Malphite");
        let lee_g = res_gold.recommendations.iter().find(|r| r.cid == 64).expect("LeeSin");
        assert!(malph_g.score > lee_g.score);
    }

    #[test]
    fn test_resistance_scalers_and_objective_siege_scoring() {
        let mut ds = base_dataset();
        let extras = [
            make_champ(33, "Rammus", &["Tank", "Fighter"], 4, 5),
            make_champ(516, "Ornn", &["Tank", "Fighter"], 5, 3),
            make_champ(115, "Ziggs", &["Mage"], 2, 9),
            make_champ(63, "Brand", &["Mage"], 2, 9),
            make_champ(111, "Nautilus", &["Tank", "Support"], 4, 6),
            make_champ(89, "Leona", &["Tank", "Support"], 4, 6),
            make_champ(412, "Thresh", &["Support", "Fighter"], 5, 6),
        ];
        for c in extras {
            ds.champions.push(c);
        }
        for lane in Lane::ALL {
            let entries: Vec<TierEntry> = ds
                .champions
                .iter()
                .enumerate()
                .map(|(i, c)| TierEntry {
                    cid: c.cid,
                    lane,
                    rank: (i + 1) as u32,
                    tier: "A".to_string(),
                    wr: 51.0,
                    avg_wr_delta: 0.0,
                    pr: 5.0,
                    br: 4.0,
                    pbi: 10.0,
                    games: 10_000,
                    pct_lane: 80.0,
                })
                .collect();
            ds.tier_lanes.insert(
                (RankTier::EmeraldPlus, lane),
                TierLaneSnapshot {
                    patch: "16.23".to_string(),
                    tier: RankTier::EmeraldPlus,
                    lane,
                    avg_wr: 51.0,
                    analysed: 500_000,
                    fetched_at: 1000,
                    entries,
                },
            );
        }

        let mut draft_ad = empty_draft();
        draft_ad.red_picks[0].cid = Some(266);
        draft_ad.red_picks[2].cid = Some(157);
        draft_ad.red_picks[3].cid = Some(222);
        let res_ad = analyze_draft(
            &ds,
            &HashMap::new(),
            &draft_ad,
            RankTier::EmeraldPlus,
            SlotTarget { side: TeamSide::Blue, lane: Lane::Jungle, is_ban: false },
            &HashMap::new(),
            false,
            PoolBonusMode::Tiered,
            false,
            false,
        );
        let rammus = res_ad.recommendations.iter().find(|r| r.cid == 33).expect("Rammus");
        assert!(rammus.reasons.iter().any(|r| r.code == "armor_scaler_vs_ad"));

        let mut draft_ap = empty_draft();
        draft_ap.red_picks[0].cid = Some(54);
        draft_ap.red_picks[2].cid = Some(103);
        draft_ap.red_picks[3].cid = Some(115);
        draft_ap.red_picks[4].cid = Some(117);
        let res_ap = analyze_draft(
            &ds,
            &HashMap::new(),
            &draft_ap,
            RankTier::EmeraldPlus,
            SlotTarget { side: TeamSide::Blue, lane: Lane::Top, is_ban: false },
            &HashMap::new(),
            false,
            PoolBonusMode::Tiered,
            false,
            false,
        );
        let ornn = res_ap.recommendations.iter().find(|r| r.cid == 516).expect("Ornn");
        assert!(ornn.reasons.iter().any(|r| r.code == "mr_scaler_vs_ap"));

        let mut draft_obj = empty_draft();
        draft_obj.blue_picks[0].cid = Some(54);
        draft_obj.blue_picks[1].cid = Some(111);
        draft_obj.blue_picks[3].cid = Some(89);
        draft_obj.blue_picks[4].cid = Some(412);
        let res_obj = analyze_draft(
            &ds,
            &HashMap::new(),
            &draft_obj,
            RankTier::EmeraldPlus,
            SlotTarget { side: TeamSide::Blue, lane: Lane::Middle, is_ban: false },
            &HashMap::new(),
            false,
            PoolBonusMode::Tiered,
            false,
            false,
        );
        assert!(res_obj.blue_team.missing_needs.iter().any(|n| n == "need_objective_dps"));
        let brand = res_obj.recommendations.iter().find(|r| r.cid == 63).expect("Brand");
        assert!(brand.reasons.iter().any(|r| r.code == "adds_objective_dps"));
    }
}
