use std::collections::HashSet;

use crate::lint::{LintSession, SourcePos};
use crate::parsers::BindingSite;

struct ScopeEntry {
    site: BindingSite,
    used: bool,
}

struct ScopeFrame {
    emit_unused: bool,
    is_function_boundary: bool,
    entries: Vec<ScopeEntry>,
    deferred_refs: Vec<String>,
    excluded: HashSet<String>,
}

pub(super) struct ScopeTracker {
    frames: Vec<ScopeFrame>,
    allows_shadowing: bool,
    allows_forward_captures: bool,
}

impl ScopeTracker {
    pub(super) fn new(allows_shadowing: bool, allows_forward_captures: bool) -> Self {
        Self {
            frames: Vec::new(),
            allows_shadowing,
            allows_forward_captures,
        }
    }

    pub(super) fn push_block_frame(&mut self) {
        let emit_unused = self.frames.last().is_some_and(|frame| frame.emit_unused);
        self.frames.push(ScopeFrame {
            emit_unused,
            is_function_boundary: false,
            entries: Vec::new(),
            deferred_refs: Vec::new(),
            excluded: HashSet::new(),
        });
    }

    pub(super) fn push_frame_with_excluded(&mut self, emit_unused: bool, excluded: Vec<String>) {
        self.frames.push(ScopeFrame {
            emit_unused,
            is_function_boundary: true,
            entries: Vec::new(),
            deferred_refs: Vec::new(),
            excluded: excluded.into_iter().collect(),
        });
    }

    pub(super) fn declare(&mut self, site: BindingSite) {
        let frame_index = self.frames.len().saturating_sub(1);
        self.declare_at(frame_index, site, self.allows_shadowing);
    }

    pub(super) fn declare_in_function(&mut self, site: BindingSite) {
        let function_frame_index = self.nested_fn_boundary();
        self.declare_at(function_frame_index, site, false);
    }

    fn declare_at(&mut self, frame_index: usize, site: BindingSite, allow_shadowing: bool) {
        let Some(frame) = self.frames.get_mut(frame_index) else {
            return;
        };
        if frame.excluded.contains(&site.name) {
            return;
        }
        if !allow_shadowing
            && frame
                .entries
                .iter()
                .any(|entry| entry.site.name == site.name)
        {
            return;
        }
        frame.entries.push(ScopeEntry { site, used: false });
    }

    pub(super) fn mark_used(&mut self, name: &str) {
        let stop_at = if self.allows_forward_captures {
            self.nested_fn_boundary()
        } else {
            0
        };
        for frame in self.frames[stop_at..].iter_mut().rev() {
            if let Some(entry_index) = find_entry_index(&frame.entries, name) {
                frame.entries[entry_index].used = true;
                return;
            }
        }
        if stop_at > 0 {
            if let Some(frame) = self.frames.get_mut(stop_at) {
                frame.deferred_refs.push(name.to_string());
            }
        }
    }

    fn nested_fn_boundary(&self) -> usize {
        self.frames
            .iter()
            .rposition(|frame| frame.is_function_boundary && !frame.emit_unused)
            .unwrap_or(0)
    }

    pub(super) fn pop_frame(&mut self, line_offset: usize, session: &mut LintSession<'_>) {
        let Some(mut frame) = self.frames.pop() else {
            return;
        };
        let mut unresolved = Vec::new();
        for name in frame.deferred_refs {
            if let Some(entry_index) = find_entry_index(&frame.entries, &name) {
                frame.entries[entry_index].used = true;
            } else {
                unresolved.push(name);
            }
        }
        if !unresolved.is_empty() {
            if let Some(parent) = self.frames.last_mut() {
                parent.deferred_refs.extend(unresolved);
            }
        }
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
                    "hygiene/unused-local",
                    format!("Local binding '{}' is never read", entry.site.name),
                );
            }
        }
    }
}

fn find_entry_index(entries: &[ScopeEntry], name: &str) -> Option<usize> {
    entries.iter().rposition(|entry| entry.site.name == name)
}
