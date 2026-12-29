//! Rock massifs: mountains made of rock rather than rock on a height map.
//!
//! A massif is a signed volume (positive is solid) built from a recipe:
//! a large form (peak, ridge, mesa, wall or spires), bedding strata of
//! alternating hardness (ledges, recesses, terraced cliffs), up to three joint
//! sets (cracks, gullies, towers, pinnacles) and weathering (rounded edges,
//! surface noise). The volume is meshed by Dual Contouring in 3D tiles on one
//! lattice, so walls can be vertical and overhang. It is a procedural
//! geometric model, not a simulation of geology or erosion.
use crate::model::{Result, invalid};
use glam::{DQuat, DVec3, Vec3};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const MAX_JOINT_SETS: usize = 3;
pub const MAX_CUTS: usize = 256;
pub const MAX_BODIES: usize = 8;
pub const MAX_PALETTE: usize = 6;
pub const MAX_SPIRES: u8 = 48;
/// Density samples over every tile together.
pub const MAX_SAMPLES: usize = 80_000_000;
pub const MAX_TRIANGLES: usize = 3_000_000;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Form {
    /// One main summit over a round footprint.
    Peak,
    /// A long crest along local X.
    Ridge,
    /// Flat top on steep sides (butte, mesa, tower block).
    Mesa,
    /// A cliff face looking toward local +Z, backed by a flat top.
    Wall,
    /// A cluster of pinnacles on a low base.
    Spires,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Shape {
    pub form: Form,
    /// Metres above the base.
    pub height: f32,
    /// Footprint extents along local X and Z (metres).
    pub width: f32,
    pub depth: f32,
    /// Side profile: 1 straight cone, below 1 concave (sharp horn, wide
    /// base), above 1 convex (steep walls, rounded top). 0.2..8.
    #[serde(default = "one")]
    pub profile: f32,
    /// Lobed, irregular footprint (0..1).
    #[serde(default = "irregularity")]
    pub irregularity: f32,
    /// Crest height variation: several summits along the top (0..1).
    #[serde(default = "summits")]
    pub summits: f32,
    /// Mesa and wall: how much narrower the top is than the base (0..0.9).
    #[serde(default = "taper")]
    pub taper: f32,
    /// Spires: number of pinnacles (1..48).
    #[serde(default = "spires")]
    pub count: u8,
}

/// Bedding: parallel layers whose hardness alternates. Hard layers stand out
/// as cliffs and ledges; soft layers recede into slopes and alcoves.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Strata {
    /// Mean layer thickness (metres).
    pub thickness: f32,
    /// Thickness variation between layers (0..1).
    #[serde(default = "half")]
    pub jitter: f32,
    /// Tilt of the bedding (0 horizontal .. 80).
    #[serde(default)]
    pub dip_degrees: f32,
    /// Direction the layers dip toward, around +Y.
    #[serde(default)]
    pub dip_azimuth_degrees: f32,
    /// 0 every layer alike .. 1 sharply hard or soft.
    #[serde(default = "half")]
    pub contrast: f32,
    /// How far soft layers recede behind hard ones (metres).
    #[serde(default = "one")]
    pub recess: f32,
    /// 0 smooth slope .. 1 hard layers become vertical cliffs with ledges.
    #[serde(default = "half")]
    pub terracing: f32,
    /// Layers change sideways: hardness, recess and ledges vary around the
    /// massif, so layers pinch out and alcoves open unevenly (0..1).
    #[serde(default = "half")]
    pub variation: f32,
}

/// One set of parallel fractures cut in from the surface.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Joints {
    /// Direction the fracture planes face, around +Y.
    #[serde(default)]
    pub azimuth_degrees: f32,
    /// 90 vertical planes .. 10 nearly flat.
    #[serde(default = "vertical")]
    pub dip_degrees: f32,
    /// Mean distance between fractures (metres).
    pub spacing: f32,
    /// Irregular spacing (0..1).
    #[serde(default = "half")]
    pub jitter: f32,
    /// How deep cracks reach in from the surface (metres). Deep cracks cut
    /// the mass into towers and pinnacles.
    pub depth: f32,
    /// Crack width at depth (metres).
    #[serde(default = "width")]
    pub width: f32,
    /// Extra width at the surface (metres): V-shaped gullies and couloirs.
    #[serde(default = "one")]
    pub flare: f32,
    /// 1 every crack runs through .. 0 short broken cracks.
    #[serde(default = "continuity")]
    pub continuity: f32,
    /// Wavy, non-planar cracks at two scales (0..1).
    #[serde(default = "waviness")]
    pub waviness: f32,
    /// Each crack bends and strays from the set's direction on its own (0..1).
    #[serde(default = "half")]
    pub bend: f32,
    /// Typical crack extent before it ends or steps aside (metres); 0 uses
    /// four spacings. Lower `continuity` breaks more of them.
    #[serde(default)]
    pub length: f32,
    /// Broken, uneven crack walls (metres).
    #[serde(default = "roughness")]
    pub roughness: f32,
    /// Fraction of cracks that are major: deeper, wider gullies (0..1). The
    /// rest vary in depth and width.
    #[serde(default = "major")]
    pub major: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Weathering {
    /// Rounds edges of cracks, ledges and summits (metres).
    #[serde(default = "rounding")]
    pub rounding: f32,
    /// Surface relief amplitude (metres).
    #[serde(default = "noise")]
    pub noise: f32,
    /// Surface relief feature size (metres).
    #[serde(default = "noise_scale")]
    pub noise_scale: f32,
    /// Large-scale bending of strata and fractures (metres), so neither is
    /// perfectly flat across the massif.
    #[serde(default)]
    pub warp: f32,
}
impl Default for Weathering {
    fn default() -> Self {
        Self {
            rounding: rounding(),
            noise: noise(),
            noise_scale: noise_scale(),
            warp: 0.,
        }
    }
}

/// A rock massif recipe and its placement.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Massif {
    /// Names the output: assets `massif-<id>-<n>`, instances `<id>-<n>`.
    pub id: String,
    /// World position of the base centre.
    pub position: [f32; 3],
    #[serde(default)]
    pub yaw_degrees: f32,
    #[serde(default)]
    pub seed: u64,
    pub shape: Shape,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strata: Option<Strata>,
    #[serde(default)]
    pub joints: Vec<Joints>,
    #[serde(default)]
    pub weathering: Weathering,
    /// Solid kept below the base so the massif sits in the ground (metres).
    #[serde(default = "base_depth")]
    pub base_depth: f32,
    /// Sampling interval (metres): smaller is finer and slower.
    #[serde(default = "one")]
    pub resolution: f32,
    /// Edge of one mesh tile (metres).
    #[serde(default = "tile")]
    pub tile: f32,
    /// Rock colours. With strata, each layer takes one of them.
    #[serde(default = "palette")]
    pub palette: Vec<[f32; 3]>,
    #[serde(default = "yes")]
    pub collision: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<Box<crate::materials::Material>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shading: Option<crate::meshes::Shading>,
    /// Coarser copies drawn from a distance. None draws full detail always.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lod: Option<Lod>,
    /// Rock removed from the volume, in order (broken out, dug, carved).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cuts: Vec<Cut>,
    /// Other rock inside the massif (marble, granite, ore): veins, pockets
    /// and nodules with their own colour and, when extracted, their own
    /// granular material. They change what the rock is, not its shape.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bodies: Vec<Body>,
}

/// A rock type inside the massif.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Body {
    /// Rock type, also the stones' material: `marble`, `granite`, `iron_ore`.
    pub id: String,
    pub color: [f32; 3],
    /// kg/m³ of the extracted stones.
    #[serde(default = "body_density")]
    pub density: f32,
    /// Reported with the stones' events (with `rock`, `massif` and `id`).
    #[serde(default)]
    pub tags: Vec<String>,
    pub shape: BodyShape,
    /// Irregular edge (metres).
    #[serde(default = "body_noise")]
    pub noise: f32,
}
fn body_density() -> f32 {
    2700.
}
fn body_noise() -> f32 {
    0.5
}

/// Where a body lies, in the massif's local frame (metres).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum BodyShape {
    /// A sheet through `point`: a vein, dyke or bed.
    Vein {
        point: [f32; 3],
        #[serde(default)]
        azimuth_degrees: f32,
        /// 0 is a horizontal bed, 90 a vertical dyke.
        #[serde(default)]
        dip_degrees: f32,
        thickness: f32,
        /// Sideways meander (metres).
        #[serde(default)]
        waviness: f32,
        /// Radius of the sheet; none runs through the whole massif.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        extent: Option<f32>,
    },
    /// One ellipsoidal pocket (lens, intrusion).
    Pocket { centre: [f32; 3], radii: [f32; 3] },
    /// `count` small pockets scattered in a box (ore nodules).
    Nodules {
        centre: [f32; 3],
        half_extents: [f32; 3],
        count: u16,
        /// Typical nodule radius; each varies 0.5..1.5 times.
        radius: f32,
    },
}

impl Body {
    fn validate(&self) -> Result<()> {
        let ok = |v: f32, lo: f32, hi: f32| v.is_finite() && (lo..=hi).contains(&v);
        let point = |p: &[f32; 3]| p.iter().all(|&v| ok(v, -10_000., 10_000.));
        let label = |t: &str| {
            !t.is_empty()
                && t.len() <= 32
                && t.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        };
        let shape = match &self.shape {
            BodyShape::Vein {
                point: p,
                azimuth_degrees,
                dip_degrees,
                thickness,
                waviness,
                extent,
            } => {
                point(p)
                    && azimuth_degrees.is_finite()
                    && ok(*dip_degrees, 0., 90.)
                    && ok(*thickness, 0.1, 1000.)
                    && ok(*waviness, 0., 500.)
                    && extent.is_none_or(|e| ok(e, 0.5, 10_000.))
            }
            BodyShape::Pocket { centre, radii } => {
                point(centre) && radii.iter().all(|&r| ok(r, 0.2, 2000.))
            }
            BodyShape::Nodules {
                centre,
                half_extents,
                count,
                radius,
            } => {
                point(centre)
                    && half_extents.iter().all(|&h| ok(h, 0.1, 5000.))
                    && (1..=512).contains(count)
                    && ok(*radius, 0.1, 50.)
            }
        };
        if !label(&self.id)
            || !self.color.iter().all(|&c| ok(c, 0., 1.))
            || !ok(self.density, 100., 25_000.)
            || self.tags.len() > 8
            || !self.tags.iter().all(|t| label(t))
            || !ok(self.noise, 0., 50.)
            || !shape
        {
            return Err(invalid(format!(
                "Massif body {}: id/tags 1..32 letters, digits, _ or -, colour 0..1, density 100..25000, noise 0..50; vein thickness 0.1..1000, dip 0..90, waviness 0..500, extent 0.5..10000; pocket radii 0.2..2000; nodules count 1..512, radius 0.1..50",
                self.id
            )));
        }
        Ok(())
    }
}

/// A body ready for evaluation: signed distance, negative inside.
enum Lode {
    Sheet {
        point: DVec3,
        normal: DVec3,
        half: f64,
        waviness: f64,
        extent: Option<f64>,
    },
    Spheres(Vec<(DVec3, DVec3)>),
}
struct Lodes {
    shape: Lode,
    noise: f64,
    seed: u64,
}
impl Lodes {
    fn new(b: &Body, seed: u64) -> Self {
        let v = |p: &[f32; 3]| DVec3::from_array(p.map(f64::from));
        let shape = match &b.shape {
            BodyShape::Vein {
                point,
                azimuth_degrees,
                dip_degrees,
                thickness,
                waviness,
                extent,
            } => {
                let dip = f64::from(*dip_degrees).to_radians();
                let az = f64::from(*azimuth_degrees).to_radians();
                Lode::Sheet {
                    point: v(point),
                    normal: DVec3::new(az.cos() * dip.sin(), dip.cos(), az.sin() * dip.sin()),
                    half: f64::from(*thickness) * 0.5,
                    waviness: f64::from(*waviness),
                    extent: extent.map(f64::from),
                }
            }
            BodyShape::Pocket { centre, radii } => Lode::Spheres(vec![(v(centre), v(radii))]),
            BodyShape::Nodules {
                centre,
                half_extents,
                count,
                radius,
            } => Lode::Spheres(
                (0..i64::from(*count))
                    .map(|i| {
                        let r = |k: u64| unit(i, seed ^ k);
                        let o = DVec3::new(r(1), r(2), r(3)) * 2. - DVec3::ONE;
                        let size = f64::from(*radius) * (0.5 + r(4));
                        (
                            v(centre) + o * v(half_extents),
                            DVec3::new(1., 0.6 + 0.8 * r(5), 1.) * size,
                        )
                    })
                    .collect(),
            ),
        };
        Self {
            shape,
            noise: f64::from(b.noise),
            seed,
        }
    }
    fn distance(&self, q: DVec3) -> f64 {
        let d = match &self.shape {
            Lode::Sheet {
                point,
                normal,
                half,
                waviness,
                extent,
            } => {
                let p = q - *point;
                let across = p.dot(*normal);
                let wave = waviness * n3(q / (waviness * 4. + 20.), self.seed ^ 0x5e, 2);
                let d = (across + wave).abs() - half;
                match extent {
                    Some(e) => d.max((p - *normal * across).length() - e),
                    None => d,
                }
            }
            Lode::Spheres(list) => list
                .iter()
                .map(|(c, r)| ((q - *c) / *r).length().mul_add(1., -1.) * r.min_element())
                .fold(f64::INFINITY, f64::min),
        };
        if self.noise > 0. {
            d + self.noise * n3(q / (self.noise * 4. + 1.), self.seed, 2)
        } else {
            d
        }
    }
}

/// Mesh colours: the palette, then one per body.
pub fn colours(m: &Massif) -> Vec<[f32; 3]> {
    m.palette
        .iter()
        .copied()
        .chain(m.bodies.iter().map(|b| b.color))
        .collect()
}

/// A region taken out of the massif's rock.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Cut {
    /// Centre in the massif's local frame (metres; before yaw and position).
    pub centre: [f32; 3],
    pub shape: CutShape,
    /// Broken, uneven surface left by the cut (metres).
    #[serde(default = "cut_roughness")]
    pub roughness: f32,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CutShape {
    Sphere {
        radius: f32,
    },
    /// Box turned by `yaw_degrees` about the vertical, in the massif frame.
    Box {
        half_extents: [f32; 3],
        #[serde(default)]
        yaw_degrees: f32,
    },
}
fn cut_roughness() -> f32 {
    0.4
}

impl Cut {
    pub fn validate(&self) -> Result<()> {
        let ok = |v: f32, lo: f32, hi: f32| v.is_finite() && (lo..=hi).contains(&v);
        let size = match self.shape {
            CutShape::Sphere { radius } => ok(radius, 0.2, 500.),
            CutShape::Box {
                half_extents,
                yaw_degrees,
            } => half_extents.iter().all(|&h| ok(h, 0.1, 500.)) && yaw_degrees.is_finite(),
        };
        if !size
            || !self.centre.iter().all(|&c| ok(c, -10_000., 10_000.))
            || !ok(self.roughness, 0., 20.)
        {
            return Err(invalid(
                "Massif cut: sphere radius 0.2..500 or box half extents 0.1..500, centre within ±10000, roughness 0..20",
            ));
        }
        Ok(())
    }
    /// Largest distance from the centre to the cut's surface.
    pub fn reach(&self) -> f32 {
        let size = match self.shape {
            CutShape::Sphere { radius } => radius,
            CutShape::Box { half_extents, .. } => Vec3::from(half_extents).length(),
        };
        size + self.roughness
    }
}

/// A cut ready for evaluation: signed distance, positive outside.
struct Carve {
    centre: DVec3,
    shape: CutShape,
    turn: DQuat,
    roughness: f64,
    seed: u64,
}
impl Carve {
    fn new(c: &Cut, seed: u64) -> Self {
        let yaw = match c.shape {
            CutShape::Box { yaw_degrees, .. } => f64::from(yaw_degrees).to_radians(),
            CutShape::Sphere { .. } => 0.,
        };
        Self {
            centre: DVec3::from_array(c.centre.map(f64::from)),
            shape: c.shape,
            turn: DQuat::from_rotation_y(-yaw),
            roughness: f64::from(c.roughness),
            seed,
        }
    }
    fn distance(&self, q: DVec3) -> f64 {
        let p = q - self.centre;
        let d = match self.shape {
            CutShape::Sphere { radius } => p.length() - f64::from(radius),
            CutShape::Box { half_extents, .. } => {
                let h = DVec3::from_array(half_extents.map(f64::from));
                let o = (self.turn * p).abs() - h;
                o.max(DVec3::ZERO).length() + o.max_element().min(0.)
            }
        };
        if self.roughness > 0. {
            d + self.roughness * n3(q / (self.roughness * 3. + 0.5), self.seed, 2)
        } else {
            d
        }
    }
}

/// Levels of detail. The massif switches as a whole, so levels never leave
/// gaps; only full detail has collision.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Lod {
    /// Coarse levels after full detail (1..3).
    #[serde(default = "lod_levels")]
    pub levels: u8,
    /// Camera distance (metres) where the first coarse level starts; each
    /// next level starts at twice the previous. 0 picks 600 × resolution,
    /// where a coarse cell covers about 3 pixels of a 1000-pixel, 60° view.
    #[serde(default)]
    pub distance: f32,
    /// Use distance to the massif's oriented bounds instead of its centre.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub distance_from_bounds: bool,
    /// First coarse voxel size as a multiple of the source voxel size.
    /// Later levels double that size. None starts at twice the source size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coarse_scale: Option<f32>,
}
fn lod_levels() -> u8 {
    2
}

fn one() -> f32 {
    1.
}
fn half() -> f32 {
    0.5
}
fn irregularity() -> f32 {
    0.35
}
fn summits() -> f32 {
    0.2
}
fn taper() -> f32 {
    0.15
}
fn spires() -> u8 {
    7
}
fn vertical() -> f32 {
    90.
}
fn width() -> f32 {
    0.3
}
fn continuity() -> f32 {
    0.75
}
fn waviness() -> f32 {
    0.3
}
fn roughness() -> f32 {
    0.3
}
fn major() -> f32 {
    0.15
}
fn rounding() -> f32 {
    0.4
}
fn noise() -> f32 {
    0.4
}
fn noise_scale() -> f32 {
    5.
}
fn base_depth() -> f32 {
    3.
}
fn tile() -> f32 {
    32.
}
fn palette() -> Vec<[f32; 3]> {
    vec![[0.55, 0.53, 0.5]]
}
fn yes() -> bool {
    true
}

impl Massif {
    pub fn validate(&self) -> Result<()> {
        let within = |v: f32, lo: f32, hi: f32| v.is_finite() && (lo..=hi).contains(&v);
        if let Some(l) = &self.lod
            && (!(1..=3).contains(&l.levels)
                || !within(l.distance, 0., 100_000.)
                || l.coarse_scale.is_some_and(|scale| !within(scale, 1.25, 8.)))
        {
            return Err(invalid(
                "Massif lod: levels 1..3, distance 0..100000, coarse scale 1.25..8",
            ));
        }
        if self.id.is_empty()
            || self.id.len() > 40
            || !self
                .id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
        {
            return Err(invalid(
                "Massif ID must be 1..40 ASCII letters, digits, _ or -",
            ));
        }
        let s = &self.shape;
        if !self
            .position
            .iter()
            .all(|v| within(*v, -100_000., 100_000.))
            || !self.yaw_degrees.is_finite()
            || !within(s.height, 1., 3000.)
            || !within(s.width, 1., 5000.)
            || !within(s.depth, 1., 5000.)
            || !within(s.profile, 0.2, 8.)
            || !within(s.irregularity, 0., 1.)
            || !within(s.summits, 0., 1.)
            || !within(s.taper, 0., 0.9)
            || !(1..=MAX_SPIRES).contains(&s.count)
        {
            return Err(invalid(
                "Massif shape: height 1..3000, width/depth 1..5000, profile 0.2..8, irregularity/summits 0..1, taper 0..0.9, count 1..48",
            ));
        }
        if let Some(t) = &self.strata
            && (!within(t.thickness, 0.2, 500.)
                || !within(t.jitter, 0., 1.)
                || !within(t.dip_degrees, 0., 80.)
                || !t.dip_azimuth_degrees.is_finite()
                || !within(t.contrast, 0., 1.)
                || !within(t.recess, 0., 100.)
                || !within(t.terracing, 0., 1.)
                || !within(t.variation, 0., 1.))
        {
            return Err(invalid(
                "Massif strata: thickness 0.2..500, jitter/contrast/terracing/variation 0..1, dip 0..80, recess 0..100",
            ));
        }
        if self.cuts.len() > MAX_CUTS {
            return Err(invalid(format!("A massif takes at most {MAX_CUTS} cuts")));
        }
        for c in &self.cuts {
            c.validate()?;
        }
        if self.bodies.len() > MAX_BODIES {
            return Err(invalid(format!(
                "A massif takes at most {MAX_BODIES} bodies"
            )));
        }
        for b in &self.bodies {
            b.validate()?;
        }
        if self.joints.len() > MAX_JOINT_SETS {
            return Err(invalid("A massif takes at most 3 joint sets"));
        }
        for j in &self.joints {
            if !j.azimuth_degrees.is_finite()
                || !within(j.dip_degrees, 10., 90.)
                || !within(j.spacing, 0.5, 1000.)
                || !within(j.jitter, 0., 1.)
                || !within(j.depth, 0.1, 3000.)
                || !within(j.width, 0., 100.)
                || !within(j.flare, 0., 200.)
                || !within(j.continuity, 0., 1.)
                || !within(j.waviness, 0., 1.)
                || !within(j.bend, 0., 1.)
                || !within(j.length, 0., 10_000.)
                || !within(j.roughness, 0., 20.)
                || !within(j.major, 0., 1.)
            {
                return Err(invalid(
                    "Massif joints: dip 10..90, spacing 0.5..1000, depth 0.1..3000, width 0..100, flare 0..200, length 0..10000, roughness 0..20, jitter/continuity/waviness/bend/major 0..1",
                ));
            }
        }
        let w = &self.weathering;
        if !within(w.rounding, 0., 50.)
            || !within(w.warp, 0., 500.)
            || !within(w.noise, 0., 50.)
            || !within(w.noise_scale, 0.5, 1000.)
            || !within(self.base_depth, 0.5, 500.)
            || !within(self.resolution, 0.1, 50.)
            || !within(self.tile, 4., 1024.)
            || self.tile < 4. * self.resolution
            || self.palette.is_empty()
            || self.palette.len() > MAX_PALETTE
            || !self.palette.iter().flatten().all(|c| within(*c, 0., 1.))
        {
            return Err(invalid(
                "Massif: rounding/noise 0..50, warp 0..500, noise_scale 0.5..1000, base_depth 0.5..500, resolution 0.1..50, tile 4..1024 and at least 4 resolutions, palette 1..6 colours 0..1",
            ));
        }
        Ok(())
    }
}

fn n3(p: DVec3, seed: u64, octaves: u32) -> f64 {
    f64::from(crate::rocks::fbm(p.as_vec3(), seed, octaves))
}
fn unit(i: i64, seed: u64) -> f64 {
    f64::from(crate::rocks::hash(i as i32, (i >> 32) as i32, 7, seed)) * 0.5 + 0.5
}
fn smoothstep(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}
/// Polynomial smooth minimum; `k` is the blend width.
fn smin(a: f64, b: f64, k: f64) -> f64 {
    if k <= 0. {
        return a.min(b);
    }
    let h = (k - (a - b).abs()).max(0.) / k;
    a.min(b) - h * h * k * 0.25
}
fn smax(a: f64, b: f64, k: f64) -> f64 {
    -smin(-a, -b, k)
}

struct Set {
    normal: DVec3,
    spacing: f64,
    jitter: f64,
    depth: f64,
    width: f64,
    flare: f64,
    continuity: f64,
    waviness: f64,
    bend: f64,
    length: f64,
    roughness: f64,
    major: f64,
    seed: u64,
}

struct Spire {
    x: f64,
    z: f64,
    radius: f64,
    height: f64,
}

/// The prepared volume in massif-local metres (base centre at the origin).
pub struct Field {
    form: Form,
    rx: f64,
    rz: f64,
    height: f64,
    profile: f64,
    irregularity: f64,
    summits: f64,
    taper: f64,
    strata: Option<(DVec3, Strata)>,
    sets: Vec<Set>,
    spires: Vec<Spire>,
    rounding: f64,
    noise: f64,
    noise_scale: f64,
    warp: f64,
    base_depth: f64,
    seed: u64,
    palette: usize,
    cuts: Vec<Carve>,
    bodies: Vec<Lodes>,
}

impl Field {
    pub fn new(m: &Massif) -> Self {
        let s = &m.shape;
        let seed = m.seed;
        let strata = m.strata.clone().map(|t| {
            let dip = f64::from(t.dip_degrees).to_radians();
            let az = f64::from(t.dip_azimuth_degrees).to_radians();
            let n = DVec3::new(az.cos() * dip.sin(), dip.cos(), az.sin() * dip.sin());
            (n, t)
        });
        let sets = m
            .joints
            .iter()
            .enumerate()
            .map(|(i, j)| {
                let dip = f64::from(j.dip_degrees).to_radians();
                let az = f64::from(j.azimuth_degrees).to_radians();
                Set {
                    normal: DVec3::new(az.cos() * dip.sin(), dip.cos(), az.sin() * dip.sin()),
                    spacing: f64::from(j.spacing),
                    jitter: f64::from(j.jitter),
                    depth: f64::from(j.depth),
                    width: f64::from(j.width),
                    flare: f64::from(j.flare),
                    continuity: f64::from(j.continuity),
                    waviness: f64::from(j.waviness),
                    bend: f64::from(j.bend),
                    length: if j.length > 0. {
                        f64::from(j.length)
                    } else {
                        f64::from(j.spacing) * 4.
                    },
                    roughness: f64::from(j.roughness),
                    major: f64::from(j.major),
                    seed: seed.wrapping_add(101 + i as u64 * 31),
                }
            })
            .collect();
        let (rx, rz) = (f64::from(s.width) * 0.5, f64::from(s.depth) * 0.5);
        let height = f64::from(s.height);
        let mut spires = Vec::new();
        if s.form == Form::Spires {
            for k in 0..i64::from(s.count) {
                let a = unit(k * 4, seed ^ 0x5151) * std::f64::consts::TAU;
                let r = unit(k * 4 + 1, seed ^ 0x5151).sqrt() * 0.7;
                spires.push(Spire {
                    x: a.cos() * r * rx,
                    z: a.sin() * r * rz,
                    radius: rx.min(rz) * (0.1 + 0.12 * unit(k * 4 + 2, seed ^ 0x5151)),
                    height: height * (0.5 + 0.5 * unit(k * 4 + 3, seed ^ 0x5151)),
                });
            }
        }
        Self {
            form: s.form,
            rx,
            rz,
            height,
            profile: f64::from(s.profile),
            irregularity: f64::from(s.irregularity),
            summits: f64::from(s.summits),
            taper: f64::from(s.taper),
            strata,
            sets,
            spires,
            rounding: f64::from(m.weathering.rounding),
            noise: f64::from(m.weathering.noise),
            noise_scale: f64::from(m.weathering.noise_scale),
            warp: f64::from(m.weathering.warp),
            base_depth: f64::from(m.base_depth),
            cuts: m
                .cuts
                .iter()
                .enumerate()
                .map(|(i, c)| Carve::new(c, m.seed ^ (0xc07 + i as u64)))
                .collect(),
            seed,
            palette: m.palette.len(),
            bodies: m
                .bodies
                .iter()
                .enumerate()
                .map(|(i, b)| Lodes::new(b, m.seed ^ (0xb0d1 + i as u64)))
                .collect(),
        }
    }

    /// Local box that contains every solid point, with margin.
    pub fn bounds(&self) -> (DVec3, DVec3) {
        let spread = 1. + 0.5 * self.irregularity;
        let margin = self.noise + self.rounding + self.warp + 2.;
        let (x, z) = match self.form {
            Form::Wall => (self.rx, self.rz * (1. + 0.25 * self.irregularity)),
            _ => (self.rx * spread, self.rz * spread),
        };
        let top = self.height * (1. + 0.6 * self.summits);
        (
            DVec3::new(-x - margin, -self.base_depth - margin, -z - margin),
            DVec3::new(x + margin, top + margin, z + margin),
        )
    }

    fn crest(&self, x: f64, z: f64) -> f64 {
        let h = self.height;
        let varied = h
            * (1.
                + self.summits
                    * n3(
                        DVec3::new(x / (self.rx * 0.35), 0.5, z / (self.rz * 0.35)),
                        self.seed ^ 0x31,
                        2,
                    ));
        let along = match self.form {
            Form::Ridge => 1. - 0.45 * (x / self.rx).powi(2),
            _ => 1.,
        };
        (varied * along).max(h * 0.15)
    }

    /// Side profile: allowed fraction of the footprint radius at height `h`.
    fn radius(&self, h: f64, top: f64) -> f64 {
        let t = (h / top).max(0.);
        match self.form {
            Form::Peak | Form::Ridge | Form::Spires => 1. - t.powf(self.profile),
            Form::Mesa => 1. - self.taper * t.powf(self.profile),
            Form::Wall => 1. - self.taper * 2. * t.powf(self.profile),
        }
    }

    /// Horizontal footprint distance divided by the side slope, so the
    /// result approximates metres along the surface normal on any slope.
    fn slanted(&self, inset: f64, hp: f64, top: f64, lobes: f64, scale: f64) -> f64 {
        let dh = (top * 0.01).max(0.05);
        let lower = (hp - dh).max(top * 0.02);
        let slope = (self.radius(lower, top) - self.radius(lower + 2. * dh, top)) / (2. * dh)
            * lobes
            * scale;
        inset / (1. + slope * slope).sqrt()
    }

    /// The large form, with the side profile evaluated at `hp` (terracing
    /// moves `hp` to a layer's base so hard layers stand vertical).
    fn form(&self, q: DVec3, hp: f64, lobes: f64, top: f64) -> f64 {
        let scale = self.rx.min(self.rz);
        match self.form {
            Form::Peak | Form::Ridge => {
                let rho = if self.form == Form::Ridge {
                    ((q.x / self.rx).abs().powi(6) + (q.z / self.rz).powi(2)).sqrt()
                } else {
                    ((q.x / self.rx).powi(2) + (q.z / self.rz).powi(2)).sqrt()
                };
                self.slanted(
                    (self.radius(hp, top) * lobes - rho) * scale,
                    hp,
                    top,
                    lobes,
                    scale,
                )
            }
            Form::Mesa => {
                let rho = ((q.x / self.rx).powi(2) + (q.z / self.rz).powi(2)).sqrt();
                smin(
                    self.slanted(
                        (self.radius(hp, top) * lobes - rho) * scale,
                        hp,
                        top,
                        lobes,
                        scale,
                    ),
                    top - q.y,
                    self.rounding * 2.,
                )
            }
            Form::Wall => {
                // Back at z = -rz; the face retreats from +rz as it rises.
                let face = -self.rz + 2. * self.rz * self.radius(hp, top) * lobes;
                let front = self.slanted(face - q.z, hp, top, lobes, 2. * self.rz);
                let ends = self.rx * lobes - q.x.abs();
                smin(
                    smin(
                        front,
                        smin(ends, q.z + self.rz, self.rounding * 4.),
                        self.rounding,
                    ),
                    top - q.y,
                    self.rounding * 2.,
                )
            }
            Form::Spires => {
                let rho = ((q.x / self.rx).powi(2) + (q.z / self.rz).powi(2)).sqrt();
                let base_top = top * 0.25;
                let t = (hp / base_top).max(0.);
                let mut d = ((1. - t) * lobes - rho) * scale;
                for s in &self.spires {
                    let t = (hp / s.height).max(0.);
                    let r = s.radius * (1. - t.powf(self.profile.max(0.6))) * lobes;
                    let dist = ((q.x - s.x).powi(2) + (q.z - s.z).powi(2)).sqrt();
                    d = smax(d, r - dist, self.rounding.max(s.radius * 0.3));
                }
                d
            }
        }
    }

    /// Layer index and hardness (blended near boundaries), plus the height
    /// offset that terracing applies.
    fn layer(&self, q: DVec3, strata: &(DVec3, Strata)) -> (i64, f64, f64) {
        let (n, t) = strata;
        let thick = f64::from(t.thickness);
        let seed = self.seed ^ 0x77;
        let u = q.dot(*n) + 0.15 * thick * n3(q / (thick * 6.), seed, 2);
        let boundary =
            |k: i64| k as f64 * thick + (unit(k, seed) - 0.5) * f64::from(t.jitter) * thick * 0.8;
        let mut k = (u / thick).floor() as i64;
        while boundary(k) > u {
            k -= 1;
        }
        while boundary(k + 1) <= u {
            k += 1;
        }
        let (b0, b1) = (boundary(k), boundary(k + 1));
        let contrast = f64::from(t.contrast);
        let variation = f64::from(t.variation);
        let side = DVec3::new(q.x, 0., q.z) / (thick * 10.);
        let hard = |i: i64| {
            let lateral = variation * 0.6 * n3(side, seed ^ (i as u64).wrapping_mul(13), 2);
            (0.5 + (unit(i, seed ^ 0x99) - 0.5 + lateral) * (1. + 6. * contrast)).clamp(0., 1.)
        };
        let own = hard(k);
        let band = self.rounding.max(thick * 0.08);
        let (to_low, to_high) = (u - b0, b1 - u);
        let blended = if to_low < to_high {
            own + (hard(k - 1) - own) * 0.5 * (1. - smoothstep(0., band, to_low))
        } else {
            own + (hard(k + 1) - own) * 0.5 * (1. - smoothstep(0., band, to_high))
        };
        // Hard layers keep the footprint of their base, then step back in a
        // ledge at their top: the profile height ramps back over `band`.
        let ramp = smoothstep(b1 - band, b1, u);
        let drop = (u - b0) * (1. - ramp);
        // Ledges come and go around the massif.
        let terrace = f64::from(t.terracing)
            * (1. - variation * 0.5 * (1. + n3(side * 2., seed ^ 0x3c, 2))).max(0.);
        (k, blended, drop * own * terrace)
    }

    pub fn density(&self, q: DVec3) -> f64 {
        let top = self.crest(q.x, q.z);
        let lobes = 1.
            + self.irregularity
                * 0.5
                * n3(
                    DVec3::new(
                        q.x / (self.rx * 0.55),
                        // Mesas and walls keep their outline up the cliff.
                        q.y / (self.height
                            * if matches!(self.form, Form::Mesa | Form::Wall) {
                                3.
                            } else {
                                0.6
                            }),
                        q.z / (self.rz * 0.55),
                    ),
                    self.seed ^ 0x11,
                    3,
                );
        let qw = self.warped(q);
        let mut d = if let Some(strata) = &self.strata {
            let (_, hard, drop) = self.layer(qw, strata);
            let d = self.form(q, q.y - drop, lobes, top);
            let t = &strata.1;
            let uneven = 1.
                + f64::from(t.variation)
                    * n3(qw / (f64::from(t.thickness) * 2.5), self.seed ^ 0x7e, 2);
            d - f64::from(t.recess) * (1. - hard) * uneven.max(0.)
        } else {
            self.form(q, q.y, lobes, top)
        };
        let rise = (q.y / self.height).clamp(0., 1.);
        for s in &self.sets {
            let before = d;
            if before < -self.rounding - 1. {
                continue;
            }
            // Two scales of waviness shared by the set...
            let wave = s.waviness
                * s.spacing
                * (0.3 * n3(qw / (s.spacing * 3.), s.seed, 2)
                    + 0.12 * n3(qw / (s.spacing * 0.7), s.seed ^ 0x3, 2));
            let along = qw.dot(s.normal) + wave;
            let k0 = (along / s.spacing).round() as i64;
            for k in k0 - 2..=k0 + 2 {
                let id = k.wrapping_mul(7919) ^ s.seed as i64;
                // ...then each crack strays and bends on its own.
                let stray = s.bend * s.spacing * 0.35 * n3(qw / (s.length * 1.5), id as u64, 2);
                let centre = (k as f64 + (unit(k, s.seed) - 0.5) * s.jitter) * s.spacing;
                let rough = s.roughness * n3(qw / (s.roughness * 4. + 0.5), id as u64 ^ 0x9, 2);
                let gap = (along - centre - stray).abs() + rough;
                let major = unit(k, s.seed ^ 0xabc) < s.major;
                let size = if major {
                    1.
                } else {
                    0.3 + 0.5 * unit(k, s.seed ^ 0xdef)
                };
                let depth = s.depth * if major { 2. } else { size };
                let flare = s.flare * if major { 2. } else { size };
                // Cracks end and resume along their length and height.
                let open = if s.continuity >= 1. {
                    1.
                } else {
                    let c = f64::from(crate::rocks::value_noise(
                        (qw / s.length).as_vec3() + Vec3::splat(k as f32 * 7.31),
                        s.seed ^ 0xc0,
                    ));
                    let threshold = 1. - 2. * s.continuity;
                    smoothstep(threshold, threshold + 0.35, c)
                };
                if open <= 0. {
                    continue;
                }
                let along_width = 1. + 0.4 * n3(qw / (s.spacing * 2.), id as u64 ^ 0x5, 1);
                // Weathering opens cracks near the surface, more toward the top.
                let near_surface = (1. - before / depth).clamp(0., 1.);
                let w = (s.width * size.max(0.6) * along_width
                    + flare * near_surface * (0.4 + 1.2 * rise))
                    * open;
                if gap - w * 0.5 > before + self.rounding {
                    continue;
                }
                let crack = (gap - w * 0.5).max(before - depth);
                d = smin(d, crack, self.rounding);
            }
        }
        d += self.noise * n3(q / self.noise_scale, self.seed ^ 0x5a, 3);
        let mut d = d.min(q.y + self.base_depth);
        for c in &self.cuts {
            d = d.min(c.distance(q));
        }
        d
    }

    /// Large-scale bend applied to strata and fractures.
    fn warped(&self, q: DVec3) -> DVec3 {
        if self.warp <= 0. {
            return q;
        }
        let p = q / (self.height * 0.5);
        q + self.warp
            * DVec3::new(
                n3(p, self.seed ^ 0xa1, 2),
                0.5 * n3(p, self.seed ^ 0xa2, 2),
                n3(p, self.seed ^ 0xa3, 2),
            )
    }

    pub fn normal(&self, q: DVec3, eps: f64) -> DVec3 {
        DVec3::new(
            self.density(q - DVec3::X * eps) - self.density(q + DVec3::X * eps),
            self.density(q - DVec3::Y * eps) - self.density(q + DVec3::Y * eps),
            self.density(q - DVec3::Z * eps) - self.density(q + DVec3::Z * eps),
        )
        .try_normalize()
        .unwrap_or(DVec3::Y)
    }

    /// Palette index at a local point: one colour per stratum.
    /// Colour index: a body (the last that holds `q`), else the stratum's.
    pub fn colour(&self, q: DVec3) -> usize {
        if let Some(b) = self.bodies.iter().rposition(|b| b.distance(q) < 0.) {
            return self.palette + b;
        }
        match &self.strata {
            Some(strata) if self.palette > 1 => {
                let (k, _, _) = self.layer(self.warped(q), strata);
                ((unit(k, self.seed ^ 0xc010) * self.palette as f64) as usize).min(self.palette - 1)
            }
            _ => 0,
        }
    }
}

/// One mesh piece: geometry relative to `centre` (local metres) and its colour.
pub struct Piece {
    pub geometry: crate::meshes::Geometry,
    pub centre: DVec3,
    pub colour: usize,
    /// Level of detail, 0 is full detail.
    pub level: u8,
}

/// Meshes the massif in local space. Tiles run in parallel on one lattice.
pub fn build(m: &Massif) -> Result<(Vec<Piece>, serde_json::Value)> {
    m.validate()?;
    mesh(m, f64::from(m.resolution), f64::from(m.tile))
}

/// Coarse levels use the same field at successively wider voxel spacings.
pub fn build_levels(m: &Massif) -> Result<Vec<Vec<Piece>>> {
    let Some(lod) = &m.lod else {
        return Ok(vec![]);
    };
    (1..=lod.levels)
        .map(|level| {
            let scale = f64::from(lod.coarse_scale.unwrap_or(2.)) * f64::from(1u32 << (level - 1));
            let (pieces, _) = mesh(
                m,
                f64::from(m.resolution) * scale,
                f64::from(m.tile) * scale,
            )?;
            Ok(pieces.into_iter().map(|p| Piece { level, ..p }).collect())
        })
        .collect()
}

/// Geometry in the massif's frame: pieces are meshed around their tile
/// centre; all parts of a massif share one pose so it switches as a whole.
fn placed(piece: Piece) -> crate::meshes::Geometry {
    let c = piece.centre.as_vec3();
    let mut g = piece.geometry;
    for p in &mut g.positions {
        *p = (Vec3::from(*p) + c).to_array();
    }
    g
}

/// Horizon pack with the massif's coarse levels, for its meshes in `scene`.
pub(crate) fn lod_pack(
    scene: &crate::model::Scene,
    m: &Massif,
) -> Result<Option<crate::horizon_lod::generated::Pack>> {
    lod_pack_for_assets(&scene.meshes.assets, m)
}

pub(crate) fn lod_pack_for_assets(
    assets: &[crate::meshes::Asset],
    m: &Massif,
) -> Result<Option<crate::horizon_lod::generated::Pack>> {
    if m.lod.is_none() {
        return Ok(None);
    }
    let prefix = asset_prefix(&m.id);
    let source: Vec<_> = assets
        .iter()
        .filter(|a| generated_by(&m.id, &a.id))
        .map(|a| (a.id.clone(), a.geometry.clone()))
        .collect();
    if source.is_empty() {
        return Ok(None);
    }
    let material = m.material.as_deref().cloned().unwrap_or_default();
    let palette = colours(m);
    let ranges = lod_ranges(m);
    let levels = build_levels(m)?
        .into_iter()
        .enumerate()
        .map(|(k, pieces)| crate::horizon_lod::generated::Level {
            distance_m: ranges[k + 1][0],
            assets: pieces
                .into_iter()
                .enumerate()
                .map(|(n, piece)| {
                    let colour = palette[piece.colour];
                    (
                        crate::meshes::Asset {
                            id: format!("{prefix}lod{}-{n}", k + 1),
                            geometry: std::sync::Arc::new(placed(piece)),
                            shading: m.shading.unwrap_or_default(),
                            material: material.clone(),
                            rig: None,
                            clips: Vec::new(),
                        },
                        colour,
                    )
                })
                .collect(),
        })
        .collect();
    let mut center = [0., m.shape.height * 0.5, 0.];
    let mut half_extents = None;
    if m.lod.as_ref().is_some_and(|lod| lod.distance_from_bounds) {
        let (min, max) = source.iter().flat_map(|(_, geometry)| &geometry.positions).fold(
            (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
            |(min, max), &point| {
                let point = Vec3::from(point);
                (min.min(point), max.max(point))
            },
        );
        center = ((min + max) * 0.5).to_array();
        half_extents = Some(((max - min) * 0.5).to_array());
    }
    let pack = crate::horizon_lod::generated::Pack {
        owner: format!("massif:{}", m.id),
        source_triangles: source.iter().map(|(_, g)| g.triangles.len()).sum(),
        source,
        center,
        half_extents,
        hysteresis: 0.1,
        clusters: None,
        levels,
    };
    pack.validate()?;
    Ok(Some(pack))
}

/// Brings the Horizon packs of the scene's massifs up to date: stale and
/// orphaned ones go, missing ones are built. Failures leave full detail.
pub(crate) fn refresh_lods(
    scene: &crate::model::Scene,
    lods: &mut std::sync::Arc<crate::mesh_lods::Document>,
) -> Vec<String> {
    let owner = |m: &Massif| format!("massif:{}", m.id);
    let wanted: Vec<_> = scene.massifs.iter().filter(|m| m.lod.is_some()).collect();
    let keep = |p: &crate::horizon_lod::generated::Pack| {
        !p.owner.starts_with("massif:")
            || (p.matches(&scene.meshes) && wanted.iter().any(|m| owner(m) == p.owner))
    };
    let missing: Vec<_> = wanted
        .iter()
        .filter(|m| {
            !lods
                .generated
                .iter()
                .any(|p| p.owner == owner(m) && p.matches(&scene.meshes))
        })
        .collect();
    if missing.is_empty() && lods.generated.iter().all(|p| keep(p)) {
        return vec![];
    }
    let mut errors = vec![];
    let document = std::sync::Arc::make_mut(lods);
    document.generated.retain(|p| keep(p));
    for m in missing {
        match lod_pack(scene, m) {
            Ok(Some(p)) => document.generated.push(std::sync::Arc::new(p)),
            Ok(None) => {}
            Err(e) => errors.push(format!("massif {}: {}", m.id, e.message)),
        }
    }
    errors
}

/// Camera distance range per level, measured from the configured reference.
pub fn lod_ranges(m: &Massif) -> Vec<[f32; 2]> {
    let Some(lod) = &m.lod else {
        return vec![[0., f32::MAX]];
    };
    let first = if lod.distance > 0. {
        lod.distance
    } else {
        // A coarse cell of 2 × resolution then spans about 3 pixels of a
        // 1000-pixel-high, 60° view.
        300. * lod.coarse_scale.unwrap_or(2.) * m.resolution
    };
    (0..=lod.levels)
        .map(|level| {
            let near = if level == 0 {
                0.
            } else {
                first * f32::from(1u16 << (level - 1))
            };
            let far = if level == lod.levels {
                f32::MAX
            } else {
                first * f32::from(1u16 << level)
            };
            [near, far]
        })
        .collect()
}

/// Raw tile surfaces of recent builds, per massif and sampling step: a new
/// cut re-extracts only the tiles it reaches. Colours, bodies and placement
/// do not change the surface, so changing them reuses every tile.
struct TileCache {
    id: String,
    step: u64,
    tile: u64,
    shape: Massif,
    tiles: Vec<crate::meshes::Geometry>,
}
const CACHED_BUILDS: usize = 12;
static TILE_CACHE: std::sync::Mutex<Vec<TileCache>> = std::sync::Mutex::new(Vec::new());

/// The recipe fields that decide the surface, without its cuts.
fn surface_recipe(m: &Massif) -> Massif {
    Massif {
        position: [0.; 3],
        yaw_degrees: 0.,
        palette: vec![],
        collision: true,
        material: None,
        shading: None,
        lod: None,
        cuts: vec![],
        bodies: vec![],
        ..m.clone()
    }
}

fn empty_geometry() -> crate::meshes::Geometry {
    crate::meshes::Geometry {
        positions: vec![],
        triangles: vec![],
        material_coordinates: None,
        material_edge: None,
    }
}

fn mesh(m: &Massif, step: f64, tile: f64) -> Result<(Vec<Piece>, serde_json::Value)> {
    let started = std::time::Instant::now();
    let field = Field::new(m);
    let (lo, hi) = field.bounds();
    let lo = (lo / step).floor() * step;
    let tile_cells = (tile / step).round().max(4.) as usize;
    let span = tile_cells as f64 * step;
    let counts = ((hi - lo) / span).ceil().as_uvec3();
    let tiles: Vec<[u32; 3]> = (0..counts.z)
        .flat_map(|z| (0..counts.y).flat_map(move |y| (0..counts.x).map(move |x| [x, y, z])))
        .collect();
    let per_tile = (tile_cells + 3).pow(3);
    let samples = per_tile.saturating_mul(tiles.len());
    if samples > MAX_SAMPLES {
        return Err(invalid(format!(
            "Massif needs about {samples} density samples (limit {MAX_SAMPLES}); raise resolution or reduce the size"
        )));
    }
    let eps = step / 64.;
    // Tiles a cached build of the same surface already has: all but those a
    // later cut reaches.
    let shape = surface_recipe(m);
    let key = (m.id.clone(), step.to_bits(), tile.to_bits());
    let cached: Option<(Vec<crate::meshes::Geometry>, Vec<bool>)> = {
        let cache = TILE_CACHE.lock().unwrap();
        cache
            .iter()
            .find(|c| {
                (c.id.as_str(), c.step, c.tile) == (key.0.as_str(), key.1, key.2)
                    && c.tiles.len() == tiles.len()
                    && c.shape.cuts.len() <= m.cuts.len()
                    && c.shape.cuts[..] == m.cuts[..c.shape.cuts.len()]
                    && Massif {
                        cuts: vec![],
                        ..c.shape.clone()
                    } == shape
            })
            .map(|c| {
                let fresh = &m.cuts[c.shape.cuts.len()..];
                let dirty = tiles
                    .iter()
                    .map(|t| {
                        let min = lo + DVec3::new(t[0] as f64, t[1] as f64, t[2] as f64) * span
                            - DVec3::splat(step * 2.);
                        let max = min + DVec3::splat(span + step * 4.);
                        fresh.iter().any(|cut| {
                            let r = f64::from(cut.reach());
                            let c = DVec3::from_array(cut.centre.map(f64::from));
                            (c - DVec3::splat(r)).cmple(max).all()
                                && (c + DVec3::splat(r)).cmpge(min).all()
                        })
                    })
                    .collect();
                (c.tiles.clone(), dirty)
            })
    };
    let todo: Vec<usize> = match &cached {
        Some((_, dirty)) => (0..tiles.len()).filter(|&i| dirty[i]).collect(),
        None => (0..tiles.len()).collect(),
    };
    let workers = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .clamp(1, 16);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(&i) = todo.get(k) else { break };
                    let t = &tiles[i];
                    let min = lo + DVec3::new(t[0] as f64, t[1] as f64, t[2] as f64) * span;
                    let max = min + DVec3::splat(span);
                    let result = crate::rock_wall::dual::extract_owned(
                        |p| field.density(p),
                        |p| field.normal(p, eps),
                        min - DVec3::splat(step),
                        [tile_cells + 2; 3],
                        step,
                        Some((min, max)),
                    );
                    results
                        .lock()
                        .unwrap()
                        .push((i, min + DVec3::splat(span * 0.5), result));
                }
            });
        }
    });
    let mut all: Vec<crate::meshes::Geometry> = match cached {
        Some((reused, _)) => reused,
        None => vec![empty_geometry(); tiles.len()],
    };
    for (i, _, result) in results.into_inner().unwrap() {
        all[i] = result?.0;
    }
    let reextracted = todo.len();
    {
        let mut cache = TILE_CACHE.lock().unwrap();
        cache.retain(|c| (c.id.as_str(), c.step, c.tile) != (key.0.as_str(), key.1, key.2));
        if cache.len() >= CACHED_BUILDS {
            cache.remove(0);
        }
        cache.push(TileCache {
            id: key.0,
            step: key.1,
            tile: key.2,
            shape: Massif {
                cuts: m.cuts.clone(),
                ..shape
            },
            tiles: all.clone(),
        });
    }
    let mut tiles_out = Vec::with_capacity(all.len());
    for (t, geometry) in tiles.iter().zip(all) {
        if !geometry.triangles.is_empty() {
            let min = lo + DVec3::new(t[0] as f64, t[1] as f64, t[2] as f64) * span;
            tiles_out.push((min + DVec3::splat(span * 0.5), geometry));
        }
    }
    let (keep, floating) = grounded(&tiles_out, -f64::from(m.base_depth) + step * 2.);
    let mut pieces = Vec::new();
    let (mut vertices, mut triangles) = (0usize, 0usize);
    let occupied = tiles_out.len();
    for (tile, (centre, geometry)) in tiles_out.into_iter().enumerate() {
        // Split by colour and keep only referenced vertices.
        let mut groups: Vec<Vec<[u32; 3]>> = vec![Vec::new(); m.palette.len() + m.bodies.len()];
        for (index, t) in geometry.triangles.iter().enumerate() {
            if !keep[tile][index] {
                continue;
            }
            let c = t
                .iter()
                .map(|&i| DVec3::from_array(geometry.positions[i as usize].map(f64::from)))
                .sum::<DVec3>()
                / 3.;
            groups[field.colour(c)].push(*t);
        }
        for (colour, group) in groups.into_iter().enumerate() {
            if group.is_empty() {
                continue;
            }
            let mut map = vec![u32::MAX; geometry.positions.len()];
            let mut positions = Vec::new();
            let mut tris = Vec::with_capacity(group.len());
            for t in group {
                let t = t.map(|i| {
                    let slot = &mut map[i as usize];
                    if *slot == u32::MAX {
                        *slot = positions.len() as u32;
                        let p = DVec3::from_array(geometry.positions[i as usize].map(f64::from));
                        positions.push((p - centre).as_vec3().to_array());
                    }
                    *slot
                });
                let [a, b, c] = t.map(|i| Vec3::from_array(positions[i as usize]));
                if (b - a).cross(c - a).length_squared() > 0. {
                    tris.push(t);
                }
            }
            if tris.is_empty() {
                continue;
            }
            vertices += positions.len();
            triangles += tris.len();
            if triangles > MAX_TRIANGLES {
                return Err(invalid(
                    "Massif exceeds 3M triangles; raise resolution or reduce the size",
                ));
            }
            pieces.push(Piece {
                geometry: crate::meshes::Geometry {
                    positions,
                    triangles: tris,
                    material_edge: None,
                    material_coordinates: None,
                },
                centre,
                colour,
                level: 0,
            });
        }
    }
    if pieces.is_empty() {
        return Err(invalid("Massif produced no surface"));
    }
    let report = serde_json::json!({
        "pieces": pieces.len(), "tiles": tiles.len(), "occupied_tiles": occupied,
        "vertices": vertices, "triangles": triangles, "density_samples": samples,
        "resolution_m": step, "local_bounds": [lo.to_array(), hi.to_array()],
        "seconds": started.elapsed().as_secs_f64(), "workers": workers,
        "floating_triangles_removed": floating, "tiles_extracted": reextracted,
        "extraction": "dual_contouring_tiles",
    });
    Ok((pieces, report))
}

/// Marks the triangles of surface pieces that reach the base; pieces cut
/// loose by cracks and left hanging in the air are dropped. Tiles share
/// vertex positions exactly at their seams, so positions weld them.
fn grounded(tiles: &[(DVec3, crate::meshes::Geometry)], base: f64) -> (Vec<Vec<bool>>, usize) {
    // Welded by millimetre: seam vertices agree to far better than that.
    let mut ids = std::collections::HashMap::<[i64; 3], usize>::new();
    let mut parent: Vec<usize> = Vec::new();
    fn find(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    let mut local = Vec::with_capacity(tiles.len());
    for (_, g) in tiles {
        let map: Vec<usize> = g
            .positions
            .iter()
            .map(|p| {
                let key = p.map(|v| (f64::from(v) * 1000.).round() as i64);
                *ids.entry(key).or_insert_with(|| {
                    parent.push(parent.len());
                    parent.len() - 1
                })
            })
            .collect();
        for t in &g.triangles {
            let [a, b, c] = t.map(|i| map[i as usize]);
            for (x, y) in [(a, b), (b, c)] {
                let (rx, ry) = (find(&mut parent, x), find(&mut parent, y));
                if rx != ry {
                    parent[rx] = ry;
                }
            }
        }
        local.push(map);
    }
    let mut low = vec![f64::INFINITY; parent.len()];
    for ((_, g), map) in tiles.iter().zip(&local) {
        for (p, &id) in g.positions.iter().zip(map) {
            let root = find(&mut parent, id);
            low[root] = low[root].min(f64::from(p[1]));
        }
    }
    let mut removed = 0;
    let keep = tiles
        .iter()
        .zip(&local)
        .map(|((_, g), map)| {
            g.triangles
                .iter()
                .map(|t| {
                    let root = find(&mut parent, map[t[0] as usize]);
                    let ok = low[root] <= base;
                    removed += usize::from(!ok);
                    ok
                })
                .collect()
        })
        .collect();
    (keep, removed)
}

/// Breaking rock out of a massif: the region is cut from its volume and the
/// rock that filled it becomes loose granular stones.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Break {
    pub massif: String,
    /// World centre of the region (metres). Give this or `aim`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub centre: Option<[f32; 3]>,
    /// Place the region where a ray first meets the scene's fixed surfaces,
    /// `depth` metres into the rock: how a tool aimed at a face strikes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aim: Option<Aim>,
    /// Region shape; a box's yaw is in world degrees.
    pub shape: CutShape,
    /// Broken, uneven surface left in the massif (metres).
    #[serde(default = "cut_roughness")]
    pub roughness: f32,
    /// Typical fragment size (metres, 0.2..20).
    #[serde(default = "fragment_size")]
    pub fragment_size: f32,
    /// Distinct stone shapes kept for this massif (1..8); later breaks reuse
    /// them.
    #[serde(default = "fragment_variants")]
    pub variants: u8,
    /// Granular material for every stone; by default one per rock colour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    /// Keep the stones fixed where they broke until something disturbs them.
    #[serde(default)]
    pub anchored: bool,
    /// How the rock comes out.
    #[serde(default)]
    pub tool: Tool,
}

/// What does the extracting, which decides the pieces.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Tool {
    /// Blasting, picks or collapse: irregular pieces of about
    /// `fragment_size`, and a rough wall left behind.
    #[default]
    Break,
    /// A quarry saw: a box region comes out as rectangular blocks of `block`
    /// edge lengths (metres) on a grid aligned with the box, and leaves clean
    /// faces. Blocks that are not nearly all rock (at the surface or the
    /// box's edge) come out as irregular pieces.
    Saw { block: [f32; 3] },
}
/// A ray from a tool to the rock face (world metres).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Aim {
    pub origin: [f32; 3],
    pub direction: [f32; 3],
    /// How far behind the face the region's centre lies (metres).
    #[serde(default)]
    pub depth: f32,
    #[serde(default = "aim_reach")]
    pub max_distance: f32,
}
fn aim_reach() -> f32 {
    500.
}

fn fragment_size() -> f32 {
    1.5
}
fn fragment_variants() -> u8 {
    5
}

impl Break {
    pub fn validate(&self) -> Result<()> {
        let ok = |v: f32, lo: f32, hi: f32| v.is_finite() && (lo..=hi).contains(&v);
        match (&self.centre, &self.aim) {
            (Some(c), None) if c.iter().all(|&v| ok(v, -100_000., 100_000.)) => {}
            (None, Some(a))
                if a.origin.iter().all(|&v| ok(v, -100_000., 100_000.))
                    && a.direction.iter().all(|v| v.is_finite())
                    && Vec3::from(a.direction).length() > 1e-6
                    && ok(a.depth, -500., 500.)
                    && ok(a.max_distance, 0.1, 10_000.) => {}
            _ => {
                return Err(invalid(
                    "Massif break: give centre or aim (origin, direction, depth -500..500, max_distance 0.1..10000)",
                ));
            }
        }
        if !ok(self.fragment_size, 0.2, 20.) || !(1..=8).contains(&self.variants) {
            return Err(invalid(
                "Massif break: fragment_size 0.2..20, variants 1..8",
            ));
        }
        if self
            .material
            .as_ref()
            .is_some_and(|m| m.is_empty() || m.len() > 64)
        {
            return Err(invalid("Massif break: material is a granular material ID"));
        }
        Cut {
            centre: [0.; 3],
            shape: self.shape,
            roughness: self.roughness,
        }
        .validate()
    }
    /// The cut in the massif's frame, around world point `centre`.
    pub fn cut(&self, m: &Massif, centre: [f32; 3]) -> Cut {
        let local = rotation(m).inverse()
            * (DVec3::from_array(centre.map(f64::from))
                - DVec3::from_array(m.position.map(f64::from)));
        let shape = match self.shape {
            CutShape::Box {
                half_extents,
                yaw_degrees,
            } => CutShape::Box {
                half_extents,
                yaw_degrees: yaw_degrees - m.yaw_degrees,
            },
            s => s,
        };
        Cut {
            centre: local.as_vec3().to_array(),
            shape,
            // Sawn faces are clean.
            roughness: match self.tool {
                Tool::Saw { .. } => 0.,
                Tool::Break => self.roughness,
            },
        }
    }
}

/// One piece of extracted rock in the massif's frame.
pub struct Fragment {
    pub centre: DVec3,
    /// Outline points relative to `centre` (irregular pieces).
    pub points: Vec<DVec3>,
    /// A whole sawn block: its edge lengths, turned by `turn`.
    pub block: Option<DVec3>,
    pub turn: DQuat,
    /// Largest extent (metres).
    pub extent: f64,
    pub colour: usize,
    pub volume: f64,
    /// Came loose: rock outside the region that the cut left hanging.
    pub loose: bool,
}

pub struct Extraction {
    pub fragments: Vec<Fragment>,
    /// Sampling interval used (metres).
    pub step: f64,
}

pub const MAX_FRAGMENTS: usize = 4000;
const MAX_EXTRACTION_SAMPLES: f64 = 8.0e6;
/// Share of a sawn block that must be rock for it to come out whole.
const WHOLE_BLOCK: f64 = 0.92;

/// Outline of a group of samples in 26 directions, relative to their mean.
fn outline(samples: &[DVec3], step: f64) -> Option<(DVec3, Vec<DVec3>, f64)> {
    if samples.len() < 4 {
        return None;
    }
    let centre = samples.iter().copied().sum::<DVec3>() / samples.len() as f64;
    let mut points: Vec<DVec3> = Vec::new();
    for z in -1..=1 {
        for y in -1..=1 {
            for x in -1..=1 {
                let d = DVec3::new(f64::from(x), f64::from(y), f64::from(z));
                if d == DVec3::ZERO {
                    continue;
                }
                let d = d.normalize();
                let p = samples
                    .iter()
                    .copied()
                    .max_by(|a, b| a.dot(d).total_cmp(&b.dot(d)))
                    .expect("non-empty");
                let p = p - centre + d * step * 0.5;
                if !points.iter().any(|q| q.distance_squared(p) < 1e-9) {
                    points.push(p);
                }
            }
        }
    }
    let (min, max) = points.iter().fold(
        (DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY)),
        |(a, b), p| (a.min(*p), b.max(*p)),
    );
    if points.len() < 4 || (max - min).min_element() < step * 0.5 {
        return None;
    }
    Some((centre, points, (max - min).max_element()))
}

/// The rock type most of a piece is: votes at its centre and halfway to
/// each outline point.
fn majority(field: &Field, centre: DVec3, points: &[DVec3]) -> usize {
    let mut votes = std::collections::BTreeMap::<usize, usize>::new();
    *votes.entry(field.colour(centre)).or_default() += 2;
    for p in points {
        *votes.entry(field.colour(centre + *p * 0.5)).or_default() += 1;
    }
    votes
        .into_iter()
        .max_by_key(|&(c, n)| (n, std::cmp::Reverse(c)))
        .map_or(0, |(c, _)| c)
}

/// Groups samples by nearest jittered seed: Voronoi cells of about `size`.
fn voronoi(samples: Vec<DVec3>, size: f64, seed: u64) -> Vec<Vec<DVec3>> {
    let site = |c: [i64; 3]| {
        let h = |k: u64| {
            unit(
                c[0].wrapping_mul(73_856_093)
                    ^ c[1].wrapping_mul(19_349_663)
                    ^ c[2].wrapping_mul(83_492_791),
                seed ^ k,
            )
        };
        (DVec3::new(c[0] as f64, c[1] as f64, c[2] as f64)
            + DVec3::splat(0.5)
            + (DVec3::new(h(1), h(2), h(3)) - DVec3::splat(0.5)) * 0.8)
            * size
    };
    let mut cells = std::collections::BTreeMap::<[i64; 3], Vec<DVec3>>::new();
    for q in samples {
        let c = (q / size).floor();
        let c = [c.x as i64, c.y as i64, c.z as i64];
        let mut best = (f64::INFINITY, c);
        for dz in -1..=1 {
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let o = [c[0] + dx, c[1] + dy, c[2] + dz];
                    let d = site(o).distance_squared(q);
                    if d < best.0 {
                        best = (d, o);
                    }
                }
            }
        }
        cells.entry(best.1).or_default().push(q);
    }
    cells.into_values().collect()
}

/// The rock a cut takes out, and the rock it leaves hanging, as pieces.
///
/// The region and a margin around it are sampled on a grid. Rock inside the
/// cut comes out; rock outside it that no longer connects to the margin's
/// edge (and so to the rest of the massif) and touches the cut comes loose
/// too. `Break` splits both into Voronoi cells of about `size`; `Saw` cuts
/// the region into blocks on a grid aligned with its box, and blocks that
/// are not nearly all rock come out as irregular pieces.
pub fn extract(m: &Massif, cut: &Cut, tool: &Tool, size: f64) -> Result<Extraction> {
    let field = Field::new(m);
    let carve = Carve::new(cut, m.seed ^ (0xc07 + m.cuts.len() as u64));
    let reach = f64::from(cut.reach());
    let half = reach * 2. + 2.;
    let mut step = match tool {
        Tool::Break => size / 4.,
        Tool::Saw { block } => f64::from(block.iter().copied().fold(f32::MAX, f32::min)) / 6.,
    }
    .max(0.05);
    while (2. * half / step).powi(3) > MAX_EXTRACTION_SAMPLES {
        step *= 1.25;
    }
    let n = (2. * half / step).ceil() as usize;
    let lo = carve.centre - DVec3::splat(half);
    let at = |i: usize, j: usize, k: usize| {
        lo + (DVec3::new(i as f64, j as f64, k as f64) + DVec3::splat(0.5)) * step
    };
    // 0 air, 1 rock in the cut, 2 rock outside it, 3 air in the cut.
    let mut label = vec![0u8; n * n * n];
    {
        let rows = std::sync::Mutex::new(&mut label);
        let next = std::sync::atomic::AtomicUsize::new(0);
        let workers = std::thread::available_parallelism()
            .map(|w| w.get())
            .unwrap_or(4)
            .clamp(1, 16);
        std::thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(|| {
                    loop {
                        let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if k >= n {
                            break;
                        }
                        let mut slab = vec![0u8; n * n];
                        for j in 0..n {
                            for i in 0..n {
                                let q = at(i, j, k);
                                let inside = carve.distance(q) < 0.;
                                let rock = field.density(q) > 0.;
                                slab[j * n + i] = match (inside, rock) {
                                    (true, true) => 1,
                                    (true, false) => 3,
                                    (false, true) => 2,
                                    (false, false) => 0,
                                };
                            }
                        }
                        rows.lock().unwrap()[k * n * n..(k + 1) * n * n].copy_from_slice(&slab);
                    }
                });
            }
        });
    }
    let index = |i: usize, j: usize, k: usize| (k * n + j) * n + i;
    let neighbours = |c: usize| {
        let (i, j, k) = (c % n, (c / n) % n, c / (n * n));
        let mut out = [usize::MAX; 6];
        if i > 0 {
            out[0] = c - 1;
        }
        if i + 1 < n {
            out[1] = c + 1;
        }
        if j > 0 {
            out[2] = c - n;
        }
        if j + 1 < n {
            out[3] = c + n;
        }
        if k > 0 {
            out[4] = c - n * n;
        }
        if k + 1 < n {
            out[5] = c + n * n;
        }
        out
    };
    // Rock outside the cut that reaches the margin's edge stays attached.
    let mut attached = vec![false; label.len()];
    let mut stack = Vec::new();
    for k in 0..n {
        for j in 0..n {
            for i in 0..n {
                let edge = i == 0 || j == 0 || k == 0 || i + 1 == n || j + 1 == n || k + 1 == n;
                let c = index(i, j, k);
                if edge && label[c] == 2 {
                    attached[c] = true;
                    stack.push(c);
                }
            }
        }
    }
    while let Some(c) = stack.pop() {
        for o in neighbours(c) {
            if o != usize::MAX && label[o] == 2 && !attached[o] {
                attached[o] = true;
                stack.push(o);
            }
        }
    }
    // Hanging rock: components that touch the cut.
    let mut loose = Vec::new();
    let mut seen = vec![false; label.len()];
    for start in 0..label.len() {
        if label[start] != 2 || attached[start] || seen[start] {
            continue;
        }
        let mut component = vec![start];
        seen[start] = true;
        let mut touches = false;
        let mut k = 0;
        while k < component.len() {
            for o in neighbours(component[k]) {
                if o == usize::MAX {
                    continue;
                }
                touches |= label[o] == 1 || label[o] == 3;
                if label[o] == 2 && !attached[o] && !seen[o] {
                    seen[o] = true;
                    component.push(o);
                }
            }
            k += 1;
        }
        if touches {
            loose.extend(component);
        }
    }
    let point = |c: usize| at(c % n, (c / n) % n, c / (n * n));
    let inside: Vec<DVec3> = (0..label.len())
        .filter(|&c| label[c] == 1)
        .map(point)
        .collect();
    let hanging: Vec<DVec3> = loose.into_iter().map(point).collect();
    let seed = m.seed ^ 0xf4a6 ^ m.cuts.len() as u64;
    let cell = step.powi(3);
    let mut out = Vec::new();
    let piece = |samples: &[DVec3], loose: bool, out: &mut Vec<Fragment>| -> Result<()> {
        if let Some((centre, points, extent)) = outline(samples, step) {
            let colour = majority(&field, centre, &points);
            out.push(Fragment {
                centre,
                points,
                block: None,
                turn: DQuat::IDENTITY,
                extent,
                colour,
                volume: samples.len() as f64 * cell,
                loose,
            });
        }
        if out.len() > MAX_FRAGMENTS {
            return Err(invalid(format!(
                "The cut makes more than {MAX_FRAGMENTS} pieces; use larger pieces or a smaller region"
            )));
        }
        Ok(())
    };
    match tool {
        Tool::Break => {
            for group in voronoi(inside, size, seed) {
                piece(&group, false, &mut out)?;
            }
        }
        Tool::Saw { block } => {
            let block = DVec3::from_array(block.map(f64::from));
            let CutShape::Box { half_extents, .. } = cut.shape else {
                return Err(invalid("A saw cuts a box"));
            };
            let h = DVec3::from_array(half_extents.map(f64::from));
            let turn = carve.turn.inverse();
            let mut cells = std::collections::BTreeMap::<[i64; 3], Vec<DVec3>>::new();
            for q in inside {
                let c = ((carve.turn * (q - carve.centre) + h) / block).floor();
                cells
                    .entry([c.x as i64, c.y as i64, c.z as i64])
                    .or_default()
                    .push(q);
            }
            for (c, samples) in cells {
                let min = DVec3::new(c[0] as f64, c[1] as f64, c[2] as f64) * block - h;
                let max = (min + block).min(h);
                let size = max - min;
                let full = (block.x * block.y * block.z) / cell;
                if (size - block).abs().max_element() < 1e-6
                    && samples.len() as f64 >= full * WHOLE_BLOCK
                {
                    let centre = carve.centre + turn * ((min + max) * 0.5);
                    let corners: Vec<DVec3> = (0..8)
                        .map(|k| {
                            let s = DVec3::new(
                                if k & 1 == 0 { -0.5 } else { 0.5 },
                                if k & 2 == 0 { -0.5 } else { 0.5 },
                                if k & 4 == 0 { -0.5 } else { 0.5 },
                            );
                            turn * (s * block)
                        })
                        .collect();
                    out.push(Fragment {
                        centre,
                        points: vec![],
                        block: Some(block),
                        turn,
                        extent: block.max_element(),
                        colour: majority(&field, centre, &corners),
                        volume: block.x * block.y * block.z,
                        loose: false,
                    });
                } else {
                    piece(&samples, false, &mut out)?;
                }
            }
        }
    }
    let loose_size = match tool {
        Tool::Break => size,
        Tool::Saw { block } => f64::from(block.iter().copied().fold(0., f32::max)),
    };
    for group in voronoi(hanging, loose_size, seed ^ 0x100) {
        piece(&group, true, &mut out)?;
    }
    Ok(Extraction {
        fragments: out,
        step,
    })
}

/// Signed distance from the region `cut` removes, in the massif's frame,
/// for a cut about to be added to `m`.
pub fn cut_distance(m: &Massif, cut: &Cut, q: DVec3) -> f64 {
    Carve::new(cut, m.seed ^ (0xc07 + m.cuts.len() as u64)).distance(q)
}

/// Scenes that store massif recipes.
pub const SCENE_VERSION: u32 = 144;
pub const MAX_MASSIFS: usize = 64;

/// Whether `asset` is one of the meshes generated for massif `id`; a massif
/// named `a` never claims the meshes of one named `a-b`.
fn generated_by(id: &str, asset: &str) -> bool {
    asset
        .strip_prefix("massif-")
        .and_then(|r| r.strip_prefix(id))
        .and_then(|r| r.strip_prefix('-'))
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

fn asset_prefix(id: &str) -> String {
    format!("massif-{id}-")
}

/// Validates the recipes a scene stores.
pub(crate) fn validate_scene(scene: &crate::model::Scene) -> Result<()> {
    if scene.massifs.is_empty() {
        return Ok(());
    }
    if scene.version < SCENE_VERSION {
        return Err(invalid(format!(
            "Massif recipes require scene{SCENE_VERSION} or newer"
        )));
    }
    if scene.massifs.len() > MAX_MASSIFS {
        return Err(invalid(format!(
            "A scene stores at most {MAX_MASSIFS} massifs"
        )));
    }
    let mut ids = std::collections::BTreeSet::new();
    for m in &scene.massifs {
        m.validate()?;
        if !ids.insert(m.id.as_str()) {
            return Err(invalid(format!("Duplicate massif id {}", m.id)));
        }
    }
    Ok(())
}

/// Removes the meshes generated for massif `id`; true if any existed.
pub(crate) fn remove_outputs(scene: &mut crate::model::Scene, id: &str) -> bool {
    let meshes = &mut scene.meshes;
    let before = meshes.assets.len() + meshes.instances.len();
    let gone: std::collections::BTreeSet<String> = meshes
        .instances
        .iter()
        .filter(|i| generated_by(id, &i.asset))
        .map(|i| i.id.clone())
        .collect();
    meshes.instances.retain(|i| !gone.contains(&i.id));
    meshes.assets.retain(|a| !generated_by(id, &a.id));
    scene.collision_meshes.retain(|c| !gone.contains(c));
    before != meshes.assets.len() + meshes.instances.len()
}

/// Builds massif `m` into the scene, replacing meshes generated earlier
/// under the same id. The recipe itself is not stored here.
pub(crate) fn install(scene: &mut crate::model::Scene, m: &Massif) -> Result<serde_json::Value> {
    let (assets, mut report) = build_assets(m)?;
    let replaced = remove_outputs(scene, &m.id);
    let rotation = rotation(m);
    let origin = DVec3::from_array(m.position.map(f64::from));
    for (n, (asset, colour)) in assets.into_iter().enumerate() {
        let instance = format!("{}-{n}", m.id);
        if scene.meshes.instances.iter().any(|i| i.id == instance) {
            return Err(invalid(format!(
                "Instance {instance} already exists and is not part of massif {}",
                m.id
            )));
        }
        let asset_id = asset.id.clone();
        scene.meshes.assets.push(asset);
        scene.meshes.instances.push(crate::meshes::Instance {
            id: instance.clone(),
            asset: asset_id,
            position: origin.as_vec3().to_array(),
            rotation: rotation.as_quat().to_array(),
            scale: 1.,
            color: colour,
            playback: None,
            attachment: None,
        });
        if m.collision {
            scene.collision_meshes.push(instance);
        }
    }
    report["massif"] = serde_json::json!(m.id);
    report["replaced_previous"] = serde_json::json!(replaced);
    Ok(report)
}

type PositionedAsset = (crate::meshes::Asset, [f32; 3]);

pub(crate) fn build_assets(m: &Massif) -> Result<(Vec<PositionedAsset>, serde_json::Value)> {
    let (pieces, report) = build(m)?;
    let palette = colours(m);
    let material = m.material.as_deref().cloned().unwrap_or_default();
    let prefix = asset_prefix(&m.id);
    let assets = pieces
        .into_iter()
        .enumerate()
        .map(|(index, piece)| {
            let colour = palette[piece.colour];
            let asset = crate::meshes::Asset {
                id: format!("{prefix}{index}"),
                geometry: std::sync::Arc::new(placed(piece)),
                shading: m.shading.unwrap_or_default(),
                material: material.clone(),
                rig: None,
                clips: Vec::new(),
            };
            (asset, colour)
        })
        .collect();
    Ok((assets, report))
}

/// Rebuilds stored recipes whose meshes are absent, as after loading a
/// scene file, which stores the recipe but not the generated meshes.
pub(crate) fn materialize(scene: &mut crate::model::Scene) -> Result<()> {
    let recipes = scene.massifs.clone();
    for m in &recipes {
        if !scene
            .meshes
            .assets
            .iter()
            .any(|a| generated_by(&m.id, &a.id))
        {
            install(scene, m)?;
        }
    }
    Ok(())
}

/// The scene as written to a file: massif meshes are derived from the stored
/// recipes and left out. None when the scene stores no recipe.
pub(crate) fn without_outputs(scene: &crate::model::Scene) -> Option<crate::model::Scene> {
    if scene.massifs.is_empty() {
        return None;
    }
    let mut copy = scene.clone();
    for m in &scene.massifs {
        remove_outputs(&mut copy, &m.id);
    }
    Some(copy)
}

/// World rotation of a massif.
pub fn rotation(m: &Massif) -> DQuat {
    DQuat::from_rotation_y(f64::from(m.yaw_degrees).to_radians())
}
