//! Semantic links supplement the generated inventory. Keep just decisions,
//! aliases and operation ids here. Parameters come from the wire types.
use serde::Serialize;

#[derive(Serialize)]
pub struct Capability {
    pub id: &'static str,
    pub purpose: &'static str,
    #[serde(skip)]
    pub terms: &'static str,
    pub operations: &'static [&'static str],
    guidance: &'static str,
    related: &'static [&'static str],
}

pub const CAPABILITIES: &[Capability] = &[
    Capability {
        id: "vegetation.forest",
        purpose: "Choose a runtime for a dense forest before authoring trees or terrain.",
        terms: "trees woods woodland pines vegetation floresta pinheiros árvores arvores vegetação vegetacao mata",
        operations: &[
            "inspect_execution",
            "inspect_planet_runtime",
            "load_planet_runtime",
            "botany.prepare_planet_environment",
            "load_planet_environment",
        ],
        guidance: "For a large planetary population plan a compatible player, terrain, environment and species templates first. Load the environment with prepared render packages before publishing grass. For an existing local world with authored meshes or Earthwork keep the world local and inspect botanical representations. Compare the same camera in Play.",
        related: &[
            "vegetation.trees",
            "vegetation.grass",
            "vegetation.wind",
            "performance.viewport",
        ],
    },
    Capability {
        id: "vegetation.trees",
        purpose: "Prepare reusable render representations for native plants and trees.",
        terms: "forest tree foliage leaves pinheiro floresta árvores arvore árvore folhas copa botânica impostores",
        operations: &[
            "botany.load",
            "botany.prepare_representations",
            "botany.inspect_representations",
            "botany.set_representation_policy",
        ],
        guidance: "Keep botanical recipes. Prepare per prefix, inspect the resulting package and check detail transitions from near and far. Keep the render companions with the scene. Raw meshes alone do not establish botanical identity.",
        related: &[
            "vegetation.forest",
            "vegetation.groundcover",
            "performance.viewport",
        ],
    },
    Capability {
        id: "vegetation.groundcover",
        purpose: "Investigate repeated local grass, flowers and other baked botanical meshes.",
        terms: "grass grama capim vegetação rasteira flores mato relva ground cover jardim lawn forest floresta",
        operations: &[
            "botany.prepare_source_levels",
            "inspect_mesh_lods",
            "capture",
        ],
        guidance: "For local meshes with matching original .ignis-botany files, pass sources to prepare_source_levels. Inspect prepared and each fallback reason. Keep the current scene when sources are missing. Check visual transitions and frame time before adopting levels.",
        related: &[
            "vegetation.grass",
            "vegetation.trees",
            "performance.viewport",
        ],
    },
    Capability {
        id: "vegetation.grass",
        purpose: "Use a continuous planetary grass field with shared templates and generated levels.",
        terms: "grass grama gramado capim relva campo densidade floresta forest dense vegetation groundcover",
        operations: &[
            "inspect_planet_runtime",
            "set_planet_grass",
            "prepare_planet_grass",
            "prepare_planet_groundcover",
        ],
        guidance: "Check guide.compatibility for set_planet_grass. In a paused continuous planetary surface session configure rendering.shared_templates and rendering.generated_levels, supply foliage sources, then inspect the runtime and capture adapter.planet_grass. Preparing a resource file alone does not activate the field.",
        related: &[
            "vegetation.groundcover",
            "vegetation.forest",
            "performance.viewport",
        ],
    },
    Capability {
        id: "vegetation.wind",
        purpose: "Inspect world wind and plant response during gameplay.",
        terms: "wind breeze vento brisa árvores forest floresta",
        operations: &["wind.inspect", "wind.preset", "wind.set_field", "capture"],
        guidance: "Inspect the wind operation schema and compare frames on advancing ticks. Check both the field and plant bindings. A still image cannot establish motion.",
        related: &["vegetation.trees", "vegetation.grass"],
    },
    Capability {
        id: "performance.viewport",
        purpose: "Separate Play cadence, CPU preparation, and GPU render costs.",
        terms: "fps desempenho lento custo performance gpu cpu frames rendering otimização otimizar gargalo",
        operations: &[
            "inspect_hardware",
            "inspect_viewport_performance",
            "set_viewport_performance",
            "capture",
            "inspect_performance",
        ],
        guidance: "Compare the same build, physical viewport, FOV, camera, VSync and simulation mode. Check sample age and intervals in Play. Use capture with profile for GPU passes and measure_frames for warm fixed-view costs. Separate first frame setup, draw and simulation. No FPS estimate from triangle counts.",
        related: &["vegetation.forest", "vegetation.groundcover"],
    },
];

pub fn find(id: &str) -> Option<&'static Capability> {
    CAPABILITIES.iter().find(|c| c.id == id)
}
