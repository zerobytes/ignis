//! Fracture density overlays on the same processed terrain field, not detached rocks.
use super::*;
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RockSurface {
    pub seed: u64,
    pub pattern: crate::rock_wall::Pattern,
    pub layer_meters: f64,
    pub block_meters: f64,
    pub relief_meters: f64,
    pub bedding_slope: f64,
    pub joint_shear: f64,
    pub wall_start_degrees: f64,
    pub wall_full_degrees: f64,
    pub resolution_meters: f64,
    pub tile_cells: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edge_wear: Option<crate::rock_wall::EdgeWear>,
    /// Keep overlapping fracture support across the wall as blocks grow.
    #[serde(default)]
    pub continuous_cover: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference_walls: Option<super::reference_walls::Settings>,
}
impl RockSurface {
    pub(super) fn validate(&self) -> Result<()> {
        self.pattern.validate()?;
        if let Some(walls) = &self.reference_walls {
            walls.validate()?;
            if !self.resolution_meters.is_finite()
                || !(0.05..=32.).contains(&self.resolution_meters)
                || !(4..=64).contains(&self.tile_cells)
            {
                return Err(invalid(
                    "Reference walls require finite resolution0.05..32m and tile_cells4..64",
                ));
            }
            return Ok(());
        }
        if self.continuous_cover && self.pattern.coverage != 1. {
            return Err(invalid(
                "continuous_cover requires pattern.coverage=1; reduce block count through layer/block size",
            ));
        }
        if let Some(wear) = &self.edge_wear {
            wear.validate()?;
        }
        if [self.layer_meters, self.block_meters]
            .iter()
            .any(|v| !v.is_finite() || !(0.1..=1000.).contains(v))
            || !self.relief_meters.is_finite()
            || !(0. ..=32.).contains(&self.relief_meters)
            || [self.bedding_slope, self.joint_shear]
                .iter()
                .any(|v| !v.is_finite() || v.abs() > 0.75)
            || !self.wall_start_degrees.is_finite()
            || !self.wall_full_degrees.is_finite()
            || self.wall_start_degrees < 0.
            || self.wall_start_degrees >= self.wall_full_degrees
            || self.wall_full_degrees > 90.
            || !self.resolution_meters.is_finite()
            || !(0.05..=32.).contains(&self.resolution_meters)
            || !(4..=64).contains(&self.tile_cells)
            || self.layer_meters.min(self.block_meters) * self.pattern.scale
                / (1.2 + 1.4 * self.pattern.density)
                < 2. * self.resolution_meters
        {
            return Err(invalid(
                "Rock surface needs positive resolvable layers/blocks, relief0..32m, ordered wall angles0..90, resolution0.05..32m, tile_cells4..64",
            ));
        }
        Ok(())
    }
    fn density(
        &self,
        p: DVec3,
        g: &Raster,
        reference: Option<&super::reference_walls::Prepared>,
    ) -> f64 {
        let (h, grad) = g.sample(p.x, p.z);
        let norm = (1. + grad[0] * grad[0] + grad[1] * grad[1]).sqrt();
        if let Some(reference) = reference {
            return reference.density(p, (h - p.y) / norm, g);
        }
        let slope = norm.recip().acos().to_degrees();
        let t = ((slope - self.wall_start_degrees)
            / (self.wall_full_degrees - self.wall_start_degrees))
            .clamp(0., 1.);
        let wall = t * t * (3. - 2. * t);
        if wall == 0.
            || self.pattern.intensity == 0.
            || self.pattern.coverage == 0.
            || self.relief_meters == 0.
        {
            return (h - p.y) / norm;
        }
        let scale = self.pattern.scale;
        let cover = if self.pattern.coverage == 1. {
            1.
        } else if self.pattern.coverage == 0. {
            0.
        } else {
            let n = 0.5
                + 0.5
                    * noise(
                        DVec3::new(p.x, 0., p.z) / (self.block_meters * scale * 4.),
                        self.seed ^ 771,
                    );
            let a = ((self.pattern.coverage - n) / 0.12 + 0.5).clamp(0., 1.);
            a * a * (3. - 2. * a)
        };
        if cover == 0. {
            return (h - p.y) / norm;
        }
        let tangent = glam::DVec2::new(grad[1], -grad[0])
            .try_normalize()
            .unwrap_or(glam::DVec2::X);
        // A frame rebuilt from each local gradient makes u jump by metres as
        // the wall turns, inventing high-frequency fractures. Continuous cover
        // uses one affine geological chart instead, independent of tessellation.
        let u = if self.continuous_cover {
            (p.x + p.z) * std::f64::consts::FRAC_1_SQRT_2 - self.joint_shear * p.y
        } else {
            tangent.x * p.x + tangent.y * p.z - self.joint_shear * p.y
        };
        let v = p.y - self.bedding_slope * p.x;
        let base = (h - p.y) / norm;
        let sampler = if self.continuous_cover {
            crate::rock_wall::continuous_plates_density
        } else {
            crate::rock_wall::plates_density
        };
        let stone = sampler(
            DVec3::new(u, v, base),
            self.seed,
            self.layer_meters * scale,
            self.block_meters * scale,
            self.relief_meters * self.pattern.intensity,
            self.pattern.density,
            self.edge_wear.as_ref(),
        );
        base + wall * cover * (stone - base)
    }
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TileWindow {
    pub minimum: [u16; 2],
    pub maximum: [u16; 2],
}
pub(super) fn compile(
    g: &Raster,
    c: &RockSurface,
    window: Option<TileWindow>,
) -> Result<(Vec<crate::meshes::Geometry>, serde_json::Value)> {
    c.validate()?;
    let step = c.resolution_meters;
    let extent = g.extent();
    let reference = c
        .reference_walls
        .as_ref()
        .map(|s| super::reference_walls::Prepared::new(s, g, c.resolution_meters))
        .transpose()?;
    let total_x = (extent[0] / step).ceil() as usize;
    let total_z = (extent[1] / step).ceil() as usize;
    let side = usize::from(c.tile_cells);
    if total_x
        .div_ceil(side)
        .saturating_mul(total_z.div_ceil(side))
        > 256
    {
        return Err(invalid(
            "Fracture publication exceeds256 local tiles; increase tile_cells/resolution or author a smaller region",
        ));
    }
    let tile_count = [total_x.div_ceil(side), total_z.div_ceil(side)];
    if let Some(w) = window
        && (0..2).any(|i| w.minimum[i] >= w.maximum[i] || usize::from(w.maximum[i]) > tile_count[i])
    {
        return Err(invalid(
            "Tile window uses nonempty min-inclusive/max-exclusive indices inside the unchanged full source grid",
        ));
    }
    let mut domains = vec![];
    let mut total_work = 0usize;
    for z in (0..total_z).step_by(side) {
        for x in (0..total_x).step_by(side) {
            if window.is_some_and(|w| {
                x / side < usize::from(w.minimum[0])
                    || x / side >= usize::from(w.maximum[0])
                    || z / side < usize::from(w.minimum[1])
                    || z / side >= usize::from(w.maximum[1])
            }) {
                continue;
            }
            let nx = side.min(total_x - x);
            let nz = side.min(total_z - z);
            let mut low = f64::INFINITY;
            let mut high = f64::NEG_INFINITY;
            let mut gradient = 1f64;
            // Sample bounds at the canonical raster vertices in/around this tile,
            // not at a coarser output grid which could miss a narrow authored peak.
            let rs = g.patch.spacing_meters;
            let w = g.width();
            let x0 = ((x as f64 * step - step) / rs).floor().max(0.) as usize;
            let x1 = (((x + nx) as f64 * step + step) / rs)
                .ceil()
                .min(f64::from(g.patch.cells[0])) as usize;
            let z0 = ((z as f64 * step - step) / rs).floor().max(0.) as usize;
            let z1 = (((z + nz) as f64 * step + step) / rs)
                .ceil()
                .min(f64::from(g.patch.cells[1])) as usize;
            for rz in z0..=z1 {
                for rx in x0..=x1 {
                    let i = rz * w + rx;
                    low = low.min(g.heights[i]);
                    high = high.max(g.heights[i]);
                    gradient = gradient
                        .max((1. + g.gradients[i][0].powi(2) + g.gradients[i][1].powi(2)).sqrt());
                }
            }
            let margin = if let Some(reference) = &reference {
                (low, high) = reference.bounds(
                    [
                        (x as f64 - 1.) * step,
                        (z as f64 - 1.) * step,
                        (x + nx + 1) as f64 * step,
                        (z + nz + 1) as f64 * step,
                    ],
                    low,
                    high,
                );
                3. * step
            } else {
                2. * c.relief_meters * c.pattern.intensity * gradient + 3. * step
            };
            let bottom = ((low - margin) / step).floor() * step;
            let top = ((high + margin) / step).ceil() * step;
            let cells = [nx + 2, ((top - bottom) / step).round() as usize, nz + 2];
            let count = cells
                .iter()
                .map(|v| v + 1)
                .try_fold(1usize, |a, b| a.checked_mul(b))
                .ok_or_else(|| invalid("Volume tile sample count overflow"))?;
            total_work = total_work.saturating_add(count);
            if count > crate::volume_terrain::MAX_POINTS || total_work > 16_000_000 {
                return Err(invalid(
                    "Fracture sample budget exceeded; coarsen resolution, reduce relief or choose a smaller authoring region",
                ));
            }
            domains.push((
                DVec3::new((x as f64 - 1.) * step, bottom, (z as f64 - 1.) * step),
                cells,
                [
                    x as f64 * step,
                    z as f64 * step,
                    (x + nx) as f64 * step,
                    (z + nz) as f64 * step,
                ],
            ));
        }
    }
    let eps = step / 128.;
    let normal = |p: DVec3| {
        let n = DVec3::new(
            c.density(p - DVec3::X * eps, g, reference.as_ref())
                - c.density(p + DVec3::X * eps, g, reference.as_ref()),
            c.density(p - DVec3::Y * eps, g, reference.as_ref())
                - c.density(p + DVec3::Y * eps, g, reference.as_ref()),
            c.density(p - DVec3::Z * eps, g, reference.as_ref())
                - c.density(p + DVec3::Z * eps, g, reference.as_ref()),
        );
        n.try_normalize().unwrap_or(DVec3::Y)
    };
    let mut output = vec![];
    let mut triangles = 0usize;
    let mut removed = 0u64;
    let tile_count = domains.len();
    for (origin, cells, owner) in domains {
        let (geometry, tile_report) = crate::rock_wall::dual::extract_density(
            |p| c.density(p, g, reference.as_ref()),
            normal,
            origin,
            cells,
            step,
            Some(owner),
        )?;
        removed += tile_report["degenerate_triangles_omitted"]
            .as_u64()
            .unwrap_or(0);
        triangles += geometry.triangles.len();
        if triangles > 1_200_000 {
            return Err(invalid(
                "Fracture publication exceeds1.2M triangles; coarsen the authoring resolution",
            ));
        }
        output.push(geometry);
    }
    Ok((
        output,
        serde_json::json!({"tiles":tile_count,"density_samples":total_work,"triangles":triangles,"degenerate_triangles_omitted":removed,"extraction":"dual_contouring_uniform_qef","manifold_guarantee":false,"sampling_interval_meters":step,"edge_wear":c.reference_walls.as_ref().map_or(c.edge_wear.as_ref(),|s|s.template.edge_wear.as_ref()),"continuous_cover":c.reference_walls.as_ref().map_or(c.continuous_cover,|s|s.template.continuous_cover),"rock_parameter_source":if c.reference_walls.is_some(){"reference_walls.template_and_placements"}else{"rocks"},"reference_wall_patches":c.reference_walls.as_ref().map_or(0,|s|s.placements.len()),"tile_window":window}),
    ))
}
