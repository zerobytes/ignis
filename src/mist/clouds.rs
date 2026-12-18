//! Periodic Perlin and cellular noise baked once per active renderer.
//! The lattice wraps. Distances to its feature points stay unwrapped.
use glam::{IVec3, Vec3};
use wgpu::*;

pub(super) const SIDE: u32 = 64;
fn random(cell: IVec3, period: i32) -> Vec3 {
    let c = cell.as_uvec3() & glam::UVec3::splat((period - 1) as u32);
    let mut h = c.x.wrapping_mul(1597334677)
        ^ c.y.wrapping_mul(3812015801)
        ^ c.z.wrapping_mul(2798796415)
        ^ 0xacaa87ac;
    h = (h ^ (h >> 16)).wrapping_mul(2246822519);
    h = (h ^ (h >> 13)).wrapping_mul(3266489917);
    h ^= h >> 16;
    Vec3::new(
        (h & 1023) as f32,
        ((h >> 10) & 1023) as f32,
        ((h >> 20) & 1023) as f32,
    ) / 1024.
}

fn lattice(p: Vec3, period: i32) -> (f32, f32, f32) {
    let cell = p.floor().as_ivec3();
    let f = p - p.floor();
    let fade = f * f * f * (f * (f * 6. - 15.) + 10.);
    let (mut first, mut second) = (4_f32, 4_f32);
    let mut perlin = 0.;
    for z in -1..=1 {
        for y in -1..=1 {
            for x in -1..=1 {
                let offset = IVec3::new(x, y, z);
                let seed = random(cell + offset, period);
                let delta = f - offset.as_vec3();
                let d = (delta - (seed * 0.82 + 0.09)).length_squared();
                second = second.min(first.max(d));
                first = first.min(d);
                if x >= 0 && y >= 0 && z >= 0 {
                    let w = (fade + offset.as_vec3() - 1.).abs();
                    perlin += (seed - 0.5).normalize_or_zero().dot(delta) * w.x * w.y * w.z;
                }
            }
        }
    }
    (
        0.5 + perlin,
        1. - first.sqrt(),
        second.sqrt() - first.sqrt(),
    )
}

pub(super) fn bake(device: &Device, queue: &Queue, enabled: bool) -> TextureView {
    let n = if enabled { SIDE } else { 1 };
    let size = Extent3d {
        width: n,
        height: n,
        depth_or_array_layers: n,
    };
    let texture = device.create_texture(&TextureDescriptor {
        label: Some("periodic Perlin-Worley cloud structure"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D3,
        format: TextureFormat::Rgba8Unorm,
        usage: TextureUsages::COPY_DST | TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    if enabled {
        let mut data = Vec::with_capacity((n * n * n * 4) as usize);
        for i in 0..n * n * n {
            let p = (Vec3::new((i % n) as f32, (i / n % n) as f32, (i / n / n) as f32) + 0.5)
                / n as f32;
            let (body, cell, gap) = lattice(p * 8., 8);
            let (_, fine, _) = lattice(p * 16., 16);
            data.extend([body, cell, gap, fine].map(|x| (x.clamp(0., 1.) * 255.).round() as u8));
        }
        queue.write_texture(
            texture.as_image_copy(),
            &data,
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(n * 4),
                rows_per_image: Some(n),
            },
            size,
        );
    }
    texture.create_view(&Default::default())
}
