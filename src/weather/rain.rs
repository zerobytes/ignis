//! Stratified rain volumes. Moving the camera selects which periodic copy of
//! a world-space streak is visible. It never rotates a drop with the camera.
use crate::model::{Result, invalid};
use glam::DVec3;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct RainDepth {
    pub focus_m: f32,
    pub range_m: f32,
    pub focus_share: f32,
    /// Keep the denser volume at least this fraction of focus away from the eye.
    pub near_clearance: f32,
    pub near_blur: f32,
    pub opacity: f32,
    /// Relative opacity at 1/9, 1/3, 2/3 and 4/3 of focus, then 2/3 of range.
    pub opacity_curve: [f32; 5],
}
impl Default for RainDepth {
    fn default() -> Self {
        Self {
            focus_m: 9.,
            range_m: 30.,
            focus_share: 0.66,
            near_clearance: 0.22,
            near_blur: 0.8,
            opacity: 0.38,
            opacity_curve: [0.10, 0.4, 0.85, 1., 0.4],
        }
    }
}
impl RainDepth {
    pub(super) fn validate(self) -> Result<()> {
        if !(2. ..=30.).contains(&self.focus_m)
            || !(self.focus_m * 2.25..=100.).contains(&self.range_m)
            || !self
                .opacity_curve
                .into_iter()
                .chain([
                    self.opacity,
                    self.near_blur,
                    self.focus_share,
                    self.near_clearance,
                ])
                .all(|x| (0. ..=1.).contains(&x))
        {
            return Err(invalid(
                "Rain requires focus 2..30 m, range 2.25 times focus through 100 m and weights in 0..1",
            ));
        }
        Ok(())
    }
    pub(super) fn volumes(self, eye: DVec3, forward: DVec3) -> [Volume; 2] {
        let focus = f64::from(self.focus_m);
        let range = f64::from(self.range_m);
        let half = 1.1 * focus;
        // Put the closest face ahead even on a diagonal. Only the sparse,
        // longer-range distribution can reach the immediate foreground.
        let offset =
            (half + focus * f64::from(self.near_clearance)) / forward.abs().max_element().max(0.5);
        [
            Volume {
                centre: eye + forward * offset,
                half,
            },
            Volume {
                centre: eye + forward * (0.56 * range),
                half: 0.68 * range,
            },
        ]
    }
    pub(super) fn appearance(self, d: f32) -> (f32, f32) {
        let f = self.focus_m;
        let [a, b, c, e, g] = self.opacity_curve;
        let points = [
            (f / 9., a),
            (f / 3., b),
            (f * 2. / 3., c),
            (f * 4. / 3., e),
            (self.range_m * 2. / 3., g),
            (self.range_m, 0.),
        ];
        let (mut start, mut previous) = (0.18, 0.);
        for (end, target) in points {
            if d < end {
                let t = ((d - start) / (end - start)).clamp(0., 1.);
                let alpha = previous + (target - previous) * smooth(t);
                let blur = self.near_blur * smooth((1. - d / f).max(0.));
                return (alpha * self.opacity, blur);
            }
            (start, previous) = (end, target);
        }
        (0., 0.)
    }
}
pub(super) fn smooth(t: f32) -> f32 {
    t * t * (3. - 2. * t)
}

pub(super) struct Volume {
    pub(super) centre: DVec3,
    pub(super) half: f64,
}
impl Volume {
    pub(super) fn position(&self, seed: DVec3, displacement: DVec3) -> (DVec3, f32) {
        let span = self.half * 2.;
        let rel =
            (seed * span + displacement - self.centre).rem_euclid(DVec3::splat(span)) - self.half;
        // Fade at every seam, including when the camera turns in place.
        let edge = ((self.half - rel.abs().max_element()) / (0.22 * self.half)).clamp(0., 1.);
        (self.centre + rel, smooth(edge as f32))
    }
}
