//! Loading-time preparation: the pipelines of systems built after startup,
//! and the effects a scene's abilities may play.
use std::sync::Arc;

/// What the warmups of later-built systems need from the renderer.
pub(crate) struct Warm<'a> {
    pub device: &'a wgpu::Device,
    pub output_format: wgpu::TextureFormat,
    pub scene_format: wgpu::TextureFormat,
    pub scene_layout: &'a wgpu::BindGroupLayout,
    pub depth_layout: &'a wgpu::BindGroupLayout,
}

impl Warm<'_> {
    /// Pipelines of systems the renderer builds on demand: the first
    /// transparent frame, a scene with edge finish, regional grass, sampled
    /// coverage or object atlases. Tool-only passes (impostor bake, volume
    /// density, planet reference) open their own loading section instead.
    fn jobs(&self) -> Vec<Box<dyn FnOnce() + Send + '_>> {
        let Warm {
            device,
            output_format,
            scene_format,
            scene_layout,
            depth_layout,
        } = *self;
        let mut jobs: Vec<Box<dyn FnOnce() + Send + '_>> = vec![
            Box::new(move || crate::render_transparency::warm(device, scene_format)),
            Box::new(move || crate::mist::gpu::warm(device, scene_format)),
            Box::new(move || crate::atmosphere_edges::warm(device, scene_format)),
            Box::new(move || crate::render_hair::warm(device, scene_layout, scene_format)),
            Box::new(move || crate::screen_occlusion::warm(device, scene_format)),
            Box::new(move || {
                drop(crate::collective_lod::gpu::pipeline(
                    device,
                    scene_layout,
                    scene_format,
                ))
            }),
            Box::new(move || {
                drop(super::object_impostor::gpu::pipelines(
                    device,
                    scene_layout,
                    depth_layout,
                    output_format,
                ))
            }),
        ];
        // Plant representations: octahedral images, leaf copies and cluster
        // hierarchies (also used by big static meshes).
        jobs.push(Box::new(move || {
            drop(super::plant_impostor::State::new(device, scene_format, scene_layout, depth_layout))
        }));
        jobs.push(Box::new(move || {
            drop(super::plant_foliage::State::new(device, scene_format, scene_layout, depth_layout))
        }));
        jobs.push(Box::new(move || {
            drop(super::plant_clusters::State::new(device, scene_format, scene_layout, depth_layout))
        }));
        for variant in crate::surface_field::Variant::ALL {
            jobs.push(Box::new(move || {
                drop(crate::surface_field::pipelines(
                    device,
                    scene_layout,
                    depth_layout,
                    scene_format,
                    variant,
                ))
            }));
        }
        jobs
    }
    /// Compiles the warmups in parallel inside one error scope. A warmup
    /// that fails is forgotten and compiles (and reports) on first use.
    pub fn precompile(&self, registry: &crate::render_pipelines::Registry) {
        if let Err(error) = registry.checked(|| registry.precompile(self.jobs())) {
            eprintln!("Pipeline warmup failed; its pipelines compile on first use: {error}");
        }
        // Error-scoped itself, so it runs alone.
        crate::surface_compact::warm(self.device);
    }
}

/// The effects a scene declares through its abilities: every particle source
/// a program cue may play. Prepared while loading, so the first cast does not
/// upload textures, grow the particle pool or allocate composition targets.
#[derive(Default)]
pub(crate) struct Effects {
    declared: Option<Arc<crate::particles::Declared>>,
    prepare_ms: f64,
    preparations: u64,
}
impl Effects {
    /// True when the declaration changed and must be prepared now.
    pub fn changed(&self, declared: Option<&Arc<crate::particles::Declared>>) -> bool {
        match (&self.declared, declared) {
            (None, None) => false,
            (Some(a), Some(b)) => a.key != b.key,
            _ => true,
        }
    }
    pub fn set(&mut self, declared: Option<Arc<crate::particles::Declared>>, ms: f64) {
        self.declared = declared;
        self.prepare_ms = ms;
        self.preparations += 1;
    }
    /// Keep transparency targets while the scene may play effects.
    pub fn reserve_transparency(&self) -> bool {
        self.declared
            .as_ref()
            .is_some_and(|d| !d.sources.is_empty())
    }
    /// Materials whose images stay resident: declared effects first, so a
    /// played effect never changes the resident set.
    pub fn resident<'a>(
        &'a self,
        selected: &'a [crate::materials::Material],
    ) -> std::borrow::Cow<'a, [crate::materials::Material]> {
        match &self.declared {
            Some(d) if !d.materials.is_empty() => d
                .materials
                .iter()
                .chain(selected)
                .cloned()
                .collect::<Vec<_>>()
                .into(),
            _ => selected.into(),
        }
    }
    pub fn info(&self) -> serde_json::Value {
        serde_json::json!({
            "declared_sources": self.declared.as_ref().map_or(&[][..], |d| &d.sources),
            "declared_materials": self.declared.as_ref().map_or(0, |d| d.materials.len()),
            "particle_pool": self.declared.as_ref().map_or(0, |d| d.max_particles),
            "last_prepare_ms": self.prepare_ms,
            "preparations": self.preparations,
        })
    }
}
