//! Static height and permeability in the wind frame. Samples are independent of
//! camera movement, vegetation LOD and the planet's moving player anchor.
use super::*;
use crate::{earthwork::Grid, meshes, planet::runtime::World};
use glam::{Vec2, Vec3};
pub(crate) const N: usize = 128;
const COARSE: usize = 32;

pub(crate) fn surfaces(
    doc: &Document,
    grids: &[Grid],
    planet: Option<&World>,
    meshes: &meshes::Document,
    botany: &[crate::botany::Recipe],
) -> Vec<[f32; 4]> {
    let mut cells = Vec::new();
    let landscape = planet.and_then(|w| {
        let e = w.environment.as_ref()?;
        Some((e, e.mist_anchor()?, &w.sampler))
    });
    for z in doc
        .zones
        .iter()
        .filter(|z| z.enabled && (!z.environmental() || sources::activity(z, &doc.automatic) > 0.))
    {
        let Some(bank) = &z.bank else { continue };
        let (s, c) = z.yaw_degrees.to_radians().sin_cos();
        let center = Vec2::new(z.center[0], z.center[2]);
        let extent = Vec2::new(
            c.abs() * z.size[0] + s.abs() * z.size[2],
            s.abs() * z.size[0] + c.abs() * z.size[2],
        ) + Vec2::splat(2. * bank.margin_m);
        let base = center - extent * 0.5;
        let step = extent / N as f32;
        let mut heights = [[0.; COARSE + 1]; COARSE + 1];
        if bank.follow_ground {
            for (j, row) in heights.iter_mut().enumerate() {
                for (i, h) in row.iter_mut().enumerate() {
                    let p = base + extent * Vec2::new(i as f32, j as f32) / COARSE as f32;
                    *h = if let Some((_, anchor, sampler)) = landscape {
                        let (unit, _) =
                            anchor.unproject(glam::DVec3::new(p.x as f64, 0., p.y as f64));
                        anchor.project(unit, sampler.height(unit)).y as f32
                    } else {
                        grids
                            .iter()
                            .find_map(|g| g.column_at(p.x, p.y).map(|k| g.column_top(k)))
                            .unwrap_or(0.)
                    };
                }
            }
        }
        let start = cells.len();
        cells.resize(start + N * N, [0.; 4]);
        let map = &mut cells[start..];
        for (index, cell) in map.iter_mut().enumerate() {
            let at = Vec2::new((index % N) as f32 + 0.5, (index / N) as f32 + 0.5);
            let uv = at * (COARSE as f32 / N as f32);
            let (x, y) = (uv.x as usize, uv.y as usize);
            let row = |j: usize| heights[j][x] + uv.fract().x * (heights[j][x + 1] - heights[j][x]);
            let ground = row(y) + (row(y + 1) - row(y)) * uv.fract().y;
            cell[0] = ground.clamp(-60000., 60000.);
            let p = base + at * step;
            let floor = ground + z.center[1] - 0.5 * z.size[1];
            for b in &doc.barriers {
                let offset = (p - Vec2::new(b.center[0], b.center[2])).abs();
                if offset.x > b.size[0] * 0.5 || offset.y > b.size[2] * 0.5 {
                    continue;
                }
                for layer in 0..3 {
                    let h = floor + (layer as f32 + 0.5) * z.size[1] / 3.;
                    if (h - b.center[1]).abs() <= b.size[1] * 0.5 {
                        cell[layer + 1] = cell[layer + 1].max(b.resistance);
                    }
                }
            }
        }
        // Rasterize porous vegetation once. A sparse stand remains permeable.
        let mut tree = |p: Vec3, scale: f32| {
            let q = (Vec2::new(p.x, p.z) - base) / step - Vec2::splat(0.5);
            let radius = (2.2 * scale).max(step.min_element() * 0.8);
            let reach = Vec2::splat(radius) / step;
            let lo = (q - reach)
                .ceil()
                .clamp(Vec2::ZERO, Vec2::splat(N as f32))
                .as_uvec2();
            let hi = (q + reach + Vec2::ONE)
                .floor()
                .clamp(Vec2::ZERO, Vec2::splat(N as f32))
                .as_uvec2();
            for j in lo.y..hi.y {
                for i in lo.x..hi.x {
                    let d = ((Vec2::new(i as f32, j as f32) - q) * step).length() / radius;
                    let cell = &mut map[j as usize * N + i as usize];
                    for l in 0..3 {
                        let h = cell[0] + z.center[1] + (l as f32 - 1.) * z.size[1] / 3. - p.y;
                        if (-0.5..18. * scale).contains(&h) {
                            let r = if h < 2. {
                                0.58 * (1. - d * 2.5)
                            } else {
                                0.48 * (1. - d)
                            };
                            cell[l + 1] = cell[l + 1].max(r);
                        }
                    }
                }
            }
        };
        if let Some((e, origin, _)) = landscape {
            for (p, scale) in e.mist_trees(origin) {
                tree(p, scale);
            }
        } else {
            for (_, roots) in grids.iter().filter_map(|g| g.backdrop.get()) {
                for &root in roots {
                    tree(root, 1.);
                }
            }
            let mut assets: std::collections::HashSet<_> =
                doc.automatic.canopy_assets.iter().cloned().collect();
            assets.extend(botany.iter().map(|b| format!("{}_wood", b.prefix)));
            for i in meshes
                .instances
                .iter()
                .filter(|i| assets.contains(&i.asset))
            {
                tree(Vec3::from(i.position), i.scale);
            }
        }
    }
    cells
}
