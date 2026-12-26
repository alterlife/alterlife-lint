pub(super) const VAGUE_IDENTIFIERS: &[&str] = &[
    "data", "result", "item", "val", "tmp", "obj", "info", "stuff", "misc", "ret", "res", "arr",
    "str", "num", "cb", "el", "mgr",
];

pub(super) const ABBREVIATED_IDENTIFIERS: &[&str] = &[
    "diag", "diags", "cfg", "ctx", "msg", "pos", "src", "err", "opt", "alt", "cons", "stmt",
    "stmts", "cond", "blk", "cand", "pat", "kw", "ch", "cp", "rel", "mac", "seg", "sym", "imp",
    "sess", "attr", "comp", "dir", "ext", "cat", "txt", "req", "resp", "env", "cur", "prev",
    "recv", "expr", "decl", "arg", "args", "cnt", "idx", "buf",
];

pub(super) const ALLOWED_SINGLE_LETTER_IDS: &[&str] = &["_"];
pub(super) const LOOP_REVIEW_SINGLE_LETTER_IDS: &[&str] = &["i", "j", "k"];

pub(super) const VAGUE_FUNCTION_EXACT: &[&str] = &[
    "handle",
    "process",
    "manage",
    "helper",
    "helpers",
    "util",
    "utils",
    "misc",
    "do_work",
    "run_helper",
];

pub(super) const VAGUE_FUNCTION_PREFIXES: &[&str] = &[
    "handle_", "process_", "manage_", "do_", "helper_", "util_", "misc_",
];

pub(super) const VAGUE_CAMEL_PREFIXES: &[&str] =
    &["handle", "process", "manage", "do", "helper", "util"];

pub(super) const BOOL_PREDICATE_PREFIXES: &[&str] = &[
    "is", "has", "can", "should", "needs", "allows", "contains", "matches", "supports", "exists",
    "equals", "starts", "ends", "validate", "check", "verify", "test", "in", "looks",
];

pub(super) const TRANSITION_PREFIXES: &[&str] = &[
    "old_", "v2_", "temp_", "tmp_", "legacy_", "compat_", "patch_",
];

pub(super) const TICKET_TEST_MARKERS: &[&str] = &["issue", "bug", "ticket", "pr", "gh", "jira"];
