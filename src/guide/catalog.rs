//! Index the very same wire contracts as tools/list. Keep references local to
//! this build: Schemars may renumber e.g. Operation15 when commands are added.
use crate::{
    engine::Request,
    extensions,
    model::{Result, invalid},
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::OnceLock};

pub struct Operation {
    pub schema: Value,
    pub selector: Value,
}
pub struct Catalog {
    pub root: Value,
    pub ops: BTreeMap<String, Operation>,
    pub commands: usize,
    pub unindexed: usize,
}

fn tagged(variant: &Value) -> Option<(&str, &str)> {
    variant["properties"]
        .as_object()?
        .iter()
        .find_map(|(key, prop)| Some((key.as_str(), prop["const"].as_str()?)))
}

impl Catalog {
    fn resolve<'a>(&'a self, field: &'a Value) -> &'a Value {
        field["$ref"]
            .as_str()
            .and_then(|r| r.strip_prefix('#'))
            .and_then(|p| self.root.pointer(p))
            .unwrap_or(field)
    }

    fn build() -> Self {
        let root = serde_json::to_value(schemars::schema_for!(Request)).expect("Request schema");
        let mut c = Self {
            root,
            ops: BTreeMap::new(),
            commands: 0,
            unindexed: 0,
        };
        let commands = c.resolve(&c.root["properties"]["command"])["oneOf"].clone();
        for schema in commands.as_array().into_iter().flatten() {
            let Some(op) = schema["properties"]["op"]["const"].as_str() else {
                c.unindexed += 1;
                continue;
            };
            c.commands += 1;
            c.ops.insert(
                op.into(),
                Operation {
                    schema: schema.clone(),
                    selector: json!({"op":op}),
                },
            );
            // Index the first tagged dispatch parameter, not data enums such as
            // a transform target or the origin of a sound.
            for field in ["operation", "edit", "query", "action", "order"] {
                let variants = c.resolve(&schema["properties"][field])["oneOf"].clone();
                for v in variants.as_array().into_iter().flatten() {
                    let Some((tag, name)) = tagged(v) else {
                        c.unindexed += 1;
                        continue;
                    };
                    let mut scoped = schema.clone();
                    scoped["properties"][field] = v.clone();
                    if let Some(description) = v.get("description") {
                        scoped["description"] = description.clone();
                    }
                    c.ops.insert(
                        format!("{op}.{name}"),
                        Operation {
                            schema: scoped,
                            selector: json!({"op":op,(field):{(tag):name}}),
                        },
                    );
                }
            }
        }
        c
    }
}

pub fn native() -> &'static Catalog {
    static INDEX: OnceLock<Catalog> = OnceLock::new();
    INDEX.get_or_init(Catalog::build)
}

pub fn registered() -> Vec<(String, std::sync::Arc<dyn extensions::CommandKind>)> {
    let r = extensions::registry();
    r.names()
        .into_iter()
        .filter_map(|n| Some((format!("tool.{n}"), r.get(n).ok()?)))
        .collect()
}

pub fn describe(id: &str, definition: Option<&str>) -> Result<Value> {
    let index = native();
    if let Some(name) = id.strip_prefix("tool.") {
        if name == crate::mcp::CHARACTER_TOOL {
            let tool = crate::mcp::character_tool().ok_or_else(|| invalid(
                "Configure IGNIS_CHARACTER_SERVER before starting MCP. See multiplayer.characters."
            ))?;
            return Ok(
                json!({"id":id,"tool":name,"description":tool["description"],
                "inputSchema":tool["inputSchema"],"read_only":tool["annotations"]["readOnlyHint"]}),
            );
        }
        let kind = extensions::registry().get(name)?;
        return Ok(
            json!({"id":id,"tool":name,"description":kind.description(),"inputSchema":kind.schema(),
            "read_only":kind.read_only()}),
        );
    }
    let op = index
        .ops
        .get(id)
        .ok_or_else(|| invalid("Unknown Guide id. Use guide.discover first."))?;
    let schema = if let Some(key) = definition {
        index.root["$defs"]
            .get(key)
            .ok_or_else(|| invalid("Unknown schema definition in this build"))?
    } else {
        &op.schema
    };
    Ok(
        json!({"id":id,"tool":"engine_command","selector":{"command":op.selector},
        "command_schema":schema,"definition":definition,
        "usage":"Fill required fields in selector.command. Resolve #/$defs/X via guide.describe with the same id and definition X. Use expected_revision beside command for edits."}),
    )
}
