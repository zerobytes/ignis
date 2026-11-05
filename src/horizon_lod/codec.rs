use super::*;
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WirePack {
    entries: Vec<WireEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    regions: Vec<RegionSource>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WireEntry {
    source: String,
    hash: [u8; 32],
    triangles: usize,
    center: [f32; 3],
    radius: f32,
    levels: Vec<WireLevel>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WireLevel {
    diameter_px: f32,
    asset: Asset,
    normals: Arc<Vec<[f32; 3]>>,
    clusters: usize,
    resolution: u16,
    #[serde(with = "blob")]
    pixels: Vec<u8>,
}
mod blob {
    use serde::{Deserializer, Serializer};
    pub fn serialize<S: Serializer>(b: &[u8], s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_bytes(b)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Vec<u8>, D::Error> {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = Vec<u8>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("bounded packed surface bytes")
            }
            fn visit_byte_buf<E: serde::de::Error>(
                self,
                b: Vec<u8>,
            ) -> std::result::Result<Vec<u8>, E> {
                if b.len() > 128 * 1024 * 1024 {
                    Err(E::custom("IGL2 surface exceeds byte budget"))
                } else {
                    Ok(b)
                }
            }
            fn visit_bytes<E: serde::de::Error>(self, b: &[u8]) -> std::result::Result<Vec<u8>, E> {
                self.visit_byte_buf(b.to_vec())
            }
        }
        d.deserialize_byte_buf(V)
    }
}
impl Pack {
    pub(crate) fn encode(&self) -> Vec<u8> {
        let entries = self
            .entries
            .iter()
            .map(|e| WireEntry {
                source: e.source.clone(),
                hash: e.hash,
                triangles: e.triangles,
                center: e.center,
                radius: e.radius,
                levels: e
                    .levels
                    .iter()
                    .map(|l| {
                        let mut asset = l.asset.clone();
                        let mut pixels = vec![];
                        let mut resolution = 0;
                        if let Some(p) = &asset.material.procedural {
                            let mut p = (**p).clone();
                            if let Some(f) = p.fixed.take() {
                                resolution = f.resolution;
                                pixels.reserve(f.samples.len() * 12);
                                for sample in f.samples.iter() {
                                    for (i, v) in sample
                                        .color_roughness
                                        .into_iter()
                                        .chain(sample.response)
                                        .chain(sample.emission)
                                        .enumerate()
                                    {
                                        let scale = if i < 3 {
                                            2.
                                        } else if (8..11).contains(&i) {
                                            64.
                                        } else {
                                            1.
                                        };
                                        pixels
                                            .push((v / scale * 255.).round().clamp(0., 255.) as u8);
                                    }
                                }
                            }
                            asset.material.procedural = Some(Arc::new(p));
                        }
                        WireLevel {
                            diameter_px: l.diameter_px,
                            asset,
                            normals: l.normals.clone(),
                            clusters: l.clusters,
                            resolution,
                            pixels,
                        }
                    })
                    .collect(),
            })
            .collect();
        let mut bytes = vec![];
        ciborium::into_writer(
            &WirePack {
                entries,
                regions: self.regions.clone(),
            },
            &mut bytes,
        )
        .expect("finite typed IGL2 data serialize to Vec");
        bytes
    }
    pub(crate) fn decode(bytes: &[u8], doc: &meshes::Document) -> Result<Self> {
        let mut cursor = std::io::Cursor::new(bytes);
        let wire: WirePack =
            ciborium::from_reader(&mut cursor).map_err(|e| invalid(e.to_string()))?;
        if cursor.position() != bytes.len() as u64 {
            return Err(invalid("Trailing IGL2 bytes"));
        }
        let mut entries = vec![];
        for e in wire.entries {
            let mut levels = vec![];
            for mut l in e.levels {
                if l.resolution != 0 {
                    if !matches!(l.resolution, 16 | 32 | 64 | 128 | 256 | 512 | 1024)
                        || l.pixels.len() != materials::recipe::sample_count(l.resolution) * 12
                    {
                        return Err(invalid("Invalid IGL2 surface payload"));
                    }
                    let mut samples = Vec::with_capacity(l.pixels.len() / 12);
                    for b in l.pixels.chunks_exact(12) {
                        let v: [f32; 12] = std::array::from_fn(|i| {
                            b[i] as f32 / 255.
                                * if i < 3 {
                                    2.
                                } else if (8..11).contains(&i) {
                                    64.
                                } else {
                                    1.
                                }
                        });
                        let mut s = Sample {
                            color_roughness: v[..4].try_into().unwrap(),
                            response: v[4..8].try_into().unwrap(),
                            emission: v[8..].try_into().unwrap(),
                        };
                        s.color_roughness[3] = s.color_roughness[3].max(0.2);
                        samples.push(s);
                    }
                    let Some(p) = l.asset.material.procedural.as_ref() else {
                        return Err(invalid("IGL2 surface recipe missing"));
                    };
                    let mut p = (**p).clone();
                    p.fixed = Some(Fixed {
                        resolution: l.resolution,
                        samples: Arc::new(samples),
                    });
                    l.asset.material.procedural = Some(Arc::new(p));
                } else if !l.pixels.is_empty() {
                    return Err(invalid("Unexpected IGL2 surface data"));
                }
                levels.push(Level {
                    diameter_px: l.diameter_px,
                    asset: l.asset,
                    normals: l.normals,
                    clusters: l.clusters,
                });
            }
            entries.push(Entry {
                source: e.source,
                hash: e.hash,
                triangles: e.triangles,
                center: e.center,
                radius: e.radius,
                levels,
            });
        }
        let p = Self {
            entries,
            regions: wire.regions,
            ..Default::default()
        };
        p.validate(doc)?;
        Ok(p)
    }
}
pub(crate) fn wrap(legacy: &[u8], pack: &Pack) -> Vec<u8> {
    let mut b = MAGIC.to_vec();
    b.extend((legacy.len() as u32).to_le_bytes());
    b.extend(legacy);
    b.extend(pack.encode());
    let hash = ring::digest::digest(&ring::digest::SHA256, &b);
    b.extend(hash.as_ref());
    b
}
pub(crate) fn unwrap(
    bytes: &[u8],
    doc: &meshes::Document,
) -> Result<(crate::mesh_lods::Document, Pack)> {
    if bytes.len() < 56 || bytes.len() > crate::mesh_lods::MAX_BYTES || &bytes[..8] != MAGIC {
        return Err(invalid("Invalid IGL2 envelope"));
    }
    let (payload, seal) = bytes.split_at(bytes.len() - 32);
    if ring::digest::digest(&ring::digest::SHA256, payload).as_ref() != seal {
        return Err(invalid("IGL2 checksum mismatch"));
    }
    let n = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
    let end = 12usize
        .checked_add(n)
        .filter(|e| *e < payload.len())
        .ok_or_else(|| invalid("Invalid nested IGL1 length"))?;
    if n < 44 || &bytes[12..20] != b"IGLOD1\0\0" {
        return Err(invalid("IGL2 requires legacy IGL1 payload"));
    }
    Ok((
        crate::mesh_lods::Document::decode(&bytes[12..end], doc)?,
        Pack::decode(&payload[end..], doc)?,
    ))
}
