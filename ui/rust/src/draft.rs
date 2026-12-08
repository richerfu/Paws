#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DraftDecision {
    Unchanged,
    Reload,
    Conflict,
}

/// Telemetry does not change configRevision. Only a new persisted revision can
/// reload a pristine draft or conflict with edits the user has made.
pub fn draft_decision(
    baseline_revision: u64,
    incoming_revision: u64,
    dirty: bool,
) -> DraftDecision {
    if incoming_revision == baseline_revision {
        return DraftDecision::Unchanged;
    }
    if dirty {
        DraftDecision::Conflict
    } else {
        DraftDecision::Reload
    }
}

/// A save receipt may clear only the edits that were actually submitted.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct DraftEdits {
    generation: u64,
}

impl DraftEdits {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn edit(&mut self) {
        self.generation += 1;
    }

    pub fn ticket(&self) -> u64 {
        self.generation
    }

    pub fn unchanged_since(&self, ticket: u64) -> bool {
        self.generation == ticket
    }
}
