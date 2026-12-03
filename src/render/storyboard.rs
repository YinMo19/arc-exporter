use super::*;

fn rotate([x, y]: Pt, angle: f32) -> Pt {
    let (s, c) = angle.to_radians().sin_cos();
    [x * c - y * s, x * s + y * c]
}

impl Scene<'_> {
    pub(super) fn prepare_story(&mut self, time: f64) {
        let objects = &self.skin.story.objects;
        self.story_items.clear();
        self.controllers = [None; 4];
        for (index, obj) in objects.iter().enumerate() {
            let mut pose = obj.at(time.floor() as i32);
            let mut next = pose.parent;
            while let Some(i) = next {
                let p = objects[i].at(time.floor() as i32);
                let [x, y] = rotate(
                    [pose.xy[0] * p.scale[0], pose.xy[1] * p.scale[1]],
                    p.rotate[2],
                );
                pose.xy[0] = x + p.xy[0];
                pose.xy[1] = y + p.xy[1];
                pose.rotate[2] += p.rotate[2];
                pose.scale[0] *= p.scale[0];
                pose.scale[1] *= p.scale[1];
                pose.active &= p.active;
                next = p.parent;
            }
            if let Some(i) = ["getbackground", "getuipause", "getuiinfo", "getuihpbar"]
                .iter()
                .position(|&s| s == obj.name)
            {
                self.controllers[i] = Some(pose);
            } else if pose.active
                && pose.color[3] > 0
                && self.skin.story_sprites[pose.asset].is_some()
            {
                self.story_items.push((index, pose));
            }
        }
        self.story_items
            .sort_unstable_by_key(|(id, p)| (p.layer, p.order, *id));
    }
    pub(super) fn scripted_layer(&mut self, layer: i8) {
        let scale = (self.w / 2048.).max(HEIGHT / 1536.);
        for i in 0..self.story_items.len() {
            let (_, p) = self.story_items[i];
            if p.layer != layer {
                continue;
            }
            let Some((sprite, [w, h])) = self.skin.story_sprites[p.asset] else {
                continue;
            };
            let q = [[-0.5, 0.5], [0.5, 0.5], [0.5, -0.5], [-0.5, -0.5]].map(|[x, y]| {
                let [x, y] = rotate(
                    [
                        x * w * p.scale[0] * p.rotate[1].to_radians().cos(),
                        y * h * p.scale[1] * p.rotate[0].to_radians().cos(),
                    ],
                    p.rotate[2],
                );
                [
                    self.w / 2. + (p.xy[0] + x) * scale,
                    HEIGHT / 2. - (p.xy[1] + y) * scale,
                ]
            });
            let first = self.vertices.len();
            self.quad(q, sprite, p.color);
            if p.additive {
                for v in &mut self.vertices[first..] {
                    v.material = Material::Additive;
                }
            }
        }
    }
    pub(super) fn apply_controller(&mut self, index: usize, first: usize, pivot: Pt) {
        let Some(p) = self.controllers[index] else {
            return;
        };
        if !p.active || p.color[3] == 0 {
            self.vertices.truncate(first);
            return;
        }
        let scale = (self.w / 2048.).max(HEIGHT / 1536.);
        for v in &mut self.vertices[first..] {
            let [x, y] = rotate(
                [
                    (v.xy[0] - pivot[0]) * p.scale[0],
                    (v.xy[1] - pivot[1]) * p.scale[1],
                ],
                -p.rotate[2],
            );
            v.xy = [
                pivot[0] + x + p.xy[0] * scale,
                pivot[1] + y - p.xy[1] * scale,
            ];
            for (c, m) in v.color.iter_mut().zip(p.color) {
                *c = ((u16::from(*c) * u16::from(m) + 127) / 255) as u8;
            }
        }
    }
}
