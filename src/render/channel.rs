//! Optional local, tileable river materials. The source files belong to the project.
use crate::{
    model::{Result, invalid},
    service::Service,
};
use serde::Deserialize;
use std::{fs::File, io::BufReader, sync::Arc};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Settings {
    rock: Maps,
    gravel: Maps,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Maps {
    diffuse: String,
    arm: String,
    displacement: String,
    width_m: f32,
    relief_m: f32,
}

pub(crate) struct Images {
    pub size: u32,
    pub metric: [f32; 4],
    layers: [Vec<[u8; 4]>; 4],
}

fn decode(service: &Service, path: &str, side: &mut u32, rgb: bool) -> Result<(Vec<u8>, usize)> {
    let error = |e: String| invalid(format!("River material {path}: {e}"));
    let file = File::open(service.resolve(path)?).map_err(|e| error(e.to_string()))?;
    let mut decoder = png::Decoder::new(BufReader::new(file));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(|e| error(e.to_string()))?;
    let (w, h) = reader.info().size();
    if !w.is_power_of_two() || w != h || !(64..=2048).contains(&w) || (*side != 0 && *side != w) {
        return Err(error(
            "Expected matching square power-of-two PNGs (64–2048)".into(),
        ));
    }
    *side = w;
    let mut bytes = vec![
        0;
        reader
            .output_buffer_size()
            .ok_or_else(|| error("PNG too large".into()))?
    ];
    let frame = reader
        .next_frame(&mut bytes)
        .map_err(|e| error(e.to_string()))?;
    let channels = frame.color_type.samples();
    if frame.width != w
        || frame.height != h
        || (rgb && channels < 3)
        || frame.bit_depth != png::BitDepth::Eight
    {
        return Err(error(
            "Expected a single full-size RGB map or grayscale height".into(),
        ));
    }
    Ok((bytes, channels))
}

impl Settings {
    pub fn load(self, service: &Service) -> Result<Arc<Images>> {
        let mut images = Images {
            size: 0,
            metric: [0.; 4],
            layers: Default::default(),
        };
        for (i, m) in [self.rock, self.gravel].into_iter().enumerate() {
            if !(0.1..=100.).contains(&m.width_m) || !(0.0..=0.5).contains(&m.relief_m) {
                return Err(invalid(
                    "River texture width must be 0.1–100 m and relief 0–0.5 m",
                ));
            }
            images.metric[2 * i] = m.width_m;
            images.metric[2 * i + 1] = m.relief_m;
            let (color, c) = decode(service, &m.diffuse, &mut images.size, true)?;
            let (arm, a) = decode(service, &m.arm, &mut images.size, true)?;
            let (height, h) = decode(service, &m.displacement, &mut images.size, false)?;
            images.layers[2 * i] = color
                .chunks_exact(c)
                .zip(arm.chunks_exact(a))
                .map(|(p, m)| [p[0], p[1], p[2], m[1]])
                .collect();
            images.layers[2 * i + 1] = height
                .chunks_exact(h)
                .zip(arm.chunks_exact(a))
                .map(|(p, m)| [p[0], m[0], 0, 0])
                .collect();
        }
        Ok(Arc::new(images))
    }
}

pub(crate) struct Gpu {
    pub view: wgpu::TextureView,
    pub wakes: wgpu::Buffer,
    cells: Vec<Vec<[[f32; 4]; 2]>>,
    staging: Vec<[f32; 4]>,
    source: Option<Arc<Images>>,
}
impl Gpu {
    fn texture(device: &wgpu::Device, side: u32) -> wgpu::Texture {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Channel PBR maps"),
            size: wgpu::Extent3d {
                width: side,
                height: side,
                depth_or_array_layers: 4,
            },
            mip_level_count: side.ilog2() + 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        })
    }
    pub fn new(device: &wgpu::Device) -> Self {
        Self {
            view: Self::texture(device, 1).create_view(&Default::default()),
            wakes: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Local water obstacle grid"),
                size: (SIDE * SIDE * (1 + 2 * MAX_CELL) * 16) as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            cells: vec![Vec::new(); SIDE * SIDE],
            staging: Vec::new(),
            source: None,
        }
    }
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        images: Option<&Arc<Images>>,
    ) -> bool {
        match (&self.source, images) {
            (None, None) => return false,
            (Some(old), Some(new)) if Arc::ptr_eq(old, new) => return false,
            _ => {}
        }
        self.source = images.cloned();
        let Some(images) = images else {
            self.view = Self::texture(device, 1).create_view(&Default::default());
            return true;
        };
        let texture = Self::texture(device, images.size);
        for (i, base) in images.layers.iter().enumerate() {
            let mut pixels = base.clone();
            let mut n = images.size as usize;
            for level in 0..=images.size.ilog2() {
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &texture,
                        mip_level: level,
                        origin: wgpu::Origin3d {
                            x: 0,
                            y: 0,
                            z: i as u32,
                        },
                        aspect: wgpu::TextureAspect::All,
                    },
                    bytemuck::cast_slice(&pixels[..n * n]),
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(n as u32 * 4),
                        rows_per_image: Some(n as u32),
                    },
                    wgpu::Extent3d {
                        width: n as u32,
                        height: n as u32,
                        depth_or_array_layers: 1,
                    },
                );
                // Reduce in place. Average colour in approximate linear light.
                for y in 0..n / 2 {
                    for x in 0..n / 2 {
                        let k = 2 * (y * n + x);
                        pixels[y * (n / 2) + x] = std::array::from_fn(|c| {
                            let v = [k, k + 1, k + n, k + n + 1].map(|j| f32::from(pixels[j][c]));
                            if i % 2 == 0 && c < 3 {
                                (v.map(|x| x * x).iter().sum::<f32>() * 0.25).sqrt().round() as u8
                            } else {
                                (v.iter().sum::<f32>() * 0.25).round() as u8
                            }
                        });
                    }
                }
                n /= 2;
            }
        }
        self.view = texture.create_view(&Default::default());
        true
    }
}

// Match the 6 m cells in channel.wgsl. Cell lists include the entire wake
// footprint. The player frame moves, but no samples are snapped to this grid.
const SIDE: usize = 32;
const MAX_CELL: usize = 24;
impl Gpu {
    pub fn upload_wakes(
        &mut self,
        queue: &wgpu::Queue,
        bodies: &[crate::planet::hydrography::Obstacle],
    ) {
        if bodies.is_empty() {
            return;
        }
        for cell in &mut self.cells {
            cell.clear();
        }
        for b in bodies {
            let r = b.radius;
            let p = b.center;
            let reach = r * 7.5 + 0.5;
            let cell = |x: f32| {
                ((x / 6.).floor() as i32 + SIDE as i32 / 2).clamp(0, SIDE as i32 - 1) as usize
            };
            let record = [
                [p.x, p.z, r, b.blockage],
                [b.velocity.x, b.velocity.z, p.y, 0.],
            ];
            for z in cell(p.z - reach)..=cell(p.z + reach) {
                for x in cell(p.x - reach)..=cell(p.x + reach) {
                    let list = &mut self.cells[z * SIDE + x];
                    // Bodies arrive before stones, which are sorted by size in
                    // adaptive mode. Bound fragment work in dense deposits.
                    if list.len() < MAX_CELL {
                        list.push(record);
                    }
                }
            }
        }
        self.staging.clear();
        self.staging.resize(SIDE * SIDE, [0.; 4]);
        for (index, list) in self.cells.iter().enumerate() {
            self.staging[index] = [self.staging.len() as f32, list.len() as f32, 0., 0.];
            self.staging.extend(list.iter().flatten().copied());
        }
        queue.write_buffer(&self.wakes, 0, bytemuck::cast_slice(&self.staging));
    }
}
