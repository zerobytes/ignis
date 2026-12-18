use super::*;

// One shared vertex per crossing cell. Resolve checkerboard faces before
// contouring so a dual edge is never shared by four triangles.
impl Grid {
    pub fn extract(
        &self,
        mut d: Vec<f32>,
        scale: f32,
        pelvis: Option<&pelvic::Frame>,
        contact: &contact::Contact,
    ) -> Result<Geometry> {
        let [nx, ny, nz] = self.dims;
        let plane = nx * ny;
        let stride = [1, nx, plane];
        self.seal(&mut d, 0.);
        resolve_checkerboards(&mut d, nx, ny, 1., |i| {
            i % nx == self.mid && contact.split[i / nx]
        })?;
        let mut ids = vec![u32::MAX; 2 * plane];
        let mut points = vec![];
        let mut triangles = vec![];
        let corners = std::array::from_fn::<_, 8, _>(|k| {
            vec3((k & 1) as f32, ((k >> 1) & 1) as f32, (k >> 2) as f32)
        });
        let offset = [
            0,
            1,
            nx,
            nx + 1,
            plane,
            plane + 1,
            plane + nx,
            plane + nx + 1,
        ];
        for z in 0..nz - 1 {
            ids[z % 2 * plane..(z % 2 + 1) * plane].fill(u32::MAX);
            for y in 0..ny - 1 {
                for x in 0..nx - 1 {
                    let i = x + nx * y + plane * z;
                    let inside = d[i] <= 0.;
                    if offset.iter().all(|&o| (d[i + o] <= 0.) == inside) {
                        continue;
                    }
                    if x == 0 || y == 0 || z == 0 || x == nx - 2 || y == ny - 2 || z == nz - 2 {
                        return Err(invalid("Tissue reaches grid boundary"));
                    }
                    let mut point = Vec3::ZERO;
                    let mut count = 0.;
                    for (k, &o) in offset.iter().enumerate() {
                        for (axis, &s) in stride.iter().enumerate() {
                            let bit = 1 << axis;
                            if k & bit != 0 {
                                continue;
                            }
                            let (a, b) = (d[i + o], d[i + o + s]);
                            if (a <= 0.) != (b <= 0.) {
                                point += corners[k]
                                    .lerp(corners[k + bit], (a / (a - b)).clamp(0.01, 0.99));
                                count += 1.;
                            }
                        }
                    }
                    let v = points.len() as u32;
                    let len = ids.len();
                    ids[i % len] = v;
                    points.push(vec3(x as f32, y as f32, z as f32) + point / count);
                    for (axis, &s) in stride.iter().enumerate() {
                        if (d[i + s] <= 0.) == inside {
                            continue;
                        }
                        let a = stride[(axis + 1) % 3];
                        let b = stride[(axis + 2) % 3];
                        let (a, b) = if inside { (a, b) } else { (b, a) };
                        let [p, q, r] = [i - a, i - a - b, i - b].map(|k| ids[k % len]);
                        if [p, q, r].contains(&u32::MAX) {
                            return Err(invalid("Incomplete tissue contour"));
                        }
                        triangles.extend([[v, p, q], [v, q, r]]);
                    }
                }
            }
        }
        if points.is_empty() {
            return Err(invalid("Empty tissue contour"));
        }
        // Smooth high-frequency steps from the section tessellation. Bound
        // the total displacement against the original crossing, including
        // when the local neighbourhood is thinner than the filter radius.
        let anchors = points.clone();
        // Give the small paired folds more room to remove voxel steps.
        // Keep the same mesh connectivity and limit in all other regions.
        let limits = pelvis.filter(|f| f.has_folds()).map(|frame| {
            anchors
                .iter()
                .map(|&p| 0.35 + 0.4 * frame.fold_weight(self.origin + self.pitch * p))
                .collect::<Vec<_>>()
        });
        let mut sum = vec![(Vec3::ZERO, 0u32); points.len()];
        for _ in 0..10 {
            sum.fill((Vec3::ZERO, 0));
            for &[a, b, c] in &triangles {
                for (i, j) in [(a, b), (b, c), (c, a)] {
                    let (s, n) = &mut sum[i as usize];
                    *s += points[j as usize];
                    *n += 1;
                }
            }
            for (i, ((p, &(s, n)), &anchor)) in
                points.iter_mut().zip(&sum).zip(&anchors).enumerate()
            {
                if n == 0 {
                    return Err(invalid("Isolated tissue vertex"));
                }
                let proposal = p.lerp(s / n as f32, 0.58);
                let shift = proposal - anchor;
                *p = anchor + shift.clamp_length_max(limits.as_ref().map_or(0.35, |v| v[i]));
            }
        }
        Ok(Geometry {
            positions: points
                .into_iter()
                .map(|p| ((self.origin + p * self.pitch) * scale).into())
                .collect(),
            triangles,
            material_coordinates: None,
            material_edge: None,
        })
    }
}
