//! Distal forearm runs. The extrinsic tendons approach the wrist along
//! the forearm and the hand continues them through the two carpal rows.
use super::*;
use sections::smooth;

#[derive(Clone, Copy)]
pub(super) struct WristRun {
    // Oriented proximal tangent in the forearm frame.
    pub(super) lead: Vec3,
    pub(super) calibre: [f32; 2],
}

impl WristRun {
    // Finish the transition before the wrist, leaving a narrow free tendon.
    pub(super) fn blend(t: f32, end: f32) -> f32 {
        // Material distance along the bundle, with the junction at 1 - end.
        // Even a short custom tendon must reach its full calibre at insertion.
        let junction = 1. - end;
        smooth((t - (junction - 0.24)) / (0.24 + end.min(0.14)))
    }
}

impl Body {
    pub(super) fn seat_wrist(&self, bundles: &mut [Bundle], arm: &Arm, recipe: &Recipe) {
        let w = self.at(arm.wrist);
        let e = self.at(arm.lower);
        let unit = 0.001 * recipe.hand_scale;
        for b in bundles
            .iter_mut()
            .filter(|b| b.zone == "forearm" && b.path[3].joint == arm.wrist)
        {
            // Radial and palmar coordinates, then transverse semiaxes.
            // Digitorum stems share the tunnel only up to their digital fan.
            let name = b.id.rsplit_once('_').unwrap().0;
            let (x, p, r, d) = match name {
                "flexor_radial" => (9.4, 7.2, 1.12, 0.82),
                "flexor_digits" => (-1.1, 8.5, 2.15, 1.12),
                "flexor_ulnar" => (-10.8, 6.7, 1.24, 0.94),
                "extensor_radial" => (9.3, -6.3, 1.08, 0.76),
                "extensor_digits" => (-1.3, -7.6, 2.25, 0.82),
                "extensor_ulnar" => (-10.5, -6.2, 1.04, 0.8),
                "palmaris_longus" => (-1.8, 10.6, 1.0, 0.65),
                "flexor_pollicis" => (4.7, 8.9, 1.05, 0.8),
                "extensor_pollicis" => (4.2, -7.7, 0.87, 0.62),
                "brachioradialis" => (11., 1.5, 1.42, 0.92),
                _ => continue,
            };
            let length = if name == "brachioradialis" {
                // Insert on the distal radius, proximal to the styloid.
                b.path[3] = Anchor {
                    joint: arm.lower,
                    p: w + (e - w) * 0.038 + vec3(arm.side * x, 0., -p) * 0.001 * recipe.bone_girth,
                };
                1.18
            } else {
                b.path[3].p = w + vec3(arm.side * x, 0., -p) * unit;
                if name.ends_with("_pollicis") {
                    0.74
                } else {
                    1.
                }
            };
            b.wrist = Some(WristRun {
                lead: (e - w) * length,
                calibre: [r * unit, d * unit],
            });
        }
    }
}
