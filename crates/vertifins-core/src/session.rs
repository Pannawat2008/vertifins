use serde::{Deserialize, Serialize};

use crate::config::{FinGlobalConfig, PrinterConfig};
use crate::fin_builder::FinPlacement;
use crate::mesh::TransformPose;

pub const SESSION_VERSION: u32 = 1;
pub const MAX_HISTORY: usize = 50;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VertiFinsSession {
    pub version: u32,
    pub model_name: String,
    pub pose: TransformPose,
    pub printer: PrinterConfig,
    pub fin_config: FinGlobalConfig,
    pub placements: Vec<FinPlacement>,
    pub next_fin_id: u64,
}

impl Default for VertiFinsSession {
    fn default() -> Self {
        Self {
            version: SESSION_VERSION,
            model_name: "model".into(),
            pose: TransformPose::default(),
            printer: PrinterConfig::default(),
            fin_config: FinGlobalConfig::default(),
            placements: Vec::new(),
            next_fin_id: 1,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct HistoryStack {
    undo: Vec<VertiFinsSession>,
    redo: Vec<VertiFinsSession>,
}

impl HistoryStack {
    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }

    pub fn push(&mut self, snapshot: VertiFinsSession) {
        if self.undo.len() >= MAX_HISTORY {
            self.undo.remove(0);
        }
        self.undo.push(snapshot);
        self.redo.clear();
    }

    pub fn undo(&mut self, current: VertiFinsSession) -> Option<VertiFinsSession> {
        let prev = self.undo.pop()?;
        self.redo.push(current);
        Some(prev)
    }

    pub fn redo(&mut self, current: VertiFinsSession) -> Option<VertiFinsSession> {
        let next = self.redo.pop()?;
        self.undo.push(current);
        Some(next)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}
