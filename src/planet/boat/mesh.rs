//! Keel to gunwale sections, wheelhouse fittings and outboard in deck space.
use crate::render::Vertex;
use glam::{Vec3, vec3};
type Color = [f32; 3];
const IVORY: Color = [0.87, 0.89, 0.83];
const TEAL: Color = [0.025, 0.32, 0.36];
const NAVY: Color = [0.027, 0.065, 0.096];
const RUBBER: Color = [0.021, 0.029, 0.036];
const STEEL: Color = [0.44, 0.55, 0.58];
const ORANGE: Color = [1., 0.22, 0.032];
const CUSHION: Color = [0.53, 0.35, 0.19];

#[derive(Default)]
struct Builder(Vec<Vertex>);
impl Builder {
    fn panel(&mut self, p: [Vec3; 4], color: Color) {
        for [a, b, c] in [[0, 1, 2], [0, 2, 3]] {
            let Some(normal) = (p[b] - p[a]).cross(p[c] - p[a]).try_normalize() else {
                continue;
            };
            for i in [a, b, c] {
                let position = p[i].to_array();
                self.0.push(Vertex {
                    position,
                    rest_position: position,
                    normal: normal.to_array(),
                    color,
                    material: 0,
                    material_projection_weights: [1. / 3.; 3],
                });
            }
        }
    }
    // A pair of bevelled rectangular sections with independent widths.
    fn block(&mut self, c: Vec3, size: Vec3, taper: f32, color: Color) {
        let ring = |y: f32, k: f32| {
            let x = size.x * 0.5 * k;
            let z = size.z * 0.5 * k;
            let r = 0.27 * x.min(z);
            [
                (x - r, -z),
                (x, -z + r),
                (x, z - r),
                (x - r, z),
                (-x + r, z),
                (-x, z - r),
                (-x, -z + r),
                (-x + r, -z),
            ]
            .map(|(a, b)| c + vec3(a, y * size.y * 0.5, b))
        };
        let lo = ring(-1., 1.);
        let hi = ring(1., taper);
        for i in 0..8 {
            let j = (i + 1) % 8;
            self.panel([lo[i], hi[i], hi[j], lo[j]], color);
            self.panel([hi[i], hi[0], hi[j], hi[j]], color);
            self.panel([lo[i], lo[j], lo[0], lo[0]], color);
        }
    }
    fn rod(&mut self, a: Vec3, b: Vec3, r: f32, color: Color) {
        let axis = (b - a).normalize();
        let x = axis.any_orthonormal_vector() * r;
        let y = axis.cross(x);
        let at = |i: usize| {
            let (s, c) = (i as f32 * std::f32::consts::TAU / 8.).sin_cos();
            x * c + y * s
        };
        for i in 0..8 {
            let (p, q) = (at(i), at(i + 1));
            self.panel([a + p, a + q, b + q, b + p], color);
        }
    }
    fn hull(&mut self) {
        let stations = [
            (-3.18, 0.027, 0.30, 0.67),
            (-2.95, 0.39, -0.10, 0.62),
            (-2.56, 0.70, -0.38, 0.56),
            (-2.05, 0.92, -0.53, 0.48),
            (-1.35, 1.06, -0.61, 0.43),
            (-0.3, 1.10, -0.64, 0.42),
            (0.85, 1.085, -0.63, 0.42),
            (1.84, 1.02, -0.59, 0.42),
        ];
        for side in [-1., 1.] {
            let sections = stations.map(|(z, w, keel, rim)| {
                let p = |u: f32, y: f32| vec3(u * w * side, y, z);
                let deck = f32::max(0., keel + 0.13);
                [
                    p(0., keel),
                    p(0.72, keel + 0.23 * (rim - keel)),
                    p(0.87, keel + 0.43 * (rim - keel)),
                    p(0.94, rim - 0.24),
                    p(0.96, rim - 0.18),
                    p(0.99, rim - 0.095),
                    p(1.015, rim - 0.08),
                    p(1.015, rim - 0.03),
                    p(0.98, rim),
                    p(0.84, rim),
                    p(0.81, rim - 0.05),
                    p(0.78, deck),
                    p(0., deck),
                ]
            });
            for pair in sections.windows(2) {
                for (i, color) in [
                    NAVY,
                    NAVY,
                    TEAL,
                    ORANGE,
                    IVORY,
                    RUBBER,
                    RUBBER,
                    RUBBER,
                    IVORY,
                    IVORY,
                    [0.52, 0.62, 0.63],
                    [0.32, 0.25, 0.17],
                ]
                .into_iter()
                .enumerate()
                {
                    let mut pts = [pair[0][i], pair[0][i + 1], pair[1][i + 1], pair[1][i]];
                    if side < 0. {
                        pts.reverse();
                    }
                    self.panel(pts, color);
                }
            }
            for seg in sections.windows(2).take(5) {
                let a = seg[0][9] + Vec3::Y * 0.19;
                let b = seg[1][9] + Vec3::Y * 0.19;
                self.rod(a, b, 0.025, STEEL);
                self.rod(b, seg[1][9], 0.018, STEEL);
            }
            for z in [0.5, 1.52] {
                let a = vec3(side * 0.96, 0.45, z);
                self.rod(a - Vec3::Z * 0.13, a + Vec3::Z * 0.13, 0.025, STEEL);
                self.block(a, vec3(0.075, 0.075, 0.07), 1., STEEL);
            }
            self.block(
                vec3(side * 0.92, 0.47, -1.42),
                vec3(0.08, 0.07, 0.16),
                0.8,
                if side > 0. {
                    [0.04, 0.75, 0.36]
                } else {
                    [0.88, 0.025, 0.01]
                },
            );
        }
        self.block(vec3(0., -0.02, 1.795), vec3(1.74, 0.83, 0.12), 1.1, IVORY);
        self.block(vec3(0., 0.395, 1.82), vec3(1.90, 0.068, 0.15), 1., TEAL);
        for i in -6i32..=6 {
            let z = if i.abs() >= 5 { -1.97 } else { -2.37 };
            self.block(
                vec3(i as f32 * 0.122, 0.004, (z + 1.72) * 0.5),
                vec3(0.115, 0.009, 1.72 - z),
                1.,
                [0.43, 0.30, 0.18],
            );
        }
        self.block(vec3(0., 0.17, -2.33), vec3(1.04, 0.35, 0.55), 1., IVORY);
        self.block(
            vec3(0., 0.385, -2.33),
            vec3(1.04, 0.10, 0.56),
            0.94,
            CUSHION,
        );
    }
    fn fittings(&mut self) {
        self.block(vec3(0., 0.48, -0.91), vec3(0.96, 0.96, 0.71), 0.89, IVORY);
        self.block(vec3(0., 1.035, -0.91), vec3(0.93, 0.20, 0.72), 0.94, NAVY);
        self.block(
            vec3(0., 1.205, -1.11),
            vec3(0.90, 0.18, 0.105),
            0.9,
            [0.085, 0.24, 0.28],
        );
        self.block(vec3(0.29, 1.15, -0.79), vec3(0.22, 0.04, 0.20), 0.95, TEAL);
        let hub = vec3(0., 1.115, -0.43);
        self.rod(hub, vec3(0., 1., -0.71), 0.06, STEEL);
        let rim = |i| {
            let (s, c) = (i as f32 * std::f32::consts::TAU / 24.).sin_cos();
            hub + vec3(c, s * 0.83, -s * 0.56) * 0.175
        };
        for i in 0..24 {
            self.rod(rim(i), rim(i + 1), 0.019, RUBBER);
            if i % 8 == 0 {
                self.rod(hub, rim(i), 0.012, STEEL);
            }
        }
        self.block(vec3(0., 0.235, 1.08), vec3(1.49, 0.47, 0.53), 1., IVORY);
        self.block(vec3(0., 0.47, 1.08), vec3(1.55, 0.12, 0.58), 0.97, CUSHION);
        self.block(vec3(0., 0.64, 1.33), vec3(1.5, 0.40, 0.11), 0.96, TEAL);
        self.block(vec3(0., 0.83, 1.33), vec3(1.46, 0.065, 0.14), 0.98, IVORY);
        // Swivel bracket, lower unit, cowling, intake and contrasting belt.
        self.block(vec3(0., 0.17, 1.99), vec3(0.42, 0.38, 0.36), 1., STEEL);
        self.block(vec3(0., -0.18, 2.14), vec3(0.18, 1.1, 0.28), 1.7, NAVY);
        self.block(vec3(0., 0.40, 2.16), vec3(0.50, 0.38, 0.60), 1.19, RUBBER);
        self.block(vec3(0., 0.608, 2.16), vec3(0.602, 0.042, 0.72), 1., ORANGE);
        self.block(vec3(0., 0.746, 2.16), vec3(0.60, 0.235, 0.72), 0.90, NAVY);
        self.block(vec3(0., 0.884, 2.16), vec3(0.54, 0.055, 0.65), 0.85, STEEL);
        for i in 0..3 {
            self.block(
                vec3(0., 0.68 + i as f32 * 0.047, 2.505 - i as f32 * 0.007),
                vec3(0.30, 0.024, 0.04),
                1.,
                RUBBER,
            );
        }
    }
}

impl super::State {
    pub(crate) fn draw(&self, out: &mut Vec<Vertex>) {
        static HULL: std::sync::OnceLock<Vec<Vertex>> = std::sync::OnceLock::new();
        let mesh = HULL.get_or_init(|| {
            let mut b = Builder::default();
            b.hull();
            b.fittings();
            b.0
        });
        let q = self.attitude();
        out.extend(mesh.iter().map(|v| {
            let position = (q * Vec3::from(v.position)).to_array();
            Vertex {
                position,
                rest_position: position,
                normal: (q * Vec3::from(v.normal)).to_array(),
                ..*v
            }
        }));
    }
}
