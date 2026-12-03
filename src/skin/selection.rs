use serde_json::Value;

const TRACKS: [&str; 11] = [
    "track",
    "track_dark",
    "track_black",
    "track_dark_nijuusei",
    "track_rei",
    "track_dark_vs",
    "track_tempestissimo",
    "track_colorless",
    "track_arcana",
    "track_finale",
    "track_pentiment",
];
const LINES: [&str; 3] = [
    "track_critical_line",
    "track_critical_line_dynamix",
    "track_critical_line_colorless",
];
const PARTICLES: [&str; 5] = [
    "note_light",
    "note_conflict",
    "note_mirai_light",
    "note_mirai_conflict",
    "note_colorless",
];
const ARC_PARTICLES: [&str; 3] = ["particle_arc", "particle_arc_2", "particle_arc_3"];
const DIAMONDS: [(&str, f32); 19] = [
    ("diamond", 0.700001),
    ("diamond_dynamix_light", 0.724515),
    ("diamond_garakuta", 0.693095),
    ("diamond_ikazuchi", 0.621214),
    ("diamond_mirai_conflict", 0.720198),
    ("diamond_mirai_light", 0.720198),
    ("diamond_shiawase", 0.773306),
    ("diamond_ringedgenesis", 0.944735),
    ("diamond_ts_light", 0.824956),
    ("diamond_vs_conflict", 1.105776),
    ("diamond_vs_light", 0.988239),
    ("diamond_worldvanquisher", 0.951528),
    ("byd_diamond_conflict", 0.998078),
    ("byd_diamond_light", 0.998078),
    ("cube", 0.580807),
    ("arcahv_diamond", 1.000079),
    ("omatsuri_overlay_light", 0.997675),
    ("etherstrike_diamond", 0.882921),
    ("triangle_light", 0.882921),
];
const SIDES: [&str; 4] = [
    "SingleLineLight",
    "SingleLineConflict",
    "single2_line_light",
    "single2_line_conflict",
];

pub(crate) struct Selection<'a> {
    pub gauge: i64,
    pub custom_hits: bool,
    pub ending: bool,
    pub story: crate::storyboard::Storyboard,
    pub project: &'a Value,
    pub background: &'a str,
}

impl Selection<'_> {
    fn index(&self, key: &str, len: usize, fallback: usize) -> usize {
        let value = if key.starts_with("Skin") {
            &self.project[key]
        } else {
            &self.project["SkinValues"][key]
        };
        value
            .as_u64()
            .and_then(|v| usize::try_from(v).ok())
            .filter(|&v| v < len)
            .unwrap_or(fallback)
    }

    pub fn uses(&self, key: &str) -> bool {
        match key {
            "sfx_l_note" | "sfx_l_core" | "note_sfx" => self.custom_hits,
            "clear_pure"
            | "grade_ex+"
            | "end_back_p"
            | "end_mid_p"
            | "end_stripe_top_p"
            | "end_stripe_bottom_p" => self.ending,
            "Info2" => self.gauge == 13,
            "hp_bar_chuni" | "hp_bar_chuni_clear" => self.gauge == 4,
            "hp_bar_easy" | "hp_bar_easy_clear" => matches!(self.gauge, 5 | 11),
            "hp_bar_grade" => self.gauge == 6,
            "hp_bar_tempest_up" | "hp_bar_tempest_down" => self.gauge == 7,
            _ => true,
        }
    }

    pub fn diamond(&self) -> Option<(&'static str, f32)> {
        self.index("SkinDiamond", DIAMONDS.len() + 1, 0)
            .checked_sub(1)
            .map(|i| DIAMONDS[i])
    }

    pub fn side(&self) -> Option<&'static str> {
        self.index("SingleLine", 5, 0)
            .checked_sub(1)
            .map(|i| SIDES[i])
    }

    pub fn combo(&self) -> [u8; 4] {
        [
            [120, 60, 120, 175],
            [150, 100, 175, 175],
            [20, 140, 140, 217],
            [85, 45, 115, 175],
        ][self.index("Combo", 4, usize::from(self.background == "base_conflict"))]
    }

    pub fn texture<'a>(&'a self, key: &'a str) -> &'a str {
        let dark = usize::from(self.background == "base_conflict");
        let track = self.index("Track", TRACKS.len(), dark);
        match key {
            "base_light" => self.background,
            "track" => TRACKS[track],
            "track_extralane_light" if !matches!(track, 0 | 4 | 7) => "track_extralane_dark",
            "TapNote" if self.index("Tap", 2, dark) == 1 => "TapNoteDark",
            "HoldNote" if self.index("Hold", 2, dark) == 1 => "HoldNoteDark",
            "HoldNoteHighlight" if self.index("Hold", 2, dark) == 1 => "HoldNoteDarkHighlight",
            "tap_l" if self.index("ArcTap", 2, dark) == 1 => "tap_d",
            "sfx_l_note" if self.index("ArcTap", 2, dark) == 1 => "sfx_d_note",
            "sfx_l_core" if self.index("ArcTap", 2, dark) == 1 => "sfx_d_core",
            "SongJacketLight" if dark == 1 => "SongJacketDark",
            "track_critical_line" => LINES[self.index("CriticalLine", LINES.len(), 0)],
            "note_light" => PARTICLES[self.index("SkinParticle", PARTICLES.len(), dark)],
            "particle_arc" => ARC_PARTICLES[self.index("SkinParticleArc", ARC_PARTICLES.len(), 0)],
            _ => key,
        }
    }
}
