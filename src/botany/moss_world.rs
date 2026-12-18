//! Explicit editor/build preparation of static coatings after world placement.
use super::*;
use glam::DQuat;
use ring::digest::{Context, SHA256};
use std::io::Write;

pub const SCENE_VERSION: u32 = 138;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Environment {
    pub humidity: f64,
    pub rainfall: f64,
    pub sun_exposure: f64,
    /// World-space direction TOWARDS the representative long-term sun.
    pub sun_direction: [f64; 3],
    pub up: [f64; 3],
    pub ground_height_m: f64,
    pub base_moisture: f64,
    pub base_falloff_m: f64,
    pub wind_exposure: f64,
    pub ambient_light: f64,
}
impl Default for Environment {
    fn default() -> Self {
        let h = moss_habitat::Habitat::default();
        Self {
            humidity: h.humidity,
            rainfall: h.rainfall,
            sun_exposure: h.sun_exposure,
            sun_direction: h.sun_direction,
            up: h.up,
            ground_height_m: h.ground_height_m,
            base_moisture: h.base_moisture,
            base_falloff_m: h.base_falloff_m,
            wind_exposure: h.wind_exposure,
            ambient_light: h.ambient_light,
        }
    }
}
impl Environment {
    pub fn validate(&self) -> Result<()> {
        let h = self.local_habitat(&moss_habitat::Habitat::default(), &Placement::default());
        h.validate()
    }
    pub fn local_habitat(
        &self,
        response: &moss_habitat::Habitat,
        placement: &Placement,
    ) -> moss_habitat::Habitat {
        let mut h = response.clone();
        let inverse = DQuat::from_array(placement.rotation.map(f64::from))
            .normalize()
            .conjugate();
        let world_up = DVec3::from_array(self.up).normalize();

        h.humidity = self.humidity;
        h.rainfall = self.rainfall;
        h.sun_exposure = self.sun_exposure;
        h.up = (inverse * world_up).to_array();
        h.sun_direction = (inverse * DVec3::from_array(self.sun_direction).normalize()).to_array();
        h.ground_height_m = self.ground_height_m
            - world_up.dot(DVec3::from_array(placement.position.map(f64::from)));
        h.base_moisture = self.base_moisture;
        h.base_falloff_m = self.base_falloff_m;
        h.wind_exposure = self.wind_exposure;
        h.ambient_light = self.ambient_light;

        h
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Placement {
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: f32,
}
impl Default for Placement {
    fn default() -> Self {
        Self {
            position: [0.; 3],
            rotation: [0., 0., 0., 1.],
            scale: 1.,
        }
    }
}
impl Placement {
    pub fn of(i: &meshes::Instance) -> Self {
        Self {
            position: i.position,
            rotation: i.rotation,
            scale: i.scale,
        }
    }
    pub fn apply(&self, i: &mut meshes::Instance) {
        i.position = self.position;
        i.rotation = self.rotation;
        i.scale = self.scale;
    }
    pub fn validate(&self) -> Result<()> {
        let q = DQuat::from_array(self.rotation.map(f64::from));
        if self
            .position
            .iter()
            .any(|v| !v.is_finite() || v.abs() > 10000.)
            || !q.is_finite()
            || (q.length_squared() - 1.).abs() > 0.0002
            || !self.scale.is_finite()
            || !(0.001..=100.).contains(&self.scale)
        {
            return Err(invalid(
                "World moss requires a finite static placement with positive uniform scale",
            ));
        }
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub prefix: String,
    pub wood_instance: String,
    #[serde(default)]
    pub foliage_instance: Option<String>,
    /// Optional sampled biome/terrain context for this particular placement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<Environment>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Prepared {
    #[serde(default)]
    pub stale: bool,
    pub target: Target,
    pub coating: String,
    pub placement: Placement,
    pub input_key: String,
    pub geometry_key: String,
    pub source_key: String,
    pub result_key: String,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct World {
    pub environment: Environment,
    pub prepared: Vec<Prepared>,
}
impl World {
    pub fn validate(&self) -> Result<()> {
        self.environment.validate()?;
        let mut wood = BTreeSet::new();
        let mut coatings = BTreeSet::new();
        for p in &self.prepared {
            p.placement.validate()?;
            if let Some(e) = &p.target.environment {
                e.validate()?;
            }
            if !wood.insert(&p.target.wood_instance)
                || !coatings.insert(&p.coating)
                || p.coating != coating_id(&p.target)?
                || p.target.wood_instance.is_empty()
                || p.coating.is_empty()
                || [&p.input_key, &p.geometry_key, &p.source_key, &p.result_key]
                    .iter()
                    .any(|s| s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit()))
            {
                return Err(invalid(
                    "Invalid or duplicate world moss preparation record",
                ));
            }
        }
        Ok(())
    }
}
struct HashWriter(Context);
impl Write for HashWriter {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.update(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
pub(crate) fn fingerprint(value: &impl Serialize) -> Result<String> {
    let mut h = HashWriter(Context::new(&SHA256));
    serde_json::to_writer(&mut h, value).map_err(|e| invalid(e.to_string()))?;
    Ok(h.0
        .finish()
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}
#[derive(Default)]
pub(crate) struct Hashes {
    geometry: BTreeMap<usize, String>,
    material: BTreeMap<String, String>,
    source: BTreeMap<String, String>,
}
impl Hashes {
    pub fn geometry(&mut self, g: &Arc<meshes::Geometry>) -> Result<String> {
        let id = Arc::as_ptr(g) as usize;
        if let Some(k) = self.geometry.get(&id) {
            return Ok(k.clone());
        }
        let k = fingerprint(g.as_ref())?;
        self.geometry.insert(id, k.clone());
        Ok(k)
    }
    pub fn result(&mut self, a: &meshes::Asset) -> Result<String> {
        let mut base = a.material.clone();
        let procedural = base.procedural.take();
        let id = fingerprint(&(base, procedural.as_ref().map(|p| Arc::as_ptr(p) as usize)))?;
        let material = if let Some(k) = self.material.get(&id) {
            k.clone()
        } else {
            let k = fingerprint(&a.material)?;
            self.material.insert(id, k.clone());
            k
        };
        fingerprint(&(self.geometry(&a.geometry)?, material, a.shading))
    }
    fn source(&mut self, r: &Recipe) -> Result<String> {
        if let Some(k) = self.source.get(&r.prefix) {
            return Ok(k.clone());
        }
        let mut settings = r.settings.clone();
        settings.moss_layer = None;
        settings.position = [0.; 3];
        let k = fingerprint(&(
            &r.source, &r.edits, &r.pruned, &r.manual, &r.living, settings,
        ))?;
        self.source.insert(r.prefix.clone(), k.clone());
        Ok(k)
    }
}
pub(crate) struct Inputs {
    pub layer: moss_layer::Layer,
    pub placement: Placement,
    pub coating: String,
    pub wood: Arc<meshes::Geometry>,
    pub foliage: Option<Arc<meshes::Geometry>>,
    pub input_key: String,
    pub geometry_key: String,
    pub source_key: String,
}
pub fn canonical(r: &Recipe) -> Target {
    Target {
        prefix: r.prefix.clone(),
        wood_instance: r.parts()[0].clone(),
        foliage_instance: Some(r.parts()[1].clone()),
        environment: None,
    }
}
/// The effective layer and placement of the plant's prepared canonical coat,
/// for regrowing it on another level of the same plant without its scene.
pub(crate) fn prepared_layer(r: &Recipe) -> Option<(moss_layer::Layer, Placement)> {
    let cfg = r.settings.moss_layer.as_ref()?;
    let world = cfg.world.as_ref()?;
    let p = world
        .prepared
        .iter()
        .find(|p| p.target.wood_instance == r.parts()[0])?;
    let mut layer = cfg.clone();
    layer.world = None;
    layer.habitat = Some(
        p.target
            .environment
            .as_ref()
            .unwrap_or(&world.environment)
            .local_habitat(&cfg.habitat.clone().unwrap_or_default(), &p.placement),
    );
    layer.validate().ok()?;
    Some((layer, p.placement.clone()))
}
pub fn coating_id(t: &Target) -> Result<String> {
    if t.wood_instance == format!("{}_wood", t.prefix) {
        Ok(format!("{}_moss_layer", t.prefix))
    } else {
        Ok(format!(
            "wmoss_{}",
            &fingerprint(&(&t.prefix, &t.wood_instance))?[..40]
        ))
    }
}
pub(crate) fn inputs(
    r: &Recipe,
    doc: &meshes::Document,
    t: &Target,
    hashes: &mut Hashes,
) -> Result<Inputs> {
    let cfg = r
        .settings
        .moss_layer
        .as_ref()
        .ok_or_else(|| invalid("Plant has no moss layer"))?;
    let world = cfg
        .world
        .as_ref()
        .ok_or_else(|| invalid("Configure a world moss environment before preparing placements"))?;
    let instance = |id: &str| {
        doc.instances
            .iter()
            .find(|i| i.id == id)
            .ok_or_else(|| invalid(format!("Moss placement instance missing: {id}")))
    };
    let wood = instance(&t.wood_instance)?;
    if wood.asset != r.parts()[0] || wood.attachment.is_some() || wood.playback.is_some() {
        return Err(invalid(
            "World moss requires an unattached static instance of this plant's wood asset",
        ));
    }
    let placement = Placement::of(wood);
    placement.validate()?;
    let wood_asset = doc.asset(&wood.asset)?;
    if wood_asset.rig.is_some() || !wood_asset.clips.is_empty() {
        return Err(invalid("Prepare a static mesh snapshot before world moss"));
    }
    let foliage = if let Some(id) = &t.foliage_instance {
        let leaf = instance(id)?;
        if leaf.asset != r.parts()[1]
            || Placement::of(leaf) != placement
            || leaf.attachment.is_some()
            || leaf.playback.is_some()
        {
            return Err(invalid(
                "Move wood and foliage together before preparing world moss",
            ));
        }
        let a = doc.asset(&leaf.asset)?;
        if a.rig.is_some() || !a.clips.is_empty() {
            return Err(invalid("World moss foliage must be static"));
        }
        Some(a.geometry.clone())
    } else {
        None
    };
    let mut layer = cfg.clone();
    layer.world = None;
    layer.habitat = Some(
        t.environment
            .as_ref()
            .unwrap_or(&world.environment)
            .local_habitat(&cfg.habitat.clone().unwrap_or_default(), &placement),
    );
    layer.validate()?;
    let geometry_key = fingerprint(&(
        placement.scale,
        hashes.geometry(&wood_asset.geometry)?,
        foliage.as_ref().map(|f| hashes.geometry(f)).transpose()?,
        layer.coverage,
        layer.seed,
        layer.patch_size_m,
        layer.fragmentation,
        layer.thickness_m,
        layer.edge_width_m,
        layer.edge_darkening > 0.,
        &layer.relief,
        &layer.habitat,
    ))?;
    let input_key = fingerprint(&(
        &geometry_key,
        &layer.material,
        layer.resolution,
        layer.textured,
        layer.edge_darkening,
        r.settings.shadows,
    ))?;
    Ok(Inputs {
        source_key: hashes.source(r)?,
        input_key,
        geometry_key,
        placement,
        coating: coating_id(t)?,
        wood: wood_asset.geometry.clone(),
        foliage,
        layer,
    })
}
pub(crate) fn ready(
    p: &Prepared,
    i: &Inputs,
    doc: &meshes::Document,
    hashes: &mut Hashes,
) -> Result<bool> {
    let Some(instance) = doc.instances.iter().find(|a| a.id == p.coating) else {
        return Ok(false);
    };
    let Some(asset) = doc.assets.iter().find(|a| a.id == p.coating) else {
        return Ok(false);
    };
    Ok(!p.stale
        && p.input_key == i.input_key
        && p.source_key == i.source_key
        && p.placement == i.placement
        && instance.asset == p.coating
        && Placement::of(instance) == i.placement
        && instance.attachment.is_none()
        && instance.playback.is_none()
        && instance.color == [1.; 3]
        && hashes.result(asset)? == p.result_key)
}
/// Discover unregistered copies as well, so an export gate cannot silently
/// accept a newly scattered wood instance without its world coating.
pub(crate) fn targets(r: &Recipe, doc: &meshes::Document) -> Result<Vec<Target>> {
    let Some(world) = r
        .settings
        .moss_layer
        .as_ref()
        .and_then(|m| m.world.as_ref())
    else {
        return Ok(vec![]);
    };
    let mut targets: Vec<_> = world.prepared.iter().map(|p| p.target.clone()).collect();
    let parts = r.parts();
    for wood in doc.instances.iter().filter(|i| i.asset == parts[0]) {
        if targets.iter().any(|t| t.wood_instance == wood.id) {
            continue;
        }
        let foliage: Vec<_> = doc
            .instances
            .iter()
            .filter(|i| i.asset == parts[1] && Placement::of(i) == Placement::of(wood))
            .collect();
        if foliage.len() > 1 {
            return Err(invalid(
                "Multiple foliage instances share a wood placement; prepare an explicit world moss target",
            ));
        }
        targets.push(Target {
            prefix: r.prefix.clone(),
            wood_instance: wood.id.clone(),
            foliage_instance: foliage.first().map(|i| i.id.clone()),
            environment: None,
        });
    }
    Ok(targets)
}
pub fn inspect(scene: &crate::model::Scene, prefixes: &[String]) -> Result<serde_json::Value> {
    if prefixes
        .iter()
        .any(|p| !scene.botany.iter().any(|r| r.prefix == *p))
    {
        return Err(invalid("World moss inspection source prefix not found"));
    }
    let mut hashes = Hashes::default();
    let mut reports = vec![];
    let mut all_ready = true;
    for r in &scene.botany {
        if !prefixes.is_empty() && !prefixes.contains(&r.prefix) {
            continue;
        }
        let Some(w) = r
            .settings
            .moss_layer
            .as_ref()
            .and_then(|m| m.world.as_ref())
        else {
            continue;
        };
        for target in targets(r, &scene.meshes)? {
            let result = inputs(r, &scene.meshes, &target, &mut hashes);
            let record = w
                .prepared
                .iter()
                .find(|p| p.target.wood_instance == target.wood_instance);
            let (fresh, reason) = match (result, record) {
                (Ok(i), Some(p)) => (
                    ready(p, &i, &scene.meshes, &mut hashes)?,
                    "placement, source, environment, settings or derived asset changed".to_string(),
                ),
                (Ok(_), None) => (false, "not prepared".into()),
                (Err(e), _) => (false, e.message),
            };
            all_ready &= fresh;
            reports.push(serde_json::json!({"target":target,"ready":fresh,"needs_update":!fresh,"reason":(!fresh).then_some(reason)}));
        }
    }
    Ok(
        serde_json::json!({"ready":all_ready,"placements":reports,"world_changed":false,"generation_performed":false}),
    )
}

/// Only editor mesh edits mark metadata. This does not sample a habitat or bake.
pub(crate) fn mark_mesh_changes(
    recipes: &mut [Recipe],
    document: &meshes::Document,
    changed: &[String],
) {
    // Instance-only edits can move a prepared coating without changing
    // any asset. Only the absence of a world layer makes this check redundant.
    if !recipes.iter().any(|r| {
        r.settings
            .moss_layer
            .as_ref()
            .is_some_and(|m| m.world.is_some())
    }) {
        return;
    }
    let instances: BTreeMap<_, _> = document
        .instances
        .iter()
        .map(|i| (i.id.as_str(), i))
        .collect();
    for r in recipes {
        let parts = r.parts();
        let Some(world) = r
            .settings
            .moss_layer
            .as_mut()
            .and_then(|m| m.world.as_mut())
        else {
            continue;
        };
        for p in &mut world.prepared {
            p.stale |= changed.contains(&parts[0])
                || (p.target.foliage_instance.is_some() && changed.contains(&parts[1]))
                || changed.contains(&p.coating);
            for id in std::iter::once(&p.target.wood_instance)
                .chain(p.target.foliage_instance.iter())
                .chain(std::iter::once(&p.coating))
            {
                p.stale |= instances
                    .get(id.as_str())
                    .is_none_or(|i| Placement::of(i) != p.placement);
            }
        }
    }
}
