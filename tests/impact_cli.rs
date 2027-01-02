use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn bin_path() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_alterlife-lint"))
}

fn init_git_repo(name: &str) -> PathBuf {
    let directory = std::env::temp_dir().join(format!("alterlife-lint-impact-{name}"));
    let _ = fs::remove_dir_all(&directory);
    fs::create_dir_all(&directory).unwrap();
    run_git(&directory, &["init"]);
    run_git(&directory, &["config", "user.name", "Test Author"]);
    run_git(&directory, &["config", "user.email", "test@example.com"]);
    directory
}

fn run_git(repo: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(arguments)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {arguments:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn write_repo_file(repo: &Path, relative: &str, contents: &[u8]) {
    let full = repo.join(relative);
    if let Some(parent) = full.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(full, contents).unwrap();
}

fn commit_all(repo: &Path, label: &str) -> String {
    run_git(repo, &["add", "-A"]);
    run_git(repo, &["commit", "-m", label]);
    run_git(repo, &["rev-parse", "HEAD"])
}

fn run_impact_json(repo: &Path, arguments: &[&str]) -> serde_json::Value {
    let mut command = Command::new(bin_path());
    command.args(["impact", "--root"]).arg(repo);
    command.args(arguments);
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "impact failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn ignores_comment_formatting_and_local_rename_edits_across_languages() {
    let repo = init_git_repo("non-semantic");
    write_repo_file(
        &repo,
        "src/auth.py",
        b"def verify_token(raw: str) -> bool:\n    cleaned = raw.strip()\n    return len(cleaned) > 0\n",
    );
    write_repo_file(
        &repo,
        "src/fmt.ts",
        b"export function formatLabel(input: string): string {\n  const trimmed = input.trim();\n  return trimmed;\n}\n",
    );
    write_repo_file(
        &repo,
        "src/lib.rs",
        b"pub fn score(limit: usize) -> usize {\n    let total = limit + 1;\n    total\n}\n",
    );
    write_repo_file(
        &repo,
        "pages/home.astro",
        b"---\nconst greeting = \"hi\";\n---\n<h1>{greeting}</h1>\n",
    );
    let base = commit_all(&repo, "initial");

    write_repo_file(
        &repo,
        "src/auth.py",
        b"# Added comment\ndef verify_token(raw: str) -> bool:\n    normalized = raw.strip()\n    return len(normalized) > 0\n",
    );
    write_repo_file(
        &repo,
        "src/fmt.ts",
        b"// Formatting and comment only\nexport function formatLabel(\n  input: string,\n): string {\n  const trimmed = input.trim();\n  return trimmed;\n}\n",
    );
    write_repo_file(
        &repo,
        "src/lib.rs",
        b"/// Doc comment added\npub fn score(limit: usize) -> usize {\n    let summed = limit + 1;\n    summed\n}\n",
    );
    write_repo_file(
        &repo,
        "pages/home.astro",
        b"---\n// Comment inside frontmatter\nconst greeting = \"hi\";\n---\n<h1>{greeting}</h1>\n",
    );
    let head = commit_all(&repo, "non-semantic edits");

    let report = run_impact_json(&repo, &["--base", &base, "--head", &head]);
    assert_eq!(report["base"], base);
    assert_eq!(report["head"], head);
    assert_eq!(report["uncommitted"], false);
    assert_eq!(report["changed_symbols"].as_array().unwrap().len(), 0);
    assert_eq!(report["impacted_files"].as_array().unwrap().len(), 0);
    assert_eq!(report["off_diff_callers"].as_array().unwrap().len(), 0);
    assert_eq!(
        report["non_impacted_files"],
        serde_json::json!([
            { "path": "pages/home.astro", "reason": "comments_or_formatting" },
            { "path": "src/auth.py", "reason": "local_rename" },
            { "path": "src/fmt.ts", "reason": "comments_or_formatting" },
            { "path": "src/lib.rs", "reason": "local_rename" }
        ])
    );

    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn filters_off_diff_callers_by_changed_symbol_and_whole_module_refs() {
    let repo = init_git_repo("symbol-callers");
    write_repo_file(
        &repo,
        "src/auth.py",
        b"def verify_token(raw):\n    return raw == 'ok'\n\ndef format_error(code):\n    return str(code)\n",
    );
    write_repo_file(
        &repo,
        "src/api.py",
        b"from src.auth import verify_token\nverify_token('ok')\n",
    );
    write_repo_file(
        &repo,
        "src/errors.py",
        b"from src.auth import format_error\nformat_error(401)\n",
    );
    write_repo_file(
        &repo,
        "src/ns_used.py",
        b"import src.auth\nsrc.auth.verify_token('ok')\n",
    );
    write_repo_file(
        &repo,
        "src/ns_unused.py",
        b"import src.auth\nsrc.auth.format_error(401)\n",
    );
    let base = commit_all(&repo, "initial");

    write_repo_file(
        &repo,
        "src/auth.py",
        b"def verify_token(raw):\n    return raw == 'valid'\n\ndef format_error(code):\n    return str(code)\n",
    );
    let head = commit_all(&repo, "update verify_token");

    let report = run_impact_json(&repo, &["--base", &base, "--head", &head]);
    assert_eq!(
        report["changed_symbols"],
        serde_json::json!([
            { "path": "src/auth.py", "name": "verify_token", "kind": "function", "line": 1, "in_tests": false }
        ])
    );
    assert_eq!(
        report["impacted_files"],
        serde_json::json!([
            { "path": "src/api.py", "role": "caller", "reason": "imports_changed_symbol", "is_test": false },
            { "path": "src/auth.py", "role": "modified", "reason": "ast_changed", "is_test": false },
            { "path": "src/ns_used.py", "role": "caller", "reason": "imports_changed_symbol", "is_test": false }
        ])
    );
    assert_eq!(report["off_diff_callers"].as_array().unwrap().len(), 2);

    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn tracks_rust_impl_callers_and_inline_cfg_test_modules() {
    let repo = init_git_repo("rust-inline-tests");
    write_repo_file(
        &repo,
        "Cargo.toml",
        b"[package]\nname = \"sample\"\nversion = \"0.1.0\"\n",
    );
    write_repo_file(&repo, "src/lib.rs", b"pub mod auth;\npub mod client;\n");
    write_repo_file(
        &repo,
        "src/auth.rs",
        b"pub struct Guard;\nimpl Guard {\n    pub fn check(&self) -> bool { true }\n}\npub struct Other;\n#[cfg(test)]\nmod tests {\n    use super::*;\n    #[test]\n    fn checks_guard() { assert!(Guard.check()); }\n}\n",
    );
    write_repo_file(
        &repo,
        "src/client.rs",
        b"use crate::auth::Guard;\npub fn run() -> bool { Guard.check() }\n",
    );
    write_repo_file(
        &repo,
        "src/other_client.rs",
        b"use crate::auth::Other;\npub fn hold() -> Other { Other }\n",
    );
    let base = commit_all(&repo, "initial");

    write_repo_file(
        &repo,
        "src/auth.rs",
        b"pub struct Guard;\nimpl Guard {\n    pub fn check(&self) -> bool { true }\n}\npub struct Other;\n#[cfg(test)]\nmod tests {\n    use super::*;\n    #[test]\n    fn checks_guard() { assert_eq!(Guard.check(), true); }\n}\n",
    );
    let test_only_commit = commit_all(&repo, "edit cfg test only");

    let test_only = run_impact_json(&repo, &["--base", &base, "--head", &test_only_commit]);
    assert_eq!(
        test_only["impacted_files"],
        serde_json::json!([
            { "path": "src/auth.rs", "role": "modified", "reason": "ast_changed", "is_test": true }
        ])
    );
    assert_eq!(test_only["off_diff_callers"].as_array().unwrap().len(), 0);
    assert_eq!(test_only["changed_symbols"][0]["in_tests"], true);

    write_repo_file(
        &repo,
        "src/auth.rs",
        b"pub struct Guard;\nimpl Guard {\n    pub fn check(&self) -> bool { false }\n}\npub struct Other;\n#[cfg(test)]\nmod tests {\n    use super::*;\n    #[test]\n    fn checks_guard() { assert_eq!(Guard.check(), true); }\n}\n",
    );
    let impl_commit = commit_all(&repo, "edit impl method");

    let impl_report = run_impact_json(
        &repo,
        &["--base", &test_only_commit, "--head", &impl_commit],
    );
    assert_eq!(
        impl_report["impacted_files"],
        serde_json::json!([
            { "path": "src/auth.rs", "role": "modified", "reason": "ast_changed", "is_test": false },
            { "path": "src/client.rs", "role": "caller", "reason": "imports_changed_symbol", "is_test": false }
        ])
    );

    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn applies_test_globs_config_overrides_and_surfaces_prod_callers_of_test_helpers() {
    let repo = init_git_repo("test-globs");
    write_repo_file(
        &repo,
        "alterlife-lint.toml",
        b"[[config]]\nfiles = [\"spec_helpers/**\"]\ntest_scope = true\n",
    );
    write_repo_file(
        &repo,
        "src/__tests__/suite.ts",
        b"export const count = 1;\n",
    );
    write_repo_file(&repo, "pkg/auth_test.go", b"package pkg\n");
    write_repo_file(
        &repo,
        "spec_helpers/fixture.py",
        b"def build_user():\n    return 'a'\n",
    );
    write_repo_file(
        &repo,
        "src/prod_bad.py",
        b"from spec_helpers.fixture import build_user\nbuild_user()\n",
    );
    let base = commit_all(&repo, "initial");

    write_repo_file(
        &repo,
        "src/__tests__/suite.ts",
        b"export const count = 2;\n",
    );
    write_repo_file(&repo, "pkg/auth_test.go", b"package pkg\n// edited\n");
    write_repo_file(
        &repo,
        "spec_helpers/fixture.py",
        b"def build_user():\n    return 'b'\n",
    );
    let head = commit_all(&repo, "edit tests");

    let report = run_impact_json(&repo, &["--base", &base, "--head", &head]);
    assert_eq!(
        report["impacted_files"],
        serde_json::json!([
            { "path": "pkg/auth_test.go", "role": "modified", "reason": "unsupported_file", "is_test": true },
            { "path": "spec_helpers/fixture.py", "role": "modified", "reason": "ast_changed", "is_test": true },
            { "path": "src/__tests__/suite.ts", "role": "modified", "reason": "ast_changed", "is_test": true },
            { "path": "src/prod_bad.py", "role": "caller", "reason": "imports_changed_symbol", "is_test": false }
        ])
    );

    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn resolves_importers_for_deleted_and_renamed_files_and_fails_closed() {
    let repo = init_git_repo("delete-rename");
    write_repo_file(&repo, "src/legacy.py", b"def run_old():\n    return 1\n");
    write_repo_file(
        &repo,
        "src/caller_deleted.py",
        b"from src.legacy import run_old\nrun_old()\n",
    );
    write_repo_file(&repo, "src/move_me.py", b"def keep():\n    return 2\n");
    write_repo_file(
        &repo,
        "src/caller_moved.py",
        b"from src.move_me import keep\nkeep()\n",
    );
    let base = commit_all(&repo, "initial");

    fs::remove_file(repo.join("src/legacy.py")).unwrap();
    fs::create_dir_all(repo.join("tests")).unwrap();
    fs::rename(repo.join("src/move_me.py"), repo.join("tests/moved.py")).unwrap();
    let head = commit_all(&repo, "delete and rename");

    let report = run_impact_json(&repo, &["--base", &base, "--head", &head]);
    assert_eq!(
        report["impacted_files"],
        serde_json::json!([
            { "path": "src/caller_deleted.py", "role": "caller", "reason": "imports_modified_file", "is_test": false },
            { "path": "src/caller_moved.py", "role": "caller", "reason": "imports_modified_file", "is_test": false },
            { "path": "src/legacy.py", "role": "modified", "reason": "file_structure", "is_test": false },
            { "path": "tests/moved.py", "role": "modified", "reason": "file_structure", "is_test": false }
        ])
    );

    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn fails_closed_on_binary_mode_parse_error_markup_unsupported_and_uncommitted() {
    let repo = init_git_repo("fail-closed-modes");
    write_repo_file(&repo, "src/script.py", b"def ping():\n    return 1\n");
    write_repo_file(&repo, "src/broken.py", b"def ok():\n    return 1\n");
    write_repo_file(&repo, "assets/blob.bin", &[0_u8, 1, 2, 3]);
    write_repo_file(
        &repo,
        "pages/view.astro",
        b"---\nconst a = 1;\n---\n<p>a</p>\n",
    );
    write_repo_file(&repo, "docs/notes.md", b"# Hello\n");
    let base = commit_all(&repo, "initial");

    write_repo_file(&repo, "src/broken.py", b"def ok(:\n");
    write_repo_file(&repo, "assets/blob.bin", &[0_u8, 9, 8, 7]);
    write_repo_file(
        &repo,
        "pages/view.astro",
        b"---\nconst a = 1;\n---\n<p>b</p>\n",
    );
    write_repo_file(&repo, "docs/notes.md", b"# Changed\n");
    run_git(&repo, &["add", "-A"]);
    run_git(&repo, &["update-index", "--chmod=+x", "src/script.py"]);
    run_git(&repo, &["commit", "-m", "fail closed changes"]);
    run_git(&repo, &["checkout", "--", "src/script.py"]);
    let head = run_git(&repo, &["rev-parse", "HEAD"]);

    let committed = run_impact_json(&repo, &["--base", &base, "--head", &head]);
    assert_eq!(
        committed["impacted_files"],
        serde_json::json!([
            { "path": "assets/blob.bin", "role": "modified", "reason": "binary_file", "is_test": false },
            { "path": "docs/notes.md", "role": "modified", "reason": "unsupported_file", "is_test": false },
            { "path": "pages/view.astro", "role": "modified", "reason": "ast_changed", "is_test": false },
            { "path": "src/broken.py", "role": "modified", "reason": "parse_error", "is_test": false },
            { "path": "src/script.py", "role": "modified", "reason": "mode_changed", "is_test": false }
        ])
    );

    write_repo_file(&repo, "src/untracked.py", b"def added():\n    return 1\n");
    let uncommitted = run_impact_json(&repo, &["--base", &head, "--uncommitted"]);
    assert_eq!(uncommitted["head"], serde_json::Value::Null);
    assert_eq!(uncommitted["uncommitted"], true);
    assert_eq!(
        uncommitted["impacted_files"],
        serde_json::json!([
            { "path": "src/untracked.py", "role": "modified", "reason": "file_structure", "is_test": false }
        ])
    );

    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn fails_closed_on_default_export_and_wildcard_reexport_and_symlinks() {
    let repo = init_git_repo("reexport-symlink");
    write_repo_file(
        &repo,
        "src/widget.ts",
        b"export default function buildWidget() { return 1; }\nexport function extra() { return 2; }\n",
    );
    write_repo_file(
        &repo,
        "src/consumer.ts",
        b"import customWidget from './widget';\nexport const rendered = customWidget();\n",
    );
    write_repo_file(&repo, "src/barrel.ts", b"export * from './widget';\n");
    let base = commit_all(&repo, "initial");

    write_repo_file(
        &repo,
        "src/widget.ts",
        b"export default function buildWidget() { return 2; }\nexport function extra() { return 2; }\n",
    );
    #[cfg(unix)]
    std::os::unix::fs::symlink("src/widget.ts", repo.join("src/link.ts")).unwrap();
    let head = commit_all(&repo, "default export and symlink");

    let report = run_impact_json(&repo, &["--base", &base, "--head", &head]);
    let impacted = report["impacted_files"].as_array().unwrap();
    assert!(impacted
        .iter()
        .any(|entry| entry["path"] == "src/consumer.ts" && entry["role"] == "caller"));
    assert!(impacted
        .iter()
        .any(|entry| entry["path"] == "src/barrel.ts" && entry["role"] == "caller"));
    #[cfg(unix)]
    assert!(impacted
        .iter()
        .any(|entry| entry["path"] == "src/link.ts" && entry["reason"] == "non_regular_file"));

    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn exits_two_for_invalid_git_refs_non_git_root_and_conflicting_flags() {
    let repo = init_git_repo("invalid-args");
    write_repo_file(&repo, "src/a.py", b"def run():\n    return 1\n");
    let base = commit_all(&repo, "initial");

    let bad_base = Command::new(bin_path())
        .args(["impact", "--root"])
        .arg(&repo)
        .args(["--base", "nonexistent-ref-xyz"])
        .output()
        .unwrap();
    assert_eq!(bad_base.status.code(), Some(2));

    let bad_head = Command::new(bin_path())
        .args(["impact", "--root"])
        .arg(&repo)
        .args(["--base", &base, "--head", "nonexistent-head"])
        .output()
        .unwrap();
    assert_eq!(bad_head.status.code(), Some(2));

    let conflicting = Command::new(bin_path())
        .args(["impact", "--root"])
        .arg(&repo)
        .args(["--base", &base, "--head", &base, "--uncommitted"])
        .output()
        .unwrap();
    assert_eq!(conflicting.status.code(), Some(2));

    let non_git = std::env::temp_dir().join("alterlife-lint-impact-non-git");
    let _ = fs::remove_dir_all(&non_git);
    fs::create_dir_all(&non_git).unwrap();
    let outside_git = Command::new(bin_path())
        .args(["impact", "--root"])
        .arg(&non_git)
        .args(["--base", "HEAD"])
        .output()
        .unwrap();
    assert_eq!(outside_git.status.code(), Some(2));

    let _ = fs::remove_dir_all(&repo);
    let _ = fs::remove_dir_all(&non_git);
}

#[test]
fn scopes_diff_to_subdirectory_root_and_flags_module_level_edits() {
    let repo = init_git_repo("subdir-root-module");
    write_repo_file(&repo, "outside.py", b"def outside():\n    return 1\n");
    write_repo_file(
        &repo,
        "pkg/src/cfg.py",
        b"LIMIT = 10\ndef get_limit():\n    return LIMIT\n",
    );
    write_repo_file(
        &repo,
        "pkg/src/user.py",
        b"from src.cfg import get_limit\nget_limit()\n",
    );
    let base = commit_all(&repo, "initial");

    write_repo_file(&repo, "outside.py", b"def outside():\n    return 2\n");
    write_repo_file(
        &repo,
        "pkg/src/cfg.py",
        b"LIMIT = 20\ndef get_limit():\n    return LIMIT\n",
    );
    let head = commit_all(&repo, "module const edit");

    let report = run_impact_json(&repo.join("pkg"), &["--base", &base, "--head", &head]);
    assert_eq!(
        report["impacted_files"],
        serde_json::json!([
            { "path": "src/cfg.py", "role": "modified", "reason": "ast_changed", "is_test": false },
            { "path": "src/user.py", "role": "caller", "reason": "imports_modified_file", "is_test": false }
        ])
    );

    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn ignores_svelte_script_comments_and_flags_script_dialect_changes_as_ast_changed() {
    let repo = init_git_repo("svelte-scripts");
    write_repo_file(
        &repo,
        "ui/Modal.svelte",
        b"<script lang=\"ts\">\nconst label = 'ok';\n</script>\n<div>{label}</div>\n",
    );
    write_repo_file(
        &repo,
        "ui/View.svelte",
        b"<script>\nconst count = 1;\n</script>\n<p>{count}</p>\n",
    );
    let base = commit_all(&repo, "initial");

    write_repo_file(
        &repo,
        "ui/Modal.svelte",
        b"<script lang=\"ts\">\n// comment only\nconst label = 'ok';\n</script>\n<div>{label}</div>\n",
    );
    write_repo_file(
        &repo,
        "ui/View.svelte",
        b"<script lang=\"ts\">\nconst count: number = 1;\n</script>\n<p>{count}</p>\n",
    );
    let head = commit_all(&repo, "svelte comment and dialect switch");

    let report = run_impact_json(&repo, &["--base", &base, "--head", &head]);
    assert_eq!(
        report["non_impacted_files"],
        serde_json::json!([
            { "path": "ui/Modal.svelte", "reason": "comments_or_formatting" }
        ])
    );
    assert_eq!(
        report["impacted_files"],
        serde_json::json!([
            { "path": "ui/View.svelte", "role": "modified", "reason": "ast_changed", "is_test": false }
        ])
    );

    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn detects_module_imports_export_aliases_and_comment_edited_callers() {
    let repo = init_git_repo("module-and-aliases");
    write_repo_file(
        &repo,
        "pkg/auth.py",
        b"def verify_token(raw):\n    return raw == 'ok'\n",
    );
    write_repo_file(
        &repo,
        "pkg/caller.py",
        b"from . import auth\nauth.verify_token('ok')\n",
    );
    write_repo_file(
        &repo,
        "src/card.ts",
        b"const Card = () => 1;\nfunction internal() { return 2; }\nexport { internal as publicApi };\nexport default Card;\n",
    );
    write_repo_file(
        &repo,
        "src/use_alias.ts",
        b"import { publicApi } from './card';\nexport const aliasVal = publicApi();\n",
    );
    write_repo_file(
        &repo,
        "src/use_default.ts",
        b"import CustomCard from './card';\nexport const rendered = CustomCard();\n",
    );
    let base = commit_all(&repo, "initial");

    write_repo_file(
        &repo,
        "pkg/auth.py",
        b"def verify_token(raw):\n    return raw == 'valid'\n",
    );
    write_repo_file(
        &repo,
        "pkg/caller.py",
        b"# Comment edit in caller\nfrom . import auth\nauth.verify_token('ok')\n",
    );
    write_repo_file(
        &repo,
        "src/card.ts",
        b"const Card = () => 2;\nfunction internal() { return 3; }\nexport { internal as publicApi };\nexport default Card;\n",
    );
    let head = commit_all(&repo, "update module and aliased exports");

    let report = run_impact_json(&repo, &["--base", &base, "--head", &head]);
    let impacted = report["impacted_files"].as_array().unwrap();
    let non_impacted = report["non_impacted_files"].as_array().unwrap();
    assert!(impacted
        .iter()
        .any(|entry| entry["path"] == "pkg/caller.py" && entry["role"] == "caller"));
    assert!(!non_impacted
        .iter()
        .any(|entry| entry["path"] == "pkg/caller.py"));
    assert!(impacted
        .iter()
        .any(|entry| entry["path"] == "src/use_alias.ts" && entry["role"] == "caller"));
    assert!(impacted
        .iter()
        .any(|entry| entry["path"] == "src/use_default.ts" && entry["role"] == "caller"));

    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn detects_semantic_trailing_commas_in_js_sparse_arrays_and_python_subscripts() {
    let repo = init_git_repo("semantic-commas");
    write_repo_file(&repo, "src/sparse.js", b"export const items = [];\n");
    write_repo_file(
        &repo,
        "src/sub.py",
        b"def read(holder, key):\n    return holder[key]\n",
    );
    let base = commit_all(&repo, "initial");

    write_repo_file(&repo, "src/sparse.js", b"export const items = [,];\n");
    write_repo_file(
        &repo,
        "src/sub.py",
        b"def read(holder, key):\n    return holder[key,]\n",
    );
    let head = commit_all(&repo, "semantic comma edits");

    let report = run_impact_json(&repo, &["--base", &base, "--head", &head]);
    assert_eq!(
        report["impacted_files"],
        serde_json::json!([
            { "path": "src/sparse.js", "role": "modified", "reason": "ast_changed", "is_test": false },
            { "path": "src/sub.py", "role": "modified", "reason": "ast_changed", "is_test": false }
        ])
    );

    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn flags_rust_inline_mod_visibility_change_as_non_test_even_with_cfg_test_edits() {
    let repo = init_git_repo("rust-inline-mod-vis");
    write_repo_file(
        &repo,
        "src/mod_vis.rs",
        b"mod inner { pub fn ping() {} }\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn checks() { assert!(true); }\n}\n",
    );
    let base = commit_all(&repo, "initial");

    write_repo_file(
        &repo,
        "src/mod_vis.rs",
        b"pub mod inner { pub fn ping() {} }\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn checks() { assert_eq!(1, 1); }\n}\n",
    );
    let head = commit_all(&repo, "expose inline mod");

    let report = run_impact_json(&repo, &["--base", &base, "--head", &head]);
    assert_eq!(
        report["impacted_files"],
        serde_json::json!([
            { "path": "src/mod_vis.rs", "role": "modified", "reason": "ast_changed", "is_test": false }
        ])
    );

    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn resolves_rust_inline_mod_enum_variant_and_inline_test_edited_callers() {
    let repo = init_git_repo("rust-inline-callers");
    write_repo_file(
        &repo,
        "Cargo.toml",
        b"[package]\nname = \"sample\"\nversion = \"0.1.0\"\n",
    );
    write_repo_file(
        &repo,
        "src/lib.rs",
        b"pub mod auth;\npub mod mod_caller;\npub mod variant_caller;\n",
    );
    write_repo_file(
        &repo,
        "src/auth.rs",
        b"pub enum AuthState { Valid, Expired }\npub mod nested {\n    pub fn verify() -> bool { true }\n}\n",
    );
    write_repo_file(
        &repo,
        "src/mod_caller.rs",
        b"use crate::auth::nested;\npub fn run() -> bool { nested::verify() }\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn checks() { assert!(super::run()); }\n}\n",
    );
    write_repo_file(
        &repo,
        "src/variant_caller.rs",
        b"use crate::auth::AuthState::Valid;\npub fn ok() -> crate::auth::AuthState { Valid }\n",
    );
    let base = commit_all(&repo, "initial");

    write_repo_file(
        &repo,
        "src/auth.rs",
        b"pub enum AuthState { Valid, Expired, Revoked }\npub mod nested {\n    pub fn verify() -> bool { false }\n}\n",
    );
    write_repo_file(
        &repo,
        "src/mod_caller.rs",
        b"use crate::auth::nested;\npub fn run() -> bool { nested::verify() }\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn checks() { assert_eq!(super::run(), true); }\n}\n",
    );
    let head = commit_all(&repo, "update rust inline mod and enum");

    let report = run_impact_json(&repo, &["--base", &base, "--head", &head]);
    let impacted = report["impacted_files"].as_array().unwrap();
    assert!(impacted.iter().any(|entry| {
        entry["path"] == "src/mod_caller.rs"
            && entry["role"] == "caller"
            && entry["is_test"] == false
    }));
    assert!(impacted.iter().any(|entry| {
        entry["path"] == "src/variant_caller.rs"
            && entry["role"] == "caller"
            && entry["reason"] == "imports_changed_symbol"
    }));

    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn resolves_rust_generic_impl_trait_arg_callers() {
    let repo = init_git_repo("rust-generic-impl");
    write_repo_file(
        &repo,
        "Cargo.toml",
        b"[package]\nname = \"sample\"\nversion = \"0.1.0\"\n",
    );
    write_repo_file(&repo, "src/lib.rs", b"pub mod conv;\npub mod caller;\n");
    write_repo_file(
        &repo,
        "src/conv.rs",
        b"pub struct Input(pub usize);\npub struct Output(pub usize);\nimpl From<Input> for Output {\n    fn from(input: Input) -> Self { Output(input.0) }\n}\n",
    );
    write_repo_file(
        &repo,
        "src/caller.rs",
        b"use crate::conv::Input;\npub fn convert(raw: usize) -> usize { Input(raw).0 }\n",
    );
    let base = commit_all(&repo, "initial");

    write_repo_file(
        &repo,
        "src/conv.rs",
        b"pub struct Input(pub usize);\npub struct Output(pub usize);\nimpl From<Input> for Output {\n    fn from(input: Input) -> Self { Output(input.0 + 1) }\n}\n",
    );
    let head = commit_all(&repo, "update From<Input> impl");

    let report = run_impact_json(&repo, &["--base", &base, "--head", &head]);
    let impacted = report["impacted_files"].as_array().unwrap();
    assert!(impacted.iter().any(|entry| {
        entry["path"] == "src/caller.rs"
            && entry["role"] == "caller"
            && entry["reason"] == "imports_changed_symbol"
    }));

    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn keeps_markup_namespace_caller_referencing_changed_symbol_in_template() {
    let repo = init_git_repo("markup-ns-caller");
    write_repo_file(
        &repo,
        "src/auth.ts",
        b"export function verifyToken() { return true; }\n",
    );
    write_repo_file(
        &repo,
        "pages/home.astro",
        b"---\nimport * as auth from '../src/auth';\n---\n<p>{auth.verifyToken()}</p>\n",
    );
    let base = commit_all(&repo, "initial");

    write_repo_file(
        &repo,
        "src/auth.ts",
        b"export function verifyToken() { return false; }\n",
    );
    let head = commit_all(&repo, "update verifyToken");

    let report = run_impact_json(&repo, &["--base", &base, "--head", &head]);
    let impacted = report["impacted_files"].as_array().unwrap();
    assert!(impacted.iter().any(|entry| {
        entry["path"] == "pages/home.astro"
            && entry["role"] == "caller"
            && entry["reason"] == "imports_changed_symbol"
    }));

    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn matches_callers_importing_rust_pub_use_aliases() {
    let repo = init_git_repo("rust-pub-use-alias");
    write_repo_file(
        &repo,
        "Cargo.toml",
        b"[package]\nname = \"sample\"\nversion = \"0.1.0\"\n",
    );
    write_repo_file(&repo, "src/lib.rs", b"pub mod auth;\npub mod caller;\n");
    write_repo_file(
        &repo,
        "src/auth.rs",
        b"pub fn verify() -> bool { true }\npub use self::verify as check_token;\n",
    );
    write_repo_file(
        &repo,
        "src/caller.rs",
        b"use crate::auth::check_token;\npub fn run() -> bool { check_token() }\n",
    );
    let base = commit_all(&repo, "initial");

    write_repo_file(
        &repo,
        "src/auth.rs",
        b"pub fn verify() -> bool { false }\npub use self::verify as check_token;\n",
    );
    let head = commit_all(&repo, "update aliased pub fn");

    let report = run_impact_json(&repo, &["--base", &base, "--head", &head]);
    let impacted = report["impacted_files"].as_array().unwrap();
    assert!(impacted.iter().any(|entry| {
        entry["path"] == "src/caller.rs"
            && entry["role"] == "caller"
            && entry["reason"] == "imports_changed_symbol"
    }));

    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn broadens_callers_when_private_rust_or_unexported_ts_declarations_change() {
    let repo = init_git_repo("private-decls");
    write_repo_file(
        &repo,
        "Cargo.toml",
        b"[package]\nname = \"sample\"\nversion = \"0.1.0\"\n",
    );
    write_repo_file(&repo, "src/lib.rs", b"pub mod auth;\npub mod caller;\n");
    write_repo_file(
        &repo,
        "src/auth.rs",
        b"const SECRET_LEN: usize = 4;\npub fn verify() -> bool { SECRET_LEN == 4 }\n",
    );
    write_repo_file(
        &repo,
        "src/caller.rs",
        b"use crate::auth::verify;\npub fn run() -> bool { verify() }\n",
    );
    write_repo_file(
        &repo,
        "src/limits.ts",
        b"const LIMIT = 10;\nexport function getLimit() { return LIMIT; }\n",
    );
    write_repo_file(
        &repo,
        "src/use_limits.ts",
        b"import { getLimit } from './limits';\nexport const current = getLimit();\n",
    );
    let base = commit_all(&repo, "initial");

    write_repo_file(
        &repo,
        "src/auth.rs",
        b"const SECRET_LEN: usize = 8;\npub fn verify() -> bool { SECRET_LEN == 4 }\n",
    );
    write_repo_file(
        &repo,
        "src/limits.ts",
        b"const LIMIT = 20;\nexport function getLimit() { return LIMIT; }\n",
    );
    let head = commit_all(&repo, "update private rust const and unexported ts const");

    let report = run_impact_json(&repo, &["--base", &base, "--head", &head]);
    let impacted = report["impacted_files"].as_array().unwrap();
    assert!(impacted.iter().any(|entry| {
        entry["path"] == "src/caller.rs"
            && entry["role"] == "caller"
            && entry["reason"] == "imports_modified_file"
    }));
    assert!(impacted.iter().any(|entry| {
        entry["path"] == "src/use_limits.ts"
            && entry["role"] == "caller"
            && entry["reason"] == "imports_modified_file"
    }));

    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn broadens_callers_when_private_rust_inherent_impl_method_changes() {
    let repo = init_git_repo("priv-rust-impl-method");
    write_repo_file(
        &repo,
        "Cargo.toml",
        b"[package]\nname = \"sample\"\nversion = \"0.1.0\"\n",
    );
    write_repo_file(&repo, "src/lib.rs", b"pub mod engine;\npub mod caller;\n");
    write_repo_file(
        &repo,
        "src/engine.rs",
        b"pub struct Runner;\nimpl Runner {\n    fn inner_step(&self) -> usize { 1 }\n}\npub fn execute() -> usize { Runner.inner_step() }\n",
    );
    write_repo_file(
        &repo,
        "src/caller.rs",
        b"use crate::engine::execute;\npub fn run() -> usize { execute() }\n",
    );
    let base = commit_all(&repo, "initial");

    write_repo_file(
        &repo,
        "src/engine.rs",
        b"pub struct Runner;\nimpl Runner {\n    fn inner_step(&self) -> usize { 2 }\n}\npub fn execute() -> usize { Runner.inner_step() }\n",
    );
    let head = commit_all(&repo, "edit private inherent method");

    let report = run_impact_json(&repo, &["--base", &base, "--head", &head]);
    let impacted = report["impacted_files"].as_array().unwrap();
    assert!(impacted.iter().any(|entry| {
        entry["path"] == "src/caller.rs"
            && entry["role"] == "caller"
            && entry["reason"] == "imports_modified_file"
    }));

    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn preserves_callers_for_dual_and_shorthand_ts_default_exports() {
    let repo = init_git_repo("dual-and-shorthand-default");
    write_repo_file(
        &repo,
        "src/dual.ts",
        b"export default function Widget() { return 1; }\nexport { Widget };\n",
    );
    write_repo_file(
        &repo,
        "src/use_dual.ts",
        b"import CustomWidget from './dual';\nexport const view = CustomWidget();\n",
    );
    write_repo_file(
        &repo,
        "src/shorthand.ts",
        b"export function verifyToken() { return true; }\nexport default { verifyToken };\n",
    );
    write_repo_file(
        &repo,
        "src/use_shorthand.ts",
        b"import authApi from './shorthand';\nexport const ready = authApi.verifyToken();\n",
    );
    let base = commit_all(&repo, "initial");

    write_repo_file(
        &repo,
        "src/dual.ts",
        b"export default function Widget() { return 2; }\nexport { Widget };\n",
    );
    write_repo_file(
        &repo,
        "src/shorthand.ts",
        b"export function verifyToken() { return false; }\nexport default { verifyToken };\n",
    );
    let head = commit_all(&repo, "edit default-exported declarations");

    let report = run_impact_json(&repo, &["--base", &base, "--head", &head]);
    let impacted = report["impacted_files"].as_array().unwrap();
    assert!(impacted.iter().any(|entry| {
        entry["path"] == "src/use_dual.ts"
            && entry["role"] == "caller"
            && entry["reason"] == "imports_modified_file"
    }));
    assert!(impacted.iter().any(|entry| {
        entry["path"] == "src/use_shorthand.ts"
            && entry["role"] == "caller"
            && entry["reason"] == "imports_modified_file"
    }));

    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn handles_python_private_helpers_and_top_level_aliases() {
    let repo = init_git_repo("py-private-and-alias");
    write_repo_file(&repo, "pkg/__init__.py", b"");
    write_repo_file(
        &repo,
        "pkg/helpers.py",
        b"def _secret_step(val):\n    return val + 1\n\ndef public_run(val):\n    return _secret_step(val)\n",
    );
    write_repo_file(
        &repo,
        "pkg/use_helper.py",
        b"from pkg.helpers import public_run\nRESULT = public_run(1)\n",
    );
    write_repo_file(
        &repo,
        "pkg/auth.py",
        b"def verify_token(raw):\n    return raw == 'ok'\n\ncheck_token = verify_token\n",
    );
    write_repo_file(
        &repo,
        "pkg/use_alias.py",
        b"from pkg.auth import check_token\nOK = check_token('ok')\n",
    );
    let base = commit_all(&repo, "initial");

    write_repo_file(
        &repo,
        "pkg/helpers.py",
        b"def _secret_step(val):\n    return val + 2\n\ndef public_run(val):\n    return _secret_step(val)\n",
    );
    write_repo_file(
        &repo,
        "pkg/auth.py",
        b"def verify_token(raw):\n    return raw == 'valid'\n\ncheck_token = verify_token\n",
    );
    let head = commit_all(&repo, "edit python private helper and aliased function");

    let report = run_impact_json(&repo, &["--base", &base, "--head", &head]);
    let impacted = report["impacted_files"].as_array().unwrap();
    assert!(impacted.iter().any(|entry| {
        entry["path"] == "pkg/use_helper.py"
            && entry["role"] == "caller"
            && entry["reason"] == "imports_modified_file"
    }));
    assert!(impacted.iter().any(|entry| {
        entry["path"] == "pkg/use_alias.py"
            && entry["role"] == "caller"
            && entry["reason"] == "imports_changed_symbol"
    }));

    let _ = fs::remove_dir_all(&repo);
}
