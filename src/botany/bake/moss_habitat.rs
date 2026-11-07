//! Optional bake-only ray queries; no habitat work runs during rendering.
use super::*;
use rapier3d::{
    na::{Point3, Vector3},
    parry::{
        query::{Ray, RayCast},
        shape::TriMesh,
    },
};

pub(super) struct Habitat {
    wood: Option<TriMesh>,
    foliage: Option<TriMesh>,
    reach: f32,
}
impl Habitat {
    pub fn new(
        wood: &Builder,
        foliage: &Builder,
        config: &super::super::moss_habitat::Habitat,
    ) -> Result<Self> {
        let build = |builder: &Builder| -> Result<Option<TriMesh>> {
            if !config.self_shading || builder.triangles.is_empty() {
                return Ok(None);
            }
            let points = builder
                .positions
                .iter()
                .map(|p| Point3::new(p[0], p[1], p[2]))
                .collect();
            Ok(Some(
                TriMesh::new(points, builder.triangles.clone())
                    .map_err(|e| invalid(e.to_string()))?,
            ))
        };
        let mut lo = DVec3::splat(f64::INFINITY);
        let mut hi = DVec3::splat(f64::NEG_INFINITY);
        for p in wood.positions.iter().chain(&foliage.positions) {
            let p = DVec3::from_array(p.map(f64::from));
            lo = lo.min(p);
            hi = hi.max(p);
        }
        let reach = ((hi - lo).length() * 2.).max(1.) as f32;
        if !reach.is_finite() {
            return Err(invalid("Moss habitat ray extent is not finite"));
        }
        Ok(Self {
            wood: build(wood)?,
            foliage: build(foliage)?,
            reach,
        })
    }
    pub fn visibility(&self, p: DVec3, n: DVec3, direction: DVec3, opacity: f64) -> f64 {
        if self.wood.is_none() && self.foliage.is_none() {
            return 1.;
        }
        let bias = p.abs().max_element().max(1.) * f64::from(f32::EPSILON) * 16. + 0.0001;
        let origin = p + n * bias + direction * bias;
        let ray = Ray::new(
            Point3::new(origin.x as f32, origin.y as f32, origin.z as f32),
            Vector3::new(direction.x as f32, direction.y as f32, direction.z as f32),
        );
        if self
            .wood
            .as_ref()
            .is_some_and(|b| b.cast_local_ray(&ray, self.reach, true).is_some())
        {
            return 0.;
        }
        if self
            .foliage
            .as_ref()
            .is_some_and(|b| b.cast_local_ray(&ray, self.reach, true).is_some())
        {
            1. - opacity
        } else {
            1.
        }
    }
}
