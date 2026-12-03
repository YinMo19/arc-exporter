use super::*;
use crate::skin::pure_memory::PureMemory;

pub(crate) const SHUTTER_CLOSE_SECONDS: f64 = 0.65;

impl Scene<'_> {
    pub fn ending(&mut self, clip: &PureMemory, elapsed: f64) {
        self.pure_memory(clip, elapsed.min(clip.seconds) as f32);

        if elapsed >= clip.seconds {
            self.close_shutters(elapsed - clip.seconds);
        }
    }

    fn close_shutters(&mut self, elapsed: f64) {
        // AdeShutterManager.Close moves each door from its own width to zero with OutCubic.
        let remaining = (1. - elapsed / SHUTTER_CLOSE_SECONDS).clamp(0., 1.).powi(3) as f32;
        let unit = (self.w / 1280.).max(HEIGHT / 960.);
        let left = (self.w - 1280. * unit) / 2.;
        let right = self.w - left;
        let top = if self.w / HEIGHT > 1.8778 {
            (HEIGHT - 960. * unit) / 2. + 95. * unit
        } else {
            0.
        };

        let height = 965. * unit;
        let left_width = 1216. * unit;
        let right_width = 425. * unit;
        self.img(
            "ShutterL",
            left - remaining * left_width,
            top,
            left_width,
            height,
            WHITE,
        );
        self.img(
            "ShutterR",
            right - (1. - remaining) * right_width,
            top,
            right_width,
            height,
            WHITE,
        );
    }

    fn pure_memory(&mut self, clip: &PureMemory, t: f32) {
        // One uses a Shrink-mode canvas and a 0.75 root scale for this animation.
        let unit = 0.75 * (self.w / 1280.).max(HEIGHT / 960.);
        let cx = self.w / 2.;
        let cy = HEIGHT / 2.;
        let width = 2500. * unit;

        self.rect(
            cx - width / 2.,
            cy - width / 2.,
            width,
            width,
            self.skin.get("white"),
            tint([0, 0, 0, 255], clip.dim.at(t)),
        );
        let height = 100. * unit * clip.band.scale.at(t);
        self.img(
            "end_back_p",
            cx - width / 2.,
            cy - height / 2.,
            width,
            height,
            // Its authored peak is 128/255. Keep the light ribbon legible over the live track.
            tint(WHITE, clip.band.alpha.at(t) * (0.90 * 255. / 128.)),
        );

        // Unity Image preserves the sprite aspect inside the square RectTransform.
        // Each stripe animates its pivot while its anchored position stays fixed.
        for (name, offset, stripe) in [
            ("end_stripe_top_p", 135., &clip.top),
            ("end_stripe_bottom_p", -135., &clip.bottom),
        ] {
            let sprite = self.skin.get(name);
            let h = width / sprite.aspect;
            self.rect(
                cx - stripe.x.at(t) * width,
                cy - offset * unit - (1. - stripe.y.at(t)) * h,
                width,
                h,
                sprite,
                tint(WHITE, stripe.alpha.at(t)),
            );
        }

        for (name, layer) in [("end_mid_p", &clip.glow), ("clear_pure", &clip.title)] {
            let sprite = self.skin.get(name);
            let side = 100. * unit * layer.scale.at(t);
            let w = side * sprite.aspect.min(1.);
            let h = side / sprite.aspect.max(1.);
            self.rect(
                cx - w / 2.,
                cy - h / 2.,
                w,
                h,
                sprite,
                tint(WHITE, layer.alpha.at(t)),
            );
        }
    }
}
