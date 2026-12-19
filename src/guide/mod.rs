//! Offline, read-only discovery for the shared command API.
mod capability;
mod catalog;
mod session;
mod vegetation;

use crate::{
    engine::Engine,
    extensions::{CommandKind, Registry, parse, schema_of},
    model::{Result, invalid},
};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Search {
    /// English command name, task keywords, or a capability id.
    #[serde(default)]
    query: String,
    /// Filter by id prefix, for example botany. or vegetation.
    #[serde(default)]
    prefix: String,
    #[serde(default)]
    offset: usize,
    /// Only native ids with no curated workflow link.
    #[serde(default)]
    without_workflow: bool,
    /// Number of entries per page (1..50).
    limit: Option<usize>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Describe {
    id: String,
    /// Follow a #/$defs/ reference in a native schema by its last component.
    definition: Option<String>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Target {
    id: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Empty {}

struct Tool<P> {
    name: &'static str,
    description: &'static str,
    run: fn(&Engine, P) -> Result<Value>,
}
impl<P: serde::de::DeserializeOwned + JsonSchema> CommandKind for Tool<P> {
    fn description(&self) -> &str {
        self.description
    }
    fn schema(&self) -> Value {
        schema_of::<P>()
    }
    fn read_only(&self) -> bool {
        true
    }
    fn execute(&self, engine: &mut Engine, params: &Value) -> Result<Value> {
        (self.run)(engine, parse(params, self.name)?)
    }
}
impl<P: serde::de::DeserializeOwned + JsonSchema + 'static> Tool<P> {
    fn add(self, r: &mut Registry) -> Result<()> {
        r.command(self.name, Arc::new(self))?;
        Ok(())
    }
}
pub(crate) fn register(r: &mut Registry) -> Result<()> {
    Tool {
        name: "guide.discover",
        description: "Start here. Find workflows, commands, subcommands and tools by keyword or prefix.",
        run: discover,
    }
    .add(r)?;
    Tool {
        name: "guide.describe",
        description: "Read a workflow or schema by id. Follow references with definition.",
        run: describe,
    }
    .add(r)?;
    Tool {
        name: "guide.coverage",
        description: "Count indexed commands, tools and gaps in guidance. Excludes GUI parity.",
        run: coverage,
    }
    .add(r)?;
    Tool {
        name: "guide.compatibility",
        description: "Check known session prerequisites for an id. Unchecked ids return unknown.",
        run: |e, q: Target| session::compatibility(e, &q.id),
    }
    .add(r)?;
    Tool {
        name: "guide.analyze",
        description: "Inspect mesh reuse, source triangles, LOD packages and grass without rendering.",
        run: |e, _: Empty| Ok(vegetation::analyze(e, false)),
    }
    .add(r)?;
    Tool {
        name: "guide.recommend",
        description: "Suggest vegetation and rendering workflows from evidence in the current scene.",
        run: |e, _: Empty| Ok(vegetation::analyze(e, true)),
    }
    .add(r)
}

fn workflows(id: &str) -> impl Iterator<Item = &'static str> + '_ {
    capability::CAPABILITIES
        .iter()
        .filter(move |c| c.operations.contains(&id))
        .map(|c| c.id)
}

fn describe(_: &Engine, q: Describe) -> Result<Value> {
    if let Some(c) = capability::find(&q.id) {
        return Ok(json!(c));
    }
    let mut result = catalog::describe(&q.id, q.definition.as_deref())?;
    result["workflows"] = json!(workflows(&q.id).collect::<Vec<_>>());
    Ok(result)
}

fn discover(_: &Engine, q: Search) -> Result<Value> {
    let limit = q.limit.unwrap_or(12);
    if !(1..=50).contains(&limit) || q.query.len() > 512 || q.prefix.len() > 128 {
        return Err(invalid(
            "Guide expects limit 1..50, query <=512 bytes and prefix <=128 bytes",
        ));
    }
    let query = q.query.trim().to_lowercase();
    let mut terms: Vec<_> = query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| t.len() > 2)
        .collect();
    terms.sort_unstable();
    terms.dedup();
    let mut hits = Vec::new();
    let mut consider = |id: &str, kind: &str, description: &str, tags: &str| {
        if !id.starts_with(&q.prefix)
            || (q.without_workflow && (kind != "native" || workflows(id).next().is_some()))
        {
            return;
        }
        let text = format!("{id} {description} {tags}").to_lowercase();
        let matches = terms.iter().filter(|t| text.contains(**t)).count();
        let exact = id.to_lowercase() == query;
        if !query.is_empty() && !exact && matches == 0 && !text.contains(&query) {
            return;
        }
        let rank = (exact, kind == "capability", id.contains(&query), matches);
        hits.push((
            rank,
            id.to_owned(),
            kind.to_owned(),
            description.chars().take(180).collect::<String>(),
        ));
    };
    for c in capability::CAPABILITIES {
        consider(c.id, "capability", c.purpose, c.terms);
    }
    for (id, op) in &catalog::native().ops {
        consider(
            id,
            "native",
            op.schema["description"].as_str().unwrap_or_default(),
            "",
        );
    }
    for (id, k) in catalog::registered() {
        consider(&id, "tool", k.description(), "")
    }
    if let Some(tool) = crate::mcp::character_tool() {
        consider(
            &format!("tool.{}", crate::mcp::CHARACTER_TOOL),
            "tool",
            tool["description"].as_str().unwrap_or_default(),
            "",
        );
    }
    hits.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let total = hits.len();
    let items = hits
        .into_iter()
        .skip(q.offset)
        .take(limit)
        .map(|(_, id, kind, summary)| json!({"id":id,"kind":kind,"summary":summary}))
        .collect::<Vec<_>>();
    let next = q.offset.saturating_add(items.len());
    Ok(
        json!({"items":items,"total":total,"next_offset":(next<total).then_some(next),"next":"guide.describe with an item id"}),
    )
}

fn coverage(_: &Engine, _: Empty) -> Result<Value> {
    use std::collections::BTreeSet;
    let c = catalog::native();
    let described: BTreeSet<_> = capability::CAPABILITIES
        .iter()
        .flat_map(|p| p.operations.iter().copied())
        .collect();
    let (tools, described): (BTreeSet<_>, BTreeSet<_>) = described
        .into_iter()
        .partition(|id| id.starts_with("tool."));
    let missing_tools = tools
        .iter()
        .filter(|id| {
            crate::extensions::registry()
                .get(&id["tool.".len()..])
                .is_err()
        })
        .collect::<Vec<_>>();
    let missing = described
        .iter()
        .filter(|id| !c.ops.contains_key(**id))
        .collect::<Vec<_>>();
    let total = c.ops.len();
    let mut families = std::collections::BTreeMap::new();
    for id in c.ops.keys() {
        if let Some((family, _)) = id.split_once('.') {
            *families.entry(family).or_insert(0usize) += 1;
        }
    }
    let linked = described.len() - missing.len();
    Ok(
        json!({"schema_version":1,"engine_version":env!("CARGO_PKG_VERSION"),
        "registered_tools_linked_to_workflows":tools.len()-missing_tools.len(),
        "unresolved_tool_ids":missing_tools,
        "conditional_mcp_tools":crate::mcp::character_tool().map(|t|t["name"].clone()).into_iter().collect::<Vec<_>>(),
        "native_commands":c.commands,"nested_variants":total-c.commands,
        "nested_by_command":families,
        "editor_workspace_panels":crate::editor::Panel::ALL,
        "unindexed_variants":c.unindexed,"registered_tools":catalog::registered().len(),
        "capabilities":capability::CAPABILITIES.len(),"native_ids_linked_to_workflows":linked,
        "native_ids_without_workflow":total-linked,
        "list_gaps":{"tool":"guide.discover","arguments":{"without_workflow":true}},
        "native_ids_with_schema_description":c.ops.values().filter(|o|o.schema["description"].is_string()).count(),"unresolved_operation_ids":missing,
        "scope":"Request.command, one level of tagged operation/edit/query/action/order, the live tool registry and configured MCP tools. Editor-only actions, reachability in every state and semantic correctness are not counted."}),
    )
}

/// Never launch a renderer or attribute an older window sample to this scene.
pub(crate) fn viewport(state: &crate::viewport_performance::State) -> Value {
    let s = &state.sample;
    if s.intervals == 0 {
        return json!({"status":"unmeasured","next":"inspect_viewport_performance"});
    }
    let r = &s.renderer;
    json!({"status":"last_published","age_ms":state.inspect()["age_ms"],
        "scope":"Window cadence. May precede current edits. No GPU timestamps.",
        "fps":s.fps,"intervals":s.intervals,"viewport":s.viewport,"present_mode":s.present_mode,
        "gpu_instance_culling":r.pointer("/instancing/gpu_cull/active"),
        "plant_representations":r["plant_representations"],
        "grass_candidates":r.pointer("/planet_grass/compaction/candidate_triangles"),
        "grass_compaction":r.pointer("/planet_grass/compaction/active"),
        "shadow_cache":r["shadow_cache"]})
}
