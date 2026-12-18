//! Human rib centre lines shared by bone sweeps and the thoracic atlas.
//! Numbering is cranial to caudal, opposite to the order of spinal pivots.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Rib {
    pub joint: Joint,
    floating: bool,
    pub back: [Vec3; 4],
    pub front: [Vec3; 4],
}

impl Rib {
    pub fn at(&self, t: f32) -> Vec3 {
        let (curve, u) = if t < 0.5 {
            (self.back, t * 2.)
        } else {
            (self.front, t * 2. - 1.)
        };
        let [a, b, c, d] = curve;
        a.lerp(b, u)
            .lerp(b.lerp(c, u), u)
            .lerp(b.lerp(c, u).lerp(c.lerp(d, u), u), u)
    }
}

impl Body {
    pub(super) fn rib(&self, r: &Recipe, n: usize, side: f32) -> Rib {
        let name = format!("spine_{:02}", 18 - n);
        let joint = self
            .pivots
            .iter()
            .position(|p| p.name == name)
            .expect("thoracic joint");
        let p = self.at(joint);
        let k = n - 1;
        let widths = [
            0.176, 0.238, 0.289, 0.335, 0.364, 0.385, 0.397, 0.399, 0.391, 0.368, 0.332, 0.276,
        ];
        let flare = [0., 0., 0., 0., 0., 0.06, 0.22, 0.51, 0.81, 1., 1., 0.9][k];
        let w = r.shoulder_ratio * r.rib_width * widths[k] * (1. + (r.costal_flare - 1.) * flare);
        let out = Vec3::X * side;
        let drop = [
            0.015, 0.018, 0.022, 0.026, 0.030, 0.034, 0.038, 0.041, 0.043, 0.045, 0.041, 0.037,
        ][k];
        let lateral = out * w;
        let middle = lateral + vec3(0., p.y - drop * 0.72, 0.002 + 0.18 * p.z);
        let back = [
            p,
            p + lateral * 0.61 + Vec3::Z * 0.014,
            middle + Vec3::Z * 0.038 + Vec3::Y * 0.012,
            middle,
        ];
        let floating = n > 10;
        let tip = if floating {
            middle
                + vec3(
                    -side * w * 0.105,
                    -0.012,
                    if n == 11 { -0.031 } else { -0.019 },
                )
        } else if n <= 7 {
            vec3(
                side * 0.004,
                p.y - [0.020, 0.022, 0.023, 0.024, 0.026, 0.024, 0.022][k],
                -0.062 - (n as f32) * 0.00135,
            )
        } else {
            // Converge on the adjacent costal cartilage, not the sternum.
            // The superior rib is already available when the atlas is built.
            let above = self.ribs[usize::from(side < 0.)][n - 2];
            above.at([0.934, 0.929, 0.918][n - 8])
        };
        let front = if floating {
            [
                middle,
                middle - Vec3::Z * 0.009 - Vec3::Y * 0.002,
                tip + Vec3::Z * 0.006 + Vec3::Y * 0.004,
                tip,
            ]
        } else {
            let fall = [
                0.002, 0.004, 0.007, 0.010, 0.014, 0.020, 0.025, 0.021, 0.017, 0.014,
            ][k];
            [
                middle,
                middle - Vec3::Z * 0.042 - Vec3::Y * 0.013,
                vec3(
                    tip.x + (side * w - tip.x) * if n >= 7 { 0.56 } else { 0.46 },
                    p.y - drop - fall,
                    -0.073 + 0.004 * (n as f32 - 7.).max(0.),
                ),
                tip,
            ]
        };
        Rib {
            joint,
            back,
            front,
            floating,
        }
    }
}

// Intercostal strips cover the gap between adjacent arcs. The floating
// pair stops near the flank and has no anterior cartilaginous extension.
pub(super) fn interspace(pair: [Rib; 2], t: f32) -> Vec3 {
    let end = if pair[1].floating { 0.54 } else { 0.82 };
    let u = 0.20 + (end - 0.20) * t;
    pair[0].at(u).lerp(pair[1].at(u), 0.5)
}
