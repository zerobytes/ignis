//! Finite tangent-local support sampled from the exact native terrain triangles.
//! Used to seat broad static landmarks without changing the planetary source.
use super::{
    Pose, Sampler, mesh,
    residency::{self, Anchor, Request},
    runtime::Config,
};
use crate::model::{Result, invalid};
use glam::{DVec2, DVec3};

struct Triangle {
    points: [DVec3; 3],
    bounds: [DVec2; 2],
    inverse: f64,
}
pub(crate) struct Surface {
    triangles: Vec<Triangle>,
    pub range: [f64; 2],
}
impl Surface {
    pub fn new(config: &Config, anchor: Anchor, radius: f64) -> Result<Self> {
        Self::new_at(config, anchor, DVec2::ZERO, radius)
    }
    pub fn new_at(config: &Config, anchor: Anchor, center: DVec2, radius: f64) -> Result<Self> {
        let (unit, height) = anchor.unproject(DVec3::new(center.x, 0., center.y));
        let pose = anchor.transported(&config.document, unit, height)?.pose;
        let plan = residency::plan(
            &config.document,
            &Request {
                pose,
                level: config.level,
                visual_radius_meters: radius * 1.5 + 1.,
                physical_radius_meters: radius * 1.5 + 1.,
            },
        )?;
        if plan.visual.len() * (usize::from(config.subdivisions) + 1).pow(2) > 2_000_000 {
            return Err(invalid(
                "Landmark support exceeds the native2M terrain vertex budget",
            ));
        }
        let sampler = Sampler::new(&config.document)?;
        let mut out = Self {
            triangles: Vec::new(),
            range: [f64::INFINITY, f64::NEG_INFINITY],
        };
        for tile in plan.visual {
            let tile_center = tile.direction([0.5, 0.5]);
            let pose = Pose {
                direction: tile_center.to_array(),
                forward: if tile_center.z.abs() < 0.9 {
                    DVec3::Z
                } else {
                    DVec3::X
                }
                .to_array(),
                altitude_meters: sampler.height(tile_center),
            };
            let source = Anchor::new(&config.document, pose)?;
            let compiled = mesh::compile_prepared(
                &config.document,
                &tile.area(config.subdivisions),
                &mesh::Projection::Surface { pose },
                &sampler,
            )?;
            let positions: Vec<_> = compiled
                .geometry
                .positions
                .iter()
                .map(|p| source.point_in(anchor, DVec3::from(p.map(f64::from))))
                .collect();
            for t in &compiled.geometry.triangles {
                let points = t.map(|i| positions[i as usize]);
                // Clipping gives an exact support-height envelope over the
                // requested square, even when source vertices lie far outside it.
                let mut polygon = points.to_vec();
                for (axis, sign) in [(0, 1.), (0, -1.), (2, 1.), (2, -1.)] {
                    let mut clipped = Vec::new();
                    for i in 0..polygon.len() {
                        let a = polygon[i];
                        let b = polygon[(i + 1) % polygon.len()];
                        let origin = if axis == 0 { center.x } else { center.y };
                        let da = radius - sign * (a[axis] - origin);
                        let db = radius - sign * (b[axis] - origin);
                        if da >= 0. {
                            clipped.push(a);
                        }
                        if (da >= 0.) != (db >= 0.) {
                            clipped.push(a.lerp(b, da / (da - db)));
                        }
                    }
                    polygon = clipped;
                }
                if polygon.is_empty() {
                    continue;
                }
                let [a, b, c] = points;
                let determinant = (b.z - c.z) * (a.x - c.x) + (c.x - b.x) * (a.z - c.z);
                if determinant.abs() < 1e-16 {
                    continue;
                }
                for p in polygon {
                    out.range[0] = out.range[0].min(p.y);
                    out.range[1] = out.range[1].max(p.y);
                }
                let xz = points.map(|p| DVec2::new(p.x, p.z));
                out.triangles.push(Triangle {
                    points,
                    bounds: [xz[0].min(xz[1]).min(xz[2]), xz[0].max(xz[1]).max(xz[2])],
                    inverse: determinant.recip(),
                });
            }
        }
        if out.triangles.is_empty() {
            return Err(invalid("Landmark has no native terrain support"));
        }
        Ok(out)
    }
    pub fn max_slope(&self) -> f64 {
        self.triangles
            .iter()
            .map(|t| {
                let [a, b, c] = t.points;
                let n = (b - a).cross(c - a);
                n.x.hypot(n.z) / n.y.abs()
            })
            .fold(0., f64::max)
    }
    pub fn height(&self, p: DVec2) -> Result<f64> {
        for t in &self.triangles {
            if p.cmplt(t.bounds[0] - DVec2::splat(1e-6)).any()
                || p.cmpgt(t.bounds[1] + DVec2::splat(1e-6)).any()
            {
                continue;
            }
            let [a, b, c] = t.points;
            let x = ((b.z - c.z) * (p.x - c.x) + (c.x - b.x) * (p.y - c.z)) * t.inverse;
            let y = ((c.z - a.z) * (p.x - c.x) + (a.x - c.x) * (p.y - c.z)) * t.inverse;
            let z = 1. - x - y;
            if x >= -1e-7 && y >= -1e-7 && z >= -1e-7 {
                return Ok(x * a.y + y * b.y + z * c.y);
            }
        }
        Err(invalid(
            "Landmark base is outside its native terrain support",
        ))
    }
}
