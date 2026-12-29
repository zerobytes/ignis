//! Pose-local tissue volumes. All fields use the same lattice and are grown
//! outwards from the posed dissection. There is no dependency on the skin rig.
mod composition;
mod contact;
mod grid;
mod maps;
mod pelvic;
mod skin;
mod surface;
use self::grid::{Boundary, Grid};
use super::*;
use crate::anatomy::shape::arch_point;
use composition::{Deposit, Distribution};
use maps::{Maps, Region};

#[derive(Clone, Copy)]
struct TissueDomain<'a> {
    grid: &'a Grid,
    contact: &'a contact::Contact,
}

#[derive(Clone, Copy, Default, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Layer {
    Interstitial,
    Fascia,
    DeepAdipose,
    #[default]
    SuperficialAdipose,
    Skin,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Tissues {
    /// Outermost compartment to publish. All boundaries are cumulative.
    layer: Layer,
    /// Optional skin controls, only for layer "skin".
    skin: Option<skin::Skin>,
    /// Adult external anatomy in the pelvic frame. Omit for a neutral study.
    adult_pelvis: Option<AdultPelvis>,
    /// Regional contrast and specialized deposition controls.
    maps: Maps,
    /// Optional mammary support attached to the posed chest.
    bust: Option<Bust>,
    /// Maximum local bridging of grooves. Millimetres at 1.8 m stature.
    #[schemars(range(min = 0, max = 14))]
    fill_mm: f32,
    /// Deep fascia, in reference mm.
    #[schemars(range(min = 0.5, max = 4))]
    fascia_mm: f32,
    /// Body fat mass percentage in the two-component authoring model.
    /// Replaces deep_mm and superficial_mm. Omit to use manual thicknesses.
    #[schemars(range(min = 0, max = 45))]
    body_fat_percent: Option<f32>,
    /// Regional preference independent of physique. Requires body_fat_percent.
    distribution: Option<Distribution>,
    /// Preferential filling of local depressions, 0..1. Default 1 in percentage mode.
    #[schemars(range(min = 0, max = 1))]
    groove_fill: Option<f32>,
    /// Share of the adipose volume in the deep layer. Default 0.4 in percentage mode.
    #[schemars(range(min = 0, max = 1))]
    deep_fraction: Option<f32>,
    /// Deep adipose compartment, in reference mm. Default 3 in manual mode.
    #[schemars(range(min = 0, max = 12))]
    deep_mm: Option<f32>,
    /// Superficial adipose compartment, in reference mm. Default 5 in manual mode.
    #[schemars(range(min = 0, max = 18))]
    superficial_mm: Option<f32>,
    /// Override adipose multipliers by atlas region, 0..2.
    regions: BTreeMap<String, f32>,
}
impl Default for Tissues {
    fn default() -> Self {
        Self {
            layer: Layer::default(),
            skin: None,
            adult_pelvis: None,
            maps: Maps::default(),
            bust: None,
            fill_mm: 7.,
            fascia_mm: 1.6,
            deep_mm: None,
            superficial_mm: None,
            body_fat_percent: None,
            distribution: None,
            groove_fill: None,
            deep_fraction: None,
            regions: BTreeMap::new(),
        }
    }
}

impl Tissues {
    pub(super) fn validate(&self, atlas: &[Bundle]) -> Result<()> {
        self.maps.validate()?;
        if let Some(skin) = self.skin {
            if !matches!(self.layer, Layer::Skin) {
                return Err(invalid("skin controls require layer skin"));
            }
            skin.validate()?;
        }
        if let Some(bust) = &self.bust {
            bust.validate()?;
        }
        if let Some(pelvis) = &self.adult_pelvis {
            pelvis.validate()?;
        }
        if let Some(p) = self.body_fat_percent {
            if !(0.0..=45.).contains(&p) || self.deep_mm.is_some() || self.superficial_mm.is_some()
            {
                return Err(invalid(
                    "Use body_fat_percent in 0..45 without manual adipose thicknesses",
                ));
            }
            if [self.deep_fraction, self.groove_fill]
                .into_iter()
                .flatten()
                .any(|v| !(0.0..=1.).contains(&v))
            {
                return Err(invalid("deep_fraction and groove_fill must be in 0..1"));
            }
        } else if self.distribution.is_some()
            || self.deep_fraction.is_some()
            || self.groove_fill.is_some()
        {
            return Err(invalid(
                "distribution, deep_fraction and groove_fill require body_fat_percent",
            ));
        }
        if !(0.0..=14.).contains(&self.fill_mm)
            || !(0.5..=4.).contains(&self.fascia_mm)
            || !(0.0..=12.).contains(&self.deep_mm.unwrap_or_default())
            || !(0.0..=18.).contains(&self.superficial_mm.unwrap_or_default())
            || self
                .regions
                .iter()
                .any(|(k, v)| !atlas.iter().any(|b| b.zone == k) || !(0.0..=2.).contains(v))
        {
            return Err(invalid(
                "Invalid tissue thickness or adipose region multiplier",
            ));
        }
        Ok(())
    }
    pub(super) fn color(&self) -> [f32; 3] {
        match self.layer {
            Layer::Skin => [0.72, 0.78, 0.82],
            Layer::Interstitial => [0.64, 0.29, 0.19],
            Layer::Fascia => [0.63, 0.74, 0.78],
            Layer::DeepAdipose => [0.82, 0.40, 0.11],
            Layer::SuperficialAdipose => [0.96, 0.66, 0.26],
        }
    }
    fn gain(&self, zone: &str) -> f32 {
        self.regions.get(zone).copied().unwrap_or(match zone {
            "hand" | "foot" => 0.23,
            "face" | "neck" => 0.55,
            "leg" | "forearm" => 0.65,
            "pelvis" => 1.25,
            "abdomen" => 1.15,
            _ => 1.,
        })
    }

    pub(super) fn compile(
        &self,
        body: &Body,
        input: &Input,
        Dissection { atlas, studies }: Dissection<'_>,
        sample: &Sample,
        id: &str,
    ) -> Result<(Asset, Value)> {
        let recipe = &input.recipe;
        let mut sources = Sources::default();
        let bones: Vec<_> = body
            .shape
            .positions
            .iter()
            .zip(&body.shape.owners)
            .map(|(&p, &j)| sample.xf[j].transform_point3(p.into()))
            .collect();
        // Keep ownership across the distance front, including bare
        // bone. The scapula belongs to the trunk, the humerus to the arm.
        let ownership = maps::bones(body);
        for &tri in &body.shape.triangles {
            let bone = ownership[body.shape.owners[tri[0] as usize]];
            sources.push(tri.map(|i| bones[i as usize]), bone);
        }
        for (b, (_, _, poses)) in atlas.iter().zip(studies) {
            sources.sweep(
                poses[0]
                    .rings
                    .iter()
                    .copied()
                    .step_by(if b.auxiliary { 2 } else { 1 }),
                self.deposit(b.zone, &b.id).side(b.side),
            );
            if b.id.starts_with("pec_clavicular_") {
                // The pectoral fan has a broad clavicular origin. Its
                // centreline has only one anchor, leaving a tunnel when
                // the clavicle rotates away from the chest. Span the deep
                // fascial bed to the posed medial half of the fan only.
                let shoulder = body.at(b.path[3].joint);
                let xf = sample.xf[b.path[0].joint];
                let mut clavicle = recipe.clavicle(shoulder);
                if let Some(profile) = recipe.trunk_depth {
                    clavicle = clavicle.map(|p| profile.point(p));
                }
                let across = xf.transform_vector3(Vec3::X);
                let deep = xf.transform_vector3(Vec3::Z);
                let medial = &poses[0].rings[..=N / 2];
                sources.sweep(
                    medial.iter().enumerate().map(|(i, ring)| {
                        let u = i as f32 / (medial.len() - 1) as f32;
                        let t = 0.08 + 0.61 * u;
                        let top = xf.transform_point3(arch_point(clavicle, t));
                        let base = ring.centre + deep * 0.004;
                        let span = (top - base) * 0.5;
                        let normal = across.cross(span).try_normalize().unwrap_or(deep);
                        Ring {
                            centre: base + span,
                            u: span,
                            v: normal * (0.005 + 0.009 * (4. * u * (1. - u))),
                        }
                    }),
                    self.deposit("thorax", "clavipectoral").side(b.side),
                );
            }
        }
        let depth_at = |y| recipe.trunk_depth.map_or(1., |profile| profile.factor(y));
        // The thoracoabdominal cavity is occupied before connective fill.
        // Stay inside the ribs and move each station with its own vertebra.
        sources.sweep(
            (0..=17).map(|j| {
                let (width, depth) = if j <= 5 {
                    (recipe.pelvis_ratio * 0.46, 0.045)
                } else {
                    let rib = body.ribs[0][17 - j];
                    (
                        rib.at(0.5).x.abs() * 0.86,
                        if j > 15 { 0.031 } else { 0.048 },
                    )
                };
                let xf = sample.xf[j];
                Ring {
                    centre: xf.transform_point3(vec3(0., body.at(j).y, -0.003)),
                    u: xf.transform_vector3(Vec3::X * width),
                    v: xf.transform_vector3(Vec3::Z * depth * depth_at(body.at(j).y)),
                }
            }),
            self.deposit("abdomen", ""),
        );

        // Continue the deep abdominal wall under the floating ribs.
        // The anterior oblique and the dorsal sheet border this interval
        // but neither muscle by itself occupies its full depth.
        for (side, ribs) in [1., -1.].into_iter().zip(&body.ribs) {
            let waist = input
                .settings
                .wall_span(recipe.pelvis_ratio * 0.5, recipe.trunk_span() * 0.5);
            let costal = ribs[9].at(0.5).x.abs();
            let crest = recipe.pelvis_ratio * 0.5 * recipe.iliac_flare;
            let stations = [
                (1, crest, 0.027),
                (2, waist, 0.043),
                (3, waist * 1.08, 0.054),
                (4, waist * 0.64 + costal * 0.52, 0.060),
                (5, waist * 0.34 + costal * 0.86, 0.062),
                (7, costal * 1.13, 0.058),
                (9, costal * 0.90, 0.042),
                (10, costal * 0.64, 0.031),
            ];
            sources.sweep(
                stations.into_iter().map(|(j, edge, depth)| {
                    let xf = sample.xf[j];
                    Ring {
                        centre: xf.transform_point3(vec3(side * edge * 0.57, body.at(j).y, -0.006)),
                        u: xf.transform_vector3(Vec3::X * (edge * 0.43)),
                        v: xf.transform_vector3(Vec3::Z * depth * depth_at(body.at(j).y)),
                    }
                }),
                self.deposit("abdomen", ""),
            );
        }

        // The paired trapezius sheets leave a midline channel above
        // the spinous processes. Seat their common deep connective bed
        // on the moving thoracic spine and taper into the nuchal region.
        // The cervical bed recedes with the upper trapezius guides. Keep
        // the lower thoracic and cranial contacts on the same vertebrae.
        let drop = recipe.shoulder_drop();
        sources.sweep(
            [
                (6, 0.022, 0.063),
                (9, 0.029, 0.087),
                (12, 0.030, 0.094),
                (14, 0.029, 0.089 - 0.3 * drop),
                (16, 0.026, 0.079 - 0.8 * drop),
                (17, 0.024, 0.073 - drop),
                (19, 0.018, 0.058 - drop),
                (22, 0.013, 0.031 - 0.4 * drop),
                (24, 0.010, 0.014),
            ]
            .into_iter()
            .map(|(j, width, back)| {
                let xf = sample.xf[j];
                let pivot = body.at(j);
                let depth = (back * depth_at(pivot.y) - pivot.z) * 0.5;
                Ring {
                    centre: xf.transform_point3(pivot + Vec3::Z * depth),
                    u: xf.transform_vector3(Vec3::X * width * recipe.bone_girth.sqrt()),
                    v: xf.transform_vector3(Vec3::Z * depth),
                }
            }),
            self.deposit("thorax", "trap_bed"),
        );

        // Reserve the central neck between the anterior straps and spine.
        // These stations overlap the thoracic inlet and end under the jaw.
        let neck_scale = (recipe.bone_girth * recipe.skull_scale).sqrt();
        sources.sweep(
            (15..=24).map(|j| {
                let xf = sample.xf[j];
                let t = (j - 15) as f32 / 9.;
                let centre = vec3(0., body.at(j).y, -0.013 - 0.013 * t);
                let radius = (0.023 + 0.006 * (1. - t).powi(2)) * neck_scale;
                Ring {
                    centre: xf.transform_point3(centre),
                    u: xf.transform_vector3(Vec3::X * radius),
                    v: xf.transform_vector3(Vec3::Z * (radius * 1.18 * depth_at(centre.y))),
                }
            }),
            self.deposit("neck", ""),
        );

        // A common pubic attachment under both rectus sheaths. End
        // above the free medial thighs instead of extending the two
        // adductor origins up to the surface as paired prominences.
        let sacrum = sample.xf[0];
        sources.sweep(
            [
                (-0.054, 0.12, 0.033, 0.004),
                (-0.045, 0.31, 0.038, 0.010),
                (-0.031, 0.50, 0.042, 0.013),
                (-0.015, 0.68, 0.044, 0.014),
                (0.008, 0.79, 0.043, 0.013),
                (0.026, 0.65, 0.036, 0.009),
            ]
            .into_iter()
            .map(|(y, w, z, depth)| Ring {
                centre: sacrum.transform_point3(vec3(0., recipe.hip_ratio + y, -z)),
                u: sacrum.transform_vector3(Vec3::X * (w * recipe.pelvis_ratio * 0.5)),
                v: sacrum.transform_vector3(Vec3::Z * depth),
            }),
            self.deposit("pelvis", ""),
        );

        // Deep bed of the femoral triangle, between the proximal
        // adductors and sartorius. Transition from pelvis to femur
        // before reaching the quadriceps. Each side has its own bed.
        for leg in &body.supports {
            let hip = body.at(leg.upper);
            let knee = body.at(leg.lower);
            let width = hip.x.abs();
            // Carry the deep inguinal wall behind the band all the
            // way to the iliac spine. These stations stay on the pelvis.
            let flare = recipe.iliac_flare;
            let stations = [
                (-0.22, 1.14 * flare, 0.026, 0.18, 0.011),
                (-0.16, 1.02 * flare, 0.033, 0.34, 0.017),
                (-0.08, 0.91, 0.037, 0.42, 0.018),
                (0., 0.80, 0.034, 0.43, 0.014),
                (0.09, 0.69, 0.035, 0.53, 0.014),
                (0.19, 0.69, 0.034, 0.52, 0.014),
                (0.31, 0.68, 0.029, 0.39, 0.012),
                (0.40, 0.76, 0.022, 0.20, 0.008),
            ];
            sources.sweep(
                stations.into_iter().map(|(t, x, z, w, depth)| {
                    let xf = sample.xf[leg.upper];
                    let point = if t < 0. {
                        hip + vec3(hip.x * (x - 1.), -0.24 * t, -z)
                    } else {
                        hip.lerp(knee, t) + vec3(hip.x * (x - 1.), 0., -z)
                    };
                    let follow = sections::smooth(t / 0.19);
                    Ring {
                        centre: sample.xf[0]
                            .transform_point3(point)
                            .lerp(xf.transform_point3(point), follow),
                        u: Vec3::X * (width * w),
                        v: Vec3::Z.lerp(xf.transform_vector3(Vec3::Z), follow) * depth,
                    }
                }),
                self.deposit("thigh", "").side(hip.x),
            );
        }

        if let Some(bust) = &self.bust {
            bust.support(
                body,
                recipe,
                Dissection { atlas, studies },
                sample,
                &mut sources,
                self.deposit("thorax", "pec_bust"),
            )?;
        }
        let grid = Grid::new(&sources)?;
        let (mut field, mut deposits) = grid.distance(sources);
        let pelvis = self.adult_pelvis.as_ref().map(|p| p.frame(input, sample));
        let mut contact = contact::Contact::new(&grid, body, sample, pelvis.as_ref(), &mut field);
        contact.arms(&grid, body, sample, &field, &deposits);
        contact.fingers(&grid, body, sample, &field, &deposits, recipe.hand_scale);
        contact.limit(&mut field);
        let mm = grid.pitch * 1800.;
        let mut volumes = BTreeMap::new();
        let mut last = 0.;
        let mut measure = |name: &str, values: &[f32]| {
            let volume = values.iter().filter(|&&v| v <= 0.).count() as f64
                * (grid.pitch as f64 * recipe.scale_m as f64 * 100.).powi(3);
            volumes.insert(name.to_owned(), (volume - last).round());
            last = volume;
        };
        measure("support", &field);
        // A wider neighbourhood pulls recessed samples towards nearby
        // tissue. Clamp independently at every sample, preserving peaks.
        let fill = self.fill_mm / mm;
        if fill > 0. {
            let mut relaxed = field.clone();
            grid.filter(
                &mut relaxed,
                (fill * 1.8).ceil() as usize,
                &contact.split,
                Boundary::Distance,
            );
            for (d, smoothed) in field.iter_mut().zip(relaxed) {
                *d = smoothed.clamp(*d - fill, *d);
            }
        }
        contact.limit(&mut field);
        measure("interstitial", &field);
        let domain = TissueDomain {
            grid: &grid,
            contact: &contact,
        };
        let mut superficial = Vec::new();
        if !matches!(self.layer, Layer::Interstitial) {
            superficial = self.apply_maps(
                body,
                sample,
                domain,
                &mut deposits,
                &mut field,
                recipe.hand_scale,
            );
            contact.limit(&mut field);
            if self.body_fat_percent.is_some() {
                grid.seal(&mut field, 0.);
            }
            measure("fascia", &field);
        }
        // Keep only the regional label through adipose allocation.
        let regions = matches!(self.layer, Layer::Skin)
            .then(|| deposits.iter().map(|d| d.region).collect::<Vec<_>>());
        let mut composition = None;
        if matches!(
            self.layer,
            Layer::DeepAdipose | Layer::SuperficialAdipose | Layer::Skin
        ) {
            if let Some(percent) = self.body_fat_percent {
                composition = Some(self.allocate(
                    percent,
                    domain,
                    &mut field,
                    deposits,
                    superficial,
                    &mut measure,
                )?);
            } else {
                let deep: Vec<_> = deposits.into_iter().map(|g| g.weight).collect();
                for (name, thickness, mut gain) in [
                    ("deep_adipose", self.deep_mm.unwrap_or(3.), deep),
                    (
                        "superficial_adipose",
                        self.superficial_mm.unwrap_or(5.),
                        superficial,
                    ),
                ] {
                    contact.attenuate(&mut gain);
                    if thickness > 0. {
                        let mut relaxed = field.clone();
                        grid.filter(
                            &mut relaxed,
                            ((thickness * 1.4 + 4.) / mm).ceil() as usize,
                            &contact.split,
                            Boundary::Distance,
                        );
                        for ((d, &weight), mean) in field.iter_mut().zip(&gain).zip(relaxed) {
                            let pad = thickness / mm * weight.clamp(0., 2.);
                            *d -= pad + (*d - mean).clamp(0., pad * 0.65);
                        }
                    }
                    contact.limit(&mut field);
                    measure(name, &field);
                    if matches!(self.layer, Layer::DeepAdipose) {
                        break;
                    }
                }
            }
        }
        let mut geometry = grid.extract(field, recipe.scale_m, pelvis.as_ref(), &contact)?;
        let mut settings = json!(self);
        if self.body_fat_percent.is_none() {
            settings["deep_mm"] = json!(self.deep_mm.unwrap_or(3.));
            settings["superficial_mm"] = json!(self.superficial_mm.unwrap_or(5.));
        }
        settings
            .as_object_mut()
            .unwrap()
            .retain(|_, value| !value.is_null());
        let mut report = json!({"settings":settings,"cell_mm":grid.pitch*recipe.scale_m*1000.,
            "dimensions":grid.dims,"estimated_increment_cm3":volumes,"static_pose":true,
            "regions":atlas.iter().map(|b|(b.zone,self.deposit(b.zone,"").weight)).collect::<BTreeMap<_,_>>()});
        if let Some(labels) = regions {
            report["skin"] = self.skin.unwrap_or_default().cover(
                &mut geometry,
                &grid,
                &labels,
                recipe.scale_m,
            )?;
        }
        if let Some(summary) = composition {
            report["composition"] = summary;
        }
        let asset = Asset {
            id: id.to_owned(),
            geometry: Arc::new(geometry),
            material: Material::default(),
            shading: Shading::Smooth,
            rig: None,
            clips: vec![],
        };
        asset.validate()?;
        Ok((asset, report))
    }
}

#[derive(Default)]
struct Sources(Vec<([Vec3; 3], Deposit)>);
impl Sources {
    fn push(&mut self, tri: [Vec3; 3], gain: Deposit) {
        self.0.push((tri, gain));
    }
    fn sweep(&mut self, rings: impl Iterator<Item = Ring>, gain: Deposit) {
        let mut prev: Option<[Vec3; SIDES]> = None;
        for r in rings {
            let row = std::array::from_fn(|j| {
                let (s, c) = (TAU * j as f32 / SIDES as f32).sin_cos();
                r.centre + r.u * c + r.v * s
            });
            if let Some(p) = prev {
                for j in 0..SIDES {
                    let k = (j + 1) % SIDES;
                    self.push([p[j], p[k], row[j]], gain);
                    self.push([row[j], p[k], row[k]], gain);
                }
            } else {
                for j in 1..SIDES - 1 {
                    self.push([row[0], row[j + 1], row[j]], gain);
                }
            }
            prev = Some(row);
        }
        if let Some(row) = prev {
            for j in 1..SIDES - 1 {
                self.push([row[0], row[j], row[j + 1]], gain);
            }
        }
    }
}
