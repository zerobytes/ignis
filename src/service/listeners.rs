//! Game code subscribes to engine events here. Handlers answer with ordinary
//! requests, which go through the same dispatcher, validation and history as
//! any MCP or editor command.
use super::*;
use crate::mechanics::{Event, EventFilter};

/// A game reaction: receives one matching event and returns requests to execute.
pub type Listener = Box<dyn FnMut(&Event) -> Vec<Request> + Send>;

#[derive(Default)]
pub(super) struct Listeners {
    entries: Vec<(EventFilter, Listener)>,
    cursor: u64,
    dispatching: bool,
}

impl Service {
    /// Register a reaction to mechanics events matching `filter`.
    pub fn on_mechanics_event(&mut self, filter: EventFilter, listener: Listener) {
        self.listeners.cursor = self.engine.simulation.mechanics.sequence;
        self.listeners.entries.push((filter, listener));
    }
    pub(super) fn dispatch_listeners(&mut self) -> Result<()> {
        if self.listeners.entries.is_empty() || self.listeners.dispatching {
            return Ok(());
        }
        let last = self.engine.simulation.mechanics.sequence;
        // A reset restarts the sequence; resume from the new stream.
        if last < self.listeners.cursor {
            self.listeners.cursor = 0;
        }
        if last == self.listeners.cursor {
            return Ok(());
        }
        let events: Vec<Event> = self
            .engine
            .simulation
            .mechanics
            .events_after(self.listeners.cursor, None)
            .into_iter()
            .cloned()
            .collect();
        self.listeners.cursor = last;
        let mut requests = Vec::new();
        for event in &events {
            for (filter, listener) in &mut self.listeners.entries {
                if filter.matches(event) {
                    requests.extend(listener(event));
                }
            }
        }
        self.listeners.dispatching = true;
        let mut result = Ok(());
        for request in requests {
            if let Err(error) = self.execute(request) {
                result = Err(error);
                break;
            }
        }
        self.listeners.dispatching = false;
        result
    }
}
