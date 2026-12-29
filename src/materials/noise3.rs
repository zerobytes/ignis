use glam::Vec3;
pub fn hash(p: [i32; 3], seed: u32) -> f32 {
    let mut h = (p[0] as u32).wrapping_mul(1597334677)
        ^ (p[1] as u32).wrapping_mul(3812015801)
        ^ (p[2] as u32).wrapping_mul(2798796415)
        ^ seed;
    h = (h ^ (h >> 16)).wrapping_mul(2246822519);
    h = (h ^ (h >> 13)).wrapping_mul(3266489917);
    h ^= h >> 16;
    (h & 16777215) as f32 / 16777215.
}
pub fn noise(p: Vec3, seed: u32) -> f32 {
    let cell = p.floor().as_ivec3();
    let f = p - p.floor();
    let w = f * f * (Vec3::splat(3.) - 2. * f);
    let at = |x, y, z| {
        hash(
            [
                cell.x.wrapping_add(x),
                cell.y.wrapping_add(y),
                cell.z.wrapping_add(z),
            ],
            seed,
        )
    };
    let a = at(0, 0, 0) + (at(1, 0, 0) - at(0, 0, 0)) * w.x;
    let b = at(0, 1, 0) + (at(1, 1, 0) - at(0, 1, 0)) * w.x;
    let c = at(0, 0, 1) + (at(1, 0, 1) - at(0, 0, 1)) * w.x;
    let d = at(0, 1, 1) + (at(1, 1, 1) - at(0, 1, 1)) * w.x;
    let e = a + (b - a) * w.y;
    let f = c + (d - c) * w.y;
    e + (f - e) * w.z
}
