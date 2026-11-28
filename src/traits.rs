use crate::models::{DamageProfile, PhaseCurve, ReasonSentiment, ScoreReason};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChampionSubclass {
    Vanguard,
    Warden,
    Juggernaut,
    Diver,
    Skirmisher,
    Assassin,
    BurstMage,
    Battlemage,
    Artillery,
    Marksman,
    Enchanter,
    Catcher,
    Specialist,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JungleStyle {
    Neutral,
    Invader,
    Farmer,
}

#[derive(Debug, Clone, Copy)]
pub struct ChampionTraits {
    pub subclass: ChampionSubclass,
    pub jungle_style: JungleStyle,
    pub ad_pct: f64,
    pub ap_pct: f64,
    pub true_pct: f64,
    pub frontline: u8,
    pub hard_cc: u8,
    pub engage: u8,
    pub peel: u8,
    pub dps: u8,
    pub burst: u8,
    pub poke: u8,
    pub waveclear: u8,
    pub sustain: u8,
    pub combat_heal: u8,
    pub anti_heal: bool,
    pub splitpush: u8,
    pub difficulty: u8,
    pub mobility: u8,
    pub knockup: bool,
    pub pure_knockup: bool,
    pub suppression: bool,
    pub anti_dash: bool,
    pub heavy_slow: bool,
    pub heavy_shields: u8,
    pub magic_shield: bool,
    pub armor_scaler: u8,
    pub mr_scaler: u8,
    pub objective_shred: u8,
    pub siege: u8,
    pub anti_shield: bool,
    pub spell_shield: bool,
    pub anti_auto_attack: bool,
    pub auto_attacker: bool,
    pub projectile_block: bool,
    pub projectile_heavy: bool,
    pub hypercarry: bool,
    pub enchanter: bool,
    pub aoe_wombo: bool,
    pub dive_delivery: bool,
    pub tank_shred: bool,
    pub early: f64,
    pub mid: f64,
    pub late: f64,
}

impl ChampionTraits {
    pub fn damage_profile(self) -> DamageProfile {
        DamageProfile {
            physical: self.ad_pct,
            magic: self.ap_pct,
            true_dmg: self.true_pct,
        }
    }

    pub fn phase_curve(self) -> PhaseCurve {
        PhaseCurve {
            early: self.early,
            mid: self.mid,
            late: self.late,
        }
    }

    pub fn is_greedy_scaler(self) -> bool {
        self.early <= 48.6 && self.late >= 51.6
    }

    pub fn lane_prio_index(self) -> f64 {
        let mut s: f64 = 0.0;
        if self.waveclear >= 2 {
            s += 0.44;
        } else if self.waveclear == 1 {
            s += 0.18;
        }
        if self.early >= 51.0 {
            s += 0.36;
        } else if self.early >= 50.0 {
            s += 0.22;
        } else if self.early <= 48.2 {
            s -= 0.24;
        }
        if self.poke >= 2 || self.mobility >= 2 {
            s += 0.20;
        } else if self.poke == 1 {
            s += 0.10;
        }
        s.clamp(0.0, 1.0)
    }

    pub fn lane_safety_index(self) -> f64 {
        let mut s: f64 = 0.0;
        if self.mobility >= 2 {
            s += 0.30;
        } else if self.peel >= 2 || self.frontline >= 2 {
            s += 0.25;
        }
        if self.waveclear >= 2 {
            s += 0.30;
        } else if self.waveclear == 1 {
            s += 0.12;
        }
        if self.early >= 49.5 {
            s += 0.20;
        }
        if self.sustain >= 1 || self.heavy_shields >= 1 || self.spell_shield {
            s += 0.20;
        }
        s.clamp(0.0, 1.0)
    }
}

pub fn get_traits(champ_id: &str, tags: &[String], attack: u8, magic: u8) -> ChampionTraits {
    let has = |t: &str| tags.iter().any(|x| x.eq_ignore_ascii_case(t));
    let is_tank = has("Tank");
    let is_fighter = has("Fighter");
    let is_mage = has("Mage");
    let is_assassin = has("Assassin");
    let is_marksman = has("Marksman");
    let is_support = has("Support");

    let (mut ad, mut ap, mut tr) = if is_marksman {
        (84.0, 12.0, 4.0)
    } else if is_mage {
        (10.0, 86.0, 4.0)
    } else if is_assassin {
        if magic > attack {
            (14.0, 82.0, 4.0)
        } else {
            (88.0, 8.0, 4.0)
        }
    } else if is_tank {
        if magic >= attack {
            (32.0, 62.0, 6.0)
        } else {
            (65.0, 29.0, 6.0)
        }
    } else if is_support {
        (16.0, 78.0, 6.0)
    } else if is_fighter {
        if magic > attack + 1 {
            (25.0, 68.0, 7.0)
        } else {
            (80.0, 13.0, 7.0)
        }
    } else {
        (50.0, 45.0, 5.0)
    };

    let base_subclass = if is_marksman {
        ChampionSubclass::Marksman
    } else if is_assassin {
        ChampionSubclass::Assassin
    } else if is_support && !is_tank {
        ChampionSubclass::Enchanter
    } else if is_tank {
        ChampionSubclass::Vanguard
    } else if is_mage {
        ChampionSubclass::BurstMage
    } else if is_fighter {
        ChampionSubclass::Diver
    } else {
        ChampionSubclass::Specialist
    };

    let mut t = ChampionTraits {
        subclass: base_subclass,
        jungle_style: JungleStyle::Neutral,
        ad_pct: ad,
        ap_pct: ap,
        true_pct: tr,
        frontline: if is_tank { 2 } else if is_fighter { 1 } else { 0 },
        hard_cc: if is_tank || is_support { 2 } else if is_mage || is_fighter { 1 } else { 0 },
        engage: if is_tank { 2 } else if is_fighter { 1 } else { 0 },
        peel: if is_support { 2 } else if is_tank { 1 } else { 0 },
        dps: if is_marksman { 2 } else if is_fighter { 1 } else { 0 },
        burst: if is_assassin || is_mage { 2 } else { 0 },
        poke: if is_mage { 1 } else { 0 },
        waveclear: if is_mage { 2 } else if is_marksman || is_fighter { 1 } else { 0 },
        sustain: if is_support && !is_tank { 1 } else { 0 },
        combat_heal: 0,
        anti_heal: false,
        splitpush: if is_fighter { 1 } else { 0 },
        difficulty: if is_assassin { 2 } else if is_tank { 0 } else { 1 },
        mobility: if is_assassin { 2 } else if is_fighter { 1 } else { 0 },
        knockup: false,
        pure_knockup: false,
        suppression: false,
        anti_dash: false,
        heavy_slow: false,
        heavy_shields: 0,
        magic_shield: false,
        armor_scaler: 0,
        mr_scaler: 0,
        objective_shred: if is_marksman { 1 } else { 0 },
        siege: if is_marksman { 1 } else { 0 },
        anti_shield: false,
        spell_shield: false,
        anti_auto_attack: false,
        auto_attacker: is_marksman,
        projectile_block: false,
        projectile_heavy: is_marksman,
        hypercarry: false,
        enchanter: is_support && !is_tank && !is_assassin,
        aoe_wombo: false,
        dive_delivery: false,
        tank_shred: false,
        early: 50.0,
        mid: 50.0,
        late: 50.0,
    };

    match champ_id {
        "Malphite" => {
            ad = 14.0; ap = 84.0; tr = 2.0;
            t.frontline = 2; t.hard_cc = 2; t.engage = 2; t.knockup = true; t.aoe_wombo = true; t.dive_delivery = true;
            t.early = 49.0; t.mid = 51.5; t.late = 51.2;
        }
        "Ornn" => {
            ad = 38.0; ap = 58.0; tr = 4.0;
            t.frontline = 2; t.hard_cc = 2; t.engage = 2; t.knockup = true; t.aoe_wombo = true;
            t.early = 48.5; t.mid = 50.5; t.late = 53.0;
        }
        "Sion" | "Maokai" | "Zac" | "Sejuani" | "Amumu" | "Nautilus" | "Leona" | "Alistar" | "Rell" | "Rakan" => {
            t.frontline = 2; t.hard_cc = 2; t.engage = 2; t.aoe_wombo = true;
            t.knockup = matches!(champ_id, "Sion" | "Zac" | "Alistar" | "Rell" | "Rakan" | "Nautilus");
            t.dive_delivery = matches!(champ_id, "Zac" | "Amumu" | "Rakan" | "Alistar" | "Leona" | "Rell" | "Malphite");
            if matches!(champ_id, "Maokai" | "Zac" | "Amumu" | "Rakan" | "Nautilus" | "Leona" | "Rell" | "Alistar" | "Sejuani") {
                ad = 20.0; ap = 74.0; tr = 6.0;
            }
            t.early = 50.2; t.mid = 51.0; t.late = 50.3;
        }
        "Braum" | "TahmKench" | "Taric" | "Poppy" | "Shen" | "Galio" | "KSante" | "DrMundo" | "Chogath" | "Rammus" | "Skarner" => {
            t.frontline = 2; t.hard_cc = 2; t.peel = 2;
            t.engage = if matches!(champ_id, "Galio" | "Rammus" | "Skarner" | "Shen") { 2 } else { 1 };
            t.knockup = matches!(champ_id, "Braum" | "Poppy" | "Galio" | "Chogath" | "KSante");
            if matches!(champ_id, "Galio" | "Rammus" | "TahmKench" | "Chogath" | "Shen") {
                ad = 25.0; ap = 67.0; tr = 8.0;
            }
            if matches!(champ_id, "DrMundo" | "Chogath" | "Taric") {
                t.early = 48.2; t.mid = 50.5; t.late = 52.5;
            }
        }
        "Blitzcrank" | "Thresh" | "Pyke" => {
            t.frontline = if champ_id == "Pyke" { 0 } else { 1 };
            t.hard_cc = 2; t.engage = 2; t.peel = if champ_id == "Thresh" { 2 } else { 1 };
            t.knockup = matches!(champ_id, "Blitzcrank" | "Thresh");
            if champ_id == "Pyke" { ad = 76.0; ap = 2.0; tr = 22.0; t.burst = 2; t.early = 52.8; t.mid = 50.0; t.late = 47.0; }
        }

        "Lulu" | "Janna" | "Nami" | "Milio" | "Soraka" | "Sona" | "Yuumi" | "Renata" | "Karma" | "Seraphine" | "Ivern" => {
            ad = 10.0; ap = 84.0; tr = 6.0;
            t.frontline = 0; t.peel = 2; t.enchanter = true; t.engage = if matches!(champ_id, "Nami" | "Seraphine" | "Renata") { 1 } else { 0 };
            t.hard_cc = if matches!(champ_id, "Janna" | "Lulu" | "Nami" | "Seraphine" | "Renata") { 2 } else { 1 };
            t.knockup = matches!(champ_id, "Janna" | "Lulu" | "Nami" | "Ivern");
            t.poke = if matches!(champ_id, "Karma" | "Seraphine" | "Sona" | "Nami") { 2 } else { 1 };
            if matches!(champ_id, "Sona" | "Seraphine" | "Milio" | "Lulu" | "Yuumi") {
                t.early = 48.5; t.mid = 50.6; t.late = 52.6;
            }
        }

        "Gwen" | "Mordekaiser" | "Rumble" | "Singed" | "Sylas" | "Diana" | "Gragas" | "Lillia" | "Shyvana" | "Nidalee" | "Elise" | "Evelynn" | "Fiddlesticks" | "Karthus" | "Taliyah" | "Ekko" | "Katarina" | "Akali" | "Fizz" | "Kassadin" | "Vladimir" | "Swain" | "Kennen" | "Teemo" | "Aurora" | "Mel" => {
            ad = 12.0; ap = 80.0; tr = 8.0;
            if matches!(champ_id, "Gwen" | "Lillia") { tr = 20.0; ap = 70.0; ad = 10.0; t.tank_shred = true; }
            t.frontline = if matches!(champ_id, "Mordekaiser" | "Gragas" | "Swain" | "Singed" | "Sylas" | "Diana") { 1 } else { 0 };
            t.engage = if matches!(champ_id, "Diana" | "Gragas" | "Fiddlesticks" | "Kennen" | "Lillia") { 2 } else { 1 };
            t.aoe_wombo = matches!(champ_id, "Diana" | "Fiddlesticks" | "Kennen" | "Rumble" | "Gragas" | "Lillia" | "Karthus");
            t.knockup = matches!(champ_id, "Gragas" | "Diana" | "Taliyah");
            t.dive_delivery = matches!(champ_id, "Diana" | "Gragas" | "Sylas" | "Ekko");
            if matches!(champ_id, "Kassadin" | "Vladimir" | "Gwen" | "Karthus") {
                t.early = 47.2; t.mid = 50.4; t.late = 53.8; t.hypercarry = true;
            } else if matches!(champ_id, "Elise" | "Nidalee" | "Rumble") {
                t.early = 52.8; t.mid = 50.4; t.late = 47.8;
            }
        }

        "Kayle" | "Kaisa" | "KogMaw" | "Varus" | "Corki" | "Jax" | "Yone" | "Volibear" | "Warwick" | "Udyr" | "Akshan" | "Ezreal" | "Smolder" | "Zeri" => {
            match champ_id {
                "Kayle" => { ad = 34.0; ap = 62.0; tr = 4.0; t.hypercarry = true; t.dps = 2; t.peel = 1; t.early = 46.2; t.mid = 50.5; t.late = 54.5; }
                "Kaisa" => { ad = 54.0; ap = 42.0; tr = 4.0; t.dps = 2; t.burst = 2; t.tank_shred = true; t.early = 49.4; t.mid = 51.2; t.late = 51.8; }
                "KogMaw" => { ad = 42.0; ap = 54.0; tr = 4.0; t.dps = 2; t.hypercarry = true; t.tank_shred = true; t.early = 48.5; t.mid = 51.0; t.late = 53.2; }
                "Varus" => { ad = 62.0; ap = 34.0; tr = 4.0; t.dps = 2; t.poke = 2; t.hard_cc = 2; t.engage = 1; t.tank_shred = true; }
                "Corki" => { ad = 68.0; ap = 22.0; tr = 10.0; t.dps = 2; t.poke = 2; t.burst = 1; }
                "Jax" => { ad = 68.0; ap = 28.0; tr = 4.0; t.frontline = 1; t.hard_cc = 1; t.dps = 2; t.dive_delivery = true; t.early = 49.0; t.mid = 51.0; t.late = 52.6; }
                "Yone" => { ad = 72.0; ap = 22.0; tr = 6.0; t.dps = 2; t.engage = 2; t.knockup = true; t.aoe_wombo = true; t.early = 48.8; t.mid = 51.0; t.late = 52.4; }
                "Volibear" | "Warwick" | "Udyr" => { ad = 54.0; ap = 40.0; tr = 6.0; t.frontline = 2; t.hard_cc = 1; t.engage = 1; t.early = 51.8; t.mid = 50.4; t.late = 48.6; }
                "Smolder" => { ad = 62.0; ap = 24.0; tr = 14.0; t.dps = 2; t.hypercarry = true; t.poke = 2; t.early = 47.0; t.mid = 50.0; t.late = 54.2; }
                "Zeri" => { ad = 76.0; ap = 20.0; tr = 4.0; t.dps = 2; t.hypercarry = true; t.early = 48.5; t.mid = 50.8; t.late = 52.6; }
                "Ezreal" => { ad = 68.0; ap = 28.0; tr = 4.0; t.dps = 2; t.poke = 2; t.early = 50.2; t.mid = 51.6; t.late = 49.6; }
                _ => { ad = 78.0; ap = 18.0; tr = 4.0; }
            }
        }

        "Jinx" | "Vayne" | "Twitch" | "Aphelios" | "Sivir" | "Tristana" | "Xayah" => {
            ad = if champ_id == "Vayne" { 68.0 } else { 88.0 };
            ap = 6.0;
            tr = if champ_id == "Vayne" { 26.0 } else { 6.0 };
            t.dps = 2; t.hypercarry = matches!(champ_id, "Jinx" | "Vayne" | "Twitch" | "Aphelios" | "Sivir");
            t.tank_shred = matches!(champ_id, "Vayne" | "Jinx" | "Aphelios");
            t.peel = if champ_id == "Xayah" { 1 } else { 0 };
            t.early = 48.5; t.mid = 50.5; t.late = 53.0;
        }
        "Draven" | "Lucian" | "Caitlyn" | "Kalista" | "Samira" | "Nilah" | "MissFortune" | "Ashe" | "Jhin" | "Senna" | "Yunara" => {
            ad = 88.0; ap = 8.0; tr = 4.0;
            t.dps = 2;
            t.aoe_wombo = matches!(champ_id, "MissFortune" | "Samira" | "Nilah");
            t.hard_cc = if matches!(champ_id, "Ashe" | "Jhin" | "Senna") { 1 } else { 0 };
            t.engage = if champ_id == "Ashe" { 2 } else { 0 };
            t.poke = if matches!(champ_id, "Caitlyn" | "Jhin" | "Ashe" | "Senna") { 2 } else { 0 };
            if matches!(champ_id, "Draven" | "Kalista" | "Lucian") {
                t.early = 52.4; t.mid = 50.4; t.late = 48.0;
            }
        }

        "Yasuo" => {
            ad = 86.0; ap = 10.0; tr = 4.0;
            t.dps = 2; t.knockup = true; t.aoe_wombo = true;
            t.early = 49.8; t.mid = 51.0; t.late = 51.5;
        }
        "LeeSin" | "JarvanIV" | "Vi" | "Wukong" | "MonkeyKing" | "Hecarim" | "Nocturne" | "XinZhao" | "RekSai" | "Pantheon" | "Renekton" | "Aatrox" | "Riven" | "Camille" | "Ambessa" | "Briar" | "Viego" | "Olaf" | "Darius" | "Fiora" | "Irelia" | "Sett" | "Garen" | "Urgot" | "Nasus" | "Tryndamere" | "MasterYi" | "Belveth" | "Kindred" | "Graves" | "Kayn" | "Khazix" | "Rengar" | "Talon" | "Zed" | "Qiyana" | "Naafiri" | "Jayce" | "Gangplank" | "Gnar" | "Kled" | "Trundle" | "Yorick" | "Illaoi" => {
            ad = 86.0; ap = 6.0; tr = 8.0;
            if matches!(champ_id, "Fiora" | "Camille" | "Darius" | "Garen" | "Olaf" | "MasterYi" | "Vayne" | "Sett" | "Belveth") {
                ad = 74.0; ap = 4.0; tr = 22.0; t.tank_shred = true;
            }
            t.frontline = if matches!(champ_id, "Aatrox" | "Renekton" | "Darius" | "Sett" | "Garen" | "Urgot" | "Nasus" | "JarvanIV" | "Vi" | "XinZhao" | "Hecarim" | "Wukong" | "MonkeyKing" | "Gnar" | "Kled" | "Olaf" | "Illaoi" | "Yorick") { 1 } else { 0 };
            t.knockup = matches!(champ_id, "LeeSin" | "JarvanIV" | "Vi" | "Wukong" | "MonkeyKing" | "XinZhao" | "RekSai" | "Aatrox" | "Riven" | "Yasuo" | "Gnar" | "Kayn");
            t.dive_delivery = matches!(champ_id, "JarvanIV" | "Vi" | "Wukong" | "MonkeyKing" | "Hecarim" | "Nocturne" | "Camille" | "LeeSin" | "XinZhao" | "Ambessa" | "Kled");
            t.engage = if t.dive_delivery || matches!(champ_id, "Gnar" | "Sett" | "Qiyana") { 2 } else { 1 };
            t.aoe_wombo = matches!(champ_id, "Wukong" | "MonkeyKing" | "JarvanIV" | "Gnar" | "Qiyana" | "Hecarim");
            t.poke = if matches!(champ_id, "Jayce" | "Gangplank") { 2 } else { 0 };
            if matches!(champ_id, "LeeSin" | "Pantheon" | "Renekton" | "XinZhao" | "RekSai" | "Darius" | "Olaf" | "Jayce") {
                t.early = 52.5; t.mid = 50.5; t.late = 47.8;
            } else if matches!(champ_id, "MasterYi" | "Nasus" | "Fiora" | "Camille" | "Gangplank" | "Belveth" | "Kindred") {
                t.early = 48.2; t.mid = 50.8; t.late = 52.8;
            }
        }

        "Orianna" | "Azir" | "Viktor" | "Syndra" | "Ahri" | "Hwei" | "Lux" | "Xerath" | "Velkoz" | "Ziggs" | "Brand" | "Zyra" | "Veigar" | "AurelionSol" | "Anivia" | "Cassiopeia" | "Ryze" | "Malzahar" | "Lissandra" | "Vex" | "TwistedFate" | "Neeko" | "Annie" | "Zoe" | "Leblanc" | "Morgana" => {
            ad = 8.0; ap = 88.0; tr = 4.0;
            if matches!(champ_id, "Velkoz" | "Ahri") { tr = 18.0; ap = 76.0; ad = 6.0; }
            t.frontline = 0;
            t.hard_cc = if matches!(champ_id, "Lissandra" | "Neeko" | "Annie" | "Malzahar" | "Morgana" | "Anivia" | "TwistedFate" | "Vex" | "Syndra" | "Ahri" | "Lux") { 2 } else { 1 };
            t.aoe_wombo = matches!(champ_id, "Orianna" | "Neeko" | "Annie" | "Brand" | "Zyra" | "Hwei" | "Azir" | "Viktor" | "AurelionSol" | "Lissandra");
            t.poke = if matches!(champ_id, "Xerath" | "Velkoz" | "Ziggs" | "Lux" | "Hwei" | "Zoe" | "Azir" | "Viktor") { 2 } else { 1 };
            t.dps = if matches!(champ_id, "Azir" | "Cassiopeia" | "Ryze" | "AurelionSol" | "Brand") { 2 } else { 0 };
            t.tank_shred = matches!(champ_id, "Brand" | "Cassiopeia" | "AurelionSol" | "Velkoz" | "Azir");
            t.knockup = matches!(champ_id, "Orianna" | "Azir" | "Zyra" | "Velkoz");
            if matches!(champ_id, "AurelionSol" | "Veigar" | "Azir" | "Viktor" | "Cassiopeia" | "Anivia" | "Ryze") {
                t.early = 47.8; t.mid = 50.6; t.late = 53.5;
            }
        }
        _ => {}
    }

    if matches!(
        champ_id,
        "Sivir" | "Anivia" | "Viktor" | "Hwei" | "Ziggs" | "Xerath" | "Lux" | "Orianna"
            | "Azir" | "Ryze" | "Taliyah" | "Velkoz" | "Brand" | "Seraphine" | "AurelionSol"
            | "Jinx" | "Caitlyn" | "Malzahar" | "Syndra" | "Ahri" | "Gragas" | "Sion" | "Rumble"
            | "Gangplank" | "Smolder" | "Xayah" | "Zeri" | "Corki"
    ) {
        t.waveclear = 2;
    } else if matches!(
        champ_id,
        "Shen" | "Pyke" | "Blitzcrank" | "Leona" | "Braum" | "Alistar" | "Thresh" | "Nautilus"
            | "Vayne" | "Ezreal" | "Yuumi" | "Soraka" | "Lulu" | "Milio" | "Janna" | "Taric"
            | "Kassadin" | "Kayle" | "Nasus" | "Katarina" | "Fizz" | "Akali" | "Evelynn"
    ) {
        t.waveclear = 0;
    }

    if matches!(
        champ_id,
        "Soraka" | "Yuumi" | "Sona" | "Nami" | "Milio" | "Seraphine" | "Taric" | "Senna"
            | "Aatrox" | "DrMundo" | "Vladimir" | "Swain" | "Briar" | "Warwick" | "Zac"
            | "Sylas" | "Kayn" | "Fiddlesticks" | "Nunu" | "Nilah" | "Fiora" | "Olaf"
            | "Illaoi" | "Maokai" | "Trundle" | "Volibear" | "Darius" | "Renekton"
            | "Nasus" | "Gwen" | "Hecarim"
    ) {
        t.sustain = 2;
        t.combat_heal = 2;
    } else if matches!(
        champ_id,
        "Irelia" | "Yone" | "Yasuo" | "Samira" | "Viego" | "Belveth" | "MasterYi" | "XinZhao"
            | "Gragas" | "Udyr" | "TahmKench" | "Mordekaiser" | "Ambessa" | "Aphelios"
            | "Rakan" | "Alistar" | "Kindred" | "Bard" | "Kayle" | "Nidalee" | "Lillia"
            | "Yorick" | "Ekko" | "Rengar" | "Naafiri" | "Tryndamere"
            | "LeeSin" | "Morgana" | "Cassiopeia" | "Draven" | "Kalista"
    ) {
        t.sustain = 1;
        t.combat_heal = 1;
    } else if matches!(champ_id, "Garen" | "Sett" | "Chogath" | "RekSai") {
        t.sustain = 1;
    }

    if matches!(champ_id, "Kled" | "Katarina" | "Varus" | "Singed") {
        t.anti_heal = true;
    }

    if matches!(
        champ_id,
        "LeeSin" | "Nidalee" | "Graves" | "Kindred" | "Elise" | "RekSai" | "XinZhao"
            | "JarvanIV" | "Belveth" | "Talon" | "Khazix" | "Rengar" | "Shaco"
            | "Pantheon" | "Warwick" | "Volibear" | "Vi" | "Wukong" | "MonkeyKing"
            | "Briar" | "Viego" | "Trundle" | "Nunu"
    ) {
        t.jungle_style = JungleStyle::Invader;
    } else if matches!(
        champ_id,
        "Karthus" | "Evelynn" | "Shyvana" | "Lillia" | "Fiddlesticks" | "Brand" | "Zyra"
            | "Diana" | "MasterYi" | "Kayn" | "Gwen" | "Hecarim" | "Nocturne"
            | "Amumu" | "Zac" | "Udyr" | "Ivern" | "Skarner"
    ) {
        t.jungle_style = JungleStyle::Farmer;
    }

    t.subclass = match champ_id {
        "Malphite" | "Ornn" | "Leona" | "Nautilus" | "Rell" | "Amumu" | "Sejuani" | "Zac"
            | "Maokai" | "Sion" | "Alistar" | "Rammus" | "Skarner" | "Nunu" | "Gragas" => {
            ChampionSubclass::Vanguard
        }
        "Braum" | "Poppy" | "TahmKench" | "Taric" | "Shen" | "Galio" | "KSante" => {
            ChampionSubclass::Warden
        }
        "Darius" | "Garen" | "Mordekaiser" | "Illaoi" | "Sett" | "Nasus" | "DrMundo"
            | "Volibear" | "Trundle" | "Yorick" | "Urgot" | "Udyr" | "Aatrox" | "Shyvana"
            | "Chogath" | "Olaf" => ChampionSubclass::Juggernaut,
        "JarvanIV" | "Vi" | "Camille" | "LeeSin" | "Wukong" | "MonkeyKing" | "Hecarim"
            | "Nocturne" | "XinZhao" | "RekSai" | "Pantheon" | "Renekton" | "Irelia" | "Briar"
            | "Diana" | "Kled" | "Ambessa" | "Warwick" | "Elise" => ChampionSubclass::Diver,
        "Fiora" | "Jax" | "Gwen" | "Yasuo" | "Yone" | "MasterYi" | "Tryndamere" | "Riven"
            | "Viego" | "Belveth" | "Sylas" | "Lillia" | "Nilah" | "Kayn" => {
            ChampionSubclass::Skirmisher
        }
        "Zed" | "Talon" | "Qiyana" | "Khazix" | "Rengar" | "Akali" | "Katarina" | "Fizz"
            | "Ekko" | "Evelynn" | "Kassadin" | "Shaco" | "Naafiri" | "Leblanc" => {
            ChampionSubclass::Assassin
        }
        "Xerath" | "Velkoz" | "Ziggs" | "Lux" | "Hwei" | "Jayce" | "Zoe" => {
            ChampionSubclass::Artillery
        }
        "Cassiopeia" | "Ryze" | "Vladimir" | "Swain" | "Anivia" | "Viktor" | "AurelionSol"
            | "Rumble" | "Karthus" | "Malzahar" | "Taliyah" | "Aurora" | "Brand" => {
            ChampionSubclass::Battlemage
        }
        "Syndra" | "Orianna" | "Ahri" | "Annie" | "Veigar" | "Lissandra" | "Vex" | "Neeko"
            | "Mel" | "TwistedFate" => ChampionSubclass::BurstMage,
        "Lulu" | "Janna" | "Soraka" | "Sona" | "Nami" | "Milio" | "Yuumi" | "Karma"
            | "Seraphine" | "Renata" | "Ivern" => ChampionSubclass::Enchanter,
        "Blitzcrank" | "Thresh" | "Morgana" | "Zyra" | "Pyke" | "Bard" | "Rakan" => {
            ChampionSubclass::Catcher
        }
        "Jinx" | "Vayne" | "Twitch" | "Aphelios" | "Sivir" | "Tristana" | "Xayah" | "Draven"
            | "Lucian" | "Caitlyn" | "Kalista" | "Samira" | "MissFortune" | "Ashe" | "Jhin"
            | "Senna" | "Yunara" | "Kaisa" | "KogMaw" | "Varus" | "Corki" | "Ezreal"
            | "Smolder" | "Zeri" | "Akshan" | "Kindred" | "Graves" | "Quinn" => {
            ChampionSubclass::Marksman
        }
        "Azir" | "Gangplank" | "Gnar" | "Kayle" | "Kennen" | "Nidalee" | "Singed" | "Teemo"
            | "Heimerdinger" | "Fiddlesticks" => ChampionSubclass::Specialist,
        _ => t.subclass,
    };

    if matches!(
        champ_id,
        "Azir" | "Nidalee" | "LeeSin" | "Kalista" | "Aphelios" | "Yasuo" | "Riven" | "Qiyana"
            | "Kindred" | "Gangplank" | "Jayce" | "Katarina" | "Irelia" | "Draven" | "Zeri"
            | "Hwei" | "Ezreal" | "Elise" | "Bard" | "Thresh" | "Akali" | "Zed" | "Leblanc"
            | "Zoe" | "KSante" | "Viego" | "Fiora" | "Camille" | "Cassiopeia"
    ) {
        t.difficulty = 2;
    } else if matches!(
        champ_id,
        "Malphite" | "Amumu" | "Annie" | "Garen" | "Leona" | "Nautilus" | "Maokai" | "Sona"
            | "Jinx" | "MissFortune" | "Lux" | "Lissandra" | "Vi" | "Wukong" | "MonkeyKing"
            | "JarvanIV" | "Lulu" | "Milio" | "Janna" | "Soraka" | "Braum" | "Ornn" | "Sion"
            | "Sejuani" | "Rammus" | "Ashe" | "Seraphine" | "DrMundo" | "Mordekaiser" | "Sett"
    ) {
        t.difficulty = 0;
    }

    if matches!(
        champ_id,
        "Hecarim" | "Kled" | "Darius" | "Mordekaiser" | "Sett" | "Urgot" | "Singed" | "Maokai"
            | "Milio" | "Swain" | "Pyke" | "Ambessa" | "Syndra" | "AurelionSol" | "Kalista"
            | "Sejuani" | "Nunu" | "Rammus" | "Tristana" | "Vayne" | "Draven" | "Quinn"
    ) {
        t.knockup = true;
    }

    if matches!(
        champ_id,
        "Malphite" | "Yasuo" | "Blitzcrank" | "Zac" | "Gragas" | "Orianna"
            | "LeeSin" | "Janna" | "Alistar" | "RekSai" | "KSante" | "Kalista"
            | "Singed" | "Urgot" | "Mordekaiser" | "Darius"
    ) {
        t.pure_knockup = true;
    }

    if matches!(champ_id, "Malzahar" | "Warwick" | "Skarner") {
        t.suppression = true;
    }

    if matches!(champ_id, "Cassiopeia" | "Singed" | "Poppy" | "Taliyah" | "Vex") {
        t.anti_dash = true;
    }

    if matches!(
        champ_id,
        "Ashe" | "Nasus" | "Zilean" | "Anivia" | "Karthus" | "Singed" | "Trundle"
            | "Rumble" | "Viktor" | "Cassiopeia" | "Kayle" | "Nunu" | "Braum"
            | "Gangplank" | "MissFortune" | "Sejuani" | "Olaf" | "DrMundo" | "Tryndamere"
    ) {
        t.heavy_slow = true;
    }

    if matches!(
        champ_id,
        "Ezreal" | "Leblanc" | "Fizz" | "Zed" | "Ahri" | "Camille" | "Kassadin" | "Tristana"
            | "Zeri" | "Ekko" | "Akali" | "Irelia" | "Riven" | "Yasuo" | "Yone" | "Katarina"
            | "LeeSin" | "Lucian" | "Ambessa" | "Kalista" | "Gwen" | "Sylas" | "Talon"
            | "Qiyana" | "Kaisa" | "Pyke" | "Rakan" | "Vayne" | "Tryndamere" | "Vladimir"
            | "Lissandra" | "Aurora" | "Smolder" | "Corki" | "Kindred" | "Graves" | "Kayn"
            | "Viego" | "Shaco" | "Khazix" | "Nidalee" | "Belveth" | "Naafiri"
    ) {
        t.mobility = 2;
    } else if matches!(
        champ_id,
        "Jinx" | "KogMaw" | "Ashe" | "Varus" | "Aphelios" | "MissFortune" | "Jhin" | "Senna"
            | "Orianna" | "Syndra" | "Viktor" | "Lux" | "Xerath" | "Velkoz" | "Hwei" | "Veigar"
            | "Anivia" | "Malzahar" | "Brand" | "Zyra" | "Swain" | "Cassiopeia" | "Karthus"
            | "Darius" | "Mordekaiser" | "Illaoi" | "Yorick" | "Nasus" | "DrMundo" | "Sion"
            | "Chogath" | "Sett" | "Garen" | "Kayle" | "Urgot" | "Soraka" | "Sona" | "Nami"
            | "Lulu" | "Milio" | "Seraphine" | "Morgana" | "Taric" | "Braum" | "Annie"
            | "AurelionSol" | "Mel"
    ) {
        t.mobility = 0;
    }

    if matches!(
        champ_id,
        "Fiora" | "Jax" | "Camille" | "Tryndamere" | "Yorick" | "Trundle" | "Gwen"
            | "Nasus" | "Illaoi" | "Sion" | "MasterYi" | "Belveth"
    ) {
        t.splitpush = 3;
    } else if matches!(
        champ_id,
        "Garen" | "Riven" | "Irelia" | "Yasuo" | "Yone" | "Kayle" | "Vayne" | "Mordekaiser"
            | "Darius" | "Olaf" | "Urgot" | "Sett" | "Volibear" | "Aatrox" | "Renekton"
            | "Kled" | "Gnar" | "Jayce" | "KSante" | "Ambessa" | "Shen" | "TwistedFate"
            | "Ryze" | "Kassadin" | "Ekko" | "Diana" | "Akali" | "Zed" | "Sylas"
            | "Udyr" | "Shyvana" | "Warwick" | "Briar" | "Quinn" | "DrMundo" | "Singed"
            | "Tristana"
    ) {
        t.splitpush = 2;
    } else if matches!(
        champ_id,
        "Kennen" | "Rumble" | "Gangplank" | "Vladimir" | "Viktor" | "Azir" | "Cassiopeia"
            | "Leblanc" | "Fizz" | "Talon" | "Naafiri" | "Viego" | "Graves" | "Nocturne"
            | "Pantheon" | "Wukong" | "MonkeyKing" | "Malzahar" | "Heimerdinger"
            | "Teemo" | "Gragas" | "Chogath" | "TahmKench" | "Aurora"
    ) {
        t.splitpush = 1;
    }

    if matches!(
        champ_id,
        "Lulu" | "Janna" | "Karma" | "Ivern" | "Seraphine" | "Milio" | "Lux" | "Orianna"
            | "Shen" | "TahmKench" | "Mordekaiser" | "Sett" | "Sion" | "Skarner" | "Riven"
    ) {
        t.heavy_shields = 2;
    } else if matches!(
        champ_id,
        "Nautilus" | "Rumble" | "Udyr" | "Ambessa" | "Yone" | "Yasuo" | "Viktor" | "Camille"
            | "LeeSin" | "Vi" | "JarvanIV" | "Diana" | "Ekko" | "Urgot" | "Volibear"
            | "Kled" | "Kaisa" | "Annie" | "Taric" | "Sona" | "Morgana" | "Thresh" | "Rakan"
            | "Malphite" | "Vex" | "Garen" | "KSante" | "Galio" | "Kassadin"
    ) {
        t.heavy_shields = 1;
    }

    if matches!(champ_id, "Galio" | "Kassadin" | "Morgana") {
        t.magic_shield = true;
    }

    if matches!(champ_id, "Malphite" | "Rammus" | "KSante" | "Ornn" | "Taric") {
        t.armor_scaler = 2;
    } else if matches!(
        champ_id,
        "Poppy" | "Leona" | "Braum" | "Sejuani" | "Rell" | "Amumu" | "Thresh"
            | "Graves" | "Wukong" | "MonkeyKing"
    ) {
        t.armor_scaler = 1;
    }

    if matches!(champ_id, "Galio" | "KSante" | "Ornn" | "Rammus" | "Kassadin") {
        t.mr_scaler = 2;
    } else if matches!(champ_id, "Poppy" | "Leona" | "Braum" | "Sejuani" | "Rell" | "Amumu") {
        t.mr_scaler = 1;
    }

    if matches!(
        champ_id,
        "Brand" | "Lillia" | "Zyra" | "Karthus" | "MasterYi" | "Viego" | "Belveth"
            | "Kindred" | "Nunu" | "Shyvana" | "Udyr" | "Gwen" | "Diana" | "Nocturne"
            | "Vi" | "Fiddlesticks" | "Amumu" | "Trundle" | "Olaf" | "Graves" | "Morgana"
            | "Mordekaiser" | "Rumble" | "Chogath" | "Vayne" | "KogMaw" | "Kaisa" | "Jinx"
            | "Aphelios" | "Xayah" | "Sivir" | "Twitch" | "Tristana" | "Ashe" | "Varus"
            | "Zeri" | "Yunara" | "Cassiopeia" | "Azir" | "Ryze" | "AurelionSol"
            | "Malzahar" | "Heimerdinger" | "Kalista" | "Jax" | "Fiora" | "Yasuo" | "Yone"
            | "Tryndamere" | "Nilah" | "Kayle" | "Nasus"
    ) {
        t.objective_shred = 2;
    } else if matches!(
        champ_id,
        "Viktor" | "Anivia" | "Velkoz" | "Swain" | "Taliyah" | "Sylas" | "Gnar" | "Irelia"
            | "Riven" | "Aatrox" | "Camille" | "Darius" | "Volibear" | "Warwick" | "XinZhao"
            | "Hecarim" | "Kayn" | "Wukong" | "MonkeyKing" | "JarvanIV" | "Briar" | "RekSai"
            | "LeeSin" | "Khazix" | "Ekko" | "Urgot" | "Yorick"
    ) {
        t.objective_shred = 1;
    }

    if matches!(
        champ_id,
        "Caitlyn" | "Jinx" | "Tristana" | "Ziggs" | "Heimerdinger" | "Azir" | "Corki"
            | "Senna" | "Sivir" | "Aphelios" | "Xerath" | "Velkoz" | "Lux" | "Jayce"
            | "Hwei" | "Ezreal" | "Varus" | "Zoe" | "Yorick" | "Trundle" | "Fiora" | "Jax"
            | "Camille" | "Tryndamere" | "Nasus" | "Sion" | "Gwen" | "Diana" | "Ekko"
            | "TwistedFate" | "Belveth" | "Garen"
    ) {
        t.siege = 2;
    } else if matches!(
        champ_id,
        "Rengar" | "Wukong" | "MonkeyKing" | "Volibear" | "Illaoi" | "Gnar" | "Kayle"
            | "Viktor" | "Orianna" | "Syndra" | "Ryze" | "Malzahar" | "Anivia"
            | "Seraphine" | "Karma" | "Brand" | "Zyra" | "MasterYi" | "Yasuo" | "Yone"
            | "Riven" | "Irelia" | "Darius" | "Sett" | "Urgot" | "Mordekaiser" | "Shyvana"
    ) {
        t.siege = 1;
    }

    if matches!(champ_id, "Rell" | "Renekton" | "Blitzcrank") {
        t.anti_shield = true;
    }

    if matches!(champ_id, "Sivir" | "Nocturne" | "Malzahar" | "Morgana") {
        t.spell_shield = true;
    }

    if matches!(champ_id, "Jax" | "Shen" | "Nilah" | "Teemo" | "Rammus" | "Malphite") {
        t.anti_auto_attack = true;
    }

    if matches!(
        champ_id,
        "MasterYi" | "Tryndamere" | "Yasuo" | "Yone" | "Belveth" | "Jax" | "Irelia" | "Kayle"
            | "Nocturne" | "Warwick" | "Trundle" | "Olaf" | "XinZhao" | "Briar" | "Vi"
            | "Udyr" | "Viego" | "Gnar" | "Kindred" | "Graves" | "Shyvana" | "Nilah"
            | "Gwen" | "Fiora" | "Sett" | "Volibear" | "Quinn" | "Akshan"
    ) {
        t.auto_attacker = true;
    } else if matches!(champ_id, "Ezreal" | "Smolder" | "Corki" | "Jhin") {
        t.auto_attacker = false;
    }

    if matches!(champ_id, "Yasuo" | "Braum" | "Samira" | "Mel") {
        t.projectile_block = true;
    }

    if matches!(
        champ_id,
        "Ezreal" | "Caitlyn" | "Jinx" | "Ashe" | "Varus" | "MissFortune" | "Jhin" | "Aphelios"
            | "Draven" | "Kaisa" | "Lucian" | "Sivir" | "Xayah" | "Smolder" | "Zeri"
            | "KogMaw" | "Tristana" | "Twitch" | "Corki" | "Lux" | "Xerath" | "Ahri" | "Karma"
            | "Syndra" | "Morgana" | "Nami" | "Seraphine" | "Hwei" | "Zoe" | "Nidalee"
            | "Jayce" | "Ornn" | "Sejuani" | "Renata" | "Braum" | "Blitzcrank" | "Thresh"
            | "Nautilus" | "Pyke" | "Brand" | "TwistedFate" | "Anivia" | "Taliyah"
            | "Veigar" | "Elise" | "Graves" | "Kindred" | "Mel" | "Aurora" | "Leblanc"
    ) {
        t.projectile_heavy = true;
    } else if matches!(champ_id, "Senna" | "Nilah") {
        t.projectile_heavy = false;
    }

    t.ad_pct = ad;
    t.ap_pct = ap;
    t.true_pct = tr;
    t
}

pub fn iconic_duo_weight(a_id: &str, b_id: &str) -> Option<f64> {
    const ICONIC_PAIRS: &[(&str, &str, f64)] = &[
        ("Xayah", "Rakan", 1.25),
        ("KogMaw", "Lulu", 1.25),
        ("KogMaw", "Milio", 1.05),
        ("KogMaw", "Braum", 0.85),
        ("Lucian", "Nami", 1.15),
        ("Lucian", "Milio", 1.05),
        ("Lucian", "Braum", 0.90),
        ("Lucian", "Sona", 0.78),
        ("Twitch", "Lulu", 1.12),
        ("Twitch", "Yuumi", 0.95),
        ("Twitch", "Milio", 0.92),
        ("Twitch", "Rakan", 0.82),
        ("Jinx", "Lulu", 1.00),
        ("Jinx", "Milio", 1.00),
        ("Jinx", "Thresh", 0.88),
        ("Jinx", "Braum", 0.82),
        ("Zeri", "Yuumi", 1.05),
        ("Zeri", "Lulu", 0.92),
        ("Zeri", "Milio", 0.88),
        ("Zeri", "Rakan", 0.82),
        ("Samira", "Nautilus", 1.15),
        ("Samira", "Rell", 1.15),
        ("Samira", "Alistar", 1.00),
        ("Samira", "Leona", 0.98),
        ("Samira", "Thresh", 0.88),
        ("Samira", "Pyke", 0.82),
        ("Nilah", "Taric", 1.25),
        ("Nilah", "Sona", 0.98),
        ("Nilah", "Soraka", 0.95),
        ("Nilah", "Rakan", 0.88),
        ("Nilah", "Yuumi", 0.85),
        ("Kalista", "Thresh", 1.02),
        ("Kalista", "Renata", 1.05),
        ("Kalista", "Rell", 0.95),
        ("Kalista", "Alistar", 0.92),
        ("Kalista", "Nautilus", 0.90),
        ("Kalista", "Amumu", 0.88),
        ("Kaisa", "Nautilus", 1.05),
        ("Kaisa", "Leona", 0.98),
        ("Kaisa", "Rell", 0.95),
        ("Kaisa", "Alistar", 0.92),
        ("Kaisa", "Pyke", 0.85),
        ("Kaisa", "Thresh", 0.85),
        ("Kaisa", "Blitzcrank", 0.82),
        ("Caitlyn", "Lux", 1.05),
        ("Caitlyn", "Morgana", 0.92),
        ("Caitlyn", "Karma", 0.88),
        ("Caitlyn", "Zyra", 0.85),
        ("Caitlyn", "Milio", 0.82),
        ("Jhin", "Xerath", 0.95),
        ("Jhin", "Lux", 0.92),
        ("Jhin", "Karma", 0.88),
        ("Jhin", "Morgana", 0.88),
        ("Jhin", "Zyra", 0.88),
        ("Jhin", "Swain", 0.85),
        ("Jhin", "Nautilus", 0.85),
        ("Jhin", "Velkoz", 0.82),
        ("Draven", "Nautilus", 0.98),
        ("Draven", "Thresh", 0.92),
        ("Draven", "Leona", 0.90),
        ("Draven", "Pyke", 0.88),
        ("Draven", "Janna", 0.88),
        ("Draven", "Blitzcrank", 0.85),
        ("Ashe", "Braum", 0.92),
        ("Ashe", "Milio", 0.88),
        ("Ashe", "Seraphine", 0.85),
        ("Ashe", "Lulu", 0.82),
        ("Ezreal", "Karma", 0.92),
        ("Ezreal", "Lux", 0.85),
        ("Ezreal", "Nami", 0.82),
        ("Ezreal", "Braum", 0.80),
        ("Ezreal", "Yuumi", 0.80),
        ("Varus", "Karma", 0.92),
        ("Varus", "Renata", 0.88),
        ("Varus", "Nautilus", 0.85),
        ("Varus", "Thresh", 0.82),
        ("Aphelios", "Thresh", 1.00),
        ("Aphelios", "Lulu", 0.95),
        ("Aphelios", "Milio", 0.92),
        ("Aphelios", "Braum", 0.85),
        ("Vayne", "Lulu", 1.02),
        ("Vayne", "Milio", 0.95),
        ("Vayne", "Braum", 0.85),
        ("Vayne", "Taric", 0.85),
        ("Sivir", "Yuumi", 0.92),
        ("Sivir", "Karma", 0.88),
        ("Sivir", "Milio", 0.88),
        ("Smolder", "Milio", 0.95),
        ("Smolder", "Lulu", 0.85),
        ("Smolder", "Braum", 0.82),
        ("Tristana", "Rell", 0.92),
        ("Tristana", "Leona", 0.90),
        ("Tristana", "Alistar", 0.88),
        ("Tristana", "Nautilus", 0.88),
        ("MissFortune", "Amumu", 1.08),
        ("MissFortune", "Rell", 1.02),
        ("MissFortune", "Leona", 0.95),
        ("MissFortune", "Nautilus", 0.90),
        ("MissFortune", "JarvanIV", 0.92),
        ("MissFortune", "Seraphine", 0.92),
        ("MissFortune", "Neeko", 0.88),
        ("Yunara", "Lulu", 0.92),
        ("Yunara", "Milio", 0.90),
        ("Yunara", "Thresh", 0.85),
        ("Yasuo", "Malphite", 1.25),
        ("Yasuo", "Diana", 1.18),
        ("Yasuo", "Gragas", 1.02),
        ("Yasuo", "Zac", 1.02),
        ("Yasuo", "Alistar", 0.96),
        ("Yasuo", "Rakan", 0.96),
        ("Yasuo", "Yone", 0.88),
        ("Yasuo", "Wukong", 0.92),
        ("Yasuo", "MonkeyKing", 0.92),
        ("Orianna", "JarvanIV", 1.08),
        ("Orianna", "Malphite", 1.08),
        ("Orianna", "Nocturne", 0.98),
        ("Orianna", "Diana", 0.98),
        ("Orianna", "Wukong", 0.94),
        ("Orianna", "MonkeyKing", 0.94),
        ("Orianna", "Vi", 0.90),
        ("Orianna", "Zac", 0.90),
        ("Galio", "Camille", 1.02),
        ("Galio", "JarvanIV", 0.98),
        ("Galio", "Nocturne", 0.98),
        ("Galio", "Vi", 0.92),
        ("Galio", "Wukong", 0.92),
        ("Galio", "MonkeyKing", 0.92),
        ("Shen", "Nocturne", 0.95),
        ("Shen", "Rengar", 0.92),
        ("Shen", "Camille", 0.90),
        ("MasterYi", "Taric", 1.12),
        ("MasterYi", "Lulu", 0.90),
        ("Rengar", "Ivern", 1.15),
        ("Kindred", "Taric", 0.95),
        ("Kindred", "Galio", 0.88),
        ("JarvanIV", "Rumble", 0.98),
        ("JarvanIV", "Kennen", 0.92),
        ("Amumu", "Kennen", 0.95),
        ("Amumu", "Brand", 0.90),
        ("Seraphine", "Sona", 0.95),
        ("Senna", "TahmKench", 1.12),
        ("Senna", "Chogath", 0.92),
        ("Senna", "Seraphine", 0.90),
    ];

    for &(a, b, val) in ICONIC_PAIRS {
        if (a_id == a && b_id == b) || (a_id == b && b_id == a) {
            return Some(val);
        }
    }
    None
}

fn is_allin_adc(id: &str) -> bool {
    matches!(id, "Samira" | "Nilah" | "Kaisa" | "Draven" | "Tristana" | "Kalista" | "Lucian")
}

fn is_poke_adc(id: &str) -> bool {
    matches!(id, "Caitlyn" | "Ezreal" | "Varus" | "Jhin" | "Ashe" | "Senna")
}

pub fn combo_synergy_bonus(
    cand_id: &str,
    cand_lane: crate::models::Lane,
    cand_traits: ChampionTraits,
    allies: &[(u32, crate::models::Lane, &str, ChampionTraits)],
) -> (f64, Vec<ScoreReason>) {
    use crate::models::Lane;
    let mut bonus = 0.0;
    let mut reasons = Vec::new();

    if allies.is_empty() {
        return (0.0, reasons);
    }

    let ally_has_id = |target: &str| allies.iter().any(|(_, _, id, _)| *id == target);
    let ally_cid_of = |target: &str| {
        allies
            .iter()
            .find(|(_, _, id, _)| *id == target)
            .map(|(cid, _, _, _)| *cid)
    };

    let mut iconic_hits = 0usize;
    let mut matched_bot_partner = false;
    for &(a_cid, a_lane, a_id, _) in allies {
        if let Some(val) = iconic_duo_weight(cand_id, a_id) {
            let is_bot_pair = matches!(
                (cand_lane, a_lane),
                (Lane::Bottom, Lane::Support) | (Lane::Support, Lane::Bottom)
            );
            if is_bot_pair {
                matched_bot_partner = true;
            }
            let mult = if iconic_hits == 0 {
                if is_bot_pair { 1.12 } else { 1.0 }
            } else {
                0.55
            };
            let contrib = val * mult;
            bonus += contrib;
            iconic_hits += 1;
            reasons.push(ScoreReason {
                code: "combo_duo".to_string(),
                sentiment: ReasonSentiment::Positive,
                impact: contrib,
                champ_cid: Some(a_cid),
                lane: Some(a_lane),
                value: Some(contrib),
            });
            if iconic_hits >= 2 {
                break;
            }
        }
    }

    if !matched_bot_partner && matches!(cand_lane, Lane::Bottom | Lane::Support) {
        let partner_lane = if cand_lane == Lane::Bottom {
            Lane::Support
        } else {
            Lane::Bottom
        };
        if let Some(&(p_cid, p_lane, p_id, p_tr)) =
            allies.iter().find(|(_, l, _, _)| *l == partner_lane)
        {
            let (adc_id, sup_id, sup_tr) = if cand_lane == Lane::Bottom {
                (cand_id, p_id, p_tr)
            } else {
                (p_id, cand_id, cand_traits)
            };

            if is_allin_adc(adc_id) && sup_tr.engage >= 2 && sup_tr.hard_cc >= 2 {
                let val = 0.62;
                bonus += val;
                reasons.push(ScoreReason {
                    code: "bot_duo_allin".to_string(),
                    sentiment: ReasonSentiment::Positive,
                    impact: val,
                    champ_cid: Some(p_cid),
                    lane: Some(p_lane),
                    value: None,
                });
            } else if is_poke_adc(adc_id) && sup_tr.poke >= 2 {
                let val = 0.52;
                bonus += val;
                reasons.push(ScoreReason {
                    code: "bot_duo_poke".to_string(),
                    sentiment: ReasonSentiment::Positive,
                    impact: val,
                    champ_cid: Some(p_cid),
                    lane: Some(p_lane),
                    value: None,
                });
            } else if matches!(adc_id, "Samira" | "Draven" | "Kalista")
                && matches!(sup_id, "Yuumi" | "Sona" | "Soraka")
            {
                let val = -0.58;
                bonus += val;
                reasons.push(ScoreReason {
                    code: "bot_duo_mismatch".to_string(),
                    sentiment: ReasonSentiment::Negative,
                    impact: val,
                    champ_cid: Some(p_cid),
                    lane: Some(p_lane),
                    value: None,
                });
            }
        }
    }

    if bonus < 0.55 {
        if cand_id == "Yasuo" {
            let knockup_allies: Vec<_> = allies.iter().filter(|(_, _, _, tr)| tr.knockup).collect();
            if !knockup_allies.is_empty() {
                let val = (0.55 * knockup_allies.len() as f64).min(1.15);
                bonus += val;
                reasons.push(ScoreReason {
                    code: "combo_knockup".to_string(),
                    sentiment: ReasonSentiment::Positive,
                    impact: val,
                    champ_cid: Some(knockup_allies[0].0),
                    lane: None,
                    value: Some(val),
                });
            }
        } else if cand_traits.knockup && ally_has_id("Yasuo") {
            let val = 0.80;
            bonus += val;
            reasons.push(ScoreReason {
                code: "combo_knockup".to_string(),
                sentiment: ReasonSentiment::Positive,
                impact: val,
                champ_cid: ally_cid_of("Yasuo"),
                lane: None,
                value: Some(val),
            });
        }
    }

    if bonus < 0.55 {
        if cand_id == "Orianna" {
            if let Some((cid, _, _, _)) = allies.iter().find(|(_, _, _, tr)| tr.dive_delivery) {
                let val = 0.75;
                bonus += val;
                reasons.push(ScoreReason {
                    code: "combo_ball_delivery".to_string(),
                    sentiment: ReasonSentiment::Positive,
                    impact: val,
                    champ_cid: Some(*cid),
                    lane: None,
                    value: Some(val),
                });
            }
        } else if cand_traits.dive_delivery && ally_has_id("Orianna") {
            let val = 0.70;
            bonus += val;
            reasons.push(ScoreReason {
                code: "combo_ball_delivery".to_string(),
                sentiment: ReasonSentiment::Positive,
                impact: val,
                champ_cid: ally_cid_of("Orianna"),
                lane: None,
                value: Some(val),
            });
        }
    }

    if bonus < 0.65 {
        if cand_traits.hypercarry && allies.iter().any(|(_, _, _, tr)| tr.enchanter) {
            let val = 0.62;
            bonus += val;
            reasons.push(ScoreReason {
                code: "combo_enabled_by_enchanter".to_string(),
                sentiment: ReasonSentiment::Positive,
                impact: val,
                champ_cid: allies.iter().find(|(_, _, _, tr)| tr.enchanter).map(|(c, _, _, _)| *c),
                lane: None,
                value: Some(val),
            });
        } else if cand_traits.enchanter && allies.iter().any(|(_, _, _, tr)| tr.hypercarry) {
            let val = 0.68;
            bonus += val;
            reasons.push(ScoreReason {
                code: "combo_protect_carry".to_string(),
                sentiment: ReasonSentiment::Positive,
                impact: val,
                champ_cid: allies.iter().find(|(_, _, _, tr)| tr.hypercarry).map(|(c, _, _, _)| *c),
                lane: None,
                value: Some(val),
            });
        }
    }

    if cand_traits.aoe_wombo {
        let wombo_count = allies.iter().filter(|(_, _, _, tr)| tr.aoe_wombo).count();
        if wombo_count >= 1 {
            let val = (0.45 * wombo_count as f64).min(0.85);
            bonus += val;
            reasons.push(ScoreReason {
                code: "combo_wombo".to_string(),
                sentiment: ReasonSentiment::Positive,
                impact: val,
                champ_cid: allies.iter().find(|(_, _, _, tr)| tr.aoe_wombo).map(|(c, _, _, _)| *c),
                lane: None,
                value: Some(val),
            });
        }
    }

    (bonus.clamp(-1.0, 1.85), reasons)
}
