mod tempest;
use super::Chart;
use tempest::Tempest;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Hidden,
    Overflow,
    Clear,
    Hard,
    Grade,
    Tempest,
    Chuni,
    Easy,
    Zero,
    Lagrange,
}

pub(crate) struct Gauge {
    mode: Mode,
    values: Vec<f32>,
    tempest: Option<Tempest>,
}

impl Gauge {
    pub fn new(chart: &Chart, seconds: f64, fps: i32, level_eleven: bool, id: i64) -> Self {
        let end = (seconds * 1000.).round() - f64::from(chart.offset);
        let total = chart.ticks.partition_point(|&t| f64::from(t) <= end);
        let gain = match total {
            0 => 0.,
            1..400 => 80. / total as f32 + 0.2,
            400..600 => 32. / total as f32 + 0.2,
            _ => 96. / total as f32 + 0.08,
        };
        let gain = if level_eleven { gain * 0.8 } else { gain };

        let mode = match id {
            1 => Mode::Overflow,
            3 => Mode::Hard,
            4 => Mode::Chuni,
            5 | 11 => Mode::Easy,
            6 => Mode::Grade,
            7 => Mode::Tempest,
            12 => Mode::Zero,
            13 => Mode::Lagrange,
            2 | 8..=10 => Mode::Clear,
            _ => Mode::Hidden, // The hidden gauge still plays hp_clear.
        };

        let values = if id == 9 {
            // NormalMultiply changes its gain at each tick. Sum in One's order once.
            let step = 2. / total.saturating_sub(1).max(1) as f32;
            let mut sum = 0.;
            std::iter::once(sum)
                .chain((1..=total).map(|combo| {
                    sum += gain * (2. - step * combo as f32);
                    sum
                }))
                .collect()
        } else {
            let (initial, scaled_gain) = match id {
                8 => (40., gain * 0.4),
                10 => (0., gain * 2.),
                11 => (30., gain * 0.7),
                _ => (0., gain),
            };
            (0..=total)
                .map(|combo| initial + scaled_gain * combo as f32)
                .collect()
        };

        let tempest =
            (mode == Mode::Tempest).then(|| Tempest::new(chart, seconds, fps, gain, total));
        Self {
            mode,
            values,
            tempest,
        }
    }

    pub fn bar(&self, combo: usize, now: f64) -> (&'static str, f32, f32) {
        let value = self.value(combo).clamp(0., 100.);
        let clear = value >= 70.;
        match self.mode {
            Mode::Hard => ("hp_bar_hard", 100., 100.),
            Mode::Grade => ("hp_bar_grade", 100., 100.),
            Mode::Tempest => {
                let (v, up) = self.tempest.as_ref().unwrap().at(now);
                (
                    if up {
                        "hp_bar_tempest_up"
                    } else {
                        "hp_bar_tempest_down"
                    },
                    v,
                    v,
                )
            }
            Mode::Chuni => (
                if clear {
                    "hp_bar_chuni_clear"
                } else {
                    "hp_bar_chuni"
                },
                value,
                if value >= 100. {
                    100.
                } else {
                    value % 10. * 10.
                },
            ),
            Mode::Easy => (
                if clear {
                    "hp_bar_easy_clear"
                } else {
                    "hp_bar_easy"
                },
                value,
                value,
            ),
            Mode::Overflow if value >= 100. => ("hp_bar_hard", value, value),
            Mode::Overflow => (
                if clear {
                    "hp_bar_overflow_clear"
                } else {
                    "hp_bar_overflow"
                },
                value,
                value,
            ),
            _ => (if clear { "hp_bar_clear" } else { "hp_bar" }, value, value),
        }
    }

    pub fn label(&self, value: f32) -> Option<&'static str> {
        const CHUNI: [&str; 11] = [
            "[0]", "[1]", "[2]", "[3]", "[4]", "[5]", "[6]", "[7]", "[8]", "[9]", "[10]",
        ];
        match self.mode {
            Mode::Grade => Some("EX+"),
            Mode::Chuni => Some(CHUNI[(value / 10.) as usize]),
            _ => None,
        }
    }

    pub fn lagrange(&self) -> bool {
        self.mode == Mode::Lagrange
    }

    pub fn shade(&self, now: f64) -> u8 {
        if self.mode == Mode::Zero {
            ((1. - (now.rem_euclid(4000.) / 2000. - 1.).abs()) * 255.).round() as u8
        } else {
            255
        }
    }

    pub fn visible(&self) -> bool {
        self.mode != Mode::Hidden
    }

    pub fn overflow(&self) -> bool {
        self.mode == Mode::Overflow
    }

    pub fn value(&self, combo: usize) -> f32 {
        self.values[combo.min(self.values.len() - 1)]
    }

    pub fn cue_times(&self, chart: &Chart, fps: i32) -> impl Iterator<Item = (&'static str, f64)> {
        [(70., "hp_clear"), (100., "char_activate")]
            .into_iter()
            .filter(move |&(threshold, _)| {
                !matches!(self.mode, Mode::Hard | Mode::Grade | Mode::Tempest)
                    && (threshold == 70. || self.overflow())
            })
            .filter_map(move |(threshold, name)| {
                let first = self.values[1..].iter().position(|&v| v >= threshold)?;
                let ticks = &chart.ticks[..self.values.len() - 1];
                let clock = |t: i32| (i64::from(t) + i64::from(chart.offset)) * i64::from(fps);
                let frame = (clock(ticks[first]) + 999).div_euclid(1000);
                let judged = ticks.partition_point(|&t| clock(t) <= frame * 1000);

                // One latches the threshold even if this frame jumps past the audible window.
                (threshold..threshold + 1.)
                    .contains(&self.value(judged))
                    .then_some((name, frame as f64 / f64::from(fps)))
            })
    }
}
