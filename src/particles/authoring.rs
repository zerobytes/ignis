//! Particle document edits. The scene transaction validates the complete
//! candidate before publishing it, including cross-references and budgets.
use super::{Document, Operation as Op, Placement, Source, fire, origin};
use crate::model::{Result, invalid};
use std::sync::Arc;

impl Document {
    pub(crate) fn source(&self, id: &str) -> Option<&Source> {
        self.sources.iter().find(|s| s.id == id).map(Arc::as_ref)
    }

    fn has_instance(&self, id: &str) -> bool {
        self.instances.iter().any(|p| p.id == id)
    }

    // Presets reserve the same name in both independent namespaces.
    fn can_place_new_source(&self, id: &str) -> bool {
        self.source(id).is_none() && !self.has_instance(id)
    }

    pub(crate) fn available_id(&self, base: &str) -> String {
        let mut id = base.to_owned();
        let mut suffix = 1;
        while !self.can_place_new_source(&id) {
            id = format!("{base}_{suffix}");
            suffix += 1;
        }
        id
    }

    fn place_new_source(&mut self, source: Source) {
        self.instances.push(Placement::new(
            source.id.clone(),
            source.id.clone(),
            origin(),
        ));
        self.sources.push(Arc::new(source));
    }

    fn set_fire(&mut self, id: &str, settings: fire::Settings) -> Result<()> {
        let source = Source::fire(id.to_owned(), settings)?;
        source.validate()?;
        if let Some(current) = self.sources.iter_mut().find(|s| s.id == id) {
            if current.fire.is_none() {
                return Err(invalid(
                    "Choose a new ID; this source has manually authored emitters",
                ));
            }
            // Updating a recipe preserves all placements, including zero.
            *current = Arc::new(source);
        } else {
            if self.has_instance(id) {
                return Err(invalid("Fire placement ID is already in use"));
            }
            self.place_new_source(source);
        }
        Ok(())
    }

    pub(crate) fn edit_candidate(&self, operation: &Op) -> Result<Arc<Self>> {
        if let Op::Replace { document } = operation {
            return Ok(Arc::clone(document));
        }
        let mut next = self.clone();
        match operation {
            Op::Preset { preset, id } => {
                let mut source = Source::preset(*preset);
                source.id = id.clone();
                source.validate()?;
                if !next.can_place_new_source(id) {
                    return Err(invalid("Preset requires a new source and instance ID"));
                }
                next.place_new_source(source);
            }
            Op::Fire { id, settings } => next.set_fire(id, *settings)?,
            Op::DetachFire { id } => {
                let source = next
                    .sources
                    .iter_mut()
                    .find(|s| s.id == *id)
                    .ok_or_else(|| invalid("Fire source not found"))?;
                if source.fire.is_none() {
                    return Err(invalid("Source has no fire recipe to detach"));
                }
                Arc::make_mut(source).fire = None;
            }
            Op::PutSource { source } => {
                source.validate()?;
                if let Some(s) = next.sources.iter_mut().find(|s| s.id == source.id) {
                    *s = Arc::clone(source);
                } else {
                    next.sources.push(Arc::clone(source));
                }
            }
            Op::RemoveSource { id } => {
                if next.instances.iter().any(|p| p.source == *id) {
                    return Err(invalid("Remove particle placements before their source"));
                }
                let i = next
                    .sources
                    .iter()
                    .position(|s| s.id == *id)
                    .ok_or_else(|| invalid("Particle source not found"))?;
                next.sources.remove(i);
            }
            Op::PutInstance { instance } => {
                if let Some(p) = next.instances.iter_mut().find(|p| p.id == instance.id) {
                    *p = instance.clone();
                } else {
                    next.instances.push(instance.clone());
                }
            }
            Op::RemoveInstance { id } => {
                let i = next
                    .instances
                    .iter()
                    .position(|p| p.id == *id)
                    .ok_or_else(|| invalid("Particle placement not found"))?;
                next.instances.remove(i);
            }
            _ => return Err(invalid("Expected a particle document edit")),
        }
        Ok(Arc::new(next))
    }
}
