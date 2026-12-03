use crate::chart::Chart;

// Accumulate the two decay kernels once on the output clock. A sustained hit
// has a continuous half-life; taps lose half their weight on whole seconds.
pub(super) struct Tempest {
    fps: f64,
    offset: f64,
    frames: Vec<f32>,
}

impl Tempest {
    pub fn new(chart: &Chart, seconds: f64, fps: i32, gain: f32, count: usize) -> Self {
        let fps = f64::from(fps);
        let offset = f64::from(chart.offset);
        let len = (seconds * fps).ceil() as usize + 1;
        let mut taps = vec![0.; len];
        let mut sustained = vec![0.; len];
        for hit in &chart.hits {
            let onset = (f64::from(hit.t) + offset) / 1000.;
            let start = (onset * fps).ceil().max(0.) as usize;
            if start >= len {
                continue;
            }
            let age = start as f64 / fps - onset;
            if hit.sustained {
                sustained[start] += (-age).exp2();
            } else {
                let mut weight = (-age.floor()).exp2();
                taps[start] += weight;
                for second in 1..=32 {
                    let next = ((onset + age.floor() + second as f64) * fps).ceil() as usize;
                    if next >= len {
                        break;
                    }
                    weight *= 0.5;
                    taps[next] -= weight;
                }
            }
        }
        let last = chart
            .ticks
            .get(count.saturating_sub(1))
            .copied()
            .unwrap_or(0)
            .max(0) as f64
            / 1000.;
        let drain = f64::from(gain) * count as f64 / (last + 0.5);
        let recovery = 2. * std::f64::consts::LN_2 * f64::from(gain) / fps;
        let decay = (-1. / fps).exp2();
        let (mut tap, mut hold, mut earned) = (0., 0., 0.);
        let frames = taps
            .into_iter()
            .zip(sustained)
            .enumerate()
            .map(|(i, (a, b))| {
                tap += a;
                hold = hold * decay + b;
                let now = (i as f64 / fps).min(last + offset / 1000.);
                let base = 100. - drain * (now + 3.);
                if base + earned <= 100. {
                    earned += (recovery * (tap + hold)).min((100. - base - earned).max(0.));
                }
                (base + earned).clamp(0., 100.) as f32
            })
            .collect();
        Self {
            fps,
            offset,
            frames,
        }
    }

    pub fn at(&self, ms: f64) -> (f32, bool) {
        let i =
            (((ms + self.offset) * self.fps / 1000.).round() as usize).min(self.frames.len() - 1);
        (
            self.frames[i],
            self.frames[i] >= self.frames[i.saturating_sub(1)],
        )
    }
}
