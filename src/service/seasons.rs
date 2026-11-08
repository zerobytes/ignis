//! Transactional shared calendar and optional phenology authoring.
use super::*;
use crate::{
    botany::{
        self as b,
        seasons::{self as s, Action},
    },
    engine::SceneEdit,
    meshes,
};
impl Service {
    pub(super) fn botanical_seasons(&mut self, action: &Action) -> Result<Value> {
        if matches!(action, Action::Inspect) {
            return Ok(
                json!({"calendar":self.engine.scene.botany_calendar,"plants":self.engine.scene.botany.iter().filter_map(|r|r.settings.phenology.as_ref().map(|b|json!({"prefix":r.prefix,"profile":b.profile,"tracked_leaves":b.leaves.len(),"dropped":b.dropped,"visible_litter":b.fallen.len(),"visual_omitted":b.visual_omitted}))).collect::<Vec<_>>(),"clock_advance":"explicit","ground":"authored flat plane"}),
            );
        }
        if self.engine.playing || self.remote_client() {
            return Err(invalid(
                "Pause the local editor before changing botanical calendar",
            ));
        }
        if let Action::Advance { day } = action
            && self
                .engine
                .scene
                .botany_calendar
                .as_ref()
                .is_some_and(|w| w.calendar.day == *day)
        {
            return Ok(json!({"world_changed":false,"day":day,"reason":"unchanged date"}));
        }
        let mut world = self
            .engine
            .scene
            .botany_calendar
            .clone()
            .unwrap_or_default();
        let mut recipes = self.engine.scene.botany.clone();
        let preview = matches!(action, Action::Preview { .. });
        let mut configured = None;
        match action {
            Action::SetCalendar { calendar } => {
                calendar.validate()?;
                if calendar.day < world.calendar.day {
                    return Err(invalid("Calendar cannot rewind; use preview or undo"));
                }
                world.calendar = calendar.clone();
            }
            Action::Advance { day } | Action::Preview { day } => world.calendar.day = *day,
            Action::SetProfile { prefix, profile } => {
                configured = Some((prefix.clone(), profile.clone()));
            }
            Action::SetPreset { prefix, preset } => {
                configured = Some((
                    prefix.clone(),
                    if preset == "none" {
                        None
                    } else {
                        Some(s::Profile::preset(preset)?)
                    },
                ));
            }
            Action::Shed { fraction, .. } => {
                if !fraction.is_finite() || !(0. ..=1.).contains(fraction) {
                    return Err(invalid("Shed fraction must be0..1"));
                }
            }
            Action::Inspect => unreachable!(),
        }
        world.calendar.validate()?;
        if !preview
            && self
                .engine
                .scene
                .botany_calendar
                .as_ref()
                .is_some_and(|w| world.calendar.day < w.calendar.day)
        {
            return Err(invalid("Calendar cannot rewind; use preview or undo"));
        }
        if let Some((prefix, profile)) = configured.as_ref() {
            let r = recipes
                .iter_mut()
                .find(|r| r.prefix == *prefix)
                .ok_or_else(|| invalid("Unknown botanical prefix"))?;
            if !r.manual.is_empty() {
                return Err(invalid(
                    "Resolve manual sculpture before replacing phenology profile",
                ));
            }
            r.version = b::VERSION;
            if r.settings.phenology.as_ref().map(|b| &b.profile) != profile.as_ref() {
                let old = r.settings.phenology.clone();
                r.settings.phenology = profile
                    .as_ref()
                    .map(|p| s::Binding::new(p.clone(), world.calendar.clone(), r))
                    .transpose()?;
                if let (Some(old), Some(next)) = (old, r.settings.phenology.as_mut()) {
                    next.dropped = old.dropped;
                    next.visual_omitted = old.visual_omitted;
                    next.harvested = old.harvested;
                    // Profile edits keep generation identities, so no previous fall can recur.
                    next.leaves.clear();
                    next.fallen = old.fallen;
                    if let Some(l) = &next.profile.litter {
                        next.fallen.truncate(l.max_visible);
                    } else {
                        next.fallen.clear();
                    }
                }
            }
        }
        if let Action::Shed { prefix, .. } = action
            && !recipes
                .iter()
                .any(|r| r.prefix == *prefix && r.settings.phenology.is_some())
        {
            return Err(invalid("Configure phenology before shedding"));
        }
        let mut lod_updates = Vec::new();
        let mut document = meshes::Document::default();
        world.litter_ids.clear();
        for recipe in &mut recipes {
            let Some(mut binding) = recipe.settings.phenology.clone() else {
                if configured
                    .as_ref()
                    .is_some_and(|(p, _)| *p == recipe.prefix)
                {
                    let compiled = b::bake::compile(recipe)?;
                    document.assets.extend(compiled.document.assets);
                    document.instances.extend(compiled.document.instances);
                }
                continue;
            };
            if !recipe.manual.is_empty() {
                return Err(invalid(
                    "Season changes with manual botanical sculpture need an explicit preservation policy",
                ));
            }
            if preview && world.calendar.day < binding.calendar.day {
                // Presentation-only reconstruction; interventions stay in the current source.
                binding = s::Binding::new(
                    binding.profile.clone(),
                    s::Calendar {
                        day: world.calendar.day,
                        ..world.calendar.clone()
                    },
                    recipe,
                )?;
            }
            if binding.calendar.year_days != world.calendar.year_days
                || binding.calendar.offset_days != world.calendar.offset_days
                || binding.calendar.starts != world.calendar.starts
            {
                binding.leaves.clear();
            }
            recipe.version = b::VERSION;
            let mut full = recipe.clone();
            full.settings.phenology = None;
            let full = b::bake::compile(&full)?;
            let force = if let Action::Shed { prefix, fraction } = action {
                (*prefix == recipe.prefix).then_some(*fraction)
            } else {
                None
            };
            binding = s::advance(recipe, binding, &world.calendar, &full, force)?;
            recipe.settings.phenology = Some(binding);
            let mut compiled = b::bake::compile(recipe)?;
            compiled.document =
                self.botanical_materials(compiled.document, b::ManualPolicy::Preserve);
            if !preview
                && let Some(settings) = self
                    .engine
                    .botany_lods
                    .packs
                    .iter()
                    .find(|p| {
                        p.stored.prefix == recipe.prefix && p.stored.settings.regenerate_on_edit
                    })
                    .map(|p| p.stored.settings.clone())
            {
                lod_updates.push((
                    recipe.prefix.clone(),
                    b::lod::compile_prepared(recipe, &compiled.document, settings, &compiled),
                ));
            }
            document.assets.extend(compiled.document.assets);
            document.instances.extend(compiled.document.instances);
            let litter = s::litter_document(recipe)?;
            world
                .litter_ids
                .extend(litter.assets.iter().map(|a| a.id.clone()));
            document.assets.extend(litter.assets);
            document.instances.extend(litter.instances);
        }
        document = self.botanical_materials(document, b::ManualPolicy::Preserve);
        let stats = json!({"day":world.calendar.day,"season":world.calendar.season(),"litter_chunks":world.litter_ids.len(),"preview":preview,"world_changed":!preview,"growth_clock":"independent; advance living age separately","ground":"authored flat plane"});
        if preview {
            let mut scene = self.engine.scene.clone();
            s::apply_scene(&mut scene, world, recipes, document)?;
            scene.validate()?;
            self.botany.preview = None;
            self.botany.physics = None;
            self.botany.overlay = Some(scene.meshes);
            self.botany.revision = Some(self.engine.revision);
        } else {
            self.engine.execute(
                Command::EditScene {
                    edits: vec![SceneEdit::SetBotanySeason {
                        world,
                        recipes,
                        document,
                    }],
                }
                .into(),
            )?;
            for (prefix, pack) in lod_updates {
                match pack {
                    Ok(pack) => self.engine.botany_lods.insert(pack),
                    Err(_) => self.engine.botany_lods.remove(&prefix),
                }
            }
            self.botany.preview = None;
            self.botany.physics = None;
            self.botany.overlay = None;
            self.botany.revision = None;
        }
        Ok(stats)
    }
}
