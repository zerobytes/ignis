//! Transient geometry for the survey craft and its terrain-following footprint.
//! Shares the dynamic vertex stream with the site, never its colliders.
use super::*;
use crate::{render::Vertex, render_earthwork::Chunk};
use std::f32::consts::TAU;

#[derive(Clone, Copy)]
struct Paint([f32; 3], bool);
const INK: Paint = Paint([0.023, 0.049, 0.074], false);
const STEEL: Paint = Paint([0.114, 0.209, 0.246], false);
const BONE: Paint = Paint([0.77, 0.83, 0.77], false);
const BRASS: Paint = Paint([0.79, 0.36, 0.082], false);

struct Mesh(Vec<Vertex>);

fn radial(angle: f32, r: f32, y: f32) -> Vec3 {
    Vec3::new(angle.cos() * r, y, angle.sin() * r)
}

impl Mesh {
    fn tri(&mut self, a: Vec3, b: Vec3, c: Vec3, paint: Paint) {
        let normal = (b - a).cross(c - a).normalize_or_zero().to_array();
        for p in [a, b, c] {
            self.0.push(Vertex {
                position: p.to_array(),
                normal,
                color: paint.0,
                rest_position: p.to_array(),
                material: 0,
                material_projection_weights: if paint.1 { [-3., 0., 0.] } else { [0.; 3] },
            });
        }
    }

    fn quad(&mut self, a: Vec3, b: Vec3, c: Vec3, d: Vec3, paint: Paint) {
        self.tri(a, b, c, paint);
        self.tri(a, c, d, paint);
    }

    // Revolve a closed radial section, leaving space between the vanes.
    fn shell(
        &mut self,
        centre: Vec3,
        start: f32,
        sweep: f32,
        steps: usize,
        section: &[(f32, f32, Paint)],
    ) {
        let point = |i: usize, j: usize| {
            let (r, h, _) = section[j % section.len()];
            centre + radial(start + sweep * i as f32 / steps as f32, r, h)
        };
        for (j, &(_, _, paint)) in section.iter().enumerate() {
            for i in 0..steps {
                self.quad(
                    point(i, j),
                    point(i + 1, j),
                    point(i + 1, j + 1),
                    point(i, j + 1),
                    paint,
                );
            }
        }
        if sweep < TAU {
            for j in 1..section.len() - 1 {
                self.tri(point(0, 0), point(0, j + 1), point(0, j), STEEL);
                self.tri(point(steps, 0), point(steps, j), point(steps, j + 1), STEEL);
            }
        }
    }

    fn crystal(&mut self, centre: Vec3, r: f32, h: f32, paint: Paint) {
        for i in 0..6 {
            let p = |j| centre + radial(j as f32 * TAU / 6., r, 0.);
            self.tri(centre + Vec3::Y * h, p(i + 1), p(i), paint);
            self.tri(centre - Vec3::Y * h, p(i), p(i + 1), paint);
        }
    }
}

impl Iris {
    pub(in super::super) fn draw(&self, service: &Service, frame: &mut RenderFrame) {
        let sim = &service.engine.simulation;
        let grid = &sim.earthwork.grids[self.site];
        let time = sim.tick as f32 * FIXED_DT;
        let working = self.beam != Beam::Idle;
        let light = if self.beam == Beam::Raise {
            Paint([1., 0.45, 0.035], true)
        } else {
            Paint([0.015, 0.88, 1.], true)
        };
        let core = Paint([0.83, 1., 1.], true);
        let mut mesh = Mesh(Vec::with_capacity(6000));
        let centre = Vec3::new(
            self.position.x,
            self.altitude + 0.14 * (time * 2.).sin(),
            self.position.y,
        );
        mesh.shell(
            centre,
            0.,
            TAU,
            32,
            &[
                (0.31, 0.33, BRASS),
                (0.46, 0.36, STEEL),
                (0.87, 0.14, INK),
                (0.91, 0.02, light),
                (0.91, -0.06, INK),
                (0.53, -0.38, BRASS),
                (0.36, -0.47, light),
                (0.27, -0.47, INK),
            ],
        );
        mesh.crystal(centre, 0.32, 0.85, light);
        let phase = time * 0.34;
        for i in 0..6 {
            let a = phase + i as f32 * TAU / 6.;
            mesh.shell(
                centre,
                a,
                0.87,
                6,
                &[
                    (1.02, 0.15, INK),
                    (1.18, 0.38, BONE),
                    (1.52, 0.27, BONE),
                    (1.96, 0.03, STEEL),
                    (2., -0.05, light),
                    (1.95, -0.105, INK),
                    (1.42, -0.28, STEEL),
                    (1.07, -0.18, INK),
                ],
            );
            mesh.shell(
                centre,
                a + 0.34,
                0.18,
                2,
                &[
                    (1.17, 0.395, BRASS),
                    (1.53, 0.29, BRASS),
                    (1.86, 0.1, INK),
                    (1.18, 0.28, INK),
                ],
            );
            let pod = centre + radial(a - 0.09, 1.67, 0.18 * (2. * time + i as f32).sin());
            mesh.crystal(pod, 0.134, 0.47, BRASS);
            mesh.crystal(pod, 0.157, 0.19, light);
        }
        for i in 0..3 {
            mesh.shell(
                centre,
                i as f32 * TAU / 3. - phase * 2.,
                1.72,
                12,
                &[
                    (0.64, -0.55, STEEL),
                    (1.16, -0.39, light),
                    (1.12, -0.48, INK),
                    (0.76, -0.67, INK),
                ],
            );
        }

        // Conform the guide to both banks and the current water level.
        let rim = |i: usize, r: f32| {
            let offset = radial(i as f32 * TAU / 120., r, 0.);
            let p = self.position + Vec2::new(offset.x, offset.z);
            Vec3::new(p.x, surface(grid, p) + 0.14, p.y)
        };
        for i in 0..120 {
            if i % 10 == 9 {
                continue;
            }
            let w = if i % 10 == 0 { 0.19 } else { 0.04 };
            mesh.quad(
                rim(i, self.radius - w),
                rim(i + 1, self.radius - w),
                rim(i + 1, self.radius + 0.04),
                rim(i, self.radius + 0.04),
                light,
            );
        }
        let mut anchor = centre;
        anchor.y = surface(grid, self.position) + 0.12;
        mesh.crystal(anchor, 0.19, 0.25, core);
        if working {
            for i in 0..3 {
                let strand = |j: usize| {
                    let u = j as f32 / 24.;
                    let a = time * 4. + u * 5. + TAU * i as f32 / 3.;
                    anchor.lerp(centre, u)
                        + radial(a, 0.21 + (1. - u).powi(4) * self.radius * 0.76, 0.)
                };
                for j in 0..24 {
                    let a = strand(j);
                    let b = strand(j + 1);
                    let w = Vec3::new((b - a).z, 0., (a - b).x).normalize_or_zero() * 0.033;
                    mesh.quad(a - w, b - w, b + w, a + w, light);
                }
            }
            for i in 0..32 {
                let u = (i as f32 / 32. + time * 0.61).fract();
                let u = if self.beam == Beam::Raise { 1. - u } else { u };
                let p = anchor.lerp(centre, u)
                    + radial(
                        i as f32 * 2.4 + time,
                        0.14 + (1. - u) * self.radius * 0.52,
                        0.,
                    );
                mesh.crystal(p, 0.052, 0.11, light);
            }
            mesh.crystal(
                anchor.lerp(centre, 0.5),
                0.12,
                centre.distance(anchor) * 0.56,
                core,
            );
        }
        frame.earthwork.push(Chunk {
            key: 1 << 58,
            revision: e::drawn::next_revision(),
            level: 0,
            centre,
            vertices: Arc::new(mesh.0),
        });
    }
}
