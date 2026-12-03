use super::*;

const HP: [&str; 10] = [
    "hp0", "hp1", "hp2", "hp3", "hp4", "hp5", "hp6", "hp7", "hp8", "hp9",
];

impl Scene<'_> {
    pub(super) fn gauge(&mut self, combo: usize, now: f64, s: f32) {
        if !self.gauge.visible() {
            return;
        }

        let (bar, value, fill) = self.gauge.bar(combo, now);
        let origin = 30. * s;
        let center = origin + 27.73 * s;

        self.img(
            "hp_base",
            origin - 13.4575 * s,
            -0.02 * s,
            103.115 * s,
            773.72 * s,
            WHITE,
        );
        let full = matches!(
            bar,
            "hp_bar_hard" | "hp_bar_grade" | "hp_bar_tempest_up" | "hp_bar_tempest_down"
        );
        // Sprites/Cut clips the upper UVs. The art remains at its original scale.
        let fraction = fill / 100.;
        let mut region = self.skin.get(bar);
        region.uv[1] += (region.uv[3] - region.uv[1]) * (1. - fraction);
        let height = 730.3 * s;
        let width = height * (39. / 487.) * 1.0179;
        self.rect(
            center - width / 2.,
            height * (1. - fraction),
            width,
            height * fraction,
            region,
            {
                let c = self.gauge.shade(now);
                [255, 255, 255, c]
            },
        );

        if !full {
            let top = if self.gauge.overflow() {
                "hp_top_red"
            } else {
                "hp_top"
            };
            let w = 222.09 * (39. / 147.) * s;
            let x = center - w / 2.;
            self.img(top, x, -0.65 * s, w, 222.09 * s, [255, 255, 255, 68]);
            let tint = if self.gauge.overflow() { 189 } else { 255 };
            self.img(top, x, -0.65 * s, w, 222.09 * s, [tint, tint, tint, 153]);
        }

        let grid_width = height * (39. / 486.) * 1.0281;
        self.img(
            "hp_grid",
            center - grid_width / 2.,
            0.,
            grid_width,
            height,
            [255, 255, 255, 187],
        );
        if value >= 70. {
            self.img(
                "hp_glow",
                center - grid_width / 2.,
                0.,
                grid_width,
                height,
                [255, 255, 255, 53],
            );
        }

        let hp = value.floor() as usize;
        let digits = hp.checked_ilog10().unwrap_or(0) as usize + 1;
        let x = origin + 28.5 * s;
        let y = (706. - (fill - 6.).clamp(0., 94.) * (685. / 94.)) * s;
        let metrics = [40. * s, 19. * s];

        if let Some(key) = self.gauge.label(value) {
            let sprite = self.skin.get(key);
            let h = 40. * s;
            let w = h * sprite.aspect;
            for [dx, dy] in [[-1.5, -1.5], [1.5, -1.5], [-1.5, 1.5], [1.5, 1.5], [0., 0.]] {
                let color = if dx == 0. { WHITE } else { [77, 38, 82, 255] };
                self.rect(
                    x - w / 2. + dx * s,
                    y - h / 2. + dy * s,
                    w,
                    h,
                    sprite,
                    color,
                );
            }
            return;
        }
        for [dx, dy] in [[-1.5, -1.5], [1.5, -1.5], [-1.5, 1.5], [1.5, 1.5]] {
            self.digits(
                hp,
                digits,
                &HP,
                [x + dx * s, y + dy * s],
                metrics,
                [77, 38, 82, 255],
            );
        }
        self.digits(hp, digits, &HP, [x, y], metrics, WHITE);
    }
}
