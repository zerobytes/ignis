//! Root-confined project metadata. No asset payloads, recursive scan or registry.
use crate::{
    model::{Result, invalid},
    service::{Service, io_error},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path, time::UNIX_EPOCH};

pub const PAGE_SIZE: usize = 256;
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Folder,
    Scene,
    Mesh,
    Material,
    Texture,
    Audio,
    Animation,
    Character,
    Botany,
    Terrain,
    Landform,
    Planet,
    Particles,
    Ui,
    Script,
    Data,
    Project,
    File,
}
impl Kind {
    pub const FILES: [Self; 17] = [
        Self::Scene,
        Self::Mesh,
        Self::Material,
        Self::Texture,
        Self::Audio,
        Self::Animation,
        Self::Character,
        Self::Botany,
        Self::Terrain,
        Self::Landform,
        Self::Planet,
        Self::Particles,
        Self::Ui,
        Self::Script,
        Self::Data,
        Self::Project,
        Self::File,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Folder => "Pasta",
            Self::Scene => "Cena",
            Self::Mesh => "Malha",
            Self::Material => "Material",
            Self::Texture => "Imagem / textura",
            Self::Audio => "Áudio",
            Self::Animation => "Animação",
            Self::Character => "Personagem",
            Self::Botany => "Vegetação",
            Self::Terrain => "Terreno",
            Self::Landform => "Forma de relevo",
            Self::Planet => "Planeta",
            Self::Particles => "Efeito / partículas",
            Self::Ui => "Interface",
            Self::Script => "Código",
            Self::Data => "Dados",
            Self::Project => "Projeto",
            Self::File => "Arquivo",
        }
    }
}
fn classify(name: &str) -> Kind {
    let name = name.to_ascii_lowercase();
    if name == crate::project::FILE {
        return Kind::Project;
    }
    for (suffix, kind) in [
        (".scene.json", Kind::Scene),
        (".ignis-botany", Kind::Botany),
        (".ignis-species", Kind::Botany),
        (".ignis-character", Kind::Character),
        (".ignis-material", Kind::Material),
        (".ignis-terrain", Kind::Terrain),
        (".ignis-landform", Kind::Landform),
        (".ignis-planet", Kind::Planet),
        (".ignis-vfx", Kind::Particles),
        (".ignis-ui", Kind::Ui),
        (".ignis-animation", Kind::Animation),
        (".ignis-motion", Kind::Animation),
    ] {
        if name.ends_with(suffix) {
            return kind;
        }
    }
    match Path::new(&name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
    {
        "obj" | "gltf" | "glb" | "fbx" | "ply" | "stl" => Kind::Mesh,
        "png" | "jpg" | "jpeg" | "webp" | "tga" | "exr" | "hdr" | "ktx2" => Kind::Texture,
        "wav" | "ogg" | "mp3" | "flac" | "m4a" => Kind::Audio,
        "bvh" => Kind::Animation,
        "rs" | "py" | "lua" | "js" | "ts" | "wgsl" | "glsl" => Kind::Script,
        "json" | "toml" | "yaml" | "yml" | "csv" | "ron" => Kind::Data,
        _ => Kind::File,
    }
}
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Query {
    /// Empty means the project root; every other path is relative to it.
    #[serde(default)]
    pub folder: String,
    #[serde(default)]
    pub search: String,
    #[serde(default)]
    pub kind: Option<Kind>,
    #[serde(default)]
    pub folders_only: bool,
    #[serde(default)]
    pub show_hidden: bool,
    #[serde(default)]
    pub after: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub path: String,
    pub name: String,
    pub kind: Kind,
    pub bytes: Option<u64>,
    pub modified: Option<u64>,
    pub unavailable: bool,
    pub symlink: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Page {
    pub folder: String,
    pub entries: Vec<Entry>,
    pub next: Option<String>,
    /// Entries that cannot be represented as project-relative UTF-8 paths.
    pub omitted_paths: usize,
}
impl Service {
    pub fn browse_project_content(&self, query: &Query) -> Result<Page> {
        if self.project.is_none() {
            return Err(invalid("Abra um projeto para navegar pelo conteúdo"));
        }
        if query.search.len() > 256 || query.after.as_ref().is_some_and(|s| s.len() > 4096) {
            return Err(invalid("Busca ou cursor excede o limite"));
        }
        let folder = if query.folder.is_empty() {
            self.root.clone()
        } else {
            self.resolve(&query.folder)?
        };
        if !folder.is_dir() {
            return Err(invalid("O local escolhido não é uma pasta"));
        }
        let search = query.search.to_lowercase();
        let mut entries = BTreeMap::new();
        let mut omitted_paths = 0;
        for item in std::fs::read_dir(&folder).map_err(io_error)? {
            let item = item.map_err(io_error)?;
            let Some(name) = item.file_name().to_str().map(str::to_owned) else {
                omitted_paths += 1;
                continue;
            };
            if (!query.show_hidden && name.starts_with('.'))
                || !name.to_lowercase().contains(&search)
            {
                continue;
            }
            let path = if query.folder.is_empty() {
                name.clone()
            } else {
                format!("{}/{}", query.folder, name)
            };
            if path.len() > 512 {
                omitted_paths += 1;
                continue;
            }
            let resolved = self.resolve(&path);
            let metadata = resolved
                .as_ref()
                .ok()
                .and_then(|p| std::fs::metadata(p).ok());
            let unavailable = metadata.is_none();
            let kind = if metadata.as_ref().is_some_and(|m| m.is_dir()) {
                Kind::Folder
            } else {
                classify(&name)
            };
            if query.folders_only && kind != Kind::Folder {
                continue;
            }
            if kind != Kind::Folder && query.kind.is_some_and(|k| k != kind) {
                continue;
            }
            let key = format!(
                "{}{}\0{}",
                if kind == Kind::Folder { '0' } else { '1' },
                name.to_lowercase(),
                name
            );
            if query.after.as_ref().is_some_and(|a| key <= *a) {
                continue;
            }
            let entry = Entry {
                path,
                name,
                kind,
                unavailable,
                bytes: metadata.as_ref().filter(|m| m.is_file()).map(|m| m.len()),
                modified: metadata
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs()),
                symlink: item.file_type().map(|t| t.is_symlink()).unwrap_or(false),
            };
            entries.insert(key, entry);
            if entries.len() > PAGE_SIZE + 1 {
                entries.pop_last();
            }
        }
        let more = entries.len() > PAGE_SIZE;
        if more {
            entries.pop_last();
        }
        let next = more.then(|| entries.last_key_value().unwrap().0.clone());
        Ok(Page {
            folder: query.folder.clone(),
            entries: entries.into_values().collect(),
            next,
            omitted_paths,
        })
    }
    pub fn create_content_folder(&mut self, folder: &str, name: &str) -> Result<serde_json::Value> {
        if self.project.is_none() {
            return Err(invalid("Abra um projeto antes de criar uma pasta"));
        }
        crate::project::validate_name(name)?;
        let path = if folder.is_empty() {
            name.to_owned()
        } else {
            format!("{folder}/{name}")
        };
        let destination = self.resolve(&path)?;
        std::fs::create_dir(destination).map_err(io_error)?;
        self.content_revision = self.content_revision.wrapping_add(1);
        Ok(serde_json::json!({"content_folder_created":path,"world_changed":false}))
    }
}
