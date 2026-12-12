use super::*;
use crate::creature::Operation as Op;
use std::io::Read;

impl Service {
    pub(super) fn creature_command(&mut self, operation: &Op) -> Result<Value> {
        let Op::ImportGltf {
            path,
            asset,
            tolerance_degrees,
        } = operation
        else {
            return self.engine.creature_command(operation);
        };
        if self.remote_client() || self.network_host.is_some() {
            return Err(invalid("glTF import requires the offline local world"));
        }
        let lower = path.to_ascii_lowercase();
        if !lower.ends_with(".glb") && !lower.ends_with(".gltf") {
            return Err(invalid("glTF import requires a .glb or .gltf path"));
        }
        let tolerance = tolerance_degrees.unwrap_or(0.5);
        if !tolerance.is_finite() || !(0.0..=10.).contains(&tolerance) {
            return Err(invalid("tolerance_degrees 0..10"));
        }
        let limit = crate::creature::gltf::MAX_FILE_BYTES;
        let read = |p: &str| -> Result<Vec<u8>> {
            let file = std::fs::File::open(self.resolve(p)?).map_err(io_error)?;
            let mut bytes = Vec::new();
            file.take(limit as u64 + 1)
                .read_to_end(&mut bytes)
                .map_err(io_error)?;
            if bytes.len() > limit {
                return Err(invalid("glTF file exceeds 64 MiB"));
            }
            Ok(bytes)
        };
        let bytes = read(path)?;
        let folder = std::path::Path::new(path)
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut external = |uri: &str| -> Result<Vec<u8>> {
            if uri.contains("..") || uri.contains(':') || uri.starts_with('/') {
                return Err(invalid("glTF buffer URI must be a sibling relative path"));
            }
            let joined = if folder.is_empty() {
                uri.to_string()
            } else {
                format!("{folder}/{uri}")
            };
            read(&joined)
        };
        let imported = crate::creature::gltf::import(&bytes, asset, &mut external, tolerance)?;
        self.engine.put_creature_asset(imported.asset)?;
        Ok(imported.report)
    }
}
