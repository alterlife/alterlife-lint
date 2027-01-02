use std::collections::{HashMap, HashSet};

use tree_sitter::{Node, Tree};

use crate::parsers::{lint_language_for, LintLanguage, ParserKind};

use super::ast_compare::{is_node_equal_modulo_comments, non_comment_children};
use super::binding_scope::{compute_binding_scope, BindingScope};
use super::rename_guards::{
    collect_all_file_identifiers, collect_lexical_outer_identifiers, collect_python_scope_decls,
    collect_rust_macro_names, collect_subtree_identifiers, has_dynamic_scope_lookup,
    is_forbidden_rename_node, is_inside_nested_param_list, is_rename_scope_function,
    is_restricted_rename_identifier, is_rust_pattern_variant_candidate, is_strict_nested_container,
};

pub fn is_pure_local_rename(
    kind: ParserKind,
    before_tree: &Tree,
    before_bytes: &[u8],
    after_tree: &Tree,
    after_bytes: &[u8],
) -> bool {
    let language = lint_language_for(kind);
    let mut state = RenameWalkState {
        kind,
        language,
        before_bytes,
        after_bytes,
        before_file_idents: None,
        saw_rename: false,
    };
    let outer_scopes_valid = is_outer_scope_rename_only(
        before_tree.root_node(),
        after_tree.root_node(),
        before_tree.root_node(),
        &mut state,
    );
    outer_scopes_valid && state.saw_rename
}

struct RenameWalkState<'a> {
    kind: ParserKind,
    language: &'static dyn LintLanguage,
    before_bytes: &'a [u8],
    after_bytes: &'a [u8],
    before_file_idents: Option<HashSet<&'a str>>,
    saw_rename: bool,
}

impl<'a> RenameWalkState<'a> {
    fn file_idents(&mut self, root: Node<'a>) -> &HashSet<&'a str> {
        let bytes = self.before_bytes;
        self.before_file_idents
            .get_or_insert_with(|| collect_all_file_identifiers(root, bytes))
    }
}

fn is_outer_scope_rename_only<'a>(
    before_root: Node<'a>,
    after_root: Node<'a>,
    file_root: Node<'a>,
    state: &mut RenameWalkState<'a>,
) -> bool {
    let mut stack = vec![(before_root, after_root)];
    while let Some((before_node, after_node)) = stack.pop() {
        if before_node.kind() != after_node.kind() {
            return false;
        }
        if is_rename_scope_function(state.kind, before_node.kind()) {
            if !is_function_scope_rename_only(before_node, after_node, file_root, state) {
                return false;
            }
            continue;
        }
        if !is_non_function_pair_equal(before_node, after_node, state, &mut stack) {
            return false;
        }
    }
    true
}

fn is_non_function_pair_equal<'a>(
    before_node: Node<'a>,
    after_node: Node<'a>,
    state: &RenameWalkState<'a>,
    stack: &mut Vec<(Node<'a>, Node<'a>)>,
) -> bool {
    let before_children = non_comment_children(before_node);
    let after_children = non_comment_children(after_node);
    if before_children.len() != after_children.len() {
        return false;
    }
    if before_children.is_empty() {
        if before_node.child_count() > 0 || after_node.child_count() > 0 {
            return true;
        }
        return before_node.utf8_text(state.before_bytes).ok()
            == after_node.utf8_text(state.after_bytes).ok();
    }
    stack.extend(before_children.into_iter().zip(after_children));
    true
}

fn is_function_scope_rename_only<'a>(
    before_fn: Node<'a>,
    after_fn: Node<'a>,
    file_root: Node<'a>,
    state: &mut RenameWalkState<'a>,
) -> bool {
    let Some((before_body, after_body)) = match_function_header(before_fn, after_fn, state) else {
        return false;
    };
    if is_node_equal_modulo_comments(
        before_body,
        state.before_bytes,
        after_body,
        state.after_bytes,
    ) {
        return true;
    }
    let is_valid = is_valid_body_rename(before_body, after_body, file_root, state);
    if is_valid {
        state.saw_rename = true;
    }
    is_valid
}

fn match_function_header<'a>(
    before_fn: Node<'a>,
    after_fn: Node<'a>,
    state: &RenameWalkState<'a>,
) -> Option<(Node<'a>, Node<'a>)> {
    let before_children = non_comment_children(before_fn);
    let after_children = non_comment_children(after_fn);
    if before_children.len() != after_children.len() {
        return None;
    }
    let before_body_id = before_fn.child_by_field_name("body").map(|body| body.id());
    let after_body_id = after_fn.child_by_field_name("body").map(|body| body.id());
    let mut body_pair = None;
    for (before_child, after_child) in before_children.into_iter().zip(after_children) {
        let is_before_body = before_body_id == Some(before_child.id());
        let is_after_body = after_body_id == Some(after_child.id());
        if is_before_body != is_after_body {
            return None;
        }
        if is_before_body {
            body_pair = Some((before_child, after_child));
            continue;
        }
        if !is_node_equal_modulo_comments(
            before_child,
            state.before_bytes,
            after_child,
            state.after_bytes,
        ) {
            return None;
        }
    }
    body_pair
}

struct BodyRenameTracker<'a> {
    body_node: Node<'a>,
    before_to_after: HashMap<&'a str, &'a str>,
    after_to_before: HashMap<&'a str, &'a str>,
    binding_scopes: HashMap<&'a str, Vec<BindingScope>>,
    references: HashMap<&'a str, Vec<(usize, usize)>>,
    forbidden_names: HashSet<&'a str>,
    macro_names: HashSet<String>,
    renamed_pairs: Vec<(&'a str, &'a str)>,
}

impl<'a> BodyRenameTracker<'a> {
    fn new(body_node: Node<'a>) -> Self {
        Self {
            body_node,
            before_to_after: HashMap::new(),
            after_to_before: HashMap::new(),
            binding_scopes: HashMap::new(),
            references: HashMap::new(),
            forbidden_names: HashSet::new(),
            macro_names: HashSet::new(),
            renamed_pairs: Vec::new(),
        }
    }

    fn has_valid_scope_for(&self, name: &str) -> bool {
        let Some(scopes) = self.binding_scopes.get(name) else {
            return false;
        };
        if scopes.is_empty() {
            return false;
        }
        let Some(refs) = self.references.get(name) else {
            return true;
        };
        refs.iter().all(|&(start_byte, end_byte)| {
            scopes
                .iter()
                .any(|scope| scope.is_reference_covered(start_byte, end_byte))
        })
    }

    fn can_record_pair(&mut self, before_name: &'a str, after_name: &'a str) -> bool {
        if let Some(&mapped) = self.before_to_after.get(before_name) {
            if mapped != after_name {
                return false;
            }
        } else {
            self.before_to_after.insert(before_name, after_name);
        }
        if let Some(&mapped) = self.after_to_before.get(after_name) {
            if mapped != before_name {
                return false;
            }
        } else {
            self.after_to_before.insert(after_name, before_name);
        }
        if before_name != after_name {
            self.renamed_pairs.push((before_name, after_name));
        }
        true
    }
}

fn is_valid_body_rename<'a>(
    before_body: Node<'a>,
    after_body: Node<'a>,
    file_root: Node<'a>,
    state: &mut RenameWalkState<'a>,
) -> bool {
    if has_dynamic_scope_lookup(state.kind, before_body, state.before_bytes) {
        return false;
    }
    let mut tracker = BodyRenameTracker::new(before_body);
    collect_lexical_outer_identifiers(
        file_root,
        before_body,
        state.kind,
        state.before_bytes,
        &mut tracker.forbidden_names,
    );
    if state.kind == ParserKind::Python {
        collect_python_scope_decls(
            before_body,
            state.before_bytes,
            &mut tracker.forbidden_names,
        );
    }
    if !is_body_pair_valid(before_body, after_body, state, &mut tracker) {
        return false;
    }
    if tracker.renamed_pairs.is_empty() {
        return false;
    }
    let kind = state.kind;
    let file_idents = state.file_idents(file_root);
    tracker
        .renamed_pairs
        .iter()
        .all(|&(before_name, after_name)| {
            tracker.has_valid_scope_for(before_name)
                && !tracker.forbidden_names.contains(before_name)
                && !tracker.macro_names.contains(before_name)
                && !tracker.macro_names.contains(after_name)
                && !is_restricted_rename_identifier(kind, before_name)
                && !is_restricted_rename_identifier(kind, after_name)
                && !file_idents.contains(after_name)
        })
}

enum StrictSubtreeOutcome {
    NotApplicable,
    Matched,
    Mismatch,
}

fn is_body_pair_valid<'a>(
    before_body: Node<'a>,
    after_body: Node<'a>,
    state: &RenameWalkState<'a>,
    tracker: &mut BodyRenameTracker<'a>,
) -> bool {
    let mut stack = vec![(before_body, after_body)];
    while let Some((before_node, after_node)) = stack.pop() {
        if before_node.kind() != after_node.kind() {
            return false;
        }
        match check_strict_subtree(before_node, after_node, state, tracker) {
            StrictSubtreeOutcome::Matched => continue,
            StrictSubtreeOutcome::Mismatch => return false,
            StrictSubtreeOutcome::NotApplicable => {}
        }
        if !is_body_node_valid(before_node, after_node, state, tracker, &mut stack) {
            return false;
        }
    }
    true
}

fn check_strict_subtree<'a>(
    before_node: Node<'a>,
    after_node: Node<'a>,
    state: &RenameWalkState<'a>,
    tracker: &mut BodyRenameTracker<'a>,
) -> StrictSubtreeOutcome {
    let is_rust_macro = state.kind == ParserKind::Rust && before_node.kind() == "macro_invocation";
    if !is_rust_macro && !is_strict_nested_container(before_node.kind()) {
        return StrictSubtreeOutcome::NotApplicable;
    }
    if !is_node_equal_modulo_comments(
        before_node,
        state.before_bytes,
        after_node,
        state.after_bytes,
    ) {
        return StrictSubtreeOutcome::Mismatch;
    }
    if is_rust_macro {
        collect_rust_macro_names(before_node, state.before_bytes, &mut tracker.macro_names);
    } else {
        collect_subtree_identifiers(
            before_node,
            state.before_bytes,
            &mut tracker.forbidden_names,
        );
    }
    StrictSubtreeOutcome::Matched
}

fn is_body_node_valid<'a>(
    before_node: Node<'a>,
    after_node: Node<'a>,
    state: &RenameWalkState<'a>,
    tracker: &mut BodyRenameTracker<'a>,
    stack: &mut Vec<(Node<'a>, Node<'a>)>,
) -> bool {
    let before_children = non_comment_children(before_node);
    let after_children = non_comment_children(after_node);
    if before_children.len() != after_children.len() {
        return false;
    }
    if before_children.is_empty() {
        return is_body_leaf_valid(before_node, after_node, state, tracker);
    }
    stack.extend(before_children.into_iter().zip(after_children));
    true
}

fn is_body_leaf_valid<'a>(
    before_node: Node<'a>,
    after_node: Node<'a>,
    state: &RenameWalkState<'a>,
    tracker: &mut BodyRenameTracker<'a>,
) -> bool {
    if before_node.child_count() > 0 || after_node.child_count() > 0 {
        return true;
    }
    let Ok(before_text) = before_node.utf8_text(state.before_bytes) else {
        return false;
    };
    let Ok(after_text) = after_node.utf8_text(state.after_bytes) else {
        return false;
    };
    if is_forbidden_rename_node(state.kind, before_node) {
        if before_text != after_text {
            return false;
        }
        tracker.forbidden_names.insert(before_text);
        return true;
    }
    if before_node.kind() != "identifier" {
        return before_text == after_text;
    }
    is_body_identifier_valid(before_node, before_text, after_text, state, tracker)
}

fn is_body_identifier_valid<'a>(
    before_node: Node<'a>,
    before_text: &'a str,
    after_text: &'a str,
    state: &RenameWalkState<'a>,
    tracker: &mut BodyRenameTracker<'a>,
) -> bool {
    let Some(parent) = before_node.parent() else {
        tracker
            .references
            .entry(before_text)
            .or_default()
            .push((before_node.start_byte(), before_node.end_byte()));
        return tracker.can_record_pair(before_text, after_text);
    };
    if state.language.is_local_var_binding(before_node, parent) {
        if is_rust_pattern_variant_candidate(state.kind, before_node, after_text)
            && before_text != after_text
        {
            return false;
        }
        if !is_rust_pattern_variant_candidate(state.kind, before_node, before_text) {
            if let Some(scope) = compute_binding_scope(state.kind, before_node, tracker.body_node) {
                tracker
                    .binding_scopes
                    .entry(before_text)
                    .or_default()
                    .push(scope);
            }
        }
        return tracker.can_record_pair(before_text, after_text);
    }
    if state.language.is_binding_identifier(before_node, parent)
        || is_inside_nested_param_list(before_node)
    {
        if before_text != after_text {
            return false;
        }
        tracker.forbidden_names.insert(before_text);
        return true;
    }
    tracker
        .references
        .entry(before_text)
        .or_default()
        .push((before_node.start_byte(), before_node.end_byte()));
    tracker.can_record_pair(before_text, after_text)
}

#[cfg(test)]
#[path = "local_rename_tests.rs"]
mod tests;
