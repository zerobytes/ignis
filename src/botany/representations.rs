//! Generator-owned semantic/image representations, projected Horizon consumption.
use super::{Recipe, bake};
use crate::{
    materials, meshes,
    model::{Result, invalid},
};
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};
mod selection;
pub(crate) use selection::{FarPlant, Selector};
const MAGIC: &[u8; 8] = b"IGPLANT5";
pub const MAX_BYTES: usize = 512 * 1024 * 1024;
/// A package's optional near level (`levels[2]`) serves plants up to this
/// multiple of the geometric level's maximum diameter; larger draws the source.
pub const NEAR_FACTOR: f32 = 4.;
#[derive(Clone, Serialize, Deserialize)]
pub struct Source {
    pub id: String,
    pub hash: [u8; 32],
    pub tint: [f32; 3],
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Group {
    pub organ: String,
    pub leaves: usize,
    pub parent: Option<String>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Asset {
    pub id: String,
    pub geometry: Arc<meshes::Geometry>,
    pub normals: Arc<Vec<[f32; 3]>>,
    pub material: usize,
}
/// Hemi-octahedral image of the whole plant: `grid`×`grid` frames of
/// `frame_px` pixels, seen from directions over the upper hemisphere and
/// framed by the package's bounding sphere. Mips are per frame and stored
/// finest first; frames never share texels.
#[derive(Clone, Serialize, Deserialize)]
pub struct Impostor {
    pub grid: u8,
    pub frame_px: u16,
    pub mips: u8,
    /// sRGB albedo and coverage, RGBA8.
    #[serde(with = "bytes")]
    pub albedo: Arc<Vec<u8>>,
    /// Octahedral object-space normal (RG), depth along the frame axis as
    /// `z / radius * 0.5 + 0.5` (B) and thin-surface transmission (A), RGBA8.
    #[serde(with = "bytes")]
    pub surface: Arc<Vec<u8>>,
    /// Per frame, the rectangle its pixels cover on the frame's plane, in
    /// the plant's units: centre along the frame's right and up axes from
    /// the bounding-sphere centre, then half width and half height. Each
    /// frame is cropped to the plant's own silhouette from that direction,
    /// so a tall narrow tree fills its frames instead of a sphere's square.
    pub rects: Vec<[f32; 4]>,
}
impl Impostor {
    pub fn atlas_px(&self) -> u32 {
        u32::from(self.grid) * u32::from(self.frame_px)
    }
    pub fn mip_bytes(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.mips).map(|m| ((self.atlas_px() >> m) as usize).pow(2) * 4)
    }
    fn valid(&self) -> bool {
        (4..=16).contains(&self.grid)
            && self.frame_px.is_power_of_two()
            && (16..=256).contains(&self.frame_px)
            && self.mips >= 1
            && u32::from(self.mips) <= self.frame_px.ilog2() - 2
            && self.albedo.len() == self.mip_bytes().sum::<usize>()
            && self.surface.len() == self.albedo.len()
            && self.rects.len() == usize::from(self.grid).pow(2)
            && self
                .rects
                .iter()
                .all(|r| r.iter().all(|v| v.is_finite()) && r[2] > 0. && r[3] > 0.)
    }
}
mod bytes {
    use serde::{Deserializer, Serializer, de};
    use std::sync::Arc;
    pub fn serialize<S: Serializer>(v: &Arc<Vec<u8>>, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_bytes(v)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Arc<Vec<u8>>, D::Error> {
        struct Bytes;
        impl<'de> de::Visitor<'de> for Bytes {
            type Value = Vec<u8>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a byte string")
            }
            fn visit_bytes<E: de::Error>(self, v: &[u8]) -> std::result::Result<Vec<u8>, E> {
                Ok(v.to_vec())
            }
            fn visit_byte_buf<E: de::Error>(self, v: Vec<u8>) -> std::result::Result<Vec<u8>, E> {
                Ok(v)
            }
        }
        d.deserialize_byte_buf(Bytes).map(Arc::new)
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Pack {
    pub version: u8,
    pub prefix: String,
    pub recipe_hash: [u8; 32],
    pub source: Vec<Source>,
    pub source_triangles: usize,
    pub center: [f32; 3],
    pub radius: f32,
    pub groups: Vec<Group>,
    pub materials: Vec<materials::Material>,
    pub assets: Vec<Asset>,
    pub levels: Vec<Vec<usize>>,
    pub impostor: Option<Impostor>,
    pub limits_px: [f32; 4],
    pub warnings: Vec<String>,
    #[serde(skip)]
    pub preview: Option<u8>,
    #[serde(skip)]
    refs: Vec<meshes::Asset>,
}
impl Pack {
    pub fn owns(&self, id: &str) -> bool {
        self.source.iter().any(|p| p.id == id)
    }
    pub fn matches(&self, doc: &meshes::Document) -> bool {
        self.refs.iter().all(|a| {
            doc.assets.iter().any(|b| {
                b.id == a.id
                    && Arc::ptr_eq(&a.geometry, &b.geometry)
                    && a.material == b.material
                    && a.shading == b.shading
            })
        }) && self.refs.len() == self.source.len()
    }
    pub fn bind(&mut self, doc: &meshes::Document) -> Result<()> {
        let mut refs = vec![];
        for s in &self.source {
            let a = doc.asset(&s.id)?;
            if crate::distant::digest(a) != s.hash {
                return Err(invalid("Stale plant render package"));
            }
            refs.push(a.clone());
        }
        // A decoded sidecar must reuse the original source's material resources,
        // not upload equal large bark/moss textures a second time.
        for material in &mut self.materials {
            if let Some(source) = refs.iter().find(|a| a.material == *material) {
                *material = source.material.clone();
            }
        }
        self.refs = refs;
        self.validate()
    }
    pub fn validate(&self) -> Result<()> {
        if !super::identifier(&self.prefix)
            || self.version != 4
            || self.source.is_empty()
            || self.source.len() > 256
            || self.prefix.len() > 64
            || !Vec3::from(self.center).is_finite()
            || !self.radius.is_finite()
            || self.radius <= 0.
            || !(2..=3).contains(&self.levels.len())
            || self.assets.len() > 512
            || self.materials.len() > 512
            || self.impostor.as_ref().is_some_and(|i| !i.valid())
        {
            return Err(invalid("Invalid plant render package"));
        }
        if self.limits_px.iter().any(|p| !p.is_finite() || *p <= 0.)
            || self.limits_px.windows(2).any(|w| w[0] <= w[1])
        {
            return Err(invalid("Invalid plant projected policy"));
        }
        for m in &self.materials {
            m.validate()?;
        }
        let mut sources = std::collections::BTreeSet::new();
        for source in &self.source {
            if (source.id.is_empty()
                || source.id.len() > 64
                || !source
                    .id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'))
                || !sources.insert(&source.id)
                || source.tint.iter().any(|v| !v.is_finite() || *v < 0.)
            {
                return Err(invalid("Invalid plant source identity/tint"));
            }
        }
        for asset in &self.refs {
            for point in &asset.geometry.positions {
                if (Vec3::from(*point) - Vec3::from(self.center)).length() > self.radius * 1.001 {
                    return Err(invalid("Plant source outside package bounds"));
                }
            }
        }
        let mut names = std::collections::BTreeSet::new();
        for a in &self.assets {
            if !a.id.starts_with(&format!("{}_plant_", self.prefix))
                || !names.insert(&a.id)
                || self.source.iter().any(|s| s.id == a.id)
            {
                return Err(invalid("Invalid plant derived identity"));
            }
            if a.material >= self.materials.len()
                || a.normals.len() != a.geometry.positions.len()
                || a.normals.iter().flatten().any(|v| !v.is_finite())
            {
                return Err(invalid("Invalid plant render asset"));
            }
            let d = meshes::Document {
                assets: vec![a.to_asset(&self.materials)],
                ..Default::default()
            };
            d.validate()?;
        }
        if self
            .levels
            .iter()
            .any(|l| l.len() != self.source.len() || l.iter().any(|i| *i >= self.assets.len()))
        {
            return Err(invalid("Invalid plant representation references"));
        }
        Ok(())
    }
    pub fn inspect(&self) -> serde_json::Value {
        serde_json::json!({"prefix":self.prefix,"format":"IGPLANT4","automatic":true,"groups":self.groups.len(),"source_triangles":self.source_triangles,"geometric_lod_triangles":self.levels[0].iter().map(|i|self.assets[*i].geometry.triangles.len()).sum::<usize>(),"card_triangles":self.levels[1].iter().map(|i|self.assets[*i].geometry.triangles.len()).sum::<usize>(),"near_triangles":self.levels.get(2).map(|l|l.iter().map(|i|self.assets[*i].geometry.triangles.len()).sum::<usize>()),"near_maximum_diameter_px":self.limits_px[0]*NEAR_FACTOR,"impostor":self.impostor.as_ref().map(|i|serde_json::json!({"layout":"hemi_octahedral","frames":u32::from(i.grid).pow(2),"frame_px":i.frame_px,"cropped_frames":true,"atlas_px":i.atlas_px(),"mips":i.mips,"bytes":i.albedo.len()+i.surface.len()})),"maximum_diameter_px":self.limits_px,"texture_sample_bytes":self.materials.iter().filter_map(|m|m.procedural.as_ref()?.fixed.as_ref()).map(|f|f.samples.len()*std::mem::size_of::<materials::recipe::Sample>()).sum::<usize>(),"preview":self.preview,"warnings":self.warnings,"physics":"source_unchanged","image_error_is_certified":false})
    }
    pub fn encode(&self) -> Result<Vec<u8>> {
        self.validate()?;
        #[derive(Serialize)]
        struct Wire {
            pack: Pack,
            materials: Vec<Vec<u8>>,
        }
        let mut metadata = self.clone();
        metadata.materials.clear();
        let materials = self
            .materials
            .iter()
            .map(materials::library::encode)
            .collect::<Result<Vec<_>>>()?;
        let mut bytes = MAGIC.to_vec();
        ciborium::into_writer(
            &Wire {
                pack: metadata,
                materials,
            },
            &mut bytes,
        )
        .map_err(|e| invalid(e.to_string()))?;
        if bytes.len() > MAX_BYTES {
            return Err(invalid("Plant package exceeds resource budget"));
        }
        let h = ring::digest::digest(&ring::digest::SHA256, &bytes);
        bytes.extend(h.as_ref());
        Ok(bytes)
    }
    pub fn decode(bytes: &[u8], doc: &meshes::Document) -> Result<Self> {
        if bytes.len() < 40 || bytes.len() > MAX_BYTES + 32 || bytes.get(..8) != Some(MAGIC) {
            return Err(invalid("Invalid plant package header/size"));
        }
        let end = bytes.len() - 32;
        if ring::digest::digest(&ring::digest::SHA256, &bytes[..end]).as_ref() != &bytes[end..] {
            return Err(invalid("Plant package checksum mismatch"));
        }
        let mut cursor = std::io::Cursor::new(&bytes[8..end]);
        #[derive(Deserialize)]
        struct Wire {
            pack: Pack,
            materials: Vec<Vec<u8>>,
        }
        let wire: Wire = ciborium::from_reader(&mut cursor).map_err(|e| invalid(e.to_string()))?;
        let mut p = wire.pack;
        p.materials = wire
            .materials
            .iter()
            .map(|b| materials::library::decode(b))
            .collect::<Result<Vec<_>>>()?;
        if cursor.position() as usize != end - 8 {
            return Err(invalid("Trailing plant package bytes"));
        }
        p.bind(doc)?;
        Ok(p)
    }
    /// Give the derived assets another package identity, e.g. one per placed
    /// copy of the same recipe.
    pub(crate) fn reprefix(&mut self, prefix: &str) {
        for a in &mut self.assets {
            if let Some(rest) = a.id.strip_prefix(self.prefix.as_str()) {
                a.id = format!("{prefix}{rest}");
            }
        }
        self.prefix = prefix.to_owned();
    }
    fn add(&mut self, a: meshes::Asset, normals: Vec<[f32; 3]>) -> usize {
        let material = if let Some(i) = self.materials.iter().position(|m| *m == a.material) {
            i
        } else {
            self.materials.push(a.material);
            self.materials.len() - 1
        };
        let i = self.assets.len();
        self.assets.push(Asset {
            id: a.id,
            geometry: a.geometry,
            normals: Arc::new(normals),
            material,
        });
        i
    }
}
impl Asset {
    fn to_asset(&self, m: &[materials::Material]) -> meshes::Asset {
        meshes::Asset {
            id: self.id.clone(),
            geometry: self.geometry.clone(),
            material: m[self.material].clone(),
            shading: meshes::Shading::Smooth,
            rig: None,
            clips: vec![],
        }
    }
}
fn normals(g: &meshes::Geometry) -> Vec<[f32; 3]> {
    let mut n = vec![Vec3::ZERO; g.positions.len()];
    crate::mesh_normals::accumulate(&g.triangles, &g.positions, &mut n);
    n.into_iter()
        .map(|v| v.try_normalize().unwrap_or(Vec3::Y).to_array())
        .collect()
}
pub fn compile(recipe: &Recipe, doc: &meshes::Document, full: &bake::Compiled) -> Result<Pack> {
    compile_placed(recipe, doc, full, &|_| Ok(()), world_moss(recipe, doc))
}
/// The plant's levels for a placed copy whose parts `doc` holds under other
/// identities or a deformed base (a planet landmark). `full` is already placed;
/// `place` applies the same placement to each regrown level before use.
pub(crate) fn compile_placed(
    recipe: &Recipe,
    doc: &meshes::Document,
    full: &bake::Compiled,
    place: &dyn Fn(&mut meshes::Document) -> Result<()>,
    moss: Result<Option<(meshes::Asset, super::moss_layer::Layer, f32)>>,
) -> Result<Pack> {
    let source = full
        .document
        .assets
        .iter()
        .map(|a| {
            let a = doc.asset(&a.id)?;
            Ok(Source {
                id: a.id.clone(),
                hash: crate::distant::digest(a),
                tint: doc
                    .instances
                    .iter()
                    .find(|i| i.asset == a.id)
                    .map_or([1.; 3], |i| i.color),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let mut local = meshes::Document::default();
    for s in &source {
        local.assets.push(doc.asset(&s.id)?.clone());
        if let Some(i) = doc.instances.iter().find(|i| i.asset == s.id) {
            let mut i = i.clone();
            i.position = [0.; 3];
            i.rotation = [0., 0., 0., 1.];
            i.scale = 1.;
            local.instances.push(i);
        }
    }
    // World moss is a coating prepared after placement, outside the bake. It
    // joins the plant's levels so a distant plant never keeps a full-detail coat.
    let mut source = source;
    let mut warnings = vec![];
    match &moss {
        // The bake already lists the canonical coating (deferred, empty): `local`
        // took the placed coating from `doc`; only its levels are generated here.
        Ok(Some((coating, _, _))) if source.iter().any(|s| s.id == coating.id) => {}
        Ok(Some((coating, _, _))) => {
            source.push(Source {
                id: coating.id.clone(),
                hash: crate::distant::digest(coating),
                tint: [1.; 3],
            });
            local.assets.push(coating.clone());
            local.instances.push(meshes::Instance {
                id: coating.id.clone(),
                asset: coating.id.clone(),
                position: [0.; 3],
                rotation: [0., 0., 0., 1.],
                scale: 1.,
                color: [1.; 3],
                playback: None,
                attachment: None,
            });
        }
        Ok(None) => {}
        Err(e) => warnings.push(format!("World moss kept outside the levels: {}", e.message)),
    }
    let mut lo = Vec3::splat(f32::INFINITY);
    let mut hi = -lo;
    for a in &local.assets {
        for p in &a.geometry.positions {
            lo = lo.min(Vec3::from(*p));
            hi = hi.max(Vec3::from(*p));
        }
    }
    let limits_px = [600., 140., 40., 10.];
    // Generator-owned geometric levels: regrow the plant at the tolerance its
    // level's largest projected diameter allows (about one pixel of error).
    let span = f64::from((hi - lo).length());
    // A coarse request beyond what the recipe's structure can be extracted at
    // settles on the coarsest tolerance the generator accepts.
    let baked = |px: f32| -> Result<(bake::Detail, bake::Compiled)> {
        let mut tolerance = span / f64::from(px);
        loop {
            let d = bake::Detail { tolerance, flexible_segments: 0 };
            match bake::compile_with(&d.recipe(recipe), Some(d)).and_then(|mut c| {
                place(&mut c.document)?;
                Ok(c)
            }) {
                Ok(c) => return Ok((d, c)),
                Err(e) if tolerance * 600. < span => return Err(e),
                Err(_) => tolerance *= 0.5,
            }
        }
    };
    let levels = [
        baked(limits_px[0]),
        baked(limits_px[1]),
        baked(limits_px[0] * NEAR_FACTOR),
    ];
    let level_part = |level: usize, part: usize| -> Option<Arc<meshes::Geometry>> {
        let (d, c) = levels[level].as_ref().ok()?;
        let id = &local.assets.get(part)?.id;
        let Ok(Some((_, layer, scale))) =
            moss.as_ref().map(|m| m.as_ref().filter(|m| m.0.id == *id))
        else {
            return c.document.asset(id).ok().map(|a| a.geometry.clone());
        };
        let mut r = recipe.clone();
        r.settings.moss_layer = Some(layer.clone());
        let r = d.recipe(&r);
        let wood = c.document.asset(&full.document.assets.first()?.id).ok()?;
        let leaves = full
            .document
            .assets
            .get(1)
            .and_then(|a| c.document.asset(&a.id).ok());
        bake::compile_static_moss_with(
            &r,
            &wood.geometry,
            leaves.map(|a| &*a.geometry),
            *scale,
            Some(*d),
        )
        .ok()
        .map(|a| a.geometry)
    };
    for l in &levels {
        if let Err(e) = l {
            warnings.push(format!("Generator level fallback: {}", e.message));
        }
    }
    let mut p = Pack {
        version: 4,
        recipe_hash: recipe_hash(recipe)?,
        prefix: recipe.prefix.clone(),
        source,
        source_triangles: local
            .assets
            .iter()
            .map(|a| a.geometry.triangles.len())
            .sum(),
        center: ((hi + lo) * 0.5).to_array(),
        radius: (hi - lo).length() * 0.505,
        groups: vec![],
        materials: vec![],
        assets: vec![],
        levels: vec![vec![], vec![]],
        impostor: None,
        limits_px,
        warnings,
        preview: None,
        refs: vec![],
    };
    let generated = levels[..2].iter().all(Result::is_ok);
    let lod = if generated {
        Err(invalid("generator levels"))
    } else {
        super::lod::compile_prepared(recipe, &local, Default::default(), full)
    };
    if let (false, Err(e)) = (generated, &lod) {
        p.warnings
            .push(format!("Wood/semantic LOD fallback: {}", e.message));
    }
    for (part, a) in local.assets.iter().enumerate() {
        let mut near = a.clone();
        near.id = format!("{}_plant_geometry_{part}", recipe.prefix);
        if let Some(g) = level_part(0, part) {
            near.geometry = g;
        } else if let Ok(l) = &lod
            && let Some(g) = l.stored.levels[0].geometry.get(part)
        {
            near.geometry = g.clone();
        }
        let n = normals(&near.geometry);
        let ni = p.add(near, n);
        p.levels[0].push(ni);
        let mut grouped = BTreeMap::<u32, Vec<[u32; 3]>>::new();
        let mut counts = BTreeMap::<usize, std::collections::BTreeSet<usize>>::new();
        if part == 1 && full.vertices[1].len() == a.geometry.positions.len() {
            for t in &a.geometry.triangles {
                let mut owner = full.vertices[1][t[0] as usize].organ;
                for _ in 0..1 {
                    if let Some(parent) = full.poses[owner].parent {
                        owner = parent;
                    }
                }
                grouped.entry(owner as u32).or_default().push(*t);
                counts
                    .entry(owner)
                    .or_default()
                    .insert(full.vertices[1][t[0] as usize].organ);
            }
            for (owner, leaves) in counts {
                let organ = &recipe.source.organs[full.poses[owner].source];
                p.groups.push(Group {
                    organ: organ.id.clone(),
                    leaves: leaves.len(),
                    parent: organ.parent.clone(),
                });
            }
        }
        let cards = if grouped.is_empty() {
            None
        } else {
            crate::horizon_lod::compiler::plant_cards(
                a,
                &grouped,
                &format!("{}_plant_cards_{part}", recipe.prefix),
            )?
        };
        let ci = if let Some((mut a, n, _)) = cards {
            a.material.shadows = recipe.settings.shadows;
            p.add(a, n)
        } else if let Some(g) = level_part(1, part) {
            let mut coarse = a.clone();
            coarse.id = format!("{}_plant_cards_{part}", recipe.prefix);
            coarse.geometry = g;
            let normal = normals(&coarse.geometry);
            p.add(coarse, normal)
        } else if part == 0 {
            if let Ok(l) = &lod {
                let mut wood = a.clone();
                wood.id = format!("{}_plant_cards_{part}", recipe.prefix);
                wood.geometry = l.stored.levels.last().unwrap().geometry[part].clone();
                let normal = normals(&wood.geometry);
                p.add(wood, normal)
            } else {
                ni
            }
        } else {
            ni
        };
        p.levels[1].push(ci);
    }
    // The near level only exists when the generator made it for every part.
    let near = (0..local.assets.len())
        .map(|part| level_part(2, part))
        .collect::<Option<Vec<_>>>();
    if let Some(near) = near {
        let mut slots = vec![];
        for (part, (a, g)) in local.assets.iter().zip(near).enumerate() {
            let mut a = a.clone();
            a.id = format!("{}_plant_near_{part}", recipe.prefix);
            a.geometry = g;
            let n = normals(&a.geometry);
            slots.push(p.add(a, n));
        }
        p.levels.push(slots);
    }
    // A few dozen pixels across, a bark or leaf pattern averages out: the
    // images are taken with each pattern folded into its mean tint.
    let mut imaged = local.clone();
    for a in &mut imaged.assets {
        let mut tint = [1f32; 3];
        for pattern in [
            a.material.pattern.take(),
            a.material.secondary_pattern.take(),
        ]
        .into_iter()
        .flatten()
        {
            for (k, t) in tint.iter_mut().enumerate() {
                *t *= (pattern.low[k] + pattern.high[k]) * 0.5;
            }
        }
        a.material.detail = None;
        for i in imaged.instances.iter_mut().filter(|i| i.asset == a.id) {
            for (c, t) in i.color.iter_mut().zip(tint) {
                *c *= t;
            }
        }
    }
    let local = &imaged;
    let shadow = local.assets.first().map(|a| a.material.shadows);
    let supported = local.assets.iter().all(|a| {
        a.rig.is_none()
            && a.clips.is_empty()
            && !a.material.transparent()
            && a.material.pattern.is_none()
            && a.material.secondary_pattern.is_none()
            && a.material.detail.is_none()
            && Some(a.material.shadows) == shadow
            && a.material
                .procedural
                .as_ref()
                .is_none_or(|p| !p.recipe.unique_instances)
    });
    if supported {
        // Imaged from the finest crowd level: at a frame's pixels it is
        // indistinguishable from the source and far cheaper to rasterize,
        // while coarse levels would thin fine foliage such as needles.
        let mut level = local.clone();
        for (part, a) in level.assets.iter_mut().enumerate() {
            a.geometry = p.assets[p.levels[image_level(&p)][part]].geometry.clone();
        }
        p.impostor = Some(crate::horizon_lod::compiler::plant_octahedral(
            &level,
            Vec3::from(p.center),
            p.radius,
        )?);
    } else {
        p.warnings.push(
            "Image atlas unsupported material/rig combination: retain semantic geometry/cards"
                .into(),
        );
    }
    p.bind(doc)?;
    Ok(p)
}

/// Level the image atlas is rendered from: near when the package has it.
fn image_level(p: &Pack) -> usize {
    if p.levels.len() > 2 { 2 } else { 0 }
}

/// The plant's canonical world moss coating, when one is prepared in `doc`:
/// the coating asset, its effective layer and its placement scale.
fn world_moss(
    recipe: &Recipe,
    doc: &meshes::Document,
) -> Result<Option<(meshes::Asset, super::moss_layer::Layer, f32)>> {
    if !recipe
        .settings
        .moss_layer
        .as_ref()
        .is_some_and(|m| m.world.is_some())
    {
        return Ok(None);
    }
    let target = super::moss_world::canonical(recipe);
    let input = super::moss_world::inputs(recipe, doc, &target, &mut Default::default())?;
    let Ok(coating) = doc.asset(&input.coating) else {
        return Ok(None);
    };
    // A freshly published plant defers its coat until world moss is prepared.
    if coating.geometry.triangles.is_empty() {
        return Ok(None);
    }
    Ok(Some((coating.clone(), input.layer, input.placement.scale)))
}

pub fn recipe_hash(r: &Recipe) -> Result<[u8; 32]> {
    struct Sink(ring::digest::Context);
    impl std::io::Write for Sink {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.update(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut sink = Sink(ring::digest::Context::new(&ring::digest::SHA256));
    // Bumped when the generator changes how levels are derived from a recipe.
    sink.0.update(b"ignis-plant-levels-29");
    serde_json::to_writer(&mut sink, r).map_err(|e| invalid(e.to_string()))?;
    Ok(sink.0.finish().as_ref().try_into().unwrap())
}

impl crate::engine::Engine {
    /// Install a generator-built package in game/runtime integrations. Bounds,
    /// material and source hashes are checked before replacing the active pack.
    pub fn install_plant_render_package(&mut self, bytes: &[u8]) -> Result<serde_json::Value> {
        let pack = Pack::decode(bytes, &self.scene.meshes)?;
        let report = pack.inspect();
        let document = Arc::make_mut(&mut self.mesh_lods);
        document.botanical.retain(|p| p.prefix != pack.prefix);
        document.botanical.push(Arc::new(pack));
        self.view_revision += 1;
        Ok(report)
    }
}

/// Cook an already authored/ground-fitted native landmark without growing or
/// rebuilding its organs. Full source geometry and materials stay authoritative.
pub(crate) fn compile_landmark(
    prefix: &str,
    doc: &meshes::Document,
    foliage: &[String],
) -> Result<Pack> {
    doc.validate()?;
    if doc.instances.len() != doc.assets.len()
        || doc
            .instances
            .iter()
            .any(|i| i.position != [0.; 3] || i.rotation != [0., 0., 0., 1.] || i.scale != 1.)
    {
        return Err(invalid(
            "Plant landmark package requires one identity instance per asset",
        ));
    }
    let mut lo = Vec3::splat(f32::INFINITY);
    let mut hi = -lo;
    for a in &doc.assets {
        for v in &a.geometry.positions {
            lo = lo.min(Vec3::from(*v));
            hi = hi.max(Vec3::from(*v));
        }
    }
    let source = doc
        .assets
        .iter()
        .map(|a| Source {
            id: a.id.clone(),
            hash: crate::distant::digest(a),
            tint: doc
                .instances
                .iter()
                .find(|i| i.asset == a.id)
                .map_or([1.; 3], |i| i.color),
        })
        .collect::<Vec<_>>();
    let identity = ring::digest::digest(
        &ring::digest::SHA256,
        &serde_json::to_vec(&source).map_err(|e| invalid(e.to_string()))?,
    );
    let mut p = Pack {
        version: 4,
        prefix: prefix.into(),
        recipe_hash: identity.as_ref().try_into().unwrap(),
        source,
        source_triangles: doc.assets.iter().map(|a| a.geometry.triangles.len()).sum(),
        center: ((lo + hi) * 0.5).to_array(),
        radius: (hi - lo).length() * 0.505,
        groups: vec![],
        materials: vec![],
        assets: vec![],
        levels: vec![vec![], vec![]],
        impostor: None,
        limits_px: [600., 140., 40., 10.],
        warnings: vec![],
        preview: None,
        refs: vec![],
    };
    for (part, a) in doc.assets.iter().enumerate() {
        let near = crate::horizon_lod::compiler::plant_geometry(
            a,
            8,
            &format!("{prefix}_plant_geometry_{part}"),
        )?;
        let ni = if let Some((a, n, _)) = near {
            p.add(a, n)
        } else {
            let mut a = a.clone();
            a.id = format!("{prefix}_plant_geometry_{part}");
            let n = normals(&a.geometry);
            p.add(a, n)
        };
        p.levels[0].push(ni);
        let cards = if foliage.contains(&a.id) {
            let labels = crate::mesh_proxy::sanitize::labels(&a.geometry);
            let mut groups = BTreeMap::<u32, Vec<[u32; 3]>>::new();
            for t in &a.geometry.triangles {
                groups.entry(labels[t[0] as usize]).or_default().push(*t);
            }
            p.groups.push(Group {
                organ: a.id.clone(),
                leaves: groups.len(),
                parent: None,
            });
            crate::horizon_lod::compiler::plant_cards(
                a,
                &groups,
                &format!("{prefix}_plant_cards_{part}"),
            )?
        } else {
            crate::horizon_lod::compiler::plant_geometry(
                a,
                32,
                &format!("{prefix}_plant_cards_{part}"),
            )?
        };
        let ci = if let Some((a, n, _)) = cards {
            p.add(a, n)
        } else {
            ni
        };
        p.levels[1].push(ci);
    }
    let shadows = doc.assets.first().map(|a| a.material.shadows);
    let supported = doc.assets.iter().all(|a| {
        !a.material.transparent()
            && a.material.pattern.is_none()
            && a.material.secondary_pattern.is_none()
            && a.material.detail.is_none()
            && Some(a.material.shadows) == shadows
            && a.material
                .procedural
                .as_ref()
                .is_none_or(|p| !p.recipe.unique_instances)
    });
    if supported {
        let mut level = doc.clone();
        for (part, a) in level.assets.iter_mut().enumerate() {
            a.geometry = p.assets[p.levels[image_level(&p)][part]].geometry.clone();
        }
        p.impostor = Some(crate::horizon_lod::compiler::plant_octahedral(
            &level,
            Vec3::from(p.center),
            p.radius,
        )?);
    } else {
        p.warnings.push("Whole-object images unavailable for mixed/unsupported landmark materials; geometric and canopy card representations remain active".into());
    }
    p.bind(doc)?;
    Ok(p)
}
