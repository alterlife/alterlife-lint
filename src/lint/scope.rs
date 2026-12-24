use std::collections::HashSet;

use crate::languages::BindingSite;
use crate::lint::{LintSession, SourcePos};

struct ScopeEntry {
    site: BindingSite,
    used: bool,
}

struct ScopeFrame {
    emit_unused: bool,
    entries: Vec<ScopeEntry>,
}

pub(super) struct ScopeTracker {
    frames: Vec<ScopeFrame>,
    allows_shadowing: bool,
    excluded: HashSet<String>,
}

impl ScopeTracker {
    pub(super) fn new(allows_shadowing: bool, excluded: Vec<String>) -> Self {
        Self {
            frames: Vec::new(),
            allows_shadowing,
            excluded: excluded.into_iter().collect(),
        }
    }

    pub(super) fn push_frame(&mut self, emit_unused: bool) {
        self.frames.push(ScopeFrame {
            emit_unused,
            entries: Vec::new(),
        });
    }

    pub(super) fn declare(&mut self, site: BindingSite) {
        if self.excluded.contains(&site.name) {
            return;
        }
        let Some(frame) = self.frames.last_mut() else {
            return;
        };
        if !self.allows_shadowing && frame.entries.iter().any(|item| item.site.name == site.name) {
            return;
        }
        frame.entries.push(ScopeEntry { site, used: false });
    }

    pub(super) fn mark_used(&mut self, name: &str) {
        for frame in self.frames.iter_mut().rev() {
            if let Some(entry) = frame
                .entries
                .iter_mut()
                .rev()
                .find(|entry| entry.site.name == name)
            {
                entry.used = true;
                return;
            }
        }
    }

    pub(super) fn pop_frame(&mut self, line_offset: usize, session: &mut LintSession<'_>) {
        let Some(frame) = self.frames.pop() else {
            return;
        };
        if !frame.emit_unused {
            return;
        }
        for entry in frame.entries {
            if !entry.used {
                session.emit(
                    SourcePos {
                        line: entry.site.line + line_offset,
                        column: entry.site.column,
                    },
                    "unused-local",
                    format!("Local binding '{}' is never read", entry.site.name),
                );
            }
        }
    }
}
