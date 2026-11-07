//! Face-coherent metric charts prepared once for an immutable rest mesh/domain.
//! Coordinates, not shaded colors, are cached: lighting, image detail and material
//! controls stay independent of triangle density. Organ/source data are untouched.
use crate::{materials::anatomy::Domain, render::Vertex};
use bytemuck::{Pod, Zeroable};
use glam::Vec3;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct Prepared {
    pub vertex: VertexBase,
    // Two metric projections per selected guide; never interpolate unlike UVs.
    pub charts: [[f32; 4]; 3],
    pub weights: [f32; 4],
    pub last_weights_evolution: [f32; 4],
    pub evolution: [f32; 4],
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct VertexBase {
    position: [f32; 3],
    normal: [f32; 3],
    rest: [f32; 3],
    weights: [f32; 3],
}
pub(crate) fn prepare(vertices: &[Vertex], domain: &Domain) -> Vec<Prepared> {
    let mut out = Vec::with_capacity(vertices.len());
    for face in vertices.chunks_exact(3) {
        let p = face
            .iter()
            .map(|v| Vec3::from(v.rest_position))
            .sum::<Vec3>()
            / 3.;
        let mut hits = domain.hits(p);
        // A stable slot order lets adjacent faces share their identical corner
        // attributes even when the nearest-guide order swaps across the face.
        hits.sort_by_key(|h| h.segment);
        for v in face {
            let point = Vec3::from(v.rest_position);
            let blend = domain.blend_weights(point, &hits);
            let mut charts = [[0.; 4]; 3];
            let mut weights = [0.; 6];
            let mut evolution = [[0.; 2]; 3];
            for (j, h) in hits.iter().enumerate() {
                let (q, arc, _) = domain.coordinates(h.segment, point);
                charts[j] = [q[0], arc, q[1], arc];
                let projection = q[1].powi(4) / (q[0].powi(4) + q[1].powi(4)).max(1e-16);
                weights[2 * j] = blend[j] * projection;
                weights[2 * j + 1] = blend[j] * (1. - projection);
                let s = &domain.segments[h.segment];
                let ab = Vec3::from(s.b) - Vec3::from(s.a);
                let t = ((point - Vec3::from(s.a)).dot(ab) / ab.length_squared()).clamp(0., 1.);
                let age = (s.surface_age[0] + (s.surface_age[1] - s.surface_age[0]) * t).max(0.);
                let maturity = 1. - (-age / domain.evolution.maturity_years).exp();
                let growth = (s.growth[0] + (s.growth[1] - s.growth[0]) * t).max(0.);
                evolution[j] = [
                    maturity,
                    domain.evolution.young_height
                        + (domain.evolution.mature_height - domain.evolution.young_height)
                            * maturity
                        + domain.evolution.growth_response * growth / (1. + growth),
                ];
            }
            out.push(Prepared {
                vertex: VertexBase {
                    position: v.position,
                    normal: v.normal,
                    rest: v.rest_position,
                    weights: v.material_projection_weights,
                },
                charts,
                weights: [weights[0], weights[1], weights[2], weights[3]],
                last_weights_evolution: [weights[4], weights[5], evolution[0][0], evolution[0][1]],
                evolution: [
                    evolution[1][0],
                    evolution[1][1],
                    evolution[2][0],
                    evolution[2][1],
                ],
            });
        }
    }
    out
}
