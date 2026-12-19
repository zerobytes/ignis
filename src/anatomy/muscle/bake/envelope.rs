//! Continuous envelope study in the unposed anatomical frame. The field
//! unites compartment sections, skeletal landmarks and cavity volumes.
mod arm;
mod contour;
mod extremities;
pub(super) mod measure;
mod pelvic;
mod shoulder;
mod tissue;
use super::*;
use crate::materials::dermis::Dermis;
use glam::{Mat3, UVec3};

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Envelope {
    /// Fascia thickness in mm, 0.5..5 at reference stature 1.8 m.
    fascia_mm: f32,
    /// Subcutaneous layer at reference stature, 0..22 mm.
    fat_mm: f32,
    /// Fat multipliers by bundle region, 0..2.
    fat_regions: BTreeMap<String, f32>,
    /// Additional surface diffusion, 0..1.
    smoothing: f32,
    /// Fraction of local muscle excursion transmitted to the surface.
    coupling: f32,
    /// Sliding along the long axis of a contracting compartment.
    slide: f32,
    /// Strength of the inner elbow and knee compression fold.
    folds: f32,
    /// Local muscular landmarks, from soft (0) to pronounced (1).
    #[schemars(range(min = 0., max = 1.))]
    definition: f32,
    /// Paired soft tissue supported by the chest, independent of pectoral mass.
    bust: Option<Bust>,
    /// Additional tapered ear reach in mm at reference stature and unit skull scale.
    #[schemars(range(min = 0., max = 65.))]
    ear_tip_mm: f32,
    /// Optional stylized external anatomy of an adult in the pelvic frame.
    adult_pelvis: Option<AdultPelvis>,
    /// Omit for a pearl-coloured connective tissue surface.
    skin: Option<Dermis>,
}

impl Default for Envelope {
    fn default() -> Self {
        Self {
            fascia_mm: 2.,
            fat_mm: 6.,
            fat_regions: BTreeMap::new(),
            smoothing: 0.5,
            coupling: 0.72,
            slide: 0.32,
            folds: 0.62,
            definition: 0.43,
            bust: None,
            ear_tip_mm: 0.,
            adult_pelvis: None,
            skin: None,
        }
    }
}

impl Envelope {
    pub(in crate::anatomy::muscle) fn validate(&self, bundles: &[Bundle]) -> Result<()> {
        if let Some(bust) = &self.bust {
            bust.validate()?;
        }
        if !(0.0..=65.).contains(&self.ear_tip_mm) {
            return Err(invalid("Ear tip reach must be 0..65 mm"));
        }
        if let Some(p) = &self.adult_pelvis {
            p.validate()?;
        }
        if !(0.5..=5.).contains(&self.fascia_mm)
            || !(0.0..=22.).contains(&self.fat_mm)
            || !(0.0..=1.).contains(&self.smoothing)
            || [self.coupling, self.slide, self.folds, self.definition]
                .iter()
                .any(|v| !(0.0..=1.).contains(v))
            || self
                .fat_regions
                .iter()
                .any(|(name, v)| !bundles.iter().any(|b| b.zone == name) || !(0.0..=2.).contains(v))
        {
            return Err(invalid(
                "Invalid tissue thickness, fat region, smoothing or coupling",
            ));
        }
        Ok(())
    }
    fn adipose_mm(&self, region: &str) -> f32 {
        let pad = self
            .fat_regions
            .get(region)
            .copied()
            .unwrap_or(match region {
                "hand" | "foot" => 0.20,
                "face" => 0.47,
                "leg" | "forearm" => 0.65,
                "pelvis" => 1.35,
                _ => 1.,
            });
        self.fat_mm * pad
    }
    // Fraction of fine anatomical relief carried through the regional
    // cushion. The same response damps excursions in the moving surface.
    fn transmission(&self, settings: &Settings, zone: &str) -> f32 {
        let development = Settings::development(settings.regional_volume(zone));
        let contrast = sections::smooth(self.definition / 0.8);
        let exposure = contrast + (1. - contrast) * 0.45 * development;
        let cover = sections::smooth((self.adipose_mm(zone) - 8.) / 16.);
        0.14 + 0.86 * exposure * (1. - 0.82 * cover)
    }

    fn thickness(&self, region: &str) -> f32 {
        (self.fascia_mm + self.adipose_mm(region) + if self.skin.is_some() { 1.5 } else { 0. })
            / 1800.
    }
}

const DX: f32 = 0.0024;
const LO: Vec3 = Vec3::new(-0.36, -0.06, -0.2448);
const NX: usize = 301;
const NY: usize = 490;
const NZ: usize = 181;
const STRIDE: [usize; 3] = [1, NX, NX * NY];
const LEN: usize = NX * NY * NZ;

struct Grid {
    field: Vec<f32>,
    joint: Vec<u8>,
}
fn index(x: usize, y: usize, z: usize) -> usize {
    x + NX * (y + NY * z)
}

impl Grid {
    fn new() -> Self {
        Self {
            field: vec![-3. * DX; LEN],
            joint: vec![0; LEN],
        }
    }
    fn ellipsoid(&mut self, centre: Vec3, axes: Mat3, owner: usize) {
        let extent =
            axes.x_axis.abs() + axes.y_axis.abs() + axes.z_axis.abs() + Vec3::splat(2. * DX);
        let node = |p: Vec3| {
            ((p - LO) / DX)
                .max(Vec3::ZERO)
                .ceil()
                .as_uvec3()
                .min(UVec3::new(NX as u32, NY as u32, NZ as u32))
        };
        let l = node(centre - extent);
        let h = node(centre + extent);
        let inv = axes.inverse();
        let unit = axes
            .x_axis
            .length()
            .min(axes.y_axis.length())
            .min(axes.z_axis.length());
        let step = inv.x_axis * DX;
        for z in l.z..h.z {
            for y in l.y..h.y {
                let p0 = inv * (LO + vec3(l.x as f32, y as f32, z as f32) * DX - centre);
                for x in l.x..h.x {
                    let d = (1. - (p0 + step * (x - l.x) as f32).length()) * unit;
                    let i = index(x as usize, y as usize, z as usize);
                    if d > self.field[i] {
                        self.field[i] = d;
                        self.joint[i] = owner as u8;
                    }
                }
            }
        }
    }
    fn oval(&mut self, p: Vec3, r: Vec3, j: usize) {
        self.ellipsoid(p, Mat3::from_diagonal(r), j);
    }
    // Fuse small spaces between the anatomical primitives before meshing.
    // Smooth the field, not just the extracted triangles. Keep the sign
    // boundary at least one cell away from the exterior of the domain.
    fn soften(&mut self, strength: f32) {
        let mut target = self.field.clone();
        for d in STRIDE {
            for i in 2 * d..LEN - 2 * d {
                let v = &self.field;
                target[i] = v[i]
                    + strength
                        * ((v[i - 2 * d] + v[i + 2 * d] + 4. * (v[i - d] + v[i + d]) + 6. * v[i])
                            / 16.
                            - v[i]);
            }
            std::mem::swap(&mut self.field, &mut target);
        }
    }

    // Recover the web spaces after smoothing the coarse hand and foot.
    // Keep each distal capsule attached to its own articulated phalanx.
    fn digits(&mut self, body: &Body, base: Joint, hand: bool, env: &Envelope, size: f32) {
        let root = body.at(base);
        let bounds = if hand {
            vec3(0.052, 0.118, 0.076) * size
        } else {
            vec3(0.051, 0.068, 0.124)
        };
        let node = |p: Vec3| {
            ((p - LO) / DX)
                .max(Vec3::ZERO)
                .as_uvec3()
                .min(UVec3::new(NX as u32, NY as u32, NZ as u32))
        };
        let low = node(root - bounds);
        let high = node(root + bounds);
        let segments: Vec<_> = body.digits.iter().filter(|p| p.base == base).collect();
        let cushion = (env.thickness(if hand { "hand" } else { "foot" }) * 0.18).min(0.0012);
        for z in low.z..high.z {
            for y in low.y..high.y {
                for x in low.x..high.x {
                    let point = LO + vec3(x as f32, y as f32, z as f32) * DX;
                    let local = (point - root) / size;
                    let lateral = local.x * root.x.signum();
                    let along = if hand { -local.y } else { -local.z };
                    let web = if hand {
                        0.059
                            - 0.022 * sections::smooth((lateral - 0.020) / 0.010)
                            - 0.006 * sections::smooth((-lateral - 0.002) / 0.014)
                    } else {
                        0.076
                    };
                    let transition = if hand { 0.018 } else { 0.025 };
                    // Only carve across the distal foot. A box ending above the
                    // ankle used to cut a horizontal ledge into the shin.
                    let foot = if hand {
                        1.
                    } else {
                        sections::smooth((0.047 - point.y) / 0.013)
                    };
                    let fade = 1. - foot * (1. - sections::smooth((web - along) / transition));
                    if fade >= 1. {
                        continue;
                    }
                    if hand && lateral < -0.049 {
                        continue;
                    }
                    let i = index(x as usize, y as usize, z as usize);
                    let mut nearest = [f32::NEG_INFINITY; 5];
                    let mut best = f32::NEG_INFINITY;
                    let mut owner = 0;
                    for &seg in &segments {
                        let a = body.at(seg.joint);
                        let axis = seg.end - a;
                        // Continue the proximal axis into the palm, with
                        // increasing thickness at the knuckle or ball.
                        let limit = if seg.segment == 1 {
                            -transition * size / axis.length()
                        } else {
                            0.
                        };
                        let t = ((point - a).dot(axis) / axis.length_squared()).clamp(limit, 1.);
                        let tip = (seg.segment - 1) as f32 + t;
                        let width = if seg.finger == 0 {
                            0.0054
                        } else if seg.finger == 4 {
                            0.00415
                        } else {
                            0.00485
                        };
                        let radius = if hand {
                            size * (extremities::radius(seg.finger, tip) + cushion + fade * 0.0025)
                        } else {
                            (width + cushion) * (1. - 0.05 * tip.max(0.)) + fade * 0.007
                        };
                        let delta = point - (a + axis * t);
                        let d = radius
                            - vec3(
                                delta.x,
                                delta.y * if hand { 1. } else { 0.76 },
                                delta.z * if hand { 0.98 } else { 1. },
                            )
                            .length();
                        nearest[seg.finger] = nearest[seg.finger].max(d);
                        if d > best {
                            owner = seg.joint;
                            best = d;
                        }
                    }
                    // Force one outside grid sample between neighbouring
                    // digits even when their padding exceeds the gap.
                    let mut second = f32::NEG_INFINITY;
                    let mut found = false;
                    for d in nearest {
                        if !found && d == best {
                            found = true;
                        } else {
                            second = second.max(d);
                        }
                    }
                    // Even corner-adjacent positive samples share a dual cell.
                    // Leave half the voxel diagonal on each side of the bisector.
                    let margin = 0.88 * DX;
                    let gap = (best - second) * 0.5 - margin + 0.014 * fade;
                    let shape = best.min(gap);
                    let palm = self.field[i];
                    if fade < 0.5 {
                        self.joint[i] = owner as u8;
                    }
                    // Blending signed fields avoids a planar cut across
                    // the roots and allows a separate web on either side.
                    self.field[i] = shape + (palm - shape) * fade;
                }
            }
        }
    }
    fn mesh(
        &self,
        softness: f32,
        scale: f32,
        body: &Body,
        hand_scale: f32,
        folds: Option<(&AdultPelvis, Vec3)>,
    ) -> Result<(Geometry, Vec<Weight>)> {
        // One dual vertex at the mean crossing of each non-uniform cell.
        // Edges from the low corner own their quad. Reverse winding on entry.
        let mut ids = vec![u32::MAX; LEN];
        let mut vertices = vec![];
        let mut owners = vec![];
        let mut triangles = vec![];
        let [dx, dy, dz] = STRIDE;
        let offsets = [0, dx, dy, dx + dy, dz, dx + dz, dy + dz, dx + dy + dz];
        let corners = std::array::from_fn::<_, 8, _>(|k| {
            vec3((k & 1) as f32, ((k >> 1) & 1) as f32, (k >> 2) as f32)
        });
        for z in 0..NZ - 1 {
            for y in 0..NY - 1 {
                for x in 0..NX - 1 {
                    let i = index(x, y, z);
                    let inside = self.field[i] > 0.;
                    if offsets.iter().all(|&j| (self.field[i + j] > 0.) == inside) {
                        continue;
                    }
                    if x == 0 || y == 0 || z == 0 || x == NX - 2 || y == NY - 2 || z == NZ - 2 {
                        return Err(invalid("Envelope exceeded the normalized body grid"));
                    }
                    let mut point = Vec3::ZERO;
                    let mut count = 0.;
                    let mut owner = i;
                    for k in 0..8 {
                        let j = i + offsets[k];
                        if self.field[j] > self.field[owner] {
                            owner = j;
                        }
                        for (axis, &d) in STRIDE.iter().enumerate() {
                            let bit = 1 << axis;
                            if k & bit != 0 {
                                continue;
                            }
                            let (a, b) = (self.field[j], self.field[j + d]);
                            if (a > 0.) != (b > 0.) {
                                point += corners[k].lerp(corners[k + bit], a / (a - b));
                                count += 1.;
                            }
                        }
                    }
                    let v = vertices.len() as u32;
                    ids[i] = v;
                    vertices.push(LO + (vec3(x as f32, y as f32, z as f32) + point / count) * DX);
                    owners.push(self.joint[owner]);
                    for axis in 0..3 {
                        if (self.field[i + STRIDE[axis]] > 0.) == inside {
                            continue;
                        }
                        let a = STRIDE[(axis + 1) % 3];
                        let b = STRIDE[(axis + 2) % 3];
                        let (a, b) = if inside { (a, b) } else { (b, a) };
                        let (m, n, o) = (ids[i - a], ids[i - a - b], ids[i - b]);
                        if [m, n, o].contains(&u32::MAX) {
                            return Err(invalid("Incomplete envelope cell"));
                        }
                        triangles.extend([[v, m, n], [v, n, o]]);
                    }
                }
            }
        }
        drop(ids);
        let mut hand =
            extremities::refine(&mut vertices, &mut triangles, &mut owners, body, hand_scale);
        let mut links = vec![vec![]; vertices.len()];
        for &[a, b, c] in &triangles {
            for (i, j) in [(a, b), (b, c), (c, a)] {
                links[i as usize].push(j as usize);
            }
        }
        // Only the outside is rendered. An interior air pocket can shrink
        // to a single point under smoothing, so discard disjoint shells
        // before diffusion, by connectivity rather than by triangle area.
        let root = vertices
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.y.total_cmp(&b.1.y))
            .ok_or_else(|| invalid("Empty tissue envelope"))?
            .0;
        let mut keep = vec![false; vertices.len()];
        let mut stack = vec![root];
        keep[root] = true;
        while let Some(i) = stack.pop() {
            for &j in &links[i] {
                if !keep[j] {
                    keep[j] = true;
                    stack.push(j);
                }
            }
        }
        let mut remap = vec![0u32; vertices.len()];
        let mut total = 0;
        for (i, &used) in keep.iter().enumerate() {
            if used {
                remap[i] = total;
                total += 1;
            }
        }
        let compact = |i: usize| remap[i] as usize;
        for i in 0..keep.len() {
            if keep[i] {
                vertices[compact(i)] = vertices[i];
                owners[compact(i)] = owners[i];
                hand[compact(i)] = hand[i];
                let mut adjacent = std::mem::take(&mut links[i]);
                for k in &mut adjacent {
                    *k = compact(*k);
                }
                links[compact(i)] = adjacent;
            }
        }
        vertices.truncate(total as usize);
        owners.truncate(total as usize);
        links.truncate(total as usize);
        triangles.retain(|t| keep[t[0] as usize]);
        for tri in &mut triangles {
            *tri = tri.map(|v| remap[v as usize]);
        }
        let original = vertices.clone();
        let mut weights: Vec<_> = owners
            .into_iter()
            .map(|j| Weight {
                joints: [j, 0, 0, 0],
                weights: [1., 0., 0., 0.],
                extra: None,
            })
            .collect();
        // Limit the high number of whole-body smoothing passes over
        // folds only a few grid cells wide. Keep weight diffusion intact.
        let local_detail = folds.map(|(shape, origin)| {
            let units = 1800. / shape.scale.unwrap_or(1.);
            original
                .iter()
                .map(|&p| shape.fold_weight((p - origin) * units))
                .collect::<Vec<_>>()
        });
        let rounds = 5 + (softness * 19.) as usize;
        for iter in 0..rounds.max(30) {
            let prev = vertices.clone();
            let old = weights.clone();
            let mut bucket = [0f32; MAX_BONES];
            let mut touched = Vec::new();
            for (i, neighbours) in links.iter().enumerate() {
                let mut centre = Vec3::ZERO;
                for &j in neighbours.iter().chain(std::iter::once(&i)) {
                    centre += prev[j];
                    for (joint, w) in old[j].influences().filter(|(_, w)| *w > 0.) {
                        let amount = &mut bucket[joint as usize];
                        if *amount == 0. {
                            touched.push(joint);
                        }
                        *amount += w;
                    }
                }
                if iter < rounds {
                    let amount = if hand[i] {
                        0.32
                    } else if (prev[i].x.abs() > 0.155 && prev[i].y < 0.46) || prev[i].y < 0.04 {
                        0.075
                    } else {
                        0.45
                    };
                    let amount = amount * local_detail.as_ref().map_or(1., |d| 1. - 0.76 * d[i]);
                    vertices[i] = prev[i]
                        .lerp(centre / (neighbours.len() + 1) as f32, amount)
                        .lerp(original[i], 0.008);
                }
                touched
                    .sort_unstable_by(|&a, &b| bucket[b as usize].total_cmp(&bucket[a as usize]));
                let sum = touched
                    .iter()
                    .take(4)
                    .map(|&j| bucket[j as usize])
                    .sum::<f32>();
                weights[i].weights = [0.; 4];
                for (k, &j) in touched.iter().take(4).enumerate() {
                    weights[i].joints[k] = j;
                    weights[i].weights[k] = bucket[j as usize] / sum;
                }
                for j in touched.drain(..) {
                    bucket[j as usize] = 0.;
                }
            }
        }
        let positions = vertices.into_iter().map(|p| (p * scale).into()).collect();
        Ok((
            Geometry {
                positions,
                triangles,
                material_coordinates: None,
                material_edge: None,
            },
            weights,
        ))
    }
}

// Anatomical cavities fill the rib cage and pelvis. Radial sweeps close
// the deep space between muscle compartments, including the palms and feet.
fn foundation(grid: &mut Grid, body: &Body, env: &Envelope, recipe: &Recipe) {
    let p = |name: &str| body.pivots.iter().position(|j| j.name == name).unwrap();
    let h = recipe.hip_ratio;
    let hip = recipe.pelvis_ratio * 0.5;
    let chest = recipe.shoulder_ratio * 0.5;
    for i in 0..=28 {
        let t = i as f32 / 28.;
        let y = h - 0.032 + (0.815 - h + 0.032) * t;
        let w = if y < h + 0.057 {
            hip * 1.42
        } else {
            (hip * 1.38).min(chest * 0.83)
        };
        let u = ((y - h - 0.078) / (0.738 - h - 0.078)).clamp(0., 1.);
        let width = w + (chest * 0.87 - w) * u;
        let rad = (1. - 0.15 * ((y - 0.793) / 0.030).clamp(0., 1.)) * width;
        let spine = if y < h {
            0
        } else if y < 0.658 {
            ((y - h) / (0.658 - h) * 5.).round() as usize
        } else {
            5 + ((y - 0.658) / 0.179 * 12.).round() as usize
        };
        let pad = env.thickness(if y < h + 0.045 {
            "pelvis"
        } else if y < 0.68 {
            "abdomen"
        } else {
            "thorax"
        });
        grid.oval(
            vec3(0., y, -0.005),
            vec3(rad + pad, 0.037, 0.058 + u * 0.009 + pad),
            spine,
        );
    }
    let head = p("skull");
    let skull = body.at(head);
    grid.oval(
        skull + Vec3::Y * 0.035,
        vec3(0.045, 0.056, 0.052) * recipe.skull_scale,
        head,
    );
    grid.oval(
        skull + vec3(0., -0.010, -0.030) * recipe.skull_scale,
        vec3(0.036, 0.031, 0.032) * recipe.skull_scale,
        p("mandible"),
    );
    // Simplified brow, closed eye volumes, nose bridge, tip and ears.
    let skull_point = |x, y, z| skull + vec3(x, y, z) * recipe.skull_scale;
    for d in [-1., 1.] {
        for (centre, radii) in [
            (
                skull_point(d * 0.018, 0.018, -0.051),
                vec3(0.014, 0.011, 0.010),
            ),
            (
                skull_point(d * 0.019, 0.031, -0.050),
                vec3(0.020, 0.008, 0.013),
            ),
            (
                skull_point(d * 0.022, -0.001, -0.044),
                vec3(0.016, 0.018, 0.013),
            ),
            (skull_point(d * 0.046, 0.005, 0.), vec3(0.008, 0.018, 0.010)),
            (
                skull_point(d * 0.007, -0.004, -0.062),
                vec3(0.005, 0.005, 0.006),
            ),
        ] {
            grid.oval(centre, radii * recipe.skull_scale, head);
        }
    }
    grid.oval(
        skull_point(0., 0.012, -0.059),
        vec3(0.0065, 0.022, 0.010) * recipe.skull_scale,
        head,
    );
    grid.oval(
        skull_point(0., -0.002, -0.064),
        vec3(0.008, 0.007, 0.009) * recipe.skull_scale,
        head,
    );
    for j in 17..=24 {
        grid.oval(body.at(j) - Vec3::Z * 0.009, vec3(0.029, 0.035, 0.032), j);
    }
    for (leg, arm) in body.supports.iter().zip(&body.arms) {
        for (a, b, r0, r1, zone) in [
            (leg.upper, leg.lower, 0.043, 0.022, "thigh"),
            (leg.lower, leg.end, 0.024, 0.013, "leg"),
            (arm.upper, arm.lower, 0.027, 0.019, "arm"),
            (arm.lower, arm.wrist, 0.021, 0.012, "forearm"),
        ] {
            for i in 0..=20 {
                let t = i as f32 / 20.;
                let r = r0 + (r1 - r0) * t + env.thickness(zone);
                let j = if i == 20 { b } else { a };
                let mut centre = body.at(a).lerp(body.at(b), t);
                let mut radii = Vec3::splat(r);
                if a == leg.upper || a == leg.lower {
                    // Fill the space behind the patella between the condyles.
                    // A sphere at the hinge also buried the patellar ligament.
                    let distance = (centre.y - body.at(leg.lower).y).abs();
                    let joint = 1. - sections::smooth(distance / (0.062 * recipe.bone_girth));
                    centre.z += joint * 0.17 * r;
                    radii.z *= 1. - 0.32 * joint;
                    radii.x += joint * (0.024 * recipe.bone_girth + env.thickness(zone) - r);
                }
                grid.oval(centre, radii, j);
            }
        }
        grid.oval(
            body.at(arm.wrist) + vec3(arm.side * 0.003, -0.029, -0.008) * recipe.hand_scale,
            vec3(0.025, 0.031, 0.012) * recipe.hand_scale,
            arm.wrist,
        );
        // Connect the ankle to the ball along the arch and extensor tendons.
        for i in 0..=12 {
            let t = i as f32 / 12.;
            grid.oval(
                body.at(leg.end) + vec3(0., -0.004 - 0.026 * t, -0.064 * t),
                vec3(0.017 + 0.008 * t, 0.019 - 0.007 * t, 0.022),
                leg.end,
            );
        }
        grid.oval(
            body.at(leg.end) + vec3(0., -0.022, -0.030),
            vec3(0.024, 0.023, 0.061),
            leg.end,
        );
    }
    // Include each rigid bone's sampled surface, especially digits and
    // landmarks too small to be represented by a major muscle group.
    for (&pos, &j) in body.shape.positions.iter().zip(&body.shape.owners) {
        let digit = body.pivots[j].name.contains("_digit_");
        let pad = if digit {
            0.0033
        } else {
            0.0038 + 0.45 * env.thickness("face")
        };
        grid.oval(pos.into(), Vec3::splat(pad), j);
    }
}

struct Driver {
    joint: Joint,
    muscle: usize,
    station: usize,
    direction: Vec3,
}

pub(super) fn compile(
    body: &Body,
    input: &Input,
    Dissection { atlas, studies }: Dissection<'_>,
    samples: &[Sample],
    step: usize,
    env: &Envelope,
    id: &str,
) -> Result<Asset> {
    let scale = input.recipe.scale_m;
    let mut grid = Grid::new();
    let material = match &env.skin {
        Some(s) => s.bake()?,
        None => Material::default(),
    };
    foundation(&mut grid, body, env, &input.recipe);
    let mut arms = [arm::Mantle::new(), arm::Mantle::new()];
    let mut back = [arm::Mantle::new(), arm::Mantle::new()];
    let mut deltoids = [Vec::new(), Vec::new()];
    // Keep bony prominences even when the surrounding muscles are small.
    for (arm, mantle) in body.arms.iter().zip(&mut arms) {
        let pad = 0.0038 + 0.45 * env.thickness("forearm");
        for (&v, &joint) in body.shape.positions.iter().zip(&body.shape.owners) {
            if joint == arm.upper || joint == arm.lower {
                mantle.include(v.into(), Mat3::from_diagonal(Vec3::splat(pad)));
            }
        }
    }
    let mut drivers = vec![];
    for (i, (bundle, (edit, bind, _))) in atlas.iter().zip(studies).enumerate() {
        let pad = env.thickness(bundle.zone);
        // The cuff reaches across the back. Including its scapular origins
        // in a transverse arm section would bridge the armpit to the torso.
        let side = usize::from(bundle.side != body.arms[0].side);
        if bundle.id.starts_with("deltoid_") {
            deltoids[side].push(&studies[i]);
        }
        let mut mantle = if matches!(bundle.zone, "arm" | "forearm")
            || bundle.id.starts_with("deltoid_")
        {
            Some(&mut arms[side])
        } else if bundle.id.starts_with("latissimus_") || bundle.id.starts_with("teres_major_") {
            Some(&mut back[side])
        } else {
            None
        };
        let j = bundle.path[1].joint;
        let name = bundle.id.rsplit_once('_').unwrap().0;
        let outward = match name {
            "biceps_long" | "biceps_short" | "brachialis" | "rectus_femoris"
            | "tibialis_anterior" | "pec_sternal" | "pec_clavicular" | "rectus_abdominis" => {
                Some(Vec3::NEG_Z)
            }
            "triceps_long"
            | "triceps_lateral"
            | "gastrocnemius_lateral"
            | "gastrocnemius_medial"
            | "biceps_femoris"
            | "gluteus_maximus_superior" => Some(Vec3::Z),
            "brachioradialis" => Some((Vec3::X * bundle.side - Vec3::Z).normalize()),
            "flexor_digits" | "flexor_radial" | "pronator" => Some(Vec3::NEG_Z),
            "extensor_digits" | "extensor_radial" => Some(Vec3::Z),
            "deltoid_middle" | "vastus_lateralis" => Some(Vec3::X * bundle.side),
            _ => None,
        };
        let helper = outward.map(|direction| {
            drivers.push(Driver {
                joint: j,
                muscle: i,
                station: bind.belly,
                direction,
            });
            body.pivots.len() + drivers.len() - 1
        });
        // A single translation at the widest ring would carry the
        // narrowing distal edge outwards when the belly contracts.
        // Track both supports independently, leaving the tendon on bone.
        let distal = (name == "vastus_lateralis").then(|| {
            // Invert the profile's taper map at 30% of the distal run.
            let rate = edit.taper.unwrap_or([1.; 2])[1];
            let fraction = 0.30 / (0.30 + 0.70 * rate);
            let span = N - 1 - bind.belly;
            let station = bind.belly + (span as f32 * fraction).round() as usize;
            drivers.push(Driver {
                joint: j,
                muscle: i,
                station,
                direction: (Vec3::X * bundle.side - Vec3::Z).normalize(),
            });
            (station, body.pivots.len() + drivers.len() - 1)
        });
        if body.pivots.len() + drivers.len() > MAX_BONES {
            return Err(invalid("Envelope control capacity exceeded"));
        }
        // Long ellipsoids spanning a tendon would bridge the relief of
        // adjacent bellies. The intermediate supports already fill each span.
        let reach = |l: f32| {
            if matches!(bundle.form, Form::Segmented) {
                l.min(1.5 * DX)
            } else {
                l
            }
        };
        for (k, r) in bind.rings.iter().enumerate() {
            let n = r.u.cross(r.v).normalize();
            let grow = |v: Vec3| v + v.normalize() * pad;
            let along = |l: usize| bind.rings[l].centre.distance(r.centre);
            let length = along(k.saturating_sub(1)).max(along((k + 1).min(N - 1)));
            let axes = Mat3::from_cols(grow(r.u), grow(r.v), n * (pad + reach(0.97 * length)));
            let owner = if let Some((_, h)) = distal
                .filter(|(s, _)| k.abs_diff(*s) < k.abs_diff(bind.belly) && k.abs_diff(*s) <= 1)
            {
                h
            } else if let Some(h) =
                helper.filter(|_| k.abs_diff(bind.belly) <= 3 && distal.is_none_or(|(s, _)| k < s))
            {
                h
            } else {
                bundle.path[((k * 3 + 8) / 16).min(3)].joint
            };
            grid.ellipsoid(r.centre, axes, owner);
            if let Some(mantle) = &mut mantle {
                mantle.include(r.centre, axes);
            }
            // Fill the scallop between longitudinal stations. Interpolate
            // transported axes and make intermediate supports shorter at tips.
            if k > 0 {
                let prev = bind.rings[k - 1];
                let span = prev.centre.distance(r.centre);
                let steps = ((span / DX).ceil() as usize).clamp(1, 8);
                for m in 1..steps {
                    let t = m as f32 / steps as f32;
                    let u = prev.u.lerp(r.u, t);
                    let v = prev.v.lerp(r.v, t);
                    if let Some(axis) = u.cross(v).try_normalize() {
                        let section =
                            Mat3::from_cols(grow(u), grow(v), axis * (pad + reach(0.72 * span)));
                        let centre = prev.centre.lerp(r.centre, t);
                        grid.ellipsoid(centre, section, owner);
                        if let Some(mantle) = &mut mantle {
                            mantle.include(centre, section);
                        }
                    }
                }
            }
        }
    }
    for arm in &mut arms {
        arm.finish(env, "arm");
    }
    for (arm, side) in body.arms.iter().zip(&mut back) {
        // Anchor the inside of the dorsal support to the rib cage. In
        // thin builds the free edge can stand clear of the trunk profile.
        let half = body.at(arm.upper).x;
        side.include(
            vec3(0.55 * half, 0.706, 0.018),
            Mat3::from_diagonal(vec3(0.22 * half.abs(), 0.115, 0.022)),
        );
        side.finish(env, "thorax");
    }
    let axillae = grid.contour(body, input, env, &arms, &back);
    if let Some(bust) = &env.bust {
        bust.apply(&mut grid, body, &input.recipe)?;
    }
    if env.ear_tip_mm > 0. {
        grid.ear_tips(body, &input.recipe, env.ear_tip_mm);
    }
    let folds = env.adult_pelvis.as_ref().and_then(|shape| {
        let origin = shape.apply(&mut grid, input)?;
        matches!(shape.anatomy, AdultAnatomy::Vulvar).then_some((shape, origin))
    });
    grid.soften(0.46 + 0.47 * env.smoothing);
    for (arm, leg) in body.arms.iter().zip(&body.supports) {
        grid.digits(body, arm.wrist, true, env, input.recipe.hand_scale);
        grid.digits(body, leg.end, false, env, 1.);
    }
    resolve_checkerboards(&mut grid.field, NX, NY, DX, |_| false)?;
    let (mut geometry, mut weights) =
        grid.mesh(env.smoothing, scale, body, input.recipe.hand_scale, folds)?;
    contour::landmarks(&mut geometry, body, input);
    extremities::finish(&mut geometry, &mut weights, body, input, env)?;
    let skull = body.pivots.iter().find(|p| p.name == "skull").unwrap().p;
    for v in &mut geometry.positions {
        let p = (Vec3::from(*v) / scale - skull) / input.recipe.skull_scale;
        v[2] -= face_relief(p) * scale * input.recipe.skull_scale;
    }
    // Flat world-space driver tracks follow the pose matrices. Add a
    // bounded local displacement from the resolved belly's outer support.
    let mut bones = vec![];
    let mut tracks = vec![];
    let duration = samples.len() - 1;
    for index in 0..body.pivots.len() + drivers.len() {
        let driver = index.checked_sub(body.pivots.len()).map(|k| &drivers[k]);
        let j = driver.map_or(index, |d| d.joint);
        let transmission = driver.map_or(1., |d| {
            env.transmission(&input.settings, atlas[d.muscle].zone)
        });
        let name = driver.map_or_else(
            || body.pivots[j].name.clone(),
            |d| {
                let suffix = if d.station == studies[d.muscle].1.belly {
                    ""
                } else {
                    "_distal"
                };
                format!("surface_{}{suffix}", atlas[d.muscle].id)
            },
        );
        let centre = body.at(j);
        bones.push(Bone {
            name,
            parent: None,
            translation: (centre * scale).into(),
            rotation: Quat::IDENTITY.into(),
        });
        let mut keys = vec![];
        for (tick, sample) in
            samples
                .iter()
                .enumerate()
                .step_by(if driver.is_some() { step } else { 1 })
        {
            let xf = sample.xf[j];
            let mut point = xf.transform_point3(centre);
            if let Some(d) = driver {
                let (_, bind, poses) = &studies[d.muscle];
                let support = |r: Ring, n: Vec3| r.centre.dot(n) + r.u.dot(n).hypot(r.v.dot(n));
                let n = xf.transform_vector3(d.direction);
                let ideal =
                    support(bind.rings[d.station], d.direction) + xf.w_axis.truncate().dot(n);
                let current = support(poses[tick].rings[d.station], n);
                point += n * ((current - ideal).clamp(-0.012, 0.016) * env.coupling * transmission);
                let rest = bind.rings[d.station];
                let tangent = xf.transform_vector3(rest.u.cross(rest.v).normalize());
                let travel = poses[tick].rings[d.station].centre - xf.transform_point3(rest.centre);
                point +=
                    tangent * travel.dot(tangent).clamp(-0.016, 0.016) * env.slide * transmission;
            }
            keys.push(Keyframe {
                tick: tick as u32,
                translation: (point * scale).into(),
                rotation: Quat::from_mat4(&xf).normalize().into(),
            });
        }
        if keys
            .iter()
            .all(|k| k.rotation == keys[0].rotation && k.translation == keys[0].translation)
        {
            keys.truncate(1);
        }
        tracks.push(Track {
            bone: index as u8,
            keys,
        });
    }
    if env.folds > 0. {
        for (arm, leg) in body.arms.iter().zip(&body.supports) {
            for (prox, dist, inward) in [
                (arm.upper, arm.lower, Vec3::NEG_Z),
                (leg.upper, leg.lower, Vec3::Z),
            ] {
                let pivot = body.at(dist);
                let axis = (pivot - body.at(prox)).normalize();
                let inner = inward.reject_from_normalized(axis).normalize();
                let id = bones.len();
                if id >= MAX_BONES {
                    return Err(invalid("Envelope crease capacity exceeded"));
                }
                bones.push(Bone {
                    name: format!("fold_{}", body.pivots[dist].name),
                    parent: None,
                    translation: (pivot * scale).into(),
                    rotation: Quat::IDENTITY.into(),
                });
                let keys = samples
                    .iter()
                    .enumerate()
                    .map(|(tick, s)| {
                        let a = Quat::from_mat4(&s.xf[prox]).normalize();
                        let b = Quat::from_mat4(&s.xf[dist]).normalize();
                        let q = a.slerp(b, 0.5);
                        let bend = (a.angle_between(b) / 1.54).min(1.);
                        let p = s.xf[dist].transform_point3(pivot) - q * inner * (0.003 * bend);
                        Keyframe {
                            tick: tick as u32,
                            translation: (p * scale).into(),
                            rotation: q.into(),
                        }
                    })
                    .collect();
                tracks.push(Track {
                    bone: id as u8,
                    keys,
                });
                for (&pos, w) in geometry.positions.iter().zip(&mut weights) {
                    let delta = Vec3::from(pos) / scale - pivot;
                    if delta.length_squared() > 0.06f32.powi(2) {
                        continue;
                    }
                    let depth = delta.dot(inner);
                    let axial = delta.dot(axis) + depth * 0.13;
                    let facing = sections::smooth((depth - 0.005) / 0.013);
                    let amount = env.folds * facing * (-(axial / 0.006).powi(2)).exp();
                    if amount < 0.0001 {
                        continue;
                    }
                    // Surface diffusion stores the dominant influences first.
                    let sum = w.weights[..3].iter().sum::<f32>();
                    for x in &mut w.weights[..3] {
                        *x *= (1. - amount) / sum;
                    }
                    w.joints[3] = id as u8;
                    w.weights[3] = amount;
                }
            }
        }
    }
    shoulder::bind(
        body,
        samples,
        &axillae,
        &drivers,
        deltoids,
        env.coupling,
        shoulder::SkinBinding {
            geometry: &geometry,
            scale,
            weights: &mut weights,
            bones: &mut bones,
            tracks: &mut tracks,
        },
    )?;
    arm::bind_elbows(body, &drivers, &geometry, &mut weights, scale)?;
    let asset = Asset {
        id: id.to_owned(),
        geometry: Arc::new(geometry),
        rig: Some(Arc::new(Rig { bones, weights })),
        clips: vec![Arc::new(Clip {
            id: CLIP.into(),
            duration_ticks: duration as u32,
            tracks,
        })],
        material,
        shading: Shading::Smooth,
    };
    asset.validate()?;
    Ok(asset)
}

// Final shallow details in the skull's local frame, smaller than the
// smoothing kernel. Closed lids and lip seam stay part of the same mesh.
fn face_relief(p: Vec3) -> f32 {
    let x = p.x.abs() * 1000.;
    let y = p.y * 1000.;
    if p.z > -0.028 || x > 46. || !(-44.0..=67.).contains(&y) {
        return 0.;
    }
    let falloff = sections::smooth((-p.z - 0.028) / 0.021)
        * sections::smooth((46. - x) / 10.)
        * sections::smooth((y + 44.) / 10.)
        * sections::smooth((67. - y) / 20.);
    let patch =
        |u: f32, v: f32, w: f32, h: f32| (-((x - u) / w).powi(2) - ((y - v) / h).powi(2)).exp();
    let eye = x - 18.;
    let lid = 17. + 0.021 * eye * eye;
    let sockets = -9.2 * patch(18., 18., 14., 9.6) + 4.6 * patch(18., lid + 2.6, 10., 5.1)
        - 3.4 * patch(18., lid, 10., 1.55)
        + 2.6 * patch(18., 30. - 0.018 * eye * eye, 15., 4.);
    let bridge = 2.1 * patch(0., 10., 6.5, 17.)
        + 2.0 * patch(0., 0., 6.3, 6.3)
        + 2.8 * patch(8., -3.8, 4.2, 4.5)
        - 3.5 * patch(6., -6.4, 2.4, 1.9);
    let cheek = 2.8 * patch(25., 2., 11., 9.) - 2.7 * patch(28., -14., 12., 10.);
    let lip = -20. + 0.008 * x * x + 0.95 * (-((x - 4.) / 3.).powi(2)).exp();
    let mouth = 2.9 * patch(5., lip + 2.1, 8.6, 2.6) + 3.5 * patch(0., lip - 3.3, 12., 3.5)
        - 3.7 * patch(0., lip, 16., 1.45)
        - 2.8 * patch(15., -18., 3., 3.)
        - 1.9 * patch(0., -28., 10., 3.);
    (sockets + bridge + cheek + mouth) * falloff * 0.001
}
