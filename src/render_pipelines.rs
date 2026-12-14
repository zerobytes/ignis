//! Central registry of shader modules, layouts and pipelines (PSO precache).
//!
//! Every system asks the registry, never the device, for these objects. Each
//! request is keyed by its whole description (shader source, entry points,
//! override constants, vertex layouts, target formats, blend, depth and
//! primitive state), so asking twice for the same pipeline returns the same
//! object without compiling again.
//!
//! While a renderer loads (startup, or a scene or zone change inside
//! [`Registry::loading`]) the declared pipelines are compiled in parallel. A
//! pipeline first compiled after that is a late compilation: the frame that
//! asked for it stalls while the driver compiles. It is still created, so
//! nothing breaks, but it is logged loudly with its cost, counted in the
//! renderer diagnostics, and in debug builds `IGNIS_LATE_PIPELINES=panic`
//! turns it into a panic. Declare it in the warmup of its system instead.
//!
//! On Vulkan, compiled pipelines also go through a `wgpu::PipelineCache`
//! saved on disk, so the next run starts from the driver's binaries. Metal and
//! DX12 have no such cache in wgpu; there the step is skipped.
use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    path::PathBuf,
    sync::{
        Arc, Mutex, OnceLock, Weak,
        atomic::{AtomicUsize, Ordering},
    },
    time::Instant,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Shader,
    Render,
    Compute,
}

/// One compilation that happened after loading finished.
#[derive(Clone, Debug, serde::Serialize)]
pub struct Late {
    pub kind: Kind,
    pub label: String,
    pub milliseconds: f64,
}

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Stats {
    /// Objects compiled while loading.
    pub precompiled_shaders: usize,
    pub precompiled_render: usize,
    pub precompiled_compute: usize,
    /// Wall time of the startup precompilation.
    pub startup_ms: f64,
    /// Wall time of the last loading section (startup or scene change).
    pub last_loading_ms: f64,
    /// Requests answered from the registry without compiling.
    pub hits: u64,
    /// Compilations after loading: each one stalled a frame.
    pub late: Vec<Late>,
    pub late_ms: f64,
    /// Bytes of the on-disk driver cache (Vulkan only).
    pub disk_cache_bytes: Option<usize>,
}

type Slot<T> = Arc<OnceLock<T>>;

#[derive(Default)]
struct Tables {
    shaders: HashMap<u64, Slot<wgpu::ShaderModule>>,
    bind_layouts: HashMap<u64, wgpu::BindGroupLayout>,
    pipeline_layouts: HashMap<u64, wgpu::PipelineLayout>,
    render: HashMap<u64, Slot<wgpu::RenderPipeline>>,
    compute: HashMap<u64, Slot<wgpu::ComputePipeline>>,
    /// Keys compiled inside [`Registry::checked`], on any thread.
    recording: Option<Vec<(Kind, u64)>>,
    stats: Stats,
}

pub struct Registry {
    device: wgpu::Device,
    tables: Mutex<Tables>,
    /// Open loading sections; zero means the game is running.
    loading: AtomicUsize,
    managed: bool,
    disk: Option<(wgpu::PipelineCache, PathBuf)>,
}

static REGISTRIES: Mutex<Vec<Weak<Registry>>> = Mutex::new(Vec::new());

/// The registry of a device. A device without a renderer gets a transient,
/// unmanaged registry: it compiles on request and never warns.
pub fn of(device: &wgpu::Device) -> Arc<Registry> {
    let mut all = REGISTRIES.lock().unwrap();
    all.retain(|r| r.strong_count() > 0);
    if let Some(r) = all
        .iter()
        .filter_map(Weak::upgrade)
        .find(|r| r.device == *device)
    {
        return r;
    }
    Arc::new(Registry::new(device.clone(), None, false))
}

pub fn shader(device: &wgpu::Device, desc: wgpu::ShaderModuleDescriptor<'_>) -> wgpu::ShaderModule {
    of(device).shader(desc)
}
pub fn bind_group_layout(
    device: &wgpu::Device,
    desc: &wgpu::BindGroupLayoutDescriptor<'_>,
) -> wgpu::BindGroupLayout {
    of(device).bind_group_layout(desc)
}
pub fn pipeline_layout(
    device: &wgpu::Device,
    desc: &wgpu::PipelineLayoutDescriptor<'_>,
) -> wgpu::PipelineLayout {
    of(device).pipeline_layout(desc)
}
pub fn render(
    device: &wgpu::Device,
    desc: &wgpu::RenderPipelineDescriptor<'_>,
) -> wgpu::RenderPipeline {
    of(device).render(desc)
}
pub fn compute(
    device: &wgpu::Device,
    desc: &wgpu::ComputePipelineDescriptor<'_>,
) -> wgpu::ComputePipeline {
    of(device).compute(desc)
}

/// Device features the registry uses when the adapter has them.
pub fn features(adapter: &wgpu::Adapter) -> wgpu::Features {
    adapter.features() & wgpu::Features::PIPELINE_CACHE
}

/// Closes a loading section when dropped.
pub struct Loading<'a> {
    registry: &'a Registry,
    start: Instant,
}
impl Drop for Loading<'_> {
    fn drop(&mut self) {
        let ms = self.start.elapsed().as_secs_f64() * 1000.;
        self.registry.tables.lock().unwrap().stats.last_loading_ms = ms;
        if self.registry.loading.fetch_sub(1, Ordering::SeqCst) == 1 {
            self.registry.save();
        }
    }
}

enum LatePolicy {
    Warn,
    Error,
    Panic,
}
fn late_policy() -> LatePolicy {
    match std::env::var("IGNIS_LATE_PIPELINES").as_deref() {
        Ok("panic") if cfg!(debug_assertions) => LatePolicy::Panic,
        Ok("warn") => LatePolicy::Warn,
        _ if cfg!(debug_assertions) => LatePolicy::Error,
        _ => LatePolicy::Warn,
    }
}

fn label(label: Option<&str>) -> String {
    label.unwrap_or("unlabelled").to_owned()
}
fn hash_stage(
    h: &mut DefaultHasher,
    module: &wgpu::ShaderModule,
    entry: Option<&str>,
    options: &wgpu::PipelineCompilationOptions<'_>,
) {
    module.hash(h);
    entry.hash(h);
    for (name, value) in options.constants {
        name.hash(h);
        value.to_bits().hash(h);
    }
    options.zero_initialize_workgroup_memory.hash(h);
}

impl Registry {
    fn new(
        device: wgpu::Device,
        disk: Option<(wgpu::PipelineCache, PathBuf)>,
        managed: bool,
    ) -> Self {
        Self {
            device,
            tables: Mutex::default(),
            loading: AtomicUsize::new(usize::from(managed)),
            managed,
            disk,
        }
    }
    /// The registry of a renderer's device. It starts loading: call
    /// [`Registry::finish_startup`] once the startup warmup is compiled.
    pub fn install(device: &wgpu::Device, adapter: &wgpu::Adapter) -> Arc<Self> {
        let disk = Self::open_disk_cache(device, adapter);
        let r = Arc::new(Self::new(device.clone(), disk, true));
        let mut all = REGISTRIES.lock().unwrap();
        all.retain(|r| r.strong_count() > 0);
        all.push(Arc::downgrade(&r));
        r
    }
    fn open_disk_cache(
        device: &wgpu::Device,
        adapter: &wgpu::Adapter,
    ) -> Option<(wgpu::PipelineCache, PathBuf)> {
        if !device.features().contains(wgpu::Features::PIPELINE_CACHE)
            || std::env::var("IGNIS_PIPELINE_DISK_CACHE").is_ok_and(|v| v == "0")
        {
            return None;
        }
        let name = wgpu::util::pipeline_cache_key(&adapter.get_info())?;
        let dir = std::env::var_os("IGNIS_PIPELINE_CACHE_DIR")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("XDG_CACHE_HOME").map(|d| PathBuf::from(d).join("ignis")))
            .or_else(|| std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("ignis")))
            .or_else(|| std::env::var_os("HOME").map(|d| PathBuf::from(d).join(".cache/ignis")))
            .unwrap_or_else(|| std::env::temp_dir().join("ignis"));
        let path = dir.join(name);
        let data = std::fs::read(&path).ok();
        // SAFETY: the data comes from `PipelineCache::get_data` of an adapter
        // with the same cache key; `fallback` discards data the driver rejects.
        let cache = unsafe {
            device.create_pipeline_cache(&wgpu::PipelineCacheDescriptor {
                label: Some("Ignis pipeline cache"),
                data: data.as_deref(),
                fallback: true,
            })
        };
        Some((cache, path))
    }
    fn save(&self) {
        let Some((cache, path)) = &self.disk else {
            return;
        };
        let Some(data) = cache.get_data() else {
            return;
        };
        self.tables.lock().unwrap().stats.disk_cache_bytes = Some(data.len());
        let write = || -> std::io::Result<()> {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let temp = path.with_extension("partial");
            std::fs::write(&temp, &data)?;
            std::fs::rename(temp, path)
        };
        if let Err(e) = write() {
            eprintln!("Pipeline cache not saved to {}: {e}", path.display());
        }
    }
    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }
    pub fn is_loading(&self) -> bool {
        self.loading.load(Ordering::SeqCst) > 0
    }
    /// Ends the startup loading section opened by [`Registry::install`].
    pub fn finish_startup(&self, start: Instant) {
        let ms = start.elapsed().as_secs_f64() * 1000.;
        {
            let mut t = self.tables.lock().unwrap();
            t.stats.startup_ms = ms;
            t.stats.last_loading_ms = ms;
        }
        if self.managed && self.loading.fetch_sub(1, Ordering::SeqCst) == 1 {
            self.save();
        }
    }
    /// Opens a loading section (scene or zone change): compilations inside it
    /// are expected and never reported as late.
    pub fn loading(&self) -> Loading<'_> {
        self.loading.fetch_add(1, Ordering::SeqCst);
        Loading {
            registry: self,
            start: Instant::now(),
        }
    }
    /// Runs warmup jobs on all cores. Each job asks the registry for the
    /// pipelines of one system; later requests for them are hits.
    pub fn precompile<'a>(&self, jobs: Vec<Box<dyn FnOnce() + Send + 'a>>) {
        use rayon::prelude::*;
        jobs.into_par_iter().for_each(|job| job());
    }
    /// Runs `build` inside a validation error scope. If it failed, forgets
    /// what it compiled (on any thread), so a later request compiles again
    /// and reports its own error. wgpu error scopes belong to the device:
    /// nothing else may create GPU objects while `build` runs.
    pub fn checked<T>(&self, build: impl FnOnce() -> T) -> Result<T, wgpu::Error> {
        self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let previous = self.tables.lock().unwrap().recording.replace(Vec::new());
        let value = build();
        let compiled = std::mem::replace(&mut self.tables.lock().unwrap().recording, previous);
        match pollster::block_on(self.device.pop_error_scope()) {
            None => {
                if let (Some(outer), Some(compiled)) =
                    (self.tables.lock().unwrap().recording.as_mut(), compiled)
                {
                    outer.extend(compiled);
                }
                Ok(value)
            }
            Some(error) => {
                let mut t = self.tables.lock().unwrap();
                for (kind, key) in compiled.unwrap_or_default() {
                    match kind {
                        Kind::Shader => drop(t.shaders.remove(&key)),
                        Kind::Render => drop(t.render.remove(&key)),
                        Kind::Compute => drop(t.compute.remove(&key)),
                    }
                }
                Err(error)
            }
        }
    }
    pub fn stats(&self) -> Stats {
        self.tables.lock().unwrap().stats.clone()
    }
    pub fn report(&self) -> serde_json::Value {
        let t = self.tables.lock().unwrap();
        serde_json::json!({
            "loading": self.is_loading(),
            "shaders": t.shaders.len(),
            "bind_group_layouts": t.bind_layouts.len(),
            "pipeline_layouts": t.pipeline_layouts.len(),
            "render_pipelines": t.render.len(),
            "compute_pipelines": t.compute.len(),
            "disk_cache": self.disk.as_ref().map(|(_, p)| p.display().to_string()),
            "stats": t.stats,
        })
    }

    fn slot<T>(
        &self,
        kind: Kind,
        key: u64,
        table: impl FnOnce(&mut Tables) -> &mut HashMap<u64, Slot<T>>,
    ) -> Slot<T> {
        let mut t = self.tables.lock().unwrap();
        let slot = table(&mut t).entry(key).or_default().clone();
        if slot.get().is_some() {
            t.stats.hits += 1;
        } else if let Some(r) = t.recording.as_mut() {
            r.push((kind, key));
        }
        slot
    }
    /// Compiles one object, timing it and reporting it if loading is over.
    fn compile<T>(&self, kind: Kind, label: Option<&str>, build: impl FnOnce() -> T) -> T {
        let start = Instant::now();
        let value = build();
        let ms = start.elapsed().as_secs_f64() * 1000.;
        let late = self.managed && !self.is_loading();
        {
            let mut t = self.tables.lock().unwrap();
            if late {
                t.stats.late.push(Late {
                    kind,
                    label: label.unwrap_or("unlabelled").to_owned(),
                    milliseconds: ms,
                });
                t.stats.late_ms += ms;
            } else {
                match kind {
                    Kind::Shader => t.stats.precompiled_shaders += 1,
                    Kind::Render => t.stats.precompiled_render += 1,
                    Kind::Compute => t.stats.precompiled_compute += 1,
                }
            }
        }
        if late {
            let message = format!(
                "\n!!! LATE PIPELINE COMPILATION: {kind:?} '{}' compiled during gameplay in {ms:.2} ms.\n!!! The frame stalled. Declare it in its system's warmup (see src/render_pipelines.rs).\n",
                label.unwrap_or("unlabelled")
            );
            match late_policy() {
                LatePolicy::Panic => panic!("{message}"),
                LatePolicy::Error => eprintln!("error: {message}"),
                LatePolicy::Warn => eprintln!("warning: {message}"),
            }
        }
        value
    }

    pub fn shader(&self, desc: wgpu::ShaderModuleDescriptor<'_>) -> wgpu::ShaderModule {
        let source = match &desc.source {
            wgpu::ShaderSource::Wgsl(s) => s.as_ref(),
            #[allow(unreachable_patterns)]
            _ => {
                let name = desc.label.map(str::to_owned);
                #[allow(clippy::disallowed_methods)]
                return self.compile(Kind::Shader, name.as_deref(), || {
                    self.device.create_shader_module(desc)
                });
            }
        };
        let mut h = DefaultHasher::new();
        desc.label.hash(&mut h);
        source.hash(&mut h);
        let slot = self.slot(Kind::Shader, h.finish(), |t| &mut t.shaders);
        let name = label(desc.label);
        slot.get_or_init(|| {
            self.compile(Kind::Shader, Some(&name), || {
                #[allow(clippy::disallowed_methods)]
                self.device.create_shader_module(desc)
            })
        })
        .clone()
    }
    pub fn bind_group_layout(
        &self,
        desc: &wgpu::BindGroupLayoutDescriptor<'_>,
    ) -> wgpu::BindGroupLayout {
        let mut h = DefaultHasher::new();
        desc.label.hash(&mut h);
        desc.entries.hash(&mut h);
        let key = h.finish();
        let mut t = self.tables.lock().unwrap();
        t.bind_layouts
            .entry(key)
            .or_insert_with(|| {
                #[allow(clippy::disallowed_methods)]
                self.device.create_bind_group_layout(desc)
            })
            .clone()
    }
    pub fn pipeline_layout(
        &self,
        desc: &wgpu::PipelineLayoutDescriptor<'_>,
    ) -> wgpu::PipelineLayout {
        let mut h = DefaultHasher::new();
        desc.label.hash(&mut h);
        desc.bind_group_layouts.hash(&mut h);
        desc.push_constant_ranges.hash(&mut h);
        let key = h.finish();
        let mut t = self.tables.lock().unwrap();
        t.pipeline_layouts
            .entry(key)
            .or_insert_with(|| {
                #[allow(clippy::disallowed_methods)]
                self.device.create_pipeline_layout(desc)
            })
            .clone()
    }
    pub fn render(&self, desc: &wgpu::RenderPipelineDescriptor<'_>) -> wgpu::RenderPipeline {
        let mut h = DefaultHasher::new();
        desc.label.hash(&mut h);
        desc.layout.hash(&mut h);
        hash_stage(
            &mut h,
            desc.vertex.module,
            desc.vertex.entry_point,
            &desc.vertex.compilation_options,
        );
        desc.vertex.buffers.hash(&mut h);
        if let Some(f) = &desc.fragment {
            hash_stage(&mut h, f.module, f.entry_point, &f.compilation_options);
            f.targets.hash(&mut h);
        }
        desc.primitive.hash(&mut h);
        desc.depth_stencil.hash(&mut h);
        desc.multisample.hash(&mut h);
        desc.multiview.hash(&mut h);
        let slot = self.slot(Kind::Render, h.finish(), |t| &mut t.render);
        slot.get_or_init(|| {
            self.compile(Kind::Render, desc.label, || {
                let mut desc = desc.clone();
                if desc.cache.is_none() {
                    desc.cache = self.disk.as_ref().map(|(c, _)| c);
                }
                #[allow(clippy::disallowed_methods)]
                self.device.create_render_pipeline(&desc)
            })
        })
        .clone()
    }
    pub fn compute(&self, desc: &wgpu::ComputePipelineDescriptor<'_>) -> wgpu::ComputePipeline {
        let mut h = DefaultHasher::new();
        desc.label.hash(&mut h);
        desc.layout.hash(&mut h);
        hash_stage(
            &mut h,
            desc.module,
            desc.entry_point,
            &desc.compilation_options,
        );
        let slot = self.slot(Kind::Compute, h.finish(), |t| &mut t.compute);
        slot.get_or_init(|| {
            self.compile(Kind::Compute, desc.label, || {
                let mut desc = desc.clone();
                if desc.cache.is_none() {
                    desc.cache = self.disk.as_ref().map(|(c, _)| c);
                }
                #[allow(clippy::disallowed_methods)]
                self.device.create_compute_pipeline(&desc)
            })
        })
        .clone()
    }
}
impl Drop for Registry {
    fn drop(&mut self) {
        if self.managed {
            self.save();
        }
    }
}
