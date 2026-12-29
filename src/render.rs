use crate::model::{Camera, Light};
use anyhow::{Context, Result};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};

pub(crate) mod anatomy;
mod biome_lighting;
mod core_pipelines;
mod plant_contact;
pub(crate) mod channel;
pub(crate) mod fixed_materials;
pub(crate) mod gpu_timing;
pub mod object_impostor;
pub(crate) mod plant_clusters;
pub(crate) mod plant_foliage;
pub(crate) mod plant_impostor;
mod warmup;
use warmup::Warm;

pub(crate) fn shader_source() -> String {
    let source = fixed_materials::shader()
        .replace("// native biome metric", "biome_metric:vec4<f32>,")
        .replace(
            "fn biome_active()->bool {return false;}\nfn biome_layer(world:vec3<f32>,layer:i32)->vec4<f32> {return vec4<f32>(0.);}",
            include_str!("render/biome_lighting.wgsl"),
        );
    if crate::render_quality::Quality::requested() {
        source.replace(
            "const quality_shadow_filter: bool = false;",
            "const quality_shadow_filter: bool = true;",
        )
    } else {
        source
    }
}
pub(crate) fn scene_shader_source() -> String {
    let source = shader_source().replace(
        "fn mapped_channel(v:VertexOut,fp:f32)->SurfaceSample { return SurfaceSample(); }",
        include_str!("render/channel.wgsl"),
    );
    if crate::world_ambient::requested() {
        source.replace(
            "fn world_ambient_visibility(world:vec3<f32>,normal:vec3<f32>)->f32 {return 1.;}",
            include_str!("world_ambient.wgsl"),
        )
    } else {
        source
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable, PartialEq)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 3],
    pub rest_position: [f32; 3],
    pub material: u32,
    pub material_projection_weights: [f32; 3],
}
const PLANT_AIR_VEC4S: usize =
    crate::planet::environment::PLANT_AIR_SIDE * crate::planet::environment::PLANT_AIR_SIDE * 2;
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    view_projection: [[f32; 4]; 4],
    shadow_projection: [[f32; 4]; 4],
    light: [f32; 4],
    shadow_settings: [f32; 4],
    view_position: [f32; 4],
    environment: [f32; 4],
    atmosphere: [f32; 4],
    atmosphere_sun: [f32; 4],
    atmosphere_right: [f32; 4],
    atmosphere_up: [f32; 4],
    atmosphere_forward: [f32; 4],
    atmosphere_sky: [f32; 4],
    atmosphere_base: [f32; 4],
    atmosphere_detail: [f32; 4],
    planet_optics: [f32; 4],
    planet_radial: [f32; 4],
    planet_space: [f32; 4],
    planet_eye_high: [f32; 4],
    planet_eye_low: [f32; 4],
    planet_axis0: [f32; 4],
    planet_axis1: [f32; 4],
    planet_axis2: [f32; 4],
    // xyz: linear color * direct intensity; w: exact legacy-white path for glass.
    direct_light: [f32; 4],
    // Far meadow past the planet grass blades: [dry rgb, dry share],
    // [patch metres, seed bits, 0, 0], then the two gust wave vectors.
    grass_far: [[f32; 4]; 4],
    // World wind for plants that opt in: [x, z (m/s), seconds, on],
    // [gust direction x, z, travelled metres, 1 / gust wavelength], [grid
    // corner x, z, spacing, cells per side], [render origin's place]; then
    // the grid's cells (see
    // planet::environment::PlantAir).
    plant_wind: [[f32; 4]; 4],
    plant_air: [[f32; 4]; PLANT_AIR_VEC4S],
    contact: [[f32; 4]; 2],
    contact_body: [[f32; 4]; 32],
    weather_sky: [f32; 4],
    water_film: crate::planet::wet::Gpu,
    water_projection: [f32; 4],
    channel_metric: [f32; 4],
    biome_metric: [f32; 4],
}

#[cfg(test)]
#[test]
fn globals_match_wgsl_camera_layout() {
    assert_eq!(std::mem::size_of::<Globals>(), 464);
    assert_eq!(std::mem::offset_of!(Globals, direct_light), 448);
    assert_eq!(std::mem::offset_of!(Globals, planet_optics), 320);
    assert_eq!(std::mem::offset_of!(Globals, planet_radial), 336);
    assert_eq!(std::mem::offset_of!(Globals, planet_space), 352);
    assert_eq!(std::mem::offset_of!(Globals, planet_eye_high), 368);
    assert_eq!(std::mem::offset_of!(Globals, planet_eye_low), 384);
    assert_eq!(std::mem::offset_of!(Globals, planet_axis0), 400);
    assert_eq!(std::mem::offset_of!(Globals, planet_axis2), 432);
    assert_eq!(std::mem::offset_of!(Globals, view_position), 160);
    assert_eq!(std::mem::offset_of!(Globals, environment), 176);
    assert_eq!(std::mem::offset_of!(Globals, atmosphere), 192);
    assert_eq!(std::mem::offset_of!(Globals, atmosphere_sun), 208);
    assert_eq!(std::mem::offset_of!(Globals, atmosphere_right), 224);
}

// Small meshes keep small allocations; large streams avoid power-of-two cliffs.
fn mesh_buffer_capacity(count: usize) -> usize {
    if count <= 4096 {
        count.max(1).next_power_of_two()
    } else {
        count.div_ceil(4096) * 4096
    }
}

/// Explicit light volume, independent of the viewing camera and gameplay.
pub fn shadow_view_projection(light: &Light) -> Option<Mat4> {
    let shadow = light.shadow.as_ref()?;
    let center = Vec3::from(shadow.center);
    let direction = Vec3::from(light.direction).normalize();
    let up = if direction.dot(Vec3::Y).abs() > 0.95 {
        Vec3::Z
    } else {
        Vec3::Y
    };
    let extent = shadow.extent;
    let padding = shadow.caster_padding_meters;
    let eye = center - direction * extent * 2. - direction * padding;
    Some(
        Mat4::orthographic_rh(-extent, extent, -extent, extent, 0.01, extent * 4. + padding)
            * Mat4::look_at_rh(eye, center, up),
    )
}

struct ShadowTarget {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}
fn shadow_map(device: &wgpu::Device, size: u32) -> ShadowTarget {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("directional shadow depth"),
        size: wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    ShadowTarget { texture, view }
}

fn fixed_texture_layout(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2Array,
            multisampled: false,
        },
        count: None,
    }
}
fn fixed_sampler_layout() -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding: 12,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}
#[allow(clippy::too_many_arguments)]
fn scene_bindings(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uniform: &wgpu::Buffer,
    map: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
    materials: (&wgpu::Buffer, &wgpu::Buffer),
    environment: &crate::environment_gpu::Gpu,
    contact: &plant_contact::Volume,
    fixed: &fixed_materials::Gpu,
    channel: &channel::Gpu,
    ambient: &crate::world_ambient::Field,
    biome: &biome_lighting::Atlas,
) -> wgpu::BindGroup {
    let [volume, linear, joints] = contact.entries();
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("scene camera light shadow"),
        layout,
        entries: &[
            volume, linear, joints,
            wgpu::BindGroupEntry { binding: 23, resource: wgpu::BindingResource::TextureView(&biome.view) },
            wgpu::BindGroupEntry { binding: 22, resource: wgpu::BindingResource::TextureView(&channel.print_view) },
            wgpu::BindGroupEntry { binding: 21, resource: wgpu::BindingResource::TextureView(&channel.wave_view) },
            wgpu::BindGroupEntry { binding: 20, resource: wgpu::BindingResource::TextureView(&channel.view) },
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(map),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: materials.0.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::TextureView(&environment.specular_view),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: wgpu::BindingResource::TextureView(&environment.diffuse_view),
            },
            wgpu::BindGroupEntry {
                binding: 6,
                resource: wgpu::BindingResource::TextureView(&environment.lut_view),
            },
            wgpu::BindGroupEntry {
                binding: 7,
                resource: wgpu::BindingResource::Sampler(&environment.sampler),
            },
            wgpu::BindGroupEntry {
                binding: 8,
                resource: materials.1.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 9,
                resource: wgpu::BindingResource::TextureView(&fixed.views[0]),
            },
            wgpu::BindGroupEntry {
                binding: 10,
                resource: wgpu::BindingResource::TextureView(&fixed.views[1]),
            },
            wgpu::BindGroupEntry {
                binding: 11,
                resource: wgpu::BindingResource::TextureView(&fixed.views[2]),
            },
            wgpu::BindGroupEntry {
                binding: 12,
                resource: wgpu::BindingResource::Sampler(&fixed.sampler),
            },
            wgpu::BindGroupEntry {
                binding: 13,
                resource: wgpu::BindingResource::TextureView(&ambient.views[0]),
            },
            wgpu::BindGroupEntry {
                binding: 14,
                resource: wgpu::BindingResource::TextureView(&ambient.views[1]),
            },
            wgpu::BindGroupEntry {
                binding: 15,
                resource: wgpu::BindingResource::Sampler(&ambient.sampler),
            },
            wgpu::BindGroupEntry {
                binding: 16,
                resource: ambient.params.as_entire_binding(),
            },
        ],
    })
}

// Submerged blades bend in both the camera and shadow passes.
const CONTACT_WAVES_LAYOUT: wgpu::BindGroupLayoutEntry = wgpu::BindGroupLayoutEntry {
    binding: 21,
    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
    ty: wgpu::BindingType::Texture {
        sample_type: wgpu::TextureSampleType::Float { filterable: true },
        view_dimension: wgpu::TextureViewDimension::D2,
        multisampled: false,
    },
    count: None,
};

fn depth_bindings(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uniform: &wgpu::Buffer,
    materials: (&wgpu::Buffer, &wgpu::Buffer),
    channel: &channel::Gpu,
    contact: &plant_contact::Volume,
    fixed: &fixed_materials::Gpu,
) -> wgpu::BindGroup {
    let [volume, linear, joints] = contact.entries();
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("shadow uniforms and surface coverage"),
        layout,
        entries: &[
            volume, linear, joints,
            wgpu::BindGroupEntry {
                binding: CONTACT_WAVES_LAYOUT.binding,
                resource: wgpu::BindingResource::TextureView(&channel.wave_view),
            },
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: materials.0.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 8,
                resource: materials.1.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 9,
                resource: wgpu::BindingResource::TextureView(&fixed.views[0]),
            },
            wgpu::BindGroupEntry {
                binding: 10,
                resource: wgpu::BindingResource::TextureView(&fixed.views[1]),
            },
            wgpu::BindGroupEntry {
                binding: 11,
                resource: wgpu::BindingResource::TextureView(&fixed.views[2]),
            },
            wgpu::BindGroupEntry {
                binding: 12,
                resource: wgpu::BindingResource::Sampler(&fixed.sampler),
            },
        ],
    })
}

/// Identifies a physical Player primitive in a single presentation snapshot.
#[derive(Debug, Clone, Copy)]
pub struct PlayerPrimitive {
    pub actor: u64,
    pub life: u64,
    /// Index in this snapshot's boxes, before a consumer replaces the primitive.
    pub box_index: usize,
}

/// Compact, reusable snapshot. No authoring IDs, scripts or NPC configuration.
pub struct RenderFrame {
    /// Render-only projection. None preserves the legacy main/depth contract.
    pub clip: Option<Clip>,
    pub planet_air: Option<PlanetAir>,
    /// A transported frame has no stationary diagnostic plane in world XZ.
    pub suppress_diagnostic_grid: bool,
    pub meshes: crate::meshes::Frame,
    pub particles: crate::particles::Frame,
    /// Earthwork ground, one entry per chunk.
    pub earthwork: Vec<crate::render_earthwork::Chunk>,
    pub distant_meshes: std::sync::Arc<Vec<crate::distant::Pack>>,
    pub mesh_lods: std::sync::Arc<crate::mesh_lods::Document>,
    pub mesh_lod_settings: crate::mesh_lods::Settings,
    pub camera: Camera,
    pub light: Light,
    pub boxes: Vec<RenderBox>,
    /// Stable public identities for replacing physical Player visuals in a game.
    /// This is presentation metadata; consuming it never changes colliders.
    pub player_primitives: Vec<PlayerPrimitive>,
    pub vision_guides: Vec<VisionGuide>,
    pub hearing_guides: Vec<RingGuide>,
    pub noise_guides: Vec<RingGuide>,
    pub route_guides: Vec<LineGuide>,
    pub truncated_navigation_paths: u8,
    pub selection: Option<RenderBox>,
    pub selection_mesh: Option<String>,
}
impl RenderFrame {
    /// Re-evaluate after editor/game overlays. Unsupported passes restore forward depth.
    pub fn resolve_automatic_depth(&mut self) {
        if self.meshes.horizon_distance.is_some()
            && self.planet_air.is_none()
            && !self.meshes.canonical_planet
        {
            let reverse = Clip::automatic_local(self);
            if let Some(clip) = &mut self.clip {
                clip.reverse_z = reverse;
            }
        }
    }
}
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Clip {
    pub near: f32,
    pub far: f32,
    pub reverse_z: bool,
}
impl Clip {
    pub(crate) fn inspection_reverse_requested() -> bool {
        std::env::var("IGNIS_INSPECTION_REVERSE_Z").is_ok_and(|v| v == "1")
    }
    /// Precise local-world depth is automatic only when every camera pass supports it.
    pub(crate) fn automatic_local(frame: &RenderFrame) -> bool {
        frame.meshes.horizon_distance.is_some()
            && frame.planet_air.is_none()
            && !frame.meshes.canonical_planet
            && frame.distant_meshes.is_empty()
            && frame.mesh_lods.packs.is_empty()
            && frame.mesh_lods.generic.is_none()
            && frame.selection.is_none()
            && frame.selection_mesh.is_none()
            && frame.particles.samples.is_empty()
            && !crate::screen_occlusion::Occlusion::requested()
            && frame.vision_guides.is_empty()
            && frame.hearing_guides.is_empty()
            && frame.noise_guides.is_empty()
            && frame.route_guides.is_empty()
            && frame
                .light
                .atmosphere
                .and_then(|a| a.edge_softness)
                .is_none_or(|e| !e.active())
            && frame.meshes.materials.iter().all(|m| {
                m.transmission == 0.
                    && m.surface.as_ref().is_none_or(|s| {
                        s.mode == crate::materials::BlendMode::Opaque && s.coverage.is_none()
                    })
            })
            && ![
                "IGNIS_HORIZON_FIELD",
                "IGNIS_HORIZON_OBJECTS",
                "IGNIS_HORIZON_PROXIES",
                "IGNIS_HORIZON_MICROGEOMETRY",
            ]
            .iter()
            .any(|k| std::env::var_os(k).is_some())
            && std::env::var("IGNIS_HORIZON_DEPTH").as_deref() != Ok("forward")
    }
    pub(crate) fn validate(self) -> crate::model::Result<()> {
        if !self.near.is_finite()
            || !self.far.is_finite()
            || self.near <= 0.
            || self.far <= self.near
        {
            return Err(crate::model::invalid(
                "Render clipping requires finite0<near<far",
            ));
        }
        Ok(())
    }
}
#[derive(Clone, Copy)]
pub struct PlanetAir {
    pub radius: f64,
    pub altitude: f64,
    pub radial: [f32; 3],
    pub height: f64,
    pub optical_depth: f64,
    pub space_color: [f32; 3],
    /// Consecutive generated terrain materials, excluding the avatar proxy.
    pub terrain_materials: u32,
    pub(crate) eye: crate::meshes::SplitPosition,
    pub(crate) axes: [[f32; 3]; 3],
}
#[derive(Clone, Copy, PartialEq)]
pub struct RenderBox {
    pub geometry: crate::geometry::Geometry,
    pub position: [f32; 3],
    pub size: [f32; 3],
    pub color: [f32; 3],
}
/// Visualization only: current orientation and last sensor result, never a perception input.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VisionGuide {
    pub position: [f32; 3],
    pub top_y: f32,
    pub ground_y: f32,
    pub facing_degrees: f32,
    pub spatial_eye: Option<[f32; 3]>,
    pub pitch_degrees: f32,
    pub range: f32,
    pub fov_degrees: f32,
    pub directional: bool,
    pub color: [f32; 3],
}
/// Nominal horizontal range; marker distinguishes an emitter from a listener.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RingGuide {
    pub center: [f32; 3],
    pub radius: f32,
    pub color: [f32; 3],
    pub emitter: bool,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineGuide {
    pub start: [f32; 3],
    pub end: [f32; 3],
    pub color: [f32; 3],
    pub dashed: bool,
}
#[derive(Default)]
struct GuideCache {
    guides: Vec<VisionGuide>,
    hearing: Vec<RingGuide>,
    noises: Vec<RingGuide>,
    routes: Vec<LineGuide>,
    selection: Option<RenderBox>,
    vertices: Vec<Vertex>,
}
impl GuideCache {
    fn update(
        &mut self,
        guides: &[VisionGuide],
        hearing: &[RingGuide],
        noises: &[RingGuide],
        routes: &[LineGuide],
        selection: Option<RenderBox>,
    ) -> bool {
        if self.guides == guides
            && self.hearing == hearing
            && self.noises == noises
            && self.routes == routes
            && self.selection == selection
        {
            return false;
        }
        self.guides.clear();
        self.guides.extend_from_slice(guides);
        self.hearing.clear();
        self.hearing.extend_from_slice(hearing);
        self.noises.clear();
        self.noises.extend_from_slice(noises);
        self.routes.clear();
        self.routes.extend_from_slice(routes);
        self.selection = selection;
        self.vertices.clear();
        if let Some(selected) = selection {
            selection_vertices(selected, &mut self.vertices);
        }
        for line in routes {
            line_vertices(line, &mut self.vertices);
        }
        for guide in guides {
            guide_vertices(guide, &mut self.vertices);
        }
        for ring in hearing.iter().chain(noises) {
            ring_vertices(ring, &mut self.vertices);
        }
        true
    }
}

#[derive(Default)]
struct GeometryCache {
    boxes: Vec<RenderBox>,
    vertices: Vec<Vertex>,
}
impl GeometryCache {
    /// Returns the changed vertex span; removal only changes the draw count.
    fn update(&mut self, boxes: &[RenderBox]) -> Option<std::ops::Range<usize>> {
        let old_len = self.boxes.len();
        self.vertices.resize(boxes.len() * 36, Vertex::zeroed());
        let mut dirty: Option<std::ops::Range<usize>> = None;
        for (i, item) in boxes.iter().enumerate() {
            if i >= old_len || self.boxes[i] != *item {
                box_vertices(item, &mut self.vertices[i * 36..(i + 1) * 36]);
                if i < old_len {
                    self.boxes[i] = *item;
                } else {
                    self.boxes.push(*item);
                }
                match &mut dirty {
                    Some(span) => span.end = (i + 1) * 36,
                    None => dirty = Some(i * 36..(i + 1) * 36),
                }
            }
        }
        self.boxes.truncate(boxes.len());
        dirty
    }
}

const SCENE_BOXES: u16 = 1;
const SCENE_EARTHWORK: u16 = 2;
const SCENE_INSTANCES: u16 = 4;
const SCENE_SURFACES: u16 = 8;
const SCENE_COLLECTIVE: u16 = 16;
const SCENE_ATMOSPHERE: u16 = 32;
const SCENE_IMPOSTORS: u16 = 64;
const SCENE_GUIDES: u16 = 128;
const SCENE_PLANT_IMAGES: u16 = 256;
const SCENE_FOLIAGE: u16 = 512;
const SCENE_WOOD: u16 = 1024;
const SCENE_STATIC: u16 = 2048;
const SCENE_ALL: u16 = u16::MAX;
/// Timestamp label of one part of the split scene pass.
fn scene_part_label(part: u16) -> &'static str {
    match part {
        SCENE_BOXES => "scene_boxes",
        SCENE_EARTHWORK => "scene_earthwork",
        SCENE_INSTANCES => "scene_instances",
        SCENE_FOLIAGE => "scene_foliage",
        SCENE_WOOD => "scene_wood",
        SCENE_STATIC => "scene_static_clusters",
        SCENE_SURFACES => "scene_surface_fields",
        SCENE_PLANT_IMAGES => "scene_plant_images",
        SCENE_COLLECTIVE => "scene_collective_lod",
        SCENE_ATMOSPHERE => "scene_atmosphere",
        SCENE_IMPOSTORS => "scene_impostors",
        _ => "scene_guides",
    }
}
/// GPU and CPU times of one benchmark frame.
pub struct BenchmarkDraw {
    /// CPU time of preparation and encoding up to submission.
    pub cpu_ms: f64,
    /// From the start of preparation to GPU completion.
    pub wall_ms: f64,
    /// GPU milliseconds of each timed pass.
    pub passes: Vec<(&'static str, f64)>,
}
#[derive(PartialEq)]
struct ShadowCache {
    projection: [u32; 16],
    resolution: u32,
    instances: u64,
    materials: u64,
}
#[derive(Clone, Copy)]
enum ShadowPhase {
    Complete,
    Static,
    Dynamic,
}
pub struct Renderer {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    /// Every shader, layout and pipeline of this device; see `render_pipelines`.
    pub pipelines: std::sync::Arc<crate::render_pipelines::Registry>,
    /// Scene declaration of the effects its abilities may play, prepared while loading.
    effects: warmup::Effects,
    pub adapter: wgpu::Adapter,
    pub format: wgpu::TextureFormat,
    scene_format: wgpu::TextureFormat,
    quality: Option<crate::render_quality::Quality>,
    gpu_timing: Option<gpu_timing::Timing>,
    /// Benchmark only: one scene pass per part, for per-part timestamps.
    scene_breakdown: bool,
    /// Offscreen target kept between benchmark frames.
    benchmark_target: Option<(u32, u32, wgpu::TextureView)>,
    pipeline: wgpu::RenderPipeline,
    inspection_pipeline: Option<wgpu::RenderPipeline>,
    /// Scene pipeline without material evaluation, forward and reversed depth.
    earthwork_pipeline: [wgpu::RenderPipeline; 2],
    transparent_pipeline: wgpu::RenderPipeline,
    earthwork_water_pipeline: [wgpu::RenderPipeline; 2],
    water_inputs: crate::render_transparency::WaterInputs,
    transparency: crate::render_transparency::Transparency,
    hair: crate::render_hair::Hair,
    particles: crate::render_particles::Gpu,
    earthwork: crate::render_earthwork::Gpu,
    surface_field: Option<crate::surface_field::Gpu>,
    /// The world wind grid every wind-bent pipeline reads (group 2).
    wind: crate::render_wind::Gpu,
    planet_grass: Option<(
        [u8; 32],
        crate::planet::grass::Config,
        crate::surface_field::Gpu,
    )>,
    mesh_proxy: Option<crate::mesh_proxy::State>,
    generic_lod: Option<crate::horizon_lod::State>,
    plant_representations: Option<crate::botany::representations::Selector>,
    generated_lods: Option<crate::horizon_lod::generated::Selector>,
    object_impostor: Option<object_impostor::State>,
    plant_impostors: Option<plant_impostor::State>,
    plant_foliage: Option<plant_foliage::State>,
    plant_clusters: Option<plant_clusters::State>,
    /// Big static meshes drawn as their cluster hierarchies.
    static_clusters: Option<plant_clusters::State>,
    plant_materials: [crate::materials::Material; 2],
    depth_layout: wgpu::BindGroupLayout,
    shadow_pipeline: wgpu::RenderPipeline,
    shadow_bind_group: wgpu::BindGroup,
    shadow_layout: wgpu::BindGroupLayout,
    shadow_map: (u32, ShadowTarget),
    shadow_static: Option<(u32, ShadowTarget)>,
    shadow_sampler: wgpu::Sampler,
    guide_pipeline: wgpu::RenderPipeline,
    atmosphere_pipeline: wgpu::RenderPipeline,
    atmosphere_reverse: wgpu::RenderPipeline,
    distant_pipeline: wgpu::RenderPipeline,
    distant: crate::distant::selection::Selection,
    instanced: crate::render_instances::Gpu,
    collective: Option<crate::collective_lod::Gpu>,
    visibility: crate::render_visibility::Visibility,
    camera_depth: serde_json::Value,
    visibility_enabled: bool,
    occlusion_enabled: bool,
    distant_buffer: wgpu::Buffer,
    distant_capacity: usize,
    distant_vertices: Vec<crate::distant::selection::CheapVertex>,
    distant_index_buffer: wgpu::Buffer,
    distant_index_capacity: usize,
    distant_indices: Vec<u32>,
    guides: GuideCache,
    outline: crate::render_outline::Outline,
    pub(crate) mist: crate::mist::gpu::Mist,
    atmosphere_edges: crate::atmosphere_edges::Edges,
    screen_occlusion: crate::screen_occlusion::Occlusion,
    world_ambient: crate::world_ambient::Field,
    biome: biome_lighting::Atlas,
    guide_buffer: wgpu::Buffer,
    guide_capacity: usize,
    uniform: wgpu::Buffer,
    material_buffer: wgpu::Buffer,
    contact: plant_contact::Volume,
    procedural_buffer: wgpu::Buffer,
    procedural_uploads: u64,
    shadow_cache: Option<ShadowCache>,
    shadow_cache_hits: u64,
    /// Static caster identity of the source frame while plant representations
    /// substitute detail levels: a level swap must not redraw cached shadows.
    shadow_source_generation: Option<u64>,
    procedural_digest: Option<u64>,
    shadow_renders: u64,
    shadow_dynamic_passes: u64,
    shadow_cache_enabled: bool,
    shadow_cache_eligible: bool,
    fixed_materials: fixed_materials::Gpu,
    channel: channel::Gpu,
    material_cache: Option<Vec<crate::materials::GpuMaterial>>,
    material_source: Vec<crate::materials::Material>,
    environment: crate::environment_gpu::Gpu,
    bind_group: wgpu::BindGroup,
    geometry: GeometryCache,
    vertex_buffer: wgpu::Buffer,
    vertex_capacity: usize,
    mesh_buffer: wgpu::Buffer,
    mesh_capacity: usize,
    mesh_vertices: Vec<Vertex>,
    depth: Option<(u32, u32, wgpu::TextureView, bool)>,
}

/// The process's one wgpu instance. Devices of separate instances share
/// ids, and wgpu compares devices by id, so per-device registries
/// (`render_pipelines::of`) need every renderer on the same instance.
pub fn instance() -> wgpu::Instance {
    static INSTANCE: std::sync::OnceLock<wgpu::Instance> = std::sync::OnceLock::new();
    INSTANCE
        .get_or_init(|| wgpu::Instance::new(&Default::default()))
        .clone()
}

impl Renderer {
    pub async fn new(
        instance: &wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
    ) -> Result<Self> {
        Self::new_internal(instance, surface, false, false).await
    }
    /// Diagnostic pass timestamps; ordinary construction has no query overhead.
    pub async fn new_profiled(
        instance: &wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
    ) -> Result<Self> {
        Self::new_internal(instance, surface, true, false).await
    }
    /// Profiled diagnostic pair; selects only zero-contribution shadow queries.
    /// No scene state, resource layout, shadow caster or persistence changes.
    pub async fn new_profiled_shadow_work(
        instance: &wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
        enabled: bool,
    ) -> Result<Self> {
        Self::new_internal(instance, surface, true, enabled).await
    }
    async fn new_internal(
        instance: &wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
        profile: bool,
        shadow_work_culling: bool,
    ) -> Result<Self> {
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: surface,
                force_fallback_adapter: false,
            })
            .await
            .context("No compatible graphics adapter")?;
        let timed = profile && adapter.features().contains(wgpu::Features::TIMESTAMP_QUERY);
        let quad_probe = std::env::var("IGNIS_HORIZON_QUAD_PROBE").is_ok_and(|v| v == "1")
            && adapter.features().contains(wgpu::Features::SUBGROUP);
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("Ignis device"),
                required_features: (if timed {
                    wgpu::Features::TIMESTAMP_QUERY
                } else {
                    wgpu::Features::empty()
                }) | if quad_probe {
                    wgpu::Features::SUBGROUP
                } else {
                    wgpu::Features::empty()
                } | crate::render_pipelines::features(&adapter),
                required_limits: wgpu::Limits {
                    max_buffer_size: adapter.limits().max_buffer_size,
                    max_texture_array_layers: adapter.limits().max_texture_array_layers,
                    max_storage_buffer_binding_size: adapter
                        .limits()
                        .max_storage_buffer_binding_size,
                    ..Default::default()
                },
                ..Default::default()
            })
            .await?;
        let loading_started = std::time::Instant::now();
        let pipelines = crate::render_pipelines::Registry::install(&device, &adapter);
        let format = surface
            .map(|s| {
                let caps = s.get_capabilities(&adapter);
                caps.formats
                    .iter()
                    .copied()
                    .find(|f| f.is_srgb())
                    .unwrap_or(caps.formats[0])
            })
            .unwrap_or(wgpu::TextureFormat::Rgba8UnormSrgb);
        let output_format = format;
        let quality = crate::render_quality::Quality::requested()
            .then(|| crate::render_quality::Quality::new(&device, output_format));
        let format = if quality.is_some() {
            wgpu::TextureFormat::Rgba16Float
        } else {
            output_format
        };
        let shader = crate::render_pipelines::shader(&device, wgpu::ShaderModuleDescriptor {
            label: Some("Ignis lit boxes"),
            source: wgpu::ShaderSource::Wgsl(
                format!(
                    "{}\n{}",
                    scene_shader_source(),
                    include_str!("particles.wgsl")
                )
                .into(),
            ),
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("camera and light"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = crate::render_pipelines::bind_group_layout(&device, &wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::Cube,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::Cube,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 7,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 8,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                fixed_texture_layout(23),
                fixed_texture_layout(20),
                fixed_texture_layout(22),
                fixed_texture_layout(9),
                fixed_texture_layout(10),
                fixed_texture_layout(11),
                fixed_sampler_layout(),
                CONTACT_WAVES_LAYOUT,
                plant_contact::LAYOUT[0], plant_contact::LAYOUT[1], plant_contact::LAYOUT[2],
                crate::world_ambient::texture_layout(13),
                crate::world_ambient::texture_layout(14),
                crate::world_ambient::sampler_layout(),
                crate::world_ambient::params_layout(),
            ],
        });
        let map = shadow_map(&device, 1);
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadow comparison"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            compare: Some(wgpu::CompareFunction::LessEqual),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let material_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("surface material storage"),
            size: std::mem::size_of::<crate::materials::GpuMaterial>() as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let procedural_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("procedural programs and fixed samples"),
            size: 16,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let environment = crate::environment_gpu::Gpu::new(&device);
        let contact = plant_contact::Volume::new(&device);
        let fixed_materials = fixed_materials::Gpu::new(&device);
        let channel = channel::Gpu::new(&device);
        let biome = biome_lighting::Atlas::new(&device, &queue, None);
        let world_ambient = crate::world_ambient::Field::new(&device, &queue);
        let bind_group = scene_bindings(
            &device,
            &layout,
            &uniform,
            &map.view,
            &shadow_sampler,
            (&material_buffer, &procedural_buffer),
            &environment,
            &contact,
            &fixed_materials,
            &channel,
            &world_ambient,
            &biome,
        );
        // Separate depth-only bindings avoid sampling the map while rendering into it.
        let depth_layout = crate::render_pipelines::bind_group_layout(&device, &wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow uniforms and surface coverage"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 8,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                fixed_texture_layout(9),
                fixed_texture_layout(10),
                fixed_texture_layout(11),
                fixed_sampler_layout(),
                CONTACT_WAVES_LAYOUT,
                plant_contact::LAYOUT[0], plant_contact::LAYOUT[1], plant_contact::LAYOUT[2],
            ],
        });
        let shadow_bind_group = depth_bindings(
            &device,
            &depth_layout,
            &uniform,
            (&material_buffer, &procedural_buffer),
            &channel,
            &contact,
            &fixed_materials,
        );
        let depth_pipeline_layout =
            crate::render_pipelines::pipeline_layout(&device, &wgpu::PipelineLayoutDescriptor {
                label: Some("shadow depth layout"),
                bind_group_layouts: &[&depth_layout],
                push_constant_ranges: &[],
            });
        let pipeline_layout = crate::render_pipelines::pipeline_layout(&device, &wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let water_inputs = crate::render_transparency::WaterInputs::new(&device);
        let water_layout = crate::render_pipelines::pipeline_layout(&device, &wgpu::PipelineLayoutDescriptor {
            label: Some("water with opaque scene"),
            bind_group_layouts: &[&layout, &water_inputs.layout],
            push_constant_ranges: &[],
        });
        let core = core_pipelines::Core {
            water: &water_layout,
            device: &device,
            shader: &shader,
            scene: &pipeline_layout,
            depth: &depth_pipeline_layout,
            format,
            shadow_work_culling,
        };
        let warm = Warm {
            device: &device,
            output_format,
            scene_format: format,
            scene_layout: &layout,
            depth_layout: &depth_layout,
        };
        // Compile every declared pipeline on all cores before the first frame:
        // the scene's own kinds next to the systems built now.
        let instanced = || {
            crate::render_instances::Gpu::new(
                &device,
                &shader,
                &pipeline_layout,
                &depth_pipeline_layout,
                format,
                shadow_work_culling,
            )
        };
        let particles = || crate::render_particles::Gpu::new(&device, &pipeline_layout, &shader);
        let outline = || crate::render_outline::Outline::new(&device, format);
        // IGNIS_PIPELINE_PRECACHE=0 restores sequential, on-demand compilation
        // (to measure what the precache saves).
        let precache = !std::env::var("IGNIS_PIPELINE_PRECACHE").is_ok_and(|v| v == "0");
        let (instanced, particles, outline) = if precache {
            std::thread::scope(|s| {
                let instanced = s.spawn(instanced);
                let particles = s.spawn(particles);
                let outline = s.spawn(outline);
                let jobs: Vec<Box<dyn FnOnce() + Send + '_>> = core_pipelines::Kind::ALL
                    .into_iter()
                    .map(|kind| {
                        let core = &core;
                        Box::new(move || drop(core.pipeline(kind))) as Box<dyn FnOnce() + Send>
                    })
                    .collect();
                pipelines.precompile(jobs);
                (
                    instanced.join().expect("instanced pipelines"),
                    particles.join().expect("particle pipelines"),
                    outline.join().expect("outline pipelines"),
                )
            })
        } else {
            (instanced(), particles(), outline())
        };
        // Systems built later (effects, fields, impostors, post passes) run
        // their warmups after, alone: they are error-scoped, and wgpu scopes
        // belong to the device.
        if precache {
            warm.precompile(&pipelines);
        }
        use core_pipelines::Kind;
        let shadow_pipeline = core.pipeline(Kind::Shadow);
        let camera_pipeline = |reversed| core.pipeline(Kind::Scene { reversed, uniform: false });
        let earthwork_pipeline = [false, true].map(|reversed| {
            core.pipeline(Kind::Scene {
                reversed,
                uniform: true,
            })
        });
        let pipeline = camera_pipeline(false);
        let inspection_pipeline = Some(camera_pipeline(true));
        let transparent_pipeline = core.pipeline(Kind::Transparent);
        let earthwork_water_pipeline = [false, true].map(|reversed| core.pipeline(Kind::Water { reversed }));
        let distant_pipeline = core.pipeline(Kind::Distant);
        let atmosphere_pipeline = core.pipeline(Kind::Atmosphere { reversed: false });
        let atmosphere_reverse = core.pipeline(Kind::Atmosphere { reversed: true });
        let guide_pipeline = core.pipeline(Kind::Guide);
        let distant_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("selected distant vertices"),
            size: 24,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let distant_index_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("selected distant indices"),
            size: 4,
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let guide_capacity = 6;
        let guide_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vision guide vertices"),
            size: (guide_capacity * std::mem::size_of::<Vertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let vertex_capacity = 36;
        let vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scene vertices"),
            size: (vertex_capacity * std::mem::size_of::<Vertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mesh_capacity = 3;
        let mesh_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("native mesh vertices"),
            size: (mesh_capacity * std::mem::size_of::<Vertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX
                | wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let gpu_timing = timed.then(|| gpu_timing::Timing::new(&device));
        pipelines.finish_startup(loading_started);
        let mut renderer = Self {
            pipelines,
            effects: Default::default(),
            gpu_timing,
            scene_breakdown: false,
            benchmark_target: None,
            environment,
            material_buffer,
            procedural_buffer,
            contact,
            procedural_uploads: 0,
            shadow_cache: None,
            shadow_cache_hits: 0,
            shadow_source_generation: None,
            procedural_digest: None,
            shadow_renders: 0,
            shadow_dynamic_passes: 0,
            shadow_cache_enabled: !std::env::var("IGNIS_SHADOW_CACHE").is_ok_and(|v| v == "0"),
            shadow_cache_eligible: false,
            fixed_materials,
            channel,
            material_cache: None,
            material_source: Vec::new(),
            transparent_pipeline,
            earthwork_water_pipeline,
            water_inputs,
            transparency: Default::default(),
            hair: Default::default(),
            particles,
            earthwork: Default::default(),
            surface_field: None,
            wind: crate::render_wind::Gpu::new(&device),
            planet_grass: None,
            mesh_proxy: None,
            generic_lod: Some(Default::default()),
            plant_representations: Some(Default::default()),
            generated_lods: Some(Default::default()),
            object_impostor: None,
            plant_impostors: None,
            plant_foliage: None,
            plant_clusters: None,
            static_clusters: None,
            plant_materials: plant_impostor::materials(),
            depth_layout,
            shadow_pipeline,
            shadow_bind_group,
            shadow_layout: layout,
            shadow_map: (1, map),
            shadow_static: None,
            shadow_sampler,
            mesh_buffer,
            mesh_capacity,
            mesh_vertices: Vec::new(),
            device,
            queue,
            adapter,
            format: output_format,
            scene_format: format,
            quality,
            pipeline,
            inspection_pipeline,
            earthwork_pipeline,
            guide_pipeline,
            atmosphere_pipeline,
            atmosphere_reverse,
            distant_pipeline,
            distant_buffer,
            distant_capacity: 1,
            distant_vertices: Vec::new(),
            distant_index_buffer,
            distant_index_capacity: 1,
            distant_indices: Vec::new(),
            distant: Default::default(),
            instanced,
            collective: None,
            visibility: Default::default(),
            camera_depth: serde_json::json!({"mode":"not_drawn"}),
            visibility_enabled: true,
            occlusion_enabled: !std::env::var("IGNIS_HORIZON_OCCLUSION").is_ok_and(|v| v == "0"),
            guides: GuideCache::default(),
            outline,
            mist: Default::default(),
            atmosphere_edges: Default::default(),
            screen_occlusion: Default::default(),
            world_ambient,
            biome,
            guide_buffer,
            guide_capacity,
            uniform,
            bind_group,
            geometry: GeometryCache::default(),
            vertex_buffer,
            vertex_capacity,
            depth: None,
        };
        // Explicit laboratory sidecar applies equally to viewport and MCP captures.
        if let Some(path) = std::env::var_os("IGNIS_HORIZON_FIELD") {
            let field = crate::surface_field::Pack::read(std::io::BufReader::new(
                std::fs::File::open(path)?,
            ))?;
            renderer.set_surface_field(Some(std::sync::Arc::new(field)))?;
        }
        if let Ok(mode) = std::env::var("IGNIS_HORIZON_COORDS") {
            renderer.set_reconstructed_coordinates(true, mode == "indexed");
        }
        if let Some(path) = std::env::var_os("IGNIS_HORIZON_OBJECTS") {
            anyhow::ensure!(
                std::fs::metadata(&path)?.len() <= 1025 * 1024 * 1024,
                "Object atlas packet too large"
            );
            let packet = object_impostor::Pack::decode(&std::fs::read(path)?)?;
            let pixels = std::env::var("IGNIS_HORIZON_OBJECT_PIXELS")
                .ok()
                .map(|v| v.parse::<f32>())
                .transpose()?
                .unwrap_or(256.);
            renderer.set_object_impostors(Some(std::sync::Arc::new(packet)), pixels)?;
            renderer.set_object_impostor_shadows(
                std::env::var_os("IGNIS_HORIZON_OBJECT_SHADOWS").is_some(),
            );
        }
        if let Some(path) = std::env::var_os("IGNIS_HORIZON_PROXIES") {
            anyhow::ensure!(
                std::fs::metadata(&path)?.len() <= 256 * 1024 * 1024,
                "Diagnostic proxy packet too large"
            );
            renderer.set_mesh_proxy(Some(std::sync::Arc::new(crate::mesh_proxy::Pack::decode(
                &std::fs::read(path)?,
            )?)));
        }
        Ok(renderer)
    }
    /// Current sprite allocation and upload counters.
    pub fn particle_diagnostics(&self) -> serde_json::Value {
        self.particles.inspect()
    }
    /// Diagnostic field installation; does not mutate Scene, physics, or replay.
    pub fn set_surface_field(
        &mut self,
        field: Option<std::sync::Arc<crate::surface_field::Pack>>,
    ) -> Result<()> {
        self.surface_field = field
            .map(|p| {
                crate::surface_field::Gpu::new(
                    &self.device,
                    &self.queue,
                    &self.shadow_layout,
                    &self.depth_layout,
                    self.scene_format,
                    p,
                )
            })
            .transpose()?;
        Ok(())
    }
    pub fn surface_field_info(&self) -> serde_json::Value {
        serde_json::to_value(self.surface_field.as_ref().map(|g| &g.stats)).unwrap()
    }
    /// Experimental estimated-error proxies; not an IGL/image certificate.
    pub fn set_mesh_proxy(&mut self, packet: Option<std::sync::Arc<crate::mesh_proxy::Pack>>) {
        self.mesh_proxy = packet.map(crate::mesh_proxy::State::new);
    }
    /// Experimental reconstruction of redundant static procedural coordinates.
    pub fn set_reconstructed_coordinates(&mut self, enabled: bool, indexed: bool) {
        self.instanced
            .set_reconstructed_coordinates(enabled, indexed);
    }
    pub fn mesh_proxy_info(&self) -> serde_json::Value {
        serde_json::to_value(self.mesh_proxy.as_ref().map(|p| &p.stats)).unwrap()
    }
    /// Diagnostic source-linked coverage/depth atlas. Not an image-error certificate.
    pub fn set_object_impostors(
        &mut self,
        packet: Option<std::sync::Arc<object_impostor::Pack>>,
        maximum_pixels: f32,
    ) -> Result<()> {
        anyhow::ensure!(
            maximum_pixels.is_finite() && (16. ..=1024.).contains(&maximum_pixels),
            "Invalid object atlas pixel threshold"
        );
        if let (Some(current), Some(pack)) = (&mut self.object_impostor, &packet)
            && current.same_pack(pack)
        {
            current.maximum_pixels = maximum_pixels;
            return Ok(());
        }
        let next = packet
            .map(|p| object_impostor::State::new(self, p, maximum_pixels))
            .transpose()?;
        self.object_impostor = next;
        Ok(())
    }
    pub fn set_object_impostor_shadows(&mut self, enabled: bool) {
        if let Some(s) = &mut self.object_impostor {
            s.shadows_enabled = enabled;
        }
    }
    pub fn object_impostor_info(&self) -> serde_json::Value {
        serde_json::to_value(self.object_impostor.as_ref().map(|p| &p.stats)).unwrap()
    }
    /// Experimental sampled-coverage packet. Installing it does not enable it.
    /// No Scene/physics/replay state changes; a failed installation preserves the old packet.
    pub fn set_collective_packet(
        &mut self,
        packet: Option<std::sync::Arc<crate::collective_lod::Pack>>,
    ) -> Result<()> {
        let next = packet
            .map(|p| {
                crate::collective_lod::Gpu::new(
                    &self.device,
                    &self.queue,
                    &self.shadow_layout,
                    self.scene_format,
                    p,
                )
            })
            .transpose()?;
        self.collective = next;
        Ok(())
    }
    pub fn set_collective_enabled(&mut self, enabled: bool) {
        if let Some(gpu) = &mut self.collective {
            gpu.enabled = enabled;
        }
    }
    pub fn set_collective_seed_culling(&mut self, enabled: bool) {
        if let Some(gpu) = &mut self.collective {
            gpu.seed_culling = enabled;
        }
    }
    /// Diagnostic device-specific raster grid. Zero retains exact ray intersections.
    pub fn set_collective_raster_grid(&mut self, grid: u32) -> Result<()> {
        anyhow::ensure!(
            grid == 0 || (grid.is_power_of_two() && (16..=4096).contains(&grid)),
            "Invalid collective raster grid"
        );
        self.collective
            .as_mut()
            .context("Install a collective packet first")?
            .raster_grid = grid;
        Ok(())
    }
    /// Diagnostic comparison of conventional-depth ties versus nearest geometry.
    pub fn set_collective_depth_order(&mut self, native: bool) -> Result<()> {
        self.collective
            .as_mut()
            .context("Install a collective packet first")?
            .native_depth_order = native;
        Ok(())
    }
    /// Diagnostic conservative selection. Zero disables the projected size cap.
    pub fn set_collective_selection(&mut self, max_pixels: f32, cost_guard: bool) -> Result<()> {
        anyhow::ensure!(
            max_pixels.is_finite() && (max_pixels == 0. || (0.25..=4096.).contains(&max_pixels)),
            "Invalid collective screen limit"
        );
        let gpu = self
            .collective
            .as_mut()
            .context("Install a collective packet first")?;
        gpu.max_pixels = max_pixels;
        gpu.cost_guard = cost_guard;
        Ok(())
    }
    pub fn set_collective_density(&mut self, density: f32) -> Result<()> {
        anyhow::ensure!(
            density.is_finite() && (0.25..=4096.).contains(&density),
            "Invalid triangles-per-pixel cost threshold"
        );
        self.collective
            .as_mut()
            .context("Install a collective packet first")?
            .density = density;
        Ok(())
    }
    /// Diagnostic oracle switch; normal rendering rejects only proven invisible bounds.
    pub fn set_occlusion_culling(&mut self, enabled: bool) {
        self.occlusion_enabled = enabled;
    }
    /// Diagnostic A/B control for the depth-seed work policy; source geometry is unchanged.
    pub fn set_adaptive_occluders(&mut self, enabled: bool) {
        self.instanced.set_adaptive_occluders(enabled);
    }
    /// Diagnostic A/B control; automatic fine tiles retain the same source/depth guards.
    pub fn set_fine_occlusion(&mut self, enabled: bool) {
        self.instanced.set_fine_occlusion(enabled);
    }
    /// Explicit blocking diagnostic; excluded from measured draws and runtime decisions.
    pub fn inspect_occlusion_gpu(&self) -> Result<serde_json::Value> {
        self.instanced
            .occlusion
            .diagnostic(&self.device, &self.queue)
    }
    /// Diagnostic oracle: retain the original per-part frustum path.
    pub fn set_object_culling(&mut self, enabled: bool) {
        self.visibility.objects_disabled = !enabled;
    }
    pub fn set_visibility_culling(&mut self, enabled: bool) {
        self.visibility_enabled = enabled;
    }
    /// Diagnostic A/B control. Indexing is lossless and automatic in normal rendering.
    pub fn set_geometry_indexing(&mut self, enabled: bool) {
        self.instanced.set_indexing(enabled);
    }
    /// Diagnostic A/B control for unused vertex/material channels.
    /// No authored channels are discarded from the source.
    pub fn set_minimal_vertices(&mut self, enabled: bool) {
        self.instanced.set_minimal_vertices(enabled);
    }
    /// Diagnostic A/B control for redundant per-vertex constants.
    pub fn set_compact_vertices(&mut self, enabled: bool) {
        self.instanced.set_compact_vertices(enabled);
    }
    /// Experimental projection bound. Disabled by default pending coverage validation.
    pub fn set_precise_lod_projection(&mut self, enabled: bool) {
        self.distant.precise_projection = enabled;
    }
    /// Resolve final pass compatibility after game/editor overlays and backend adapters.
    pub fn resolve_automatic_depth(&self, frame: &mut RenderFrame) {
        frame.resolve_automatic_depth();
        if frame.meshes.horizon_distance.is_some()
            && frame.planet_air.is_none()
            && !frame.meshes.canonical_planet
            && (self.surface_field.is_some()
                || self.object_impostor.is_some()
                || self.collective.is_some()
                || self.instanced.has_microgeometry())
            && let Some(clip) = &mut frame.clip {
                clip.reverse_z = false;
            }
    }
    pub fn info(&self) -> serde_json::Value {
        let info = self.adapter.get_info();
        serde_json::json!({"camera_depth":self.camera_depth,"name":info.name,"backend":format!("{:?}",info.backend),"device_type":format!("{:?}",info.device_type),"environment_preparation":self.environment.stats(),"distant_selection":self.distant.stats,"mesh_lods":self.distant.lods.stats,"plant_representations":self.plant_representations.as_ref().map(|p|&p.stats),"generated_lods":self.generated_lods.as_ref().map(|g|&g.stats),"generic_lod":self.generic_lod.as_ref().map(|g|&g.stats),"instancing":self.instanced.stats,"collective_lod":self.collective.as_ref().map(|g|&g.stats),"object_impostor":self.object_impostor_info(),"plant_images":self.plant_impostors.as_ref().map(|p|&p.stats),"plant_foliage":self.plant_foliage.as_ref().map(|p|&p.stats),"plant_clusters":self.plant_clusters.as_ref().map(|p|&p.stats),"static_clusters":self.static_clusters.as_ref().map(|p|&p.stats),"planet_grass":self.planet_grass.as_ref().map(|(_,_,g)|&g.stats),"world_wind":&self.wind.stats,"mist":self.mist.info(),"visibility":self.visibility.stats,"occlusion":self.instanced.occlusion.stats,"regional_visibility":self.instanced.regions.stats,"device_limits":{"max_buffer_bytes":self.device.limits().max_buffer_size,"max_material_binding_bytes":self.device.limits().max_storage_buffer_binding_size},"selection_outline":self.outline.info(),"atmospheric_edges":self.atmosphere_edges.info(),"screen_occlusion":self.screen_occlusion.info(),"world_ambient":self.world_ambient.stats,"transparency":self.transparency.info(),"particles":self.particles.inspect(),"pipelines":self.pipelines.report(),"effects":self.effects.info(),"earthwork":self.earthwork.stats,"shadow_cache":{"enabled":self.shadow_cache_enabled,"eligible":self.shadow_cache_eligible,"renders":self.shadow_renders,"hits":self.shadow_cache_hits,"dynamic_passes":self.shadow_dynamic_passes,"extra_depth_bytes":self.shadow_static.as_ref().map_or(0,|(size,_)|u64::from(*size)*u64::from(*size)*4)},"procedural_materials":{"storage_bytes":self.procedural_buffer.size(),"texture_bytes":self.fixed_materials.bytes,"texture_uploads":self.fixed_materials.uploads,"uploads":self.procedural_uploads,"materials":self.material_source.iter().filter(|m|m.procedural.is_some()).count()}})
    }
    pub fn draw(
        &mut self,
        scene: &RenderFrame,
        view: &wgpu::TextureView,
        width: u32,
        height: u32,
    ) -> Result<()> {
        anyhow::ensure!(width > 0 && height > 0, "Viewport cannot be empty");
        if let Some(mut plants) = self.plant_representations.take() {
            let prepared = plants.prepare(scene, width, height).map_err(|e|anyhow::anyhow!(e.message));
            if matches!(prepared, Ok(true)) && !plants.far.is_empty() && self.plant_impostors.is_none() {
                self.plant_impostors = Some(plant_impostor::State::new(
                    &self.device,
                    self.scene_format,
                    &self.shadow_layout,
                    &self.depth_layout,
                ));
            }
            if let Some(images) = &mut self.plant_impostors {
                if matches!(prepared, Ok(true)) {
                    images.update(&self.device, &self.queue, plants.packs(), &plants.far)?;
                } else {
                    images.clear();
                }
            }
            if matches!(prepared, Ok(true)) && !plants.near.is_empty() && self.plant_foliage.is_none() {
                self.plant_foliage = Some(plant_foliage::State::new(
                    &self.device,
                    self.scene_format,
                    &self.shadow_layout,
                    &self.depth_layout,
                ));
            }
            if let Some(leaves) = &mut self.plant_foliage {
                if matches!(prepared, Ok(true)) {
                    leaves.update(&self.device, &self.queue, plants.packs(), &plants.near)?;
                } else {
                    leaves.clear();
                }
            }
            if matches!(prepared, Ok(true)) && !plants.clustered.is_empty() && self.plant_clusters.is_none() {
                self.plant_clusters = Some(plant_clusters::State::new(
                    &self.device,
                    self.scene_format,
                    &self.shadow_layout,
                    &self.depth_layout,
                ));
            }
            if let Some(wood) = &mut self.plant_clusters {
                if matches!(prepared, Ok(true)) {
                    wood.update(&self.device, &self.queue, plants.packs(), &scene.meshes.source, &plants.clustered)?;
                } else {
                    wood.clear();
                }
            }
            // Cached shadows keep whichever level a tree had when they were drawn;
            // they are redrawn when the authored scene or shared geometry changes.
            self.shadow_source_generation = prepared.as_ref().ok().filter(|s|**s).map(|_|
                scene.meshes.static_generation.rotate_left(32) ^ scene.meshes.geometry_generation);
            let result = prepared.and_then(|selected|self.draw(if selected {plants.frame.as_ref().unwrap()}else{scene},view,width,height));
            self.shadow_source_generation = None;
            self.plant_representations = Some(plants);
            return result;
        }
        // Generator-owned levels: swapped in for drawing only.
        if let Some(mut generated) = self.generated_lods.take() {
            let prepared = generated.prepare(scene).map_err(|e| anyhow::anyhow!(e.message));
            if matches!(prepared, Ok(true)) && !generated.clustered.is_empty() && self.static_clusters.is_none() {
                self.static_clusters = Some(plant_clusters::State::new(
                    &self.device,
                    self.scene_format,
                    &self.shadow_layout,
                    &self.depth_layout,
                ));
            }
            if let Some(clusters) = &mut self.static_clusters {
                if matches!(prepared, Ok(true)) {
                    clusters.update_generated(
                        &self.device,
                        &self.queue,
                        &scene.mesh_lods.generated,
                        &scene.meshes,
                        &generated.clustered,
                    );
                } else {
                    clusters.clear();
                }
            }
            let result = prepared.and_then(|selected| {
                self.draw(
                    if selected {
                        generated.frame.as_ref().unwrap()
                    } else {
                        scene
                    },
                    view,
                    width,
                    height,
                )
            });
            self.generated_lods = Some(generated);
            return result;
        }
        if let Some(objects) = &mut self.object_impostor {
            objects.prepare(&self.device, &self.queue, scene, width, height)?;
        }
        let result = self.draw_prepared(scene, view, width, height);
        if let Some(objects) = &mut self.object_impostor {
            objects.restore(&mut self.visibility);
        }
        result
    }
    fn draw_prepared(
        &mut self,
        scene: &RenderFrame,
        view: &wgpu::TextureView,
        width: u32,
        height: u32,
    ) -> Result<()> {
        anyhow::ensure!(width > 0 && height > 0, "Viewport cannot be empty");
        if let Some(mut lod) = self.generic_lod.take() {
            let result = lod
                .prepare(scene, height)
                .map_err(|e| anyhow::anyhow!(e.message))
                .and_then(|selected| {
                    self.draw_prepared(
                        if selected {
                            lod.frame.as_ref().unwrap()
                        } else {
                            scene
                        },
                        view,
                        width,
                        height,
                    )
                });
            self.generic_lod = Some(lod);
            return result;
        }
        if let Some(mut proxy) = self.mesh_proxy.take() {
            let result = proxy.prepare(scene, width, height).and_then(|selected| {
                self.draw_prepared(
                    if selected {
                        proxy.frame.as_ref().unwrap()
                    } else {
                        scene
                    },
                    view,
                    width,
                    height,
                )
            });
            self.mesh_proxy = Some(proxy);
            return result;
        }
        let output_view = view;
        let quality_view = self
            .quality
            .as_mut()
            .map(|q| q.prepare(&self.device, width, height));
        let view = quality_view.as_ref().unwrap_or(output_view);
        if let Some(clip) = scene.clip {
            clip.validate()?;
        }
        let reverse = scene.clip.is_some_and(|c| c.reverse_z);
        self.camera_depth = serde_json::json!({"mode":if reverse {"reversed"}else{"forward"},"clip":scene.clip,"automatic_local_compatible":Clip::automatic_local(scene),"local_horizon":scene.meshes.horizon_distance.is_some()});
        let ordinary_reverse =
            reverse && scene.planet_air.is_none() && !scene.meshes.canonical_planet;
        anyhow::ensure!(
            scene.particles.samples.is_empty() || (!reverse && scene.planet_air.is_none()),
            "Particle sprites require the ordinary metre-frame adapter"
        );
        if reverse {
            anyhow::ensure!(
                (ordinary_reverse || scene.boxes.is_empty())
                    && (ordinary_reverse || scene.meshes.draws.iter().all(|d| d.shared))
                    && (ordinary_reverse || scene.light.shadow.is_none())
                    && scene.selection.is_none()
                    && scene.selection_mesh.is_none()
                    && scene
                        .light
                        .atmosphere
                        .and_then(|a| a.edge_softness)
                        .is_none_or(|a| !a.active())
                    && scene
                        .meshes
                        .source
                        .assets
                        .iter()
                        .all(|a| if ordinary_reverse {
                            a.material.transmission == 0.
                                && a.material.surface.as_ref().is_none_or(|s| {
                                    s.mode == crate::materials::BlendMode::Opaque
                                        && s.coverage.is_none()
                                })
                        } else {
                            a.material.opaque_occluder()
                        })
                    && scene.vision_guides.is_empty()
                    && scene.hearing_guides.is_empty()
                    && scene.noise_guides.is_empty()
                    && scene.route_guides.is_empty(),
                "Reverse planet view requires opaque mesh-only geometry without shadows, selection, guides or depth-edge filtering"
            );
            if ordinary_reverse {
                anyhow::ensure!(
                    self.surface_field.is_none() && self.object_impostor.is_none(),
                    "Inspection reversed depth requires ordinary opaque shared meshes"
                );
            }
            if let Some(gpu) = &mut self.collective {
                gpu.stats = Default::default();
            }
        }

        let edge_settings = scene
            .light
            .atmosphere
            .and_then(|a| a.edge_softness)
            .filter(|s| s.active());
        let soft = edge_settings.is_some();
        // The display resolve reprojects its temporal history through it.
        let readable_depth = soft
            || self.quality.is_some()
            || (crate::screen_occlusion::Occlusion::requested()
                && !reverse
                && scene.planet_air.is_none()
                && !scene.meshes.canonical_planet);
        if self.depth.as_ref().is_none_or(|(w, h, _, readable)| {
            *w != width || *h != height || *readable != readable_depth
        }) {
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("depth"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Depth32Float,
                // Always sampled by the hair strand rasterizer.
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            self.depth = Some((
                width,
                height,
                texture.create_view(&Default::default()),
                readable_depth,
            ));
        }
        self.environment
            .prepare(&self.queue, scene.light.environment.as_ref());
        let ambient_supported = self.collective.is_none()
            && self.object_impostor.is_none()
            && self.surface_field.is_none()
            && !self.instanced.has_microgeometry();
        let biome_changed = self.biome.prepare(&self.device, &self.queue, scene.meshes.biome_lighting.as_ref());
        let channel_changed = self.channel.prepare(&self.device, &self.queue, scene.meshes.channel_materials.as_ref());
        if self
            .world_ambient
            .prepare(&self.device, &self.queue, scene, ambient_supported) || channel_changed || biome_changed
        {
            self.bind_group = scene_bindings(
                &self.device,
                &self.shadow_layout,
                &self.uniform,
                &self.shadow_map.1.view,
                &self.shadow_sampler,
                (&self.material_buffer, &self.procedural_buffer),
                &self.environment,
                &self.contact,
                &self.fixed_materials,
                &self.channel,
                &self.world_ambient,
                &self.biome,
            );
        }
        if let Some(c) = &scene.meshes.contact {
            self.contact.upload(&self.queue, c);
        }
        let camera = &scene.camera;
        let plain_vp = crate::picking::view_projection_clip(camera, width, height, scene.clip);
        // Rasterized views take the temporal antialiasing sub-pixel jitter;
        // culling keeps the unjittered view.
        let temporal = !reverse && scene.planet_air.is_none() && !scene.meshes.canonical_planet;
        let vp = self
            .quality
            .as_mut()
            .map_or(plain_vp, |q| q.jitter(plain_vp, width, height, temporal, scene.meshes.placement));
        let light = scene.light.direction;
        let shadow = scene.light.shadow.as_ref();
        let resolution = shadow.map_or(1, |s| s.resolution);
        if self.shadow_map.0 != resolution {
            self.shadow_cache = None;
            self.shadow_map = (resolution, shadow_map(&self.device, resolution));
            self.bind_group = scene_bindings(
                &self.device,
                &self.shadow_layout,
                &self.uniform,
                &self.shadow_map.1.view,
                &self.shadow_sampler,
                (&self.material_buffer, &self.procedural_buffer),
                &self.environment,
                &self.contact,
                &self.fixed_materials,
                &self.channel,
                &self.world_ambient,
                &self.biome,
            );
        }
        self.visibility
            .update(scene, plain_vp, width, height, self.visibility_enabled);
        if let Some(gpu) = &mut self.collective
            && !reverse
        {
            gpu.prepare(
                &self.device,
                &self.queue,
                scene,
                &mut self.visibility,
                width,
                height,
            );
        }
        if let Some(objects) = &mut self.object_impostor {
            objects.mask(&mut self.visibility, scene);
        }
        self.distant.update(scene, height, &self.visibility);
        if ordinary_reverse {
            anyhow::ensure!(
                self.distant
                    .plan
                    .iter()
                    .all(|c| c.color.is_none() && c.geometric.is_none()),
                "Inspection reversed depth does not support distant representations yet"
            );
        }
        self.instanced.prepare(
            &self.device,
            &self.queue,
            scene,
            &self.distant,
            &self.visibility,
            width,
            height,
        )?;
        if ordinary_reverse {
            anyhow::ensure!(
                !self.instanced.has_microgeometry(),
                "Inspection reversed depth does not support microgeometry yet"
            );
        }
        self.instanced.prepare_occlusion(
            &self.device,
            &self.queue,
            scene,
            &self.distant,
            &self.visibility,
            width,
            height,
            self.occlusion_enabled && !scene.meshes.canonical_planet && scene.planet_air.is_none(),
            self.collective
                .as_ref()
                .map_or(0, |g| g.stats.candidate_triangles_replaced),
        );
        if let Some(gpu) = &mut self.collective
            && !reverse
        {
            gpu.set_seed(
                &self.device,
                &self.queue,
                self.instanced
                    .occlusion
                    .stats
                    .active
                    .then(|| self.instanced.occlusion.depth()),
            );
        }

        let selected_materials = if self.distant.active {
            &self.distant.materials
        } else {
            &scene.meshes.materials
        };
        // Slot zero also shades legacy boxes when the mesh frame is empty.
        // Reserve it before appending emitter materials.
        let default_material = [crate::materials::Material::default()];
        let selected_materials = if selected_materials.is_empty() {
            default_material.as_slice()
        } else {
            selected_materials.as_slice()
        };
        // A new scene (or new abilities) declares the effects it may play:
        // size the particle pool and keep their images resident now, so the
        // first cast uploads nothing.
        let effects_changed = self.effects.changed(scene.particles.declared());
        let effects_started = std::time::Instant::now();
        if effects_changed {
            if let Some(d) = scene.particles.declared() {
                self.particles.reserve(&self.device, d.max_particles);
            }
            self.material_cache = None;
        }
        let particle_base = selected_materials.len() as u32;
        let plant_material = particle_base + scene.particles.materials.len() as u32;
        let all_materials = selected_materials
            .iter()
            .chain(scene.particles.materials.iter())
            .chain(
                self.plant_impostors
                    .is_some()
                    .then_some(self.plant_materials.iter())
                    .into_iter()
                    .flatten(),
            )
            .chain(self.plant_foliage.iter().flat_map(|f| f.materials().iter()))
            .chain(self.plant_clusters.iter().flat_map(|f| f.materials().iter()))
            .chain(self.static_clusters.iter().flat_map(|f| f.materials().iter()));
        let foliage_material = plant_material
            + if self.plant_impostors.is_some() { self.plant_materials.len() as u32 } else { 0 };
        let cluster_material =
            foliage_material + self.plant_foliage.as_ref().map_or(0, |f| f.materials().len() as u32);
        let static_cluster_material =
            cluster_material + self.plant_clusters.as_ref().map_or(0, |f| f.materials().len() as u32);
        if self.material_cache.is_none()
            || self.material_source.len() != all_materials.clone().count()
            || !self
                .material_source
                .iter()
                .zip(all_materials.clone())
                .all(|(a, b)| a.resources_match(b) && a == b)
        {
            let combined: Vec<_> = all_materials.cloned().collect();
            let selected_materials = &combined;
            let limit = u64::from(self.device.limits().max_storage_buffer_binding_size);
            let table_bytes = selected_materials.len().max(1) as u64
                * std::mem::size_of::<crate::materials::GpuMaterial>() as u64;
            let images_changed = self.fixed_materials.prepare(
                &self.device,
                &self.queue,
                &self.effects.resident(selected_materials),
            );
            let sample_bytes = crate::materials::recipe::storage_bytes(
                selected_materials,
                &self.fixed_materials.slots,
            );
            anyhow::ensure!(
                table_bytes <= limit && sample_bytes <= limit,
                "Material tables require {}+{} bytes; this GPU supports {} bytes per storage binding",
                table_bytes,
                sample_bytes,
                limit
            );
            let (mut material_table, procedural) =
                crate::materials::recipe::pack_gpu(selected_materials, &self.fixed_materials.slots);
            if material_table.is_empty() {
                material_table.push((&crate::materials::Material::default()).into());
            }
            let bytes = bytemuck::cast_slice(&material_table);
            let procedural_bytes = bytemuck::cast_slice(&procedural);
            let limit = u64::from(self.device.limits().max_storage_buffer_binding_size);
            anyhow::ensure!(
                bytes.len() as u64 <= limit && procedural_bytes.len() as u64 <= limit,
                "Material tables require {}+{} bytes; this GPU supports {} bytes per storage binding",
                bytes.len(),
                procedural_bytes.len(),
                limit
            );
            let mut bindings_changed = images_changed;
            if self.material_buffer.size() != bytes.len() as u64 {
                self.material_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("surface material storage"),
                    size: bytes.len() as u64,
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                bindings_changed = true;
                self.material_cache = None;
            }
            if self.procedural_buffer.size() != procedural_bytes.len() as u64 {
                self.procedural_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("procedural programs and fixed samples"),
                    size: procedural_bytes.len() as u64,
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                bindings_changed = true;
            }
            if bindings_changed {
                self.bind_group = scene_bindings(
                    &self.device,
                    &self.shadow_layout,
                    &self.uniform,
                    &self.shadow_map.1.view,
                    &self.shadow_sampler,
                    (&self.material_buffer, &self.procedural_buffer),
                    &self.environment,
                    &self.contact,
                    &self.fixed_materials,
                    &self.channel,
                    &self.world_ambient,
                    &self.biome,
                );
                self.shadow_bind_group = depth_bindings(
                    &self.device,
                    &self.depth_layout,
                    &self.uniform,
                    (&self.material_buffer, &self.procedural_buffer),
                    &self.channel,
                    &self.contact,
                    &self.fixed_materials,
                );
            }
            self.queue
                .write_buffer(&self.procedural_buffer, 0, procedural_bytes);
            // Cached shadows depend on material content, not on how often an
            // equal table is re-sent (plant levels reshuffle the list per view).
            let digest = {
                use std::hash::{Hash, Hasher};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                procedural_bytes.hash(&mut h);
                h.finish()
            };
            if self.procedural_digest != Some(digest) {
                self.procedural_digest = Some(digest);
                self.procedural_uploads += 1;
            }
            if self.material_cache.as_ref() != Some(&material_table) {
                self.queue.write_buffer(&self.material_buffer, 0, bytes);
                self.material_cache = Some(material_table);
            }
            self.material_source.clone_from(selected_materials);
        }
        if effects_changed {
            self.effects.set(
                scene.particles.declared().cloned(),
                effects_started.elapsed().as_secs_f64() * 1000.,
            );
        }
        if let Some(leaves) = &mut self.plant_foliage {
            leaves.set_view(
                &self.device,
                &self.queue,
                foliage_material,
                scene.meshes.water_film.as_ref().map_or([0.; 2], |film| [film.crown[3], film.origin[3]]),
                plain_vp,
                Vec3::from(camera.position),
                height as f32 / (2. * (camera.fov_degrees.to_radians() * 0.5).tan()),
                crate::botany::representations::Air::of(&scene.light).density,
            );
        }
        if let Some(clusters) = &mut self.static_clusters {
            clusters.set_view(
                &self.device,
                &self.queue,
                static_cluster_material,
                plain_vp,
                Vec3::from(camera.position),
                height as f32 / (2. * (camera.fov_degrees.to_radians() * 0.5).tan()),
                crate::botany::representations::Air::of(&scene.light).density,
            );
        }
        if let Some(wood) = &mut self.plant_clusters {
            wood.set_view(
                &self.device,
                &self.queue,
                cluster_material,
                plain_vp,
                Vec3::from(camera.position),
                height as f32 / (2. * (camera.fov_degrees.to_radians() * 0.5).tan()),
                crate::botany::representations::Air::of(&scene.light).density,
            );
        }
        if let Some(images) = &self.plant_impostors {
            images.set_view(
                &self.queue,
                plant_material,
                height as f32 / (2. * (camera.fov_degrees.to_radians() * 0.5).tan()),
            );
        }
        let atmosphere = scene
            .light
            .atmosphere
            .filter(|a| a.density > 0. || a.layers.is_some());
        // Camera-relative rays avoid far-plane unprojection/cancellation at large coordinates.
        let (right, up, forward) = {
            let forward = (Vec3::from(camera.target) - Vec3::from(camera.position)).normalize();
            let right = forward.cross(Vec3::Y).normalize();
            let scale = (camera.fov_degrees.to_radians() * 0.5).tan();
            (
                right * scale * width as f32 / height as f32,
                right.cross(forward) * scale,
                forward,
            )
        };
        let grass = scene.meshes.planet_grass.as_ref().filter(|g| g.planar_origin.is_none());
        // Local ground cover shares one wind sample per view. The sky only uses xyz.
        let mut breeze = Vec3::ZERO;
        if (!scene.earthwork.is_empty() || !scene.meshes.perennial.is_empty()) && let Some(source) = &scene.meshes.wind {
            let velocity = source.field.at_time(source.time).sample(Vec3::from(camera.position).as_dvec3());
            breeze = Vec3::new(velocity.x as f32, source.time as f32, velocity.z as f32);
        }
        self.queue.write_buffer(
            &self.uniform,
            0,
            bytemuck::bytes_of(&Globals {
                view_projection: vp.to_cols_array_2d(),
                shadow_projection: shadow_view_projection(&scene.light)
                    .unwrap_or(Mat4::IDENTITY)
                    .to_cols_array_2d(),
                light: [light[0], light[1], light[2], scene.light.ambient],
                shadow_settings: shadow.map_or([0.; 4], |s| {
                    [
                        // Integral part enables shadows. The fraction is the
                        // edge fade in shadow-map UV, at most half the map.
                        1. + s.edge_fade_meters / (2. * s.extent),
                        s.bias,
                        1. / s.resolution as f32,
                        f32::from(s.receiver_plane_bias),
                    ]
                }),
                view_position: [
                    camera.position[0],
                    camera.position[1],
                    camera.position[2],
                    crate::render_occlusion::depth_parameters(scene.clip)[2],
                ],
                atmosphere: atmosphere
                    .map_or([0.; 4], |a| [a.color[0], a.color[1], a.color[2], a.density]),
                atmosphere_sun: atmosphere.map_or([0.; 4], |a| {
                    [
                        a.sun_color[0],
                        a.sun_color[1],
                        a.sun_color[2],
                        a.sun_strength,
                    ]
                }),
                atmosphere_right: right.extend(breeze.x).to_array(),
                atmosphere_up: up.extend(breeze.y).to_array(),
                atmosphere_forward: forward.extend(breeze.z).to_array(),
                atmosphere_sky: atmosphere.and_then(|a| a.layers).map_or([0.; 4], |l| {
                    [l.sky_color[0], l.sky_color[1], l.sky_color[2], 1.]
                }),
                atmosphere_base: atmosphere.and_then(|a| a.layers).map_or([0.; 4], |l| {
                    [
                        l.mountain_color[0],
                        l.mountain_color[1],
                        l.mountain_color[2],
                        l.influence,
                    ]
                }),
                atmosphere_detail: atmosphere.and_then(|a| a.layers).map_or(
                    [0., 0., 0., f32::from(grass.is_some())],
                    |l| {
                        [
                            l.detail_start,
                            l.detail_end,
                            scene.meshes.horizon_distance.unwrap_or(0.),
                            f32::from(grass.is_some()),
                        ]
                    },
                ),
                planet_optics: scene.planet_air.map_or([0.; 4], |p| {
                    [
                        1.,
                        (p.altitude / p.radius) as f32,
                        (p.height / p.radius) as f32,
                        (p.optical_depth * p.radius / p.height) as f32,
                    ]
                }),
                planet_radial: scene.planet_air.map_or_else(
                    || {
                        grass.map_or([0.; 4], |g| {
                            [
                                g.config.center.altitude_meters as f32,
                                g.config.height_limit_meters,
                                g.config.region_radius_meters,
                                g.radius,
                            ]
                        })
                    },
                    |p| [p.radial[0], p.radial[1], p.radial[2], p.radius as f32],
                ),
                planet_space: scene.planet_air.map_or_else(
                    || {
                        grass.map_or([0.; 4], |g| {
                            [
                                g.config.color[0],
                                g.config.color[1],
                                g.config.color[2],
                                g.terrain_materials as f32,
                            ]
                        })
                    },
                    |p| {
                        [
                            p.space_color[0],
                            p.space_color[1],
                            p.space_color[2],
                            p.terrain_materials as f32,
                        ]
                    },
                ),
                planet_eye_high: scene.planet_air.map_or_else(
                    || grass.map_or([0.; 4], |g| g.transform.w_axis.to_array()),
                    |p| {
                        [
                            p.eye.high[0],
                            p.eye.high[1],
                            p.eye.high[2],
                            (crate::atmosphere::transport::correction_limit(p.radius, p.altitude)
                                / p.radius) as f32,
                        ]
                    },
                ),
                planet_eye_low: scene
                    .planet_air
                    .map_or([0.; 4], |p| [p.eye.low[0], p.eye.low[1], p.eye.low[2], 0.]),
                planet_axis0: scene.planet_air.map_or_else(
                    || {
                        grass.map_or([0.; 4], |g| {
                            g.transform
                                .x_axis
                                .truncate()
                                .extend(g.config.slope_cosines().0)
                                .to_array()
                        })
                    },
                    |p| [p.axes[0][0], p.axes[0][1], p.axes[0][2], 0.],
                ),
                planet_axis1: scene.planet_air.map_or_else(
                    || {
                        grass.map_or([0.; 4], |g| {
                            g.transform
                                .y_axis
                                .truncate()
                                .extend(g.config.slope_cosines().1)
                                .to_array()
                        })
                    },
                    |p| [p.axes[1][0], p.axes[1][1], p.axes[1][2], 0.],
                ),
                planet_axis2: scene.planet_air.map_or_else(
                    || grass.map_or([0.; 4], |g| g.transform.z_axis.to_array()),
                    |p| [p.axes[2][0], p.axes[2][1], p.axes[2][2], 0.],
                ),
                grass_far: grass.map_or([[0.; 4]; 4], |g| {
                    let waves = crate::surface_field::gust_wave_params(g, scene.meshes.wind.as_ref());
                    let (dry, patch) = g.config.clumps.map_or(([0.; 4], 1.), |c| {
                        ([c.dry_color[0], c.dry_color[1], c.dry_color[2], c.dry_share], c.patch_meters)
                    });
                    // Leaf area per ground area: how much of the soil the blades
                    // hide and shade, seen from above.
                    let c = &g.config;
                    let area = c.blades_per_square_meter
                        * 0.5
                        * (c.blade_height_meters[0] + c.blade_height_meters[1])
                        * c.blade_width_meters;
                    let cover = 1. - (-0.5 * area).exp();
                    [dry, [patch, f32::from_bits(g.config.seed), cover, c.spacing()], waves[0], waves[1]]
                }),
                contact: scene.meshes.contact.as_ref().map_or([[0.; 4]; 2], |c| [c.origin, c.params]),
                contact_body: scene.meshes.contact.as_ref().map_or([[0.; 4]; 32], |c| c.boundary),
                water_projection: {
                    let [a,b,metric] = crate::render_occlusion::depth_parameters(scene.clip);
                    [a, b * metric, 0., 0.]
                },
                biome_metric: scene.meshes.biome_lighting.as_ref().map_or([0.;4], |field| {
                    [field.min_m, field.step_m.recip(), 1. / field.side as f32, 1.]
                }),
                channel_metric: scene.meshes.channel_materials.as_ref().map_or([0.;4], |m|m.metric),
                water_film: scene.meshes.water_film.as_deref().copied().unwrap_or_else(|| {
                    let mut film = crate::planet::wet::Gpu::zeroed();
                    // Authored liquid sites can flow even without weather or wind.
                    film.water[1] = scene.meshes.water_seconds;
                    film
                }),
                weather_sky: scene.meshes.weather_sky.map_or([0.; 4], |[r,g,b]| [r,g,b,1.]),
                plant_wind: scene.meshes.plant_wind.as_ref().map_or([[0.; 4]; 4], |a| a.head),
                plant_air: scene.meshes.plant_wind.as_ref().map_or([[0.; 4]; PLANT_AIR_VEC4S], |a| {
                    let mut out = [[0.; 4]; PLANT_AIR_VEC4S];
                    out[..a.cells.len().min(PLANT_AIR_VEC4S)].copy_from_slice(&a.cells[..a.cells.len().min(PLANT_AIR_VEC4S)]);
                    out
                }),
                direct_light: [
                    scene.light.direct_color[0] * scene.light.direct_intensity,
                    scene.light.direct_color[1] * scene.light.direct_intensity,
                    scene.light.direct_color[2] * scene.light.direct_intensity,
                    f32::from(scene.light.direct_color == [1.; 3]),
                ],
                environment: [
                    scene.light.environment.map_or(0., |e| e.intensity),
                    6.,
                    scene.light.direct_intensity,
                    f32::from(scene.suppress_diagnostic_grid),
                ],
            }),
        );
        self.channel.upload_tracks(&self.queue, &scene.meshes.snow_tracks);
        if let Some(samples) = &scene.meshes.contact_waves {
            let n = samples.len().isqrt() as u32;
            self.queue.write_texture(
                self.channel.waves.as_image_copy(), bytemuck::cast_slice(samples.as_slice()),
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(n*8), rows_per_image: None },
                wgpu::Extent3d { width: n, height: n, depth_or_array_layers: 1 },
            );
        }
        let mut combined;
        let chunks = if scene.meshes.perennial.is_empty() {
            &scene.earthwork
        } else {
            combined = scene.earthwork.clone();
            self.channel.wakes.prepare(
                &scene.meshes.current_obstacles,
                scene.meshes.water_film.as_ref().map_or(0., |film| film.water[1]),
                !scene.meshes.vehicle_vertices.is_empty() && scene.meshes.contact_waves.is_some(),
            );
            crate::planet::hydrography::visible_chunks(
                &scene.meshes.perennial, vp, &self.channel.wakes, &mut combined,
            );
            &combined
        };
        self.earthwork.prepare(
            &self.device,
            &self.queue,
            chunks,
            glam::Vec3::from(scene.camera.position),
        );
        let mut dirty = self.geometry.update(&self.visibility.boxes);
        // Keep this dynamic geometry out of the static forest's bounds cache.
        if !scene.meshes.vehicle_vertices.is_empty() {
            let start = self.geometry.vertices.len();
            self.geometry.vertices.extend_from_slice(&scene.meshes.vehicle_vertices);
            let end = self.geometry.vertices.len();
            let range = start as u32..end as u32;
            self.visibility.box_camera.push(range.clone());
            self.visibility.box_shadow.push(range);
            dirty = Some(dirty.map_or(start, |span| span.start)..end);
        }
        if let Some(c) = &scene.meshes.contact && !c.walker.is_empty() {
            let start = self.geometry.vertices.len();
            self.geometry.vertices.extend_from_slice(&c.walker);
            let end = self.geometry.vertices.len();
            let range = start as u32..end as u32;
            if c.walker_visible {
                self.visibility.box_camera.push(range.clone());
            }
            self.visibility.box_shadow.push(range);
            dirty = Some(dirty.map_or(start, |span| span.start)..end);
        }
        let count = self.geometry.vertices.len();
        if count > self.vertex_capacity {
            self.vertex_capacity = count.next_power_of_two();
            self.vertex_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("scene vertices"),
                size: (self.vertex_capacity * std::mem::size_of::<Vertex>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            dirty = Some(0..count);
        }
        if let Some(span) = dirty {
            self.queue.write_buffer(
                &self.vertex_buffer,
                (span.start * std::mem::size_of::<Vertex>()) as u64,
                bytemuck::cast_slice(&self.geometry.vertices[span]),
            );
        }
        let selected_vertices = if self.distant.active {
            &self.distant.full
        } else {
            &scene.meshes.vertices
        };
        let mesh_count = selected_vertices.len();
        for (name, count, stride) in [
            ("expanded mesh vertices", mesh_count, 64usize),
            ("atmospheric vertices", self.distant.cheap.len(), 24),
            ("atmospheric indices", self.distant.indices.len(), 4),
        ] {
            let bytes = mesh_buffer_capacity(count).checked_mul(stride);
            anyhow::ensure!(
                count <= u32::MAX as usize
                    && bytes.is_some_and(|n| n as u64 <= self.device.limits().max_buffer_size),
                "{name}: {count} elements exceed this device's buffer/draw capacity ({} bytes per buffer)",
                self.device.limits().max_buffer_size
            );
        }

        // Compare the upload payload directly. Field-by-field float equality
        // scans millions of components even when the static mesh is unchanged.
        if bytemuck::cast_slice::<_, u8>(&self.mesh_vertices)
            != bytemuck::cast_slice::<_, u8>(selected_vertices)
        {
            if mesh_count > self.mesh_capacity
                || self.mesh_capacity > mesh_buffer_capacity(mesh_count) * 5 / 4
            {
                self.mesh_capacity = mesh_buffer_capacity(mesh_count);
                self.mesh_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("native mesh vertices"),
                    size: (self.mesh_capacity * std::mem::size_of::<Vertex>()) as u64,
                    usage: wgpu::BufferUsages::VERTEX
                        | wgpu::BufferUsages::STORAGE
                        | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
            }
            if mesh_count > 0 {
                self.queue.write_buffer(
                    &self.mesh_buffer,
                    0,
                    bytemuck::cast_slice(selected_vertices),
                );
            }
            self.mesh_vertices.clone_from(selected_vertices);
        }
        let distant_count = self.distant.cheap.len();
        if bytemuck::cast_slice::<_, u8>(&self.distant_vertices)
            != bytemuck::cast_slice::<_, u8>(&self.distant.cheap)
        {
            if distant_count > self.distant_capacity
                || self.distant_capacity > mesh_buffer_capacity(distant_count) * 5 / 4
            {
                self.distant_capacity = mesh_buffer_capacity(distant_count);
                self.distant_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("selected distant vertices"),
                    size: (self.distant_capacity * 24) as u64,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
            }
            if distant_count > 0 {
                self.queue.write_buffer(
                    &self.distant_buffer,
                    0,
                    bytemuck::cast_slice(&self.distant.cheap),
                );
            }
            self.distant_vertices.clone_from(&self.distant.cheap);
        }
        let index_count = self.distant.indices.len();
        if self.distant_indices != self.distant.indices {
            let capacity = mesh_buffer_capacity(index_count);
            if index_count > self.distant_index_capacity
                || self.distant_index_capacity > capacity * 5 / 4
            {
                self.distant_index_capacity = capacity;
                self.distant_index_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("selected distant indices"),
                    size: (capacity * 4) as u64,
                    usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
            }
            if index_count > 0 {
                self.queue.write_buffer(
                    &self.distant_index_buffer,
                    0,
                    bytemuck::cast_slice(&self.distant.indices),
                );
            }
            self.distant_indices.clone_from(&self.distant.indices);
        }
        self.distant.stats.allocated_index_bytes =
            self.distant_index_capacity * 4 + self.instanced.stats.allocated_index_bytes;
        self.distant.stats.allocated_vertex_bytes = self.mesh_capacity * 64
            + self.distant_capacity * 24
            + self.instanced.stats.allocated_geometry_bytes
            - self.instanced.stats.allocated_index_bytes;
        self.distant.stats.allocated_geometry_bytes =
            self.distant.stats.allocated_vertex_bytes + self.distant.stats.allocated_index_bytes;
        self.distant.stats.detailed_triangles =
            mesh_count / 3 + self.instanced.stats.detailed_triangles;
        self.distant.stats.cheap_triangles =
            self.distant.indices.len() / 3 + self.instanced.stats.cheap_triangles;
        self.distant.stats.selected_vertex_bytes = mesh_count * 64
            + self.distant.cheap.len() * 24
            + self.instanced.stats.selected_geometry_bytes
            - self.instanced.stats.selected_index_bytes;
        self.distant.stats.selected_index_bytes =
            self.distant.indices.len() * 4 + self.instanced.stats.selected_index_bytes;
        self.distant.stats.selected_geometry_bytes =
            self.distant.stats.selected_vertex_bytes + self.distant.stats.selected_index_bytes;
        self.distant.stats.substituted_instances = self
            .distant
            .plan
            .iter()
            .filter(|c| c.color.is_some())
            .count();
        self.distant.stats.geometric_lod_instances = self
            .distant
            .plan
            .iter()
            .filter(|c| c.level.is_some())
            .count();
        let guides_changed = self.guides.update(
            &scene.vision_guides,
            &scene.hearing_guides,
            &scene.noise_guides,
            &scene.route_guides,
            None,
        );
        let guide_count = self.guides.vertices.len();
        if guide_count > self.guide_capacity {
            self.guide_capacity = guide_count.next_power_of_two();
            self.guide_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("vision guide vertices"),
                size: (self.guide_capacity * std::mem::size_of::<Vertex>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        if guides_changed && guide_count > 0 {
            self.queue.write_buffer(
                &self.guide_buffer,
                0,
                bytemuck::cast_slice(&self.guides.vertices),
            );
        }
        self.screen_occlusion.prepare(
            &self.device,
            &self.queue,
            self.scene_format,
            &self.depth.as_ref().unwrap().2,
            width,
            height,
            vp,
            Vec3::from(scene.camera.position),
            scene.camera.fov_degrees,
            Vec3::from(scene.light.direction),
            !reverse && scene.planet_air.is_none() && !scene.meshes.canonical_planet,
        );
        let screen_obscurance = self.screen_occlusion.source().is_some();
        self.atmosphere_edges.prepare(
            &self.device,
            &self.queue,
            self.scene_format,
            &self.depth.as_ref().unwrap().2,
            width,
            height,
            &scene.camera,
            edge_settings,
        );
        self.particles
            .prepare(&self.device, &self.queue, &scene.particles, particle_base);
        let transparent_draw_units = self.instanced.transparent_draw_units()
            + usize::from(!scene.particles.samples.is_empty())
            + usize::from(self.earthwork.has_water());
        self.transparency.prepare(
            &self.device,
            self.scene_format,
            width,
            height,
            transparent_draw_units,
            self.effects.reserve_transparency(),
        );
        let composed_view = self.transparency.background().unwrap_or(view).clone();
        let obscurance_output = self
            .atmosphere_edges
            .source()
            .unwrap_or(&composed_view)
            .clone();
        let scene_view = self
            .screen_occlusion
            .source()
            .unwrap_or(&obscurance_output)
            .clone();
        if let Some(field) = &mut self.surface_field {
            anyhow::ensure!(
                !reverse,
                "Diagnostic surface field does not support planetary reverse depth"
            );
            field.prepare(&self.queue, &scene.camera, width, height, &scene.light, false);
        }
        let mist = self.mist.prepare(
            &self.device, &self.queue, self.scene_format, &self.depth.as_ref().unwrap().2,
            &self.shadow_map.1.view, scene, width, height, [right, up, forward],
        );
        if let Some(grass) = &scene.meshes.planet_grass {
            anyhow::ensure!(
                !reverse || ordinary_reverse,
                "Regional grass needs a local camera"
            );
            if self
                .planet_grass
                .as_ref()
                .is_none_or(|(hash, c, field)| *hash != grass.source_hash
                    || *c != grass.config
                    || field.has_block_styles() != grass.block_styles.is_some())
            {
                self.planet_grass = Some((
                    grass.source_hash,
                    grass.config,
                    crate::surface_field::Gpu::new_planet(
                        &self.device,
                        &self.queue,
                        &self.shadow_layout,
                        &self.depth_layout,
                        self.scene_format,
                        grass,
                    )?,
                ));
            }
            let field = &mut self.planet_grass.as_mut().unwrap().2;
            field.set_reverse_depth(reverse);
            field.update_planet(&self.queue, grass, scene.meshes.wind.as_ref())?;
            let contact = scene.meshes.contact.as_ref().is_some_and(|c| c.params[0] > 0.);
            field.prepare(&self.queue, &scene.camera, width, height, &scene.light, contact);
        } else {
            self.planet_grass = None;
        }
        // Particles, hair and atmospheric media sample the analytic field directly.
        let grid_needed = self.surface_field.is_some()
            || self.planet_grass.as_ref().is_some_and(|(_, _, g)| !g.stats.buried_by_snow);
        self.wind.update(
            &self.queue,
            scene.meshes.wind.as_ref().filter(|_| grid_needed),
            glam::Vec3::from(scene.camera.position),
        );
        let mut encoder = self.device.create_command_encoder(&Default::default());
        if let Some(timer) = &mut self.gpu_timing {
            timer.reset();
        }
        if let Some(leaves) = &self.plant_foliage {
            leaves.select(&mut encoder);
        }
        if let Some(wood) = &self.plant_clusters {
            wood.select(&mut encoder);
        }
        if let Some(clusters) = &self.static_clusters {
            clusters.select(&mut encoder);
        }
        for field in self
            .surface_field
            .iter()
            .chain(self.planet_grass.iter().map(|(_, _, f)| f))
        {
            if field.compact_active() {
                for (stage, label) in crate::surface_compact::STAGES.into_iter().enumerate() {
                    let timing = self.gpu_timing.as_mut().map(|t| t.pass(label)).map(|t| {
                        wgpu::ComputePassTimestampWrites {
                            query_set: t.query_set,
                            beginning_of_pass_write_index: t.beginning_of_pass_write_index,
                            end_of_pass_write_index: t.end_of_pass_write_index,
                        }
                    });
                    field.encode_compaction(&mut encoder, stage, timing);
                }
            }
        }
        self.instanced.cull.encode(&mut encoder);
        self.instanced.encode_occlusion(
            &mut encoder,
            &self.bind_group,
            &self.mesh_buffer,
            &self.distant_buffer,
            &self.distant_index_buffer,
            self.gpu_timing.as_mut(),
        );
        let shadow_key = ShadowCache {
            projection: shadow_view_projection(&scene.light)
                .unwrap_or(Mat4::IDENTITY)
                .to_cols_array()
                .map(f32::to_bits),
            resolution,
            instances: self.shadow_source_generation.unwrap_or(self.instanced.shadow_revision),
            // With plant levels substituted the material list is reshuffled per
            // view; the authored generation already covers material edits.
            materials: if self.shadow_source_generation.is_some() {
                0
            } else {
                self.procedural_uploads
            },
        };
        // Reuse only ordinary raster input. Specialized view-dependent/GPU
        // geometry keeps rendering its shadow until it supplies an invalidation
        // contract. Pose/legacy vertex uploads and material changes invalidate.
        let cache_shadow = self.shadow_cache_enabled
            && !scene.meshes.contact.as_ref().is_some_and(|c| c.params[1] > 0.)
            && self
                .distant
                .plan
                .iter()
                .all(|c| c.color.is_none() && c.geometric.is_none())
            && self.surface_field.is_none()
            && self.object_impostor.is_none()
            && !self.instanced.has_microgeometry()
            && scene.planet_air.is_none()
            && (!reverse || ordinary_reverse);
        self.shadow_cache_eligible = cache_shadow;
        let mut next_shadow_cache = None;
        if shadow.is_some() {
            if cache_shadow {
                if self
                    .shadow_static
                    .as_ref()
                    .is_none_or(|(size, _)| *size != resolution)
                {
                    self.shadow_static = Some((resolution, shadow_map(&self.device, resolution)));
                    self.shadow_cache = None;
                }
                if self.shadow_cache.as_ref() != Some(&shadow_key) {
                    self.shadow_renders += 1;
                    self.encode_shadow_pass(&mut encoder, ShadowPhase::Static);
                    next_shadow_cache = Some(Some(shadow_key));
                } else {
                    self.shadow_cache_hits += 1;
                }
                // Restore the immutable base before drawing movable casters. A
                // moving character must not invalidate millions of static leaves.
                encoder.copy_texture_to_texture(
                    self.shadow_static
                        .as_ref()
                        .unwrap()
                        .1
                        .texture
                        .as_image_copy(),
                    self.shadow_map.1.texture.as_image_copy(),
                    wgpu::Extent3d {
                        width: resolution,
                        height: resolution,
                        depth_or_array_layers: 1,
                    },
                );
                // Planet grass sways and changes level: it is a movable caster.
                if !self.visibility.box_shadow.is_empty()
                    || self.instanced.has_dynamic_shadows()
                    || self.planet_grass.as_ref().is_some_and(|(_, _, g)| !g.stats.buried_by_snow)
                {
                    self.shadow_dynamic_passes += 1;
                    self.encode_shadow_pass(&mut encoder, ShadowPhase::Dynamic);
                }
            } else {
                self.shadow_renders += 1;
                self.encode_shadow_pass(&mut encoder, ShadowPhase::Complete);
                next_shadow_cache = Some(None);
            }
        }

        let hair = !reverse
            && self.hair.prepare(
                &self.device,
                &self.queue,
                &self.shadow_layout,
                self.scene_format,
                &self.instanced.hair_quads,
                &self.mesh_vertices,
                vp,
                Vec3::from(scene.camera.position),
                scene.camera.fov_degrees,
                (width, height),
            );
        let scene_depth_store = if mist
            || soft
            || hair
            || screen_obscurance
            || transparent_draw_units > 0
            || scene.selection.is_some()
            || scene.selection_mesh.is_some()
        {
            wgpu::StoreOp::Store
        } else {
            wgpu::StoreOp::Discard
        };
        let scene_guides =
            guide_count > 0 && !mist && !soft && !screen_obscurance && transparent_draw_units == 0;
        // One scene pass; the benchmark breakdown splits it into one pass per
        // non-empty part so each part gets its own timestamps.
        let segments: Vec<(u16, &'static str)> = if self.scene_breakdown {
            [
                (SCENE_BOXES, !self.visibility.box_camera.is_empty()),
                (SCENE_EARTHWORK, self.earthwork.drawn()),
                (SCENE_INSTANCES, true),
                (SCENE_FOLIAGE, self.plant_foliage.as_ref().is_some_and(|f| f.active())),
                (SCENE_WOOD, self.plant_clusters.as_ref().is_some_and(|c| c.active())),
                (SCENE_STATIC, self.static_clusters.is_some()),
                (
                    SCENE_SURFACES,
                    self.surface_field.is_some() || self.planet_grass.is_some(),
                ),
                (
                    SCENE_PLANT_IMAGES,
                    self.plant_impostors.as_ref().is_some_and(|p| p.active()),
                ),
                (SCENE_COLLECTIVE, self.collective.is_some() && !reverse),
                (SCENE_ATMOSPHERE, atmosphere.is_some()),
                (SCENE_IMPOSTORS, self.object_impostor.is_some()),
                (SCENE_GUIDES, scene_guides),
            ]
            .into_iter()
            .filter(|(_, present)| *present)
            .map(|(part, _)| (part, scene_part_label(part)))
            .collect()
        } else {
            vec![(SCENE_ALL, "scene")]
        };
        let camera_pipeline = if ordinary_reverse {
            self.inspection_pipeline.as_ref().unwrap()
        } else {
            &self.pipeline
        };
        let segment_count = segments.len();
        for (index, (parts, label)) in segments.into_iter().enumerate() {
            let first = index == 0;
            let last = index + 1 == segment_count;
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(label),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &scene_view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: if first {
                            wgpu::LoadOp::Clear(wgpu::Color {
                                r: 0.018,
                                g: 0.027,
                                b: 0.045,
                                a: 1.,
                            })
                        } else {
                            wgpu::LoadOp::Load
                        },
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth.as_ref().unwrap().2,
                    depth_ops: Some(wgpu::Operations {
                        load: if first {
                            wgpu::LoadOp::Clear(if reverse { 0. } else { 1. })
                        } else {
                            wgpu::LoadOp::Load
                        },
                        store: if last {
                            scene_depth_store
                        } else {
                            wgpu::StoreOp::Store
                        },
                    }),
                    stencil_ops: None,
                }),
                occlusion_query_set: None,
                timestamp_writes: self.gpu_timing.as_mut().map(|t| t.pass(label)),
            });
            pass.set_pipeline(camera_pipeline);
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
            if parts & SCENE_BOXES != 0 {
                for range in &self.visibility.box_camera {
                    pass.draw(range.clone(), 0..1);
                }
            }
            if parts & SCENE_EARTHWORK != 0 && self.earthwork.drawn() {
                pass.set_pipeline(&self.earthwork_pipeline[usize::from(ordinary_reverse)]);
                self.earthwork.draw(&mut pass);
                pass.set_pipeline(camera_pipeline);
            }
            if parts & SCENE_INSTANCES != 0 {
                self.instanced.draw(
                    &mut pass,
                    crate::render_instances::Pass::Opaque,
                    camera_pipeline,
                    &self.distant_pipeline,
                    &self.mesh_buffer,
                    &self.distant_buffer,
                    &self.distant_index_buffer,
                );
            }
            if parts & SCENE_FOLIAGE != 0 && let Some(leaves) = &self.plant_foliage {
                leaves.draw(&mut pass, &self.bind_group, reverse);
            }
            if parts & SCENE_WOOD != 0 && let Some(wood) = &self.plant_clusters {
                wood.draw(&mut pass, &self.bind_group, reverse);
            }
            if parts & SCENE_STATIC != 0 && let Some(clusters) = &self.static_clusters {
                clusters.draw(&mut pass, &self.bind_group, reverse);
            }
            if parts & SCENE_SURFACES != 0 {
                if let Some(field) = &self.surface_field {
                    field.draw(&mut pass, &self.bind_group, &self.wind.bind_group, false);
                }
                if let Some((_, _, field)) = &self.planet_grass {
                    field.draw(&mut pass, &self.bind_group, &self.wind.bind_group, false);
                }
            }
            // Let nearby foliage, wood and grass populate depth before the
            // expensive three-view atlas lookup. The cutouts still write depth
            // and use the same coverage and material as the shadow casters.
            if parts & SCENE_PLANT_IMAGES != 0
                && let Some(images) = &self.plant_impostors
            {
                images.draw(&mut pass, &self.bind_group, reverse);
            }
            if parts & SCENE_COLLECTIVE != 0
                && let Some(gpu) = &self.collective
                && !reverse
            {
                gpu.draw(&mut pass, &self.bind_group);
            }
            if parts & SCENE_ATMOSPHERE != 0 && atmosphere.is_some() {
                pass.set_pipeline(if reverse {
                    &self.atmosphere_reverse
                } else {
                    &self.atmosphere_pipeline
                });
                pass.draw(0..3, 0..1);
            }
            if parts & SCENE_IMPOSTORS != 0
                && let Some(objects) = &self.object_impostor
            {
                objects.draw(&mut pass, &self.bind_group);
            }
            if parts & SCENE_GUIDES != 0 && scene_guides {
                pass.set_pipeline(&self.guide_pipeline);
                pass.set_vertex_buffer(0, self.guide_buffer.slice(..));
                pass.draw(0..guide_count as u32, 0..1);
            }
        }
        if hair {
            self.hair.draw(
                &self.device,
                &mut encoder,
                &self.bind_group,
                &self.mesh_buffer,
                &self.depth.as_ref().unwrap().2,
                &scene_view,
                self.gpu_timing.as_mut(),
            );
        }
        if screen_obscurance {
            self.screen_occlusion.draw_mask(
                &mut encoder,
                self.gpu_timing.as_mut().map(|t| t.pass("occlusion_mask")),
            );
            self.screen_occlusion.draw(
                &mut encoder,
                &obscurance_output,
                self.gpu_timing
                    .as_mut()
                    .map(|t| t.pass("occlusion_composite")),
            );
        }
        self.atmosphere_edges
            .draw(&mut encoder, &composed_view, self.gpu_timing.as_mut());
        if !self.earthwork.has_water() {
            self.water_inputs.clear();
        }
        if let Some(layers) = self.transparency.layers() {
            let attachments: [_; 3] = std::array::from_fn(|i| {
                Some(wgpu::RenderPassColorAttachment {
                    view: &layers[i],
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(if i == 1 {
                            wgpu::Color::WHITE
                        } else {
                            wgpu::Color::TRANSPARENT
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("order-independent transparent surfaces"),
                color_attachments: &attachments,
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth.as_ref().unwrap().2,
                    depth_ops: None,
                    stencil_ops: None,
                }),
                timestamp_writes: self.gpu_timing.as_mut().map(|t| t.pass("transparency")),
                occlusion_query_set: None,
            });
            pass.set_bind_group(0, &self.bind_group, &[]);
            self.instanced.draw(
                &mut pass,
                crate::render_instances::Pass::Transparent,
                &self.transparent_pipeline,
                &self.distant_pipeline,
                &self.mesh_buffer,
                &self.distant_buffer,
                &self.distant_index_buffer,
            );
            self.particles.draw(&mut pass);
            if self.earthwork.has_water() {
                let inputs = self.water_inputs.prepare(
                    &self.device, &composed_view, &self.depth.as_ref().unwrap().2,
                );
                pass.set_pipeline(&self.earthwork_water_pipeline[usize::from(reverse)]);
                pass.set_bind_group(0, &self.bind_group, &[]);
                pass.set_bind_group(1, inputs, &[]);
                self.earthwork.draw_water(&mut pass);
            }
        }
        self.transparency
            .composite(&mut encoder, view, self.gpu_timing.as_mut());
        self.mist.draw(&mut encoder, view, self.gpu_timing.as_mut());
        if (mist || soft || screen_obscurance || transparent_draw_units > 0) && guide_count > 0 {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("sharp diagnostic overlays"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth.as_ref().unwrap().2,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                occlusion_query_set: None,
                timestamp_writes: self.gpu_timing.as_mut().map(|t| t.pass("guides")),
            });
            pass.set_pipeline(&self.guide_pipeline);
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.set_vertex_buffer(0, self.guide_buffer.slice(..));
            pass.draw(0..guide_count as u32, 0..1);
        }
        self.outline.prepare(&self.device, &self.queue, scene);
        self.outline.draw(
            &self.device,
            &self.queue,
            &mut encoder,
            view,
            &self.depth.as_ref().unwrap().2,
            width,
            height,
            vp,
            self.gpu_timing.as_mut(),
        );
        if let Some(quality) = &mut self.quality {
            quality.draw(
                &self.device,
                &self.queue,
                &mut encoder,
                output_view,
                &self.depth.as_ref().unwrap().2,
                self.gpu_timing.as_mut(),
            );
        }
        self.queue.submit([encoder.finish()]);
        if let Some(cache) = next_shadow_cache {
            self.shadow_cache = cache;
        }
        Ok(())
    }
    fn encode_shadow_pass(&mut self, encoder: &mut wgpu::CommandEncoder, phase: ShadowPhase) {
        let static_only = matches!(phase, ShadowPhase::Static);
        let dynamic_only = matches!(phase, ShadowPhase::Dynamic);
        let label = match phase {
            ShadowPhase::Complete => "shadow",
            ShadowPhase::Static => "shadow_static",
            ShadowPhase::Dynamic => "shadow_dynamic",
        };
        let target = if static_only {
            &self.shadow_static.as_ref().unwrap().1.view
        } else {
            &self.shadow_map.1.view
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(label),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: target,
                depth_ops: Some(wgpu::Operations {
                    load: if dynamic_only {
                        wgpu::LoadOp::Load
                    } else {
                        wgpu::LoadOp::Clear(1.)
                    },
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            occlusion_query_set: None,
            timestamp_writes: self.gpu_timing.as_mut().map(|t| t.pass(label)),
        });
        pass.set_pipeline(&self.shadow_pipeline);
        pass.set_bind_group(0, &self.shadow_bind_group, &[]);
        if !static_only {
            pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
            for range in &self.visibility.box_shadow {
                pass.draw(range.clone(), 0..1);
            }
            self.earthwork.draw(&mut pass);
        }
        self.instanced.draw(
            &mut pass,
            match phase {
                ShadowPhase::Complete => crate::render_instances::Pass::Shadow,
                ShadowPhase::Static => crate::render_instances::Pass::StaticShadow,
                ShadowPhase::Dynamic => crate::render_instances::Pass::DynamicShadow,
            },
            &self.shadow_pipeline,
            &self.distant_pipeline,
            &self.mesh_buffer,
            &self.distant_buffer,
            &self.distant_index_buffer,
        );
        if !static_only && let Some((_, _, field)) = &self.planet_grass {
            field.draw(&mut pass, &self.shadow_bind_group, &self.wind.bind_group, true);
        }
        // Images belong to the static scene: drawn into the cached map.
        if !matches!(phase, ShadowPhase::Dynamic)
            && let Some(images) = &self.plant_impostors
        {
            images.draw_shadow(&mut pass, &self.shadow_bind_group);
        }
        if !matches!(phase, ShadowPhase::Dynamic)
            && let Some(leaves) = &self.plant_foliage
        {
            leaves.draw_shadow(&mut pass, &self.shadow_bind_group);
        }
        if !matches!(phase, ShadowPhase::Dynamic)
            && let Some(wood) = &self.plant_clusters
        {
            wood.draw_shadow(&mut pass, &self.shadow_bind_group);
        }
        if !matches!(phase, ShadowPhase::Dynamic)
            && let Some(clusters) = &self.static_clusters
        {
            clusters.draw_shadow(&mut pass, &self.shadow_bind_group);
        }
        if matches!(phase, ShadowPhase::Complete) {
            if let Some(field) = &self.surface_field {
                field.draw(&mut pass, &self.shadow_bind_group, &self.wind.bind_group, true);
            }
            if let Some(objects) = &self.object_impostor {
                objects.draw_shadow(&mut pass, &self.shadow_bind_group);
            }
        }
    }
    /// One benchmark frame: drawn into a kept offscreen target without
    /// readback, fenced, then its pass timestamps read. Needs a profiled
    /// renderer; `breakdown` splits the scene pass into its parts.
    pub fn benchmark_draw(
        &mut self,
        scene: &RenderFrame,
        width: u32,
        height: u32,
        breakdown: bool,
    ) -> Result<BenchmarkDraw> {
        anyhow::ensure!(
            self.gpu_timing.is_some(),
            "Benchmark needs an adapter with timestamp queries"
        );
        anyhow::ensure!(
            (64..=4096).contains(&width) && (64..=4096).contains(&height),
            "Benchmark dimensions must be in [64,4096]"
        );
        if self
            .benchmark_target
            .as_ref()
            .is_none_or(|(w, h, _)| *w != width || *h != height)
        {
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("benchmark target"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            self.benchmark_target =
                Some((width, height, texture.create_view(&Default::default())));
        }
        let view = self.benchmark_target.as_ref().unwrap().2.clone();
        self.scene_breakdown = breakdown;
        let started = std::time::Instant::now();
        let drawn = self.draw(scene, &view, width, height);
        let cpu_ms = started.elapsed().as_secs_f64() * 1000.;
        self.scene_breakdown = false;
        drawn?;
        self.device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(std::time::Duration::from_secs(30)),
        })?;
        let wall_ms = started.elapsed().as_secs_f64() * 1000.;
        let passes = self
            .gpu_timing
            .as_ref()
            .unwrap()
            .read_passes(&self.device, &self.queue)?;
        Ok(BenchmarkDraw {
            cpu_ms,
            wall_ms,
            passes,
        })
    }
    /// Work counters of the passes of the last draw at `width`x`height`,
    /// keyed by timestamp label. Triangle and instance counts are the CPU
    /// selection; GPU culling may draw fewer.
    pub fn pass_counters(&self, scene: &RenderFrame, width: u32, height: u32) -> serde_json::Value {
        use serde_json::json;
        let pixels = u64::from(width) * u64::from(height);
        let color = u64::from(self.scene_format.target_pixel_byte_cost().unwrap_or(4));
        let output = u64::from(self.format.target_pixel_byte_cost().unwrap_or(4));
        let stats = &self.instanced.stats;
        let mesh_triangles = (stats.detailed_triangles + stats.cheap_triangles + stats.minimal_triangles) as u64
            + (self.mesh_vertices.len() / 3) as u64
            + (self.distant.indices.len() / 3) as u64;
        let box_triangles = self.visibility.box_camera.iter().map(|r| r.len() as u64 / 3).sum::<u64>();
        let earthwork_triangles = self.earthwork.stats.drawn_vertices as u64 / 3;
        let surface_triangles = self
            .surface_field
            .iter()
            .chain(self.planet_grass.iter().map(|(_, _, f)| f))
            .map(|f| f.stats.triangles as u64)
            .sum::<u64>();
        let images = self
            .plant_impostors
            .as_ref()
            .filter(|p| p.active())
            .map_or(0, |p| u64::from(p.stats.instances));
        let image_triangles = images * 2 * u64::from(plant_impostor::CARD_ROWS);
        let image_draws = u64::from(images > 0);
        let collective_triangles = self
            .collective
            .as_ref()
            .map_or(0, |c| c.stats.quad_triangles as u64);
        let raster = |triangles: u64, instances: u64, draws: u64| {
            json!({"kind":"raster","pixels":pixels,"color_bytes_per_pixel":color,"depth_bytes_per_pixel":4,
                "triangles":triangles,"instances":instances,"draws":draws})
        };
        let fullscreen = |pixels: u64, write: u64, read: u64| {
            json!({"kind":"fullscreen","pixels":pixels,"color_bytes_per_pixel":write,"sampled_bytes_per_pixel":read,"triangles":1,"draws":1})
        };
        let shadow_pixels = u64::from(self.shadow_map.0) * u64::from(self.shadow_map.0);
        let shadow = json!({"kind":"depth_only","pixels":shadow_pixels,"color_bytes_per_pixel":0,"depth_bytes_per_pixel":4,
            "triangles":mesh_triangles + self.visibility.stats.shadow_boxes as u64 * 12 + earthwork_triangles,
            "instances":self.visibility.stats.shadow_mesh_instances,"draws":stats.draw_calls});
        let compute = |items: u64| json!({"kind":"compute","work_items":items});
        let all = mesh_triangles + box_triangles + earthwork_triangles + surface_triangles + collective_triangles + image_triangles;
        json!({
            "scene": raster(all, stats.instances as u64 + images, stats.draw_calls as u64 + image_draws + self.visibility.box_camera.len() as u64),
            "scene_boxes": raster(box_triangles, self.visibility.stats.camera_boxes as u64, self.visibility.box_camera.len() as u64),
            "scene_earthwork": raster(earthwork_triangles, 0, self.earthwork.stats.drawn_by_level.iter().sum::<usize>() as u64),
            "scene_instances": raster(mesh_triangles, stats.instances as u64, stats.draw_calls as u64),
            "scene_surface_fields": raster(surface_triangles, 0, 1),
            "scene_plant_images": raster(image_triangles, images, image_draws),
            "scene_collective_lod": raster(collective_triangles, self.collective.as_ref().map_or(0, |c| c.stats.selected_objects as u64), 1),
            "scene_atmosphere": fullscreen(pixels, color, 4),
            "scene_impostors": raster(0, 0, 1),
            "scene_guides": raster(self.guides.vertices.len() as u64 / 3, 0, 1),
            "shadow": shadow, "shadow_static": shadow, "shadow_dynamic": shadow,
            "transparency": json!({"kind":"raster","pixels":pixels,"color_bytes_per_pixel":24,"depth_bytes_per_pixel":4,
                "triangles":0,"draws":self.instanced.transparent_draw_units(),"particles":scene.particles.samples.len()}),
            "transparency_composite": fullscreen(pixels, output, 24 + color),
            "guides": raster(self.guides.vertices.len() as u64 / 3, 0, 1),
            "occlusion_mask": fullscreen(pixels.div_ceil(4), 1, 4 + color),
            "occlusion_composite": fullscreen(pixels, color, color + 1),
            "edge_finish_horizontal": fullscreen(pixels, color, color + 4),
            "edge_finish_vertical": fullscreen(pixels, color, color + 4),
            "outline_mask": raster(0, 0, 1),
            "outline_edge": fullscreen(pixels, output, 1),
            "hdr_resolve": fullscreen(pixels, output, 8),
            "occlusion_depth": json!({"kind":"depth_only","pixels":pixels.div_ceil(16),"depth_bytes_per_pixel":4,"triangles":stats.occluder_work_budget_triangles}),
            "occlusion_reduce": compute(pixels.div_ceil(16)),
            "occlusion_coarse": compute(pixels.div_ceil(256)),
            "occlusion_hiz": compute(pixels.div_ceil(256)),
            "occlusion_instances": compute(stats.instances as u64),
            "hierarchy_dispatch": compute(1),
            "hierarchy_traverse": compute(stats.instances as u64),
            "hierarchy_prefix": compute(1),
            "hierarchy_emit": compute(stats.instances as u64),
            "surface_select": compute(surface_triangles / 2),
            "surface_prefix": compute(surface_triangles / 2),
            "surface_scatter": compute(surface_triangles / 2),
        })
    }
    /// Blocks for diagnostic results only when explicitly called.
    /// The sum covers named render passes, excluding auxiliary compute,
    /// atmosphere composition, outlines, transfer, and presentation.
    pub fn read_gpu_timing(&self) -> Result<Option<serde_json::Value>> {
        self.gpu_timing
            .as_ref()
            .map(|t| t.read(&self.device, &self.queue))
            .transpose()
    }
    /// An offline frame can follow a cut, a seek or an unrelated capture.
    /// Keep resident resources but converge TAA and LOD from a fresh view.
    pub(crate) fn begin_film_frame(&mut self) {
        // Trees share static geometry across poses, but their shadow depends
        // on the current shot's wind and LOD. Reuse it only within this frame.
        self.shadow_cache = None;
        if let Some(quality) = &mut self.quality {
            quality.reset_history();
        }
        if let Some(plants) = &mut self.plant_representations {
            plants.reset_history();
        }
        if let Some(generated) = &mut self.generated_lods {
            generated.reset_history();
        }
    }

    pub fn capture(&mut self, scene: &RenderFrame, width: u32, height: u32) -> Result<Vec<u8>> {
        anyhow::ensure!(
            (64..=2048).contains(&width) && (64..=2048).contains(&height),
            "Capture dimensions must be in [64,2048]"
        );
        anyhow::ensure!(
            matches!(self.format, wgpu::TextureFormat::Rgba8UnormSrgb | wgpu::TextureFormat::Bgra8UnormSrgb),
            "Capture requires an RGBA/BGRA sRGB renderer"
        );
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("offscreen capture"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let draw_started = std::time::Instant::now();
        let view = texture.create_view(&Default::default());
        // A still capture has no earlier frames: draw the view a few times so
        // the temporal antialiasing history converges before the readback.
        if self.quality.as_ref().is_some_and(|q| q.temporal()) {
            // IGNIS_CAPTURE_DRAWS=1 keeps the history of the previous capture,
            // so a series of captures along a path shows the image in motion.
            let draws = std::env::var("IGNIS_CAPTURE_DRAWS")
                .ok()
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(crate::render_quality::CAPTURE_CONVERGENCE_DRAWS)
                .clamp(1, 64);
            for _ in 1..draws {
                self.draw(scene, &view, width, height)?;
            }
        }
        self.draw(scene, &view, width, height)?;
        if let Some(timing) = &mut self.gpu_timing {
            timing.capture_draw_cpu_ms = Some(draw_started.elapsed().as_secs_f64() * 1000.);
        }
        let png = self.read_texture_png(&texture, width, height)?;
        if self.instanced.occlusion.stats.active {
            self.instanced.occlusion.stats.last_capture = Some(
                self.instanced
                    .occlusion
                    .diagnostic(&self.device, &self.queue)?,
            );
        }
        if self.instanced.regions.stats.active {
            self.instanced.regions.stats.last_capture = Some(
                self.instanced
                    .regions
                    .diagnostic(&self.device, &self.queue)?,
            );
        }
        if let Some((_, _, field)) = &mut self.planet_grass {
            field.capture_compaction(&self.device, &self.queue)?;
        }
        if let Some(field) = &mut self.surface_field {
            field.capture_compaction(&self.device, &self.queue)?;
        }
        Ok(png)
    }
    /// Wall time of `frames` consecutive offscreen frames of `scene`, each
    /// waited to GPU completion: the figure FPS comes from, unlike per-pass
    /// timestamps, which overlap on tile GPUs. Caches stay warm between frames.
    pub fn measure_frames(
        &mut self,
        scene: &RenderFrame,
        width: u32,
        height: u32,
        frames: u32,
    ) -> Result<Vec<(f64, f64)>> {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("frame timing target"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let mut times = Vec::with_capacity(frames as usize);
        for _ in 0..frames {
            let started = std::time::Instant::now();
            self.draw(scene, &view, width, height)?;
            let cpu = started.elapsed().as_secs_f64() * 1000.;
            self.device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(std::time::Duration::from_secs(20)),
            })?;
            times.push((started.elapsed().as_secs_f64() * 1000., cpu));
        }
        Ok(times)
    }
    pub fn read_texture_png(
        &self,
        texture: &wgpu::Texture,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>> {
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let padded = (width * 4).div_ceil(256) * 256;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("capture readback"),
            size: padded as u64 * height as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: Some(height),
                },
            },
            size,
        );
        let submission = self.queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.device.poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: Some(std::time::Duration::from_secs(20)),
        })?;
        rx.recv_timeout(std::time::Duration::from_secs(20))??;
        let mapped = buffer.slice(..).get_mapped_range();
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        for row in mapped.chunks(padded as usize) {
            pixels.extend_from_slice(&row[..(width * 4) as usize]);
        }
        drop(mapped);
        buffer.unmap();
        if matches!(texture.format(), wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb) {
            for pixel in pixels.chunks_exact_mut(4) {
                pixel.swap(0, 2);
            }
        }
        let mut png_bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png_bytes, width, height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.write_header()?.write_image_data(&pixels)?;
        }
        Ok(png_bytes)
    }
}

// Crossed ribbons keep vertical and camera-aligned edges visible without a new pipeline.
fn selection_vertices(selected: RenderBox, out: &mut Vec<Vertex>) {
    if !selected.geometry.is_box() {
        let vertices = selected.geometry.vertices(selected.size);
        for [a, b] in crate::geometry::EDGES {
            let a = Vec3::from(selected.position) + vertices[a];
            let b = Vec3::from(selected.position) + vertices[b];
            let delta = b - a;
            let mut side = delta.cross(Vec3::Y);
            if side.length_squared() < 1e-12 {
                side = delta.cross(Vec3::X);
            }
            let side = side.normalize() * 0.018;
            for side in [side, delta.normalize().cross(side)] {
                for p in [a - side, a + side, b + side, a - side, b + side, b - side] {
                    out.push(Vertex {
                        material_projection_weights: [1. / 3.; 3],
                        rest_position: [0.; 3],
                        material: 0,
                        position: p.to_array(),
                        normal: [0., 1., 0.],
                        color: selected.color,
                    });
                }
            }
        }
        return;
    }
    let center = Vec3::from(selected.position);
    let half = Vec3::from(selected.size) * 0.5;
    for axis in 0..3 {
        let u = (axis + 1) % 3;
        let v = (axis + 2) % 3;
        for su in [-1., 1.] {
            for sv in [-1., 1.] {
                let mut a = center;
                a[axis] -= half[axis];
                a[u] += su * half[u];
                a[v] += sv * half[v];
                let mut b = a;
                b[axis] += 2. * half[axis];
                for side_axis in [u, v] {
                    let mut side = Vec3::ZERO;
                    side[side_axis] = 0.018;
                    for point in [a - side, a + side, b + side, a - side, b + side, b - side] {
                        out.push(Vertex {
                            material_projection_weights: [1. / 3.; 3],
                            rest_position: [0.; 3],
                            material: 0,
                            position: point.into(),
                            normal: [0., 1., 0.],
                            color: selected.color,
                        });
                    }
                }
            }
        }
    }
}

fn direction(degrees: f32) -> Vec3 {
    let (sin, cos) = degrees.to_radians().sin_cos();
    Vec3::new(sin, 0., -cos)
}
fn ribbon(a: Vec3, b: Vec3, width: f32, color: [f32; 3], out: &mut Vec<Vertex>) {
    let delta = b - a;
    let mut side = delta.cross(Vec3::Y);
    if side.length_squared() < 1e-12 {
        side = delta.cross(Vec3::X);
    }
    let side = side.normalize_or_zero() * width * 0.5;
    for point in [a - side, a + side, b + side, a - side, b + side, b - side] {
        out.push(Vertex {
            material_projection_weights: [1. / 3.; 3],
            rest_position: [0.; 3],
            material: 0,
            position: point.to_array(),
            normal: [0., 1., 0.],
            color,
        });
    }
}
fn line_vertices(g: &LineGuide, out: &mut Vec<Vertex>) {
    let a = Vec3::from(g.start);
    let b = Vec3::from(g.end);
    if g.dashed {
        for i in 0..8 {
            ribbon(
                a.lerp(b, i as f32 / 8.),
                a.lerp(b, (i as f32 + 0.5) / 8.),
                0.035,
                g.color,
                out,
            );
        }
    } else {
        ribbon(a, b, 0.055, g.color, out);
    }
}
fn ring_vertices(g: &RingGuide, out: &mut Vec<Vertex>) {
    let center = Vec3::from(g.center);
    for i in 0..48 {
        if !g.emitter || i % 2 == 0 {
            ribbon(
                center + direction(i as f32 * 7.5) * g.radius,
                center + direction((i + 1) as f32 * 7.5) * g.radius,
                0.045,
                g.color,
                out,
            );
        }
    }
    if g.emitter {
        for axis in [Vec3::X, Vec3::Z] {
            ribbon(center - axis * 0.2, center + axis * 0.2, 0.07, g.color, out);
        }
    }
}
fn guide_vertices(g: &VisionGuide, out: &mut Vec<Vertex>) {
    if g.directional
        && let Some(eye) = g.spatial_eye
    {
        spatial_guide_vertices(g, Vec3::from(eye), out);
        return;
    }
    let center = Vec3::new(g.position[0], g.top_y, g.position[2]);
    if g.directional {
        let forward = direction(g.facing_degrees);
        let side = forward.cross(Vec3::Y);
        let tip = center + forward * 1.3;
        ribbon(center, tip, 0.09, g.color, out);
        ribbon(tip, tip - forward * 0.38 + side * 0.27, 0.09, g.color, out);
        ribbon(tip, tip - forward * 0.38 - side * 0.27, 0.09, g.color, out);
    } else {
        // Omniscience has no meaningful gaze; use a diamond instead of a cone/arrow.
        for i in 0..4 {
            ribbon(
                center + direction(i as f32 * 90.) * 0.5,
                center + direction((i + 1) as f32 * 90.) * 0.5,
                0.08,
                g.color,
                out,
            );
        }
    }
    if g.range <= 0. {
        return;
    }
    let base = Vec3::new(g.position[0], g.ground_y, g.position[2]);
    let start = g.facing_degrees - g.fov_degrees * 0.5;
    // Dashed nominal arc: it deliberately does not claim line-of-sight around obstacles.
    for i in 0..48 {
        if i % 2 == 0 {
            ribbon(
                base + direction(start + g.fov_degrees * i as f32 / 48.) * g.range,
                base + direction(start + g.fov_degrees * (i + 1) as f32 / 48.) * g.range,
                0.045,
                g.color,
                out,
            );
        }
    }
    if g.fov_degrees < 360. {
        for degrees in [start, start + g.fov_degrees] {
            let edge = direction(degrees) * g.range;
            for i in 0..12 {
                ribbon(
                    base + edge * (i as f32 / 12.),
                    base + edge * ((i as f32 + 0.55) / 12.),
                    0.035,
                    g.color,
                    out,
                );
            }
        }
    }
}
/// Nominal spherical cap, not an occlusion map. Fixed resolution bounds guide cost.
fn spatial_guide_vertices(g: &VisionGuide, eye: Vec3, out: &mut Vec<Vertex>) {
    let forward = crate::perception::view_direction(g.facing_degrees, g.pitch_degrees);
    let reference = if forward.y.abs() > 0.99 {
        Vec3::X
    } else {
        Vec3::Y
    };
    let right = forward.cross(reference).normalize();
    let up = right.cross(forward).normalize();
    let tip = eye + forward * 1.3;
    ribbon(eye, tip, 0.09, g.color, out);
    for sign in [-1., 1.] {
        ribbon(
            tip,
            tip - forward * 0.38 + right * (sign * 0.27),
            0.09,
            g.color,
            out,
        );
    }
    if g.range <= 0. {
        return;
    }
    let half = (g.fov_degrees * 0.5).to_radians();
    let (sin, cos) = half.sin_cos();
    if g.fov_degrees < 360. {
        let center = eye + forward * (g.range * cos);
        for i in (0..48).step_by(2) {
            let point = |i: usize| {
                let (s, c) = (i as f32 * std::f32::consts::TAU / 48.).sin_cos();
                center + (right * c + up * s) * (g.range * sin)
            };
            ribbon(point(i), point(i + 1), 0.045, g.color, out);
        }
    }
    for tangent in [right, -right, up, -up] {
        for i in (0..24).step_by(2) {
            let point = |i: usize| {
                let (s, c) = (half * i as f32 / 24.).sin_cos();
                eye + (forward * c + tangent * s) * g.range
            };
            ribbon(point(i), point(i + 1), 0.035, g.color, out);
        }
        if g.fov_degrees < 360. {
            let edge = (forward * cos + tangent * sin) * g.range;
            for i in (0..12).step_by(2) {
                ribbon(
                    eye + edge * (i as f32 / 12.),
                    eye + edge * ((i + 1) as f32 / 12.),
                    0.035,
                    g.color,
                    out,
                );
            }
        }
    }
}

pub(crate) fn box_vertices(e: &RenderBox, out: &mut [Vertex]) {
    if !e.geometry.is_box() {
        let vertices = e.geometry.vertices(e.size);
        let center = vertices.iter().copied().sum::<Vec3>() / 6.;
        out.fill(Vertex {
            material_projection_weights: [1. / 3.; 3],
            rest_position: [0.; 3],
            material: 0,
            position: e.position,
            normal: [0., 1., 0.],
            color: e.color,
        });
        for (i, [a, b, c]) in crate::geometry::TRIANGLES.into_iter().enumerate() {
            let mut points = [vertices[a], vertices[b], vertices[c]];
            let mut normal = (points[1] - points[0]).cross(points[2] - points[0]);
            if normal.dot((points[0] + points[1] + points[2]) / 3. - center) < 0. {
                points.swap(1, 2);
                normal = -normal;
            }
            let normal = normal.normalize().to_array();
            for (j, p) in points.into_iter().enumerate() {
                out[i * 3 + j] = Vertex {
                    material_projection_weights: [1. / 3.; 3],
                    rest_position: [0.; 3],
                    material: 0,
                    position: (Vec3::from(e.position) + p).to_array(),
                    normal,
                    color: e.color,
                };
            }
        }
        return;
    }
    let faces = [
        (
            [1., 0., 0.],
            [[1., -1., -1.], [1., 1., -1.], [1., 1., 1.], [1., -1., 1.]],
        ),
        (
            [-1., 0., 0.],
            [
                [-1., -1., 1.],
                [-1., 1., 1.],
                [-1., 1., -1.],
                [-1., -1., -1.],
            ],
        ),
        (
            [0., 1., 0.],
            [[-1., 1., -1.], [-1., 1., 1.], [1., 1., 1.], [1., 1., -1.]],
        ),
        (
            [0., -1., 0.],
            [
                [-1., -1., 1.],
                [-1., -1., -1.],
                [1., -1., -1.],
                [1., -1., 1.],
            ],
        ),
        (
            [0., 0., 1.],
            [[1., -1., 1.], [1., 1., 1.], [-1., 1., 1.], [-1., -1., 1.]],
        ),
        (
            [0., 0., -1.],
            [
                [-1., -1., -1.],
                [-1., 1., -1.],
                [1., 1., -1.],
                [1., -1., -1.],
            ],
        ),
    ];
    let position = Vec3::from(e.position);
    let half = Vec3::from(e.size) * 0.5;
    let mut index = 0;
    for (normal, corners) in &faces {
        for i in [0, 1, 2, 0, 2, 3] {
            out[index] = Vertex {
                material_projection_weights: [1. / 3.; 3],
                rest_position: [0.; 3],
                material: 0,
                position: (position + Vec3::from(corners[i]) * half).to_array(),
                normal: *normal,
                color: e.color,
            };
            index += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wedge_render_has_outward_solid_faces_and_degenerate_padding_only() {
        use crate::geometry::{Geometry, Rise, Volume};
        for rise in [
            Rise::PositiveX,
            Rise::NegativeX,
            Rise::PositiveZ,
            Rise::NegativeZ,
        ] {
            let item = RenderBox {
                geometry: Geometry::Wedge { rise },
                position: [2., 3., 4.],
                size: [6., 2., 4.],
                color: [0.2, 0.5, 0.7],
            };
            let mut vertices = [Vertex::zeroed(); 36];
            box_vertices(&item, &mut vertices);
            let volume = Volume {
                geometry: item.geometry,
                center: item.position.into(),
                size: item.size.into(),
            };
            let center = item
                .geometry
                .vertices(item.size)
                .iter()
                .copied()
                .sum::<Vec3>()
                / 6.
                + Vec3::from(item.position);
            for triangle in vertices[..24].chunks_exact(3) {
                let p = [
                    Vec3::from(triangle[0].position),
                    Vec3::from(triangle[1].position),
                    Vec3::from(triangle[2].position),
                ];
                let normal = Vec3::from(triangle[0].normal);
                assert!((p[1] - p[0]).cross(p[2] - p[0]).length_squared() > 0.);
                assert!(normal.dot((p[0] + p[1] + p[2]) / 3. - center) > 0.);
                for v in triangle {
                    let p = Vec3::from(v.position);
                    assert!(p.is_finite());
                    assert!(
                        volume
                            .cast(p, Vec3::ZERO, Vec3::splat(0.00001), false, 0.)
                            .is_some()
                    );
                }
            }
            assert!(
                vertices[24..]
                    .iter()
                    .all(|v| v.position == item.position && Vec3::from(v.normal).is_finite())
            );
        }
    }

    #[test]
    fn geometry_cache_and_selection_invalidate_shape_and_restore_box() {
        let mut item = RenderBox {
            geometry: Default::default(),
            position: [0.; 3],
            size: [4., 2., 4.],
            color: [1.; 3],
        };
        let mut cache = GeometryCache::default();
        assert_eq!(cache.update(&[item]), Some(0..36));
        let original = bytemuck::cast_slice::<_, u8>(&cache.vertices).to_vec();
        item.geometry = crate::geometry::Geometry::Wedge {
            rise: crate::geometry::Rise::PositiveX,
        };
        assert_eq!(cache.update(&[item]), Some(0..36));
        assert!(cache.update(&[item]).is_none());
        let mut guides = GuideCache::default();
        assert!(guides.update(&[], &[], &[], &[], Some(item)));
        assert_eq!(guides.vertices.len(), 108);
        item.geometry = Default::default();
        assert_eq!(cache.update(&[item]), Some(0..36));
        assert_eq!(bytemuck::cast_slice::<_, u8>(&cache.vertices), original);
        assert!(guides.update(&[], &[], &[], &[], Some(item)));
        assert_eq!(guides.vertices.len(), 144);
        cache.update(&[]);
        assert!(cache.vertices.is_empty());
    }

    #[test]
    fn spatial_guides_render_vertical_arrows_and_invalidate_pitch_cache() {
        let mut g = VisionGuide {
            position: [0.; 3],
            top_y: 2.,
            ground_y: 0.,
            facing_degrees: 0.,
            spatial_eye: Some([0., 1., 0.]),
            pitch_degrees: 90.,
            range: 6.,
            fov_degrees: 60.,
            directional: true,
            color: [0.1, 0.6, 1.],
        };
        let mut cache = GuideCache::default();
        assert!(cache.update(&[g], &[], &[], &[], None));
        let a = Vec3::from(cache.vertices[0].position);
        let b = Vec3::from(cache.vertices[1].position);
        let c = Vec3::from(cache.vertices[2].position);
        assert!(
            (b - a).cross(c - a).length() > 0.01,
            "vertical ribbon must have area"
        );
        assert!(
            cache
                .vertices
                .iter()
                .all(|v| Vec3::from(v.position).is_finite())
        );
        let first = bytemuck::cast_slice::<_, u8>(&cache.vertices).to_vec();
        assert!(!cache.update(&[g], &[], &[], &[], None));
        g.pitch_degrees = -90.;
        assert!(cache.update(&[g], &[], &[], &[], None));
        assert_ne!(bytemuck::cast_slice::<_, u8>(&cache.vertices), first);
        g.fov_degrees = 360.;
        assert!(cache.update(&[g], &[], &[], &[], None));
        assert!(cache.vertices.len() < 1000);
        g.range = 0.;
        assert!(cache.update(&[g], &[], &[], &[], None));
        assert_eq!(cache.vertices.len(), 18);
    }

    #[test]
    fn guide_geometry_tracks_yaw_and_reuses_cache_without_stale_vertices() {
        assert!(direction(0.).abs_diff_eq(Vec3::NEG_Z, 1e-6));
        assert!(direction(90.).abs_diff_eq(Vec3::X, 1e-6));
        assert!(direction(-90.).abs_diff_eq(Vec3::NEG_X, 1e-6));
        let mut g = VisionGuide {
            position: [0.; 3],
            top_y: 2.,
            ground_y: 0.04,
            facing_degrees: 0.,
            spatial_eye: None,
            pitch_degrees: 0.,
            range: 6.,
            fov_degrees: 120.,
            directional: true,
            color: [0.1, 0.65, 1.],
        };
        let mut cache = GuideCache::default();
        assert!(cache.update(&[g], &[], &[], &[], None));
        assert_eq!(cache.vertices.len(), 306);
        let ptr = cache.vertices.as_ptr();
        let initial = bytemuck::cast_slice::<_, u8>(&cache.vertices).to_vec();
        assert!(!cache.update(&[g], &[], &[], &[], None));
        assert_eq!(cache.vertices.as_ptr(), ptr);
        g.facing_degrees = 90.;
        assert!(cache.update(&[g], &[], &[], &[], None));
        assert_eq!(cache.vertices.as_ptr(), ptr);
        assert_ne!(bytemuck::cast_slice::<_, u8>(&cache.vertices), initial);
        // The shaft's two tip vertices average to +X for a 90 degree yaw.
        let tip =
            (Vec3::from(cache.vertices[2].position) + Vec3::from(cache.vertices[5].position)) * 0.5;
        assert!(tip.abs_diff_eq(Vec3::new(1.3, 2., 0.), 1e-6));
        g.fov_degrees = 360.;
        assert!(cache.update(&[g], &[], &[], &[], None));
        assert_eq!(cache.vertices.len(), 162);
        assert!(cache.update(&[g; 8], &[], &[], &[], None));
        assert_eq!(cache.vertices.len(), 8 * 162);
        assert!(cache.update(&[], &[], &[], &[], None));
        assert!(cache.vertices.is_empty());
        g.range = 0.;
        g.directional = false;
        assert!(cache.update(&[g], &[], &[], &[], None));
        assert_eq!(cache.vertices.len(), 24);
    }

    #[test]
    fn acoustic_rings_reuse_buffers_and_clear_all_layers() {
        let listener = RingGuide {
            center: [0., 0.05, 0.],
            radius: 12.,
            color: [0.75, 0.45, 1.],
            emitter: false,
        };
        let noise = RingGuide {
            radius: 3.,
            emitter: true,
            ..listener
        };
        let mut cache = GuideCache::default();
        assert!(cache.update(&[], &[listener; 8], &[noise; 16], &[], None));
        assert_eq!(cache.vertices.len(), 8 * 288 + 16 * 156);
        let ptr = cache.vertices.as_ptr();
        assert!(!cache.update(&[], &[listener; 8], &[noise; 16], &[], None));
        assert_eq!(cache.vertices.as_ptr(), ptr);
        assert!(cache.update(&[], &[listener], &[], &[], None));
        assert_eq!(cache.vertices.len(), 288);
        assert_eq!(cache.vertices.as_ptr(), ptr);
        assert!(cache.update(&[], &[], &[], &[], None));
        assert!(cache.vertices.is_empty());
    }

    #[test]
    fn route_lines_cache_growth_style_shrink_and_removal() {
        let line = LineGuide {
            start: [0., 0.07, 0.],
            end: [2., 0.07, 2.],
            color: [1.; 3],
            dashed: false,
        };
        let mut lines = vec![line; 8 * (32 + 256 + 2)];
        lines.extend(
            [LineGuide {
                dashed: true,
                ..line
            }; 8 * 16],
        );
        let mut cache = GuideCache::default();
        assert!(cache.update(&[], &[], &[], &lines, None));
        assert_eq!(cache.vertices.len(), 20064);
        let ptr = cache.vertices.as_ptr();
        assert!(!cache.update(&[], &[], &[], &lines, None));
        assert_eq!(cache.vertices.as_ptr(), ptr);
        lines.truncate(1);
        assert!(cache.update(&[], &[], &[], &lines, None));
        assert_eq!(cache.vertices.len(), 6);
        lines[0].dashed = true;
        lines[0].color = [1., 0., 0.];
        assert!(cache.update(&[], &[], &[], &lines, None));
        assert_eq!(cache.vertices.len(), 48);
        assert_eq!(cache.vertices.as_ptr(), ptr);
        assert!(cache.update(&[], &[], &[], &[], None));
        assert!(cache.vertices.is_empty());
    }

    #[test]
    fn selection_outline_handles_vertical_edges_and_reuses_cache() {
        let mut cache = GuideCache::default();
        let mut selected = RenderBox {
            geometry: Default::default(),
            position: [0., 1., 0.],
            size: [1., 2., 1.],
            color: [1., 0.8, 0.15],
        };
        assert!(cache.update(&[], &[], &[], &[], Some(selected)));
        assert_eq!(cache.vertices.len(), 144);
        let ptr = cache.vertices.as_ptr();
        for triangle in cache.vertices.chunks_exact(3) {
            let a = Vec3::from(triangle[0].position);
            let b = Vec3::from(triangle[1].position);
            let c = Vec3::from(triangle[2].position);
            assert!((b - a).cross(c - a).length_squared() > 0.);
        }
        assert!(!cache.update(&[], &[], &[], &[], Some(selected)));
        selected.position[0] = 3.;
        assert!(cache.update(&[], &[], &[], &[], Some(selected)));
        assert_eq!(cache.vertices.as_ptr(), ptr);
        assert!(cache.update(&[], &[], &[], &[], None));
        assert!(cache.vertices.is_empty());
        assert_eq!(cache.vertices.as_ptr(), ptr);
    }

    #[test]
    fn geometry_cache_invalidates_content_growth_removal_and_reordering() {
        let a = RenderBox {
            geometry: Default::default(),
            position: [0., 1., 0.],
            size: [2.; 3],
            color: [1., 0., 0.],
        };
        let b = RenderBox {
            position: [4., 1., 0.],
            ..a
        };
        let mut cache = GeometryCache::default();
        assert_eq!(cache.update(&[a, b]), Some(0..72));
        let original = bytemuck::cast_slice::<_, u8>(&cache.vertices).to_vec();
        let ptr = cache.vertices.as_ptr();
        assert_eq!(cache.update(&[a, b]), None);
        assert_eq!(cache.vertices.as_ptr(), ptr);
        for changed in [
            RenderBox {
                color: [0., 1., 0.],
                ..b
            },
            RenderBox { size: [4.; 3], ..b },
            RenderBox {
                position: [8., 2., 0.],
                ..b
            },
        ] {
            assert_eq!(cache.update(&[a, changed]), Some(36..72));
            assert_ne!(bytemuck::cast_slice::<_, u8>(&cache.vertices), original);
        }
        assert_eq!(cache.update(&[a, b]), Some(36..72));
        assert_eq!(bytemuck::cast_slice::<_, u8>(&cache.vertices), original);
        assert_eq!(cache.update(&[a]), None);
        assert_eq!(cache.vertices.len(), 36);
        assert_eq!(cache.update(&[a, b]), Some(36..72));
        assert_eq!(cache.update(&[b, a]), Some(0..72));
        assert_eq!(cache.update(&[]), None);
        assert!(cache.vertices.is_empty());
        assert_eq!(cache.update(&[a, b]), Some(0..72));
        assert_eq!(bytemuck::cast_slice::<_, u8>(&cache.vertices), original);
    }
}
