//! The renderer's own scene pipelines, declared by kind so the registry can
//! compile all of them in parallel while loading.
use super::Vertex;

/// Everything the scene pipelines share.
pub(crate) struct Core<'a> {
    pub device: &'a wgpu::Device,
    pub shader: &'a wgpu::ShaderModule,
    pub water: &'a wgpu::PipelineLayout,
    pub scene: &'a wgpu::PipelineLayout,
    pub depth: &'a wgpu::PipelineLayout,
    pub format: wgpu::TextureFormat,
    pub shadow_work_culling: bool,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Kind {
    Shadow,
    /// Opaque scene; `uniform` is earthwork ground (vertex colour only).
    Scene {
        reversed: bool,
        uniform: bool,
    },
    Transparent,
    Water {
        reversed: bool,
    },
    Distant,
    Atmosphere {
        reversed: bool,
    },
    Guide,
}
impl Kind {
    pub const ALL: [Kind; 12] = [
        Kind::Shadow,
        Kind::Scene {
            reversed: false,
            uniform: false,
        },
        Kind::Scene {
            reversed: true,
            uniform: false,
        },
        Kind::Scene {
            reversed: false,
            uniform: true,
        },
        Kind::Scene {
            reversed: true,
            uniform: true,
        },
        Kind::Transparent,
        Kind::Water { reversed: false },
        Kind::Water { reversed: true },
        Kind::Distant,
        Kind::Atmosphere { reversed: false },
        Kind::Atmosphere { reversed: true },
        Kind::Guide,
    ];
}

const VERTEX_ATTRIBUTES: [wgpu::VertexAttribute; 6] = wgpu::vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32x3,3=>Float32x3,4=>Uint32,5=>Float32x3];
const DISTANT_ATTRIBUTES: [wgpu::VertexAttribute; 2] =
    wgpu::vertex_attr_array![0=>Float32x3,1=>Float32x3];

impl Core<'_> {
    pub fn pipeline(&self, kind: Kind) -> wgpu::RenderPipeline {
        let cull = if self.shadow_work_culling { 1. } else { 0. };
        let mesh = [wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &VERTEX_ATTRIBUTES,
        }];
        let distant = [wgpu::VertexBufferLayout {
            array_stride: 24,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &DISTANT_ATTRIBUTES,
        }];
        let opaque = [Some(wgpu::ColorTargetState {
            format: self.format,
            blend: None,
            write_mask: wgpu::ColorWrites::ALL,
        })];
        let transparent = crate::render_transparency::targets();
        let depth = |write: bool, compare| wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: write,
            depth_compare: compare,
            stencil: Default::default(),
            bias: Default::default(),
        };
        use wgpu::CompareFunction as C;
        let constants_scene;
        let constants_cull = [("cull_zero_light_shadow", cull)];
        let constants_water = [
            ("cull_zero_light_shadow", cull),
            ("uniform_material", 1.),
            ("anatomical_material", 0.),
        ];
        #[allow(clippy::type_complexity)]
        let (label, layout, vs, buffers, fs, constants, targets, depth_stencil): (
            &str,
            &wgpu::PipelineLayout,
            &str,
            &[wgpu::VertexBufferLayout],
            &str,
            &[(&str, f64)],
            &[Option<wgpu::ColorTargetState>],
            wgpu::DepthStencilState,
        ) = match kind {
            Kind::Shadow => (
                "directional shadow depth",
                self.depth,
                "vs_shadow",
                &mesh,
                "fs_shadow",
                &[],
                &[],
                wgpu::DepthStencilState {
                    bias: wgpu::DepthBiasState {
                        constant: 1,
                        slope_scale: 1.,
                        clamp: 0.,
                    },
                    ..depth(true, C::Less)
                },
            ),
            Kind::Scene { reversed, uniform } => {
                // Earthwork ground has vertex colour only: no recipe or noise.
                constants_scene = [
                    ("cull_zero_light_shadow", cull),
                    ("uniform_material", if uniform { 1. } else { 0. }),
                    ("anatomical_material", if uniform { 0. } else { 1. }),
                ];
                (
                    if uniform {
                        "earthwork ground"
                    } else {
                        "Ignis scene pipeline"
                    },
                    self.scene,
                    "vs_main",
                    &mesh,
                    if uniform { "fs_earthwork" } else { "fs_main" },
                    &constants_scene,
                    &opaque,
                    depth(true, if reversed { C::Greater } else { C::Less }),
                )
            }
            Kind::Transparent => (
                "native transparent surfaces",
                self.scene,
                "vs_main",
                &mesh,
                "fs_transparent",
                &constants_cull,
                &transparent,
                depth(false, C::Less),
            ),
            Kind::Water { reversed } => (
                "earthwork water",
                self.water,
                "vs_water",
                &mesh,
                "fs_water",
                &constants_water,
                &transparent,
                depth(false, if reversed { C::Greater } else { C::Less }),
            ),
            Kind::Distant => (
                "compiled distant fill, no material evaluation",
                self.scene,
                "vs_distant",
                &distant,
                "fs_distant",
                &[],
                &opaque,
                depth(true, C::Less),
            ),
            Kind::Atmosphere { reversed } => (
                "atmosphere background",
                self.scene,
                if reversed {
                    "vs_atmosphere_reverse"
                } else {
                    "vs_atmosphere"
                },
                &[],
                "fs_atmosphere",
                &[],
                &opaque,
                depth(
                    false,
                    if reversed {
                        C::GreaterEqual
                    } else {
                        C::LessEqual
                    },
                ),
            ),
            // Opaque diagnostic lines drawn on top: nominal limits, not an occlusion mask.
            Kind::Guide => (
                "NPC vision guides",
                self.scene,
                "vs_main",
                &mesh,
                "fs_guide",
                &[],
                &opaque,
                depth(false, C::Always),
            ),
        };
        crate::render_pipelines::render(
            self.device,
            &wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: self.shader,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers,
                },
                fragment: Some(wgpu::FragmentState {
                    module: self.shader,
                    entry_point: Some(fs),
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants,
                        ..Default::default()
                    },
                    targets,
                }),
                primitive: wgpu::PrimitiveState {
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(depth_stencil),
                multisample: Default::default(),
                multiview: None,
                cache: None,
            },
        )
    }
}
