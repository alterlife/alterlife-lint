use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn bin_path() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_alterlife-lint"))
}

fn run_index_json(target: &Path) -> Vec<serde_json::Value> {
    let output = Command::new(bin_path())
        .args(["index", "--format", "json"])
        .arg(target)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn indexes_rust_and_typescript_via_cli() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-cli-index-rs-ts");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).unwrap();

    fs::write(
        work_dir.join("sample.rs"),
        "use clap::Parser;\npub struct Engine;\npub fn main() {}\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("sample.ts"),
        "import { calc } from \"./kit\";\nexport const buildArrow = (w: number) => w;\n",
    )
    .unwrap();

    let entries = run_index_json(&work_dir);
    assert_eq!(entries.len(), 2);
    assert!(entries[0]["imports"].is_array());
    assert!(entries[1]["symbols"].is_array());

    let _ = fs::remove_dir_all(&work_dir);
}

#[test]
fn indexes_python_and_embedded_markup_with_line_offsets() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-cli-index-markup");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).unwrap();

    fs::write(
        work_dir.join("sample.py"),
        "from pathlib import Path\ndef verify_doc():\n    pass\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("page.astro"),
        "---\nimport { calc } from \"./kit\";\n---\n<script>\n  function hydrateView() {}\n</script>\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("widget.svelte"),
        "<script lang=\"ts\">\n  import { loadNotes } from \"./notes\";\n  export function refreshNotes() {}\n</script>\n",
    )
    .unwrap();

    let entries = run_index_json(&work_dir);
    assert_eq!(entries.len(), 3);
    let astro = entries
        .iter()
        .find(|entry| entry["path"].as_str().unwrap().ends_with("page.astro"))
        .unwrap();
    assert!(astro["imports"]
        .as_array()
        .unwrap()
        .iter()
        .any(|imp| imp["module"] == "./kit" && imp["line"] == 2));
    assert!(astro["symbols"]
        .as_array()
        .unwrap()
        .iter()
        .any(|sym| sym["name"] == "hydrateView" && sym["line"] == 5));

    let _ = fs::remove_dir_all(&work_dir);
}

fn run_index_with_flags(cli_flags: &[&str], target: &Path) -> Vec<serde_json::Value> {
    let output = Command::new(bin_path())
        .arg("index")
        .args(cli_flags)
        .arg(target)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn find_entry<'a>(entries: &'a [serde_json::Value], suffix: &str) -> &'a serde_json::Value {
    entries
        .iter()
        .find(|entry| entry["path"].as_str().unwrap().ends_with(suffix))
        .unwrap()
}

fn write_hash_variants(base_dir: &Path, formatted_dir: &Path, semantic_dir: &Path) {
    for directory in [base_dir, formatted_dir, semantic_dir] {
        let _ = fs::remove_dir_all(directory);
        fs::create_dir_all(directory).unwrap();
    }
    fs::write(
        base_dir.join("app.py"),
        "def add(left, right):\n    return left + right\n\ndef keep():\n    return 1\n",
    )
    .unwrap();
    fs::write(
        formatted_dir.join("app.py"),
        "# comment\ndef add(left,  right):\n    # inline\n    return left+right\n\n\ndef keep():\n    return 1\n",
    )
    .unwrap();
    fs::write(
        semantic_dir.join("app.py"),
        "def add(left, right):\n    return left - right\n\ndef keep():\n    return 1\n",
    )
    .unwrap();
    fs::write(
        base_dir.join("app.ts"),
        "export function score(num: number): number { return num + 1; }\n",
    )
    .unwrap();
    fs::write(
        formatted_dir.join("app.ts"),
        "// doc\nexport function score(\n  num: number\n): number {\n  /* body */\n  return num+1;\n}\n",
    )
    .unwrap();
    fs::write(
        semantic_dir.join("app.ts"),
        "export function score(num: number): number { return num + 2; }\n",
    )
    .unwrap();
    fs::write(
        base_dir.join("app.rs"),
        "pub fn double(num: i32) -> i32 { num * 2 }\n",
    )
    .unwrap();
    fs::write(
        formatted_dir.join("app.rs"),
        "/// doc\npub fn double(num: i32) -> i32 {\n    /* note */\n    num*2\n}\n",
    )
    .unwrap();
    fs::write(
        semantic_dir.join("app.rs"),
        "pub fn double(num: i32) -> i32 { num * 3 }\n",
    )
    .unwrap();
}

#[test]
fn hashes_ignore_comments_and_formatting_and_detect_semantic_changes() {
    let base_dir = std::env::temp_dir().join("alterlife-lint-cli-index-hash-base");
    let formatted_dir = std::env::temp_dir().join("alterlife-lint-cli-index-hash-fmt");
    let semantic_dir = std::env::temp_dir().join("alterlife-lint-cli-index-hash-sem");
    write_hash_variants(&base_dir, &formatted_dir, &semantic_dir);

    let base_entries = run_index_json(&base_dir);
    let formatted_entries = run_index_json(&formatted_dir);
    let semantic_entries = run_index_json(&semantic_dir);

    for filename in ["app.py", "app.ts", "app.rs"] {
        let base_item = find_entry(&base_entries, filename);
        let formatted_item = find_entry(&formatted_entries, filename);
        let semantic_item = find_entry(&semantic_entries, filename);
        assert_eq!(base_item["has_syntax_error"], false);
        assert_eq!(base_item["ast_hash"], formatted_item["ast_hash"]);
        assert_ne!(base_item["ast_hash"], semantic_item["ast_hash"]);
        assert_eq!(
            base_item["symbols"][0]["ast_hash"],
            formatted_item["symbols"][0]["ast_hash"]
        );
        assert_ne!(
            base_item["symbols"][0]["ast_hash"],
            semantic_item["symbols"][0]["ast_hash"]
        );
    }

    let base_py = find_entry(&base_entries, "app.py");
    let semantic_py = find_entry(&semantic_entries, "app.py");
    assert_eq!(
        base_py["symbols"][1]["ast_hash"],
        semantic_py["symbols"][1]["ast_hash"]
    );
    assert_eq!(base_py["symbols"][0]["line"], 1);
    assert_eq!(base_py["symbols"][0]["end_line"], 2);

    for directory in [&base_dir, &formatted_dir, &semantic_dir] {
        let _ = fs::remove_dir_all(directory);
    }
}

fn rust_cfg_test_source(production_value: i32, test_left: i32, test_right: i32) -> String {
    format!(
        "\
pub fn add(left: i32, right: i32) -> i32 {{
    left + right
}}

#[cfg(not(test))]
mod prod_extra {{
    pub fn prod_only() -> i32 {{ {production_value} }}
}}

#[cfg(test)]
mod tests {{
    use super::add;
    fn helper_case() -> i32 {{ add({test_left}, {test_right}) }}
}}
"
    )
}

#[test]
fn separates_rust_cfg_test_modules_for_non_test_ast_hash_and_symbol_flags() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-cli-index-rust-cfg-test");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(work_dir.join("src")).unwrap();

    let file_path = work_dir.join("src/math.rs");
    let root_text = work_dir.to_str().unwrap();
    fs::write(&file_path, rust_cfg_test_source(1, 1, 2)).unwrap();
    let initial = run_index_with_flags(&["--root", root_text], &file_path);
    let first = &initial[0];
    assert_eq!(first["is_test"], false);
    assert_ne!(first["ast_hash"], first["non_test_ast_hash"]);

    let symbols = first["symbols"].as_array().unwrap();
    let lookup = |name: &str| {
        symbols
            .iter()
            .find(|symbol| symbol["name"] == name)
            .unwrap()
    };
    assert_eq!(lookup("add")["in_tests"], false);
    assert_eq!(lookup("prod_only")["in_tests"], false);
    assert_eq!(lookup("helper_case")["in_tests"], true);

    fs::write(&file_path, rust_cfg_test_source(1, 10, 20)).unwrap();
    let after_test_edit = run_index_with_flags(&["--root", root_text], &file_path);
    assert_ne!(first["ast_hash"], after_test_edit[0]["ast_hash"]);
    assert_eq!(
        first["non_test_ast_hash"],
        after_test_edit[0]["non_test_ast_hash"]
    );

    fs::write(&file_path, rust_cfg_test_source(2, 10, 20)).unwrap();
    let after_not_test_edit = run_index_with_flags(&["--root", root_text], &file_path);
    assert_ne!(
        after_test_edit[0]["non_test_ast_hash"],
        after_not_test_edit[0]["non_test_ast_hash"]
    );

    let _ = fs::remove_dir_all(&work_dir);
}

#[test]
fn reports_syntax_errors_and_hashes_embedded_astro_markup() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-cli-index-syntax-astro");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).unwrap();

    let broken_rs = work_dir.join("broken.rs");
    fs::write(&broken_rs, "pub fn broken( {\n").unwrap();
    let broken_entries = run_index_json(&broken_rs);
    assert_eq!(broken_entries[0]["has_syntax_error"], true);
    assert!(broken_entries[0]["ast_hash"].is_null());
    assert!(broken_entries[0]["non_test_ast_hash"].is_null());

    let astro_path = work_dir.join("page.astro");
    fs::write(
        &astro_path,
        "---\n// v1\nconst title = 'Hi';\n---\n<div>{title}</div>\n",
    )
    .unwrap();
    let astro_v1 = run_index_json(&astro_path);

    fs::write(
        &astro_path,
        "---\n// v2 comment change\nconst title = 'Hi';\n---\n<div>{title}</div>\n",
    )
    .unwrap();
    let astro_comment = run_index_json(&astro_path);
    assert_eq!(astro_v1[0]["ast_hash"], astro_comment[0]["ast_hash"]);

    fs::write(
        &astro_path,
        "---\n// v2 comment change\nconst title = 'Hi';\n---\n<main>{title}</main>\n",
    )
    .unwrap();
    let astro_markup = run_index_json(&astro_path);
    assert_ne!(astro_v1[0]["ast_hash"], astro_markup[0]["ast_hash"]);

    let _ = fs::remove_dir_all(&work_dir);
}

#[test]
fn hashes_embedded_svelte_markup_and_flags_script_syntax_errors() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-cli-index-syntax-svelte");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).unwrap();

    let svelte_path = work_dir.join("widget.svelte");
    fs::write(
        &svelte_path,
        "<script lang=\"ts\">\n// old\nexport function run() { return 1; }\n</script>\n<p>One</p>\n",
    )
    .unwrap();
    let svelte_v1 = run_index_json(&svelte_path);

    fs::write(
        &svelte_path,
        "<script lang=\"ts\">\n// new\nexport function run() {\n  return 1;\n}\n</script>\n<p>One</p>\n",
    )
    .unwrap();
    let svelte_comment = run_index_json(&svelte_path);
    assert_eq!(svelte_v1[0]["ast_hash"], svelte_comment[0]["ast_hash"]);

    fs::write(
        &svelte_path,
        "<script lang=\"ts\">\nexport function run() { return 1; }\n</script>\n<p>Two</p>\n",
    )
    .unwrap();
    let svelte_markup = run_index_json(&svelte_path);
    assert_ne!(svelte_v1[0]["ast_hash"], svelte_markup[0]["ast_hash"]);

    fs::write(
        &svelte_path,
        "<script lang=\"ts\">\nexport function broken( {\n</script>\n<p>Two</p>\n",
    )
    .unwrap();
    let svelte_broken = run_index_json(&svelte_path);
    assert_eq!(svelte_broken[0]["has_syntax_error"], true);
    assert!(svelte_broken[0]["ast_hash"].is_null());

    let _ = fs::remove_dir_all(&work_dir);
}

#[test]
fn resolves_test_scope_from_defaults_root_and_config_overrides() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-cli-index-test-scope");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(work_dir.join("src/__tests__")).unwrap();
    fs::create_dir_all(work_dir.join("src/specs")).unwrap();
    fs::create_dir_all(work_dir.join("tests")).unwrap();

    fs::write(
        work_dir.join("src/__tests__/suite.ts"),
        "export function runSuite() {}\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("src/specs/custom.py"),
        "def custom_check():\n    pass\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("tests/prod_override.py"),
        "def prod_helper():\n    pass\n",
    )
    .unwrap();

    let root_text = work_dir.to_str().unwrap();
    let default_entries = run_index_with_flags(&["--root", root_text], &work_dir);
    let suite = find_entry(&default_entries, "src/__tests__/suite.ts");
    assert_eq!(suite["is_test"], true);
    assert!(suite["non_test_ast_hash"].is_null());
    assert_eq!(suite["symbols"][0]["in_tests"], true);
    assert_eq!(
        find_entry(&default_entries, "src/specs/custom.py")["is_test"],
        false
    );
    assert_eq!(
        find_entry(&default_entries, "tests/prod_override.py")["is_test"],
        true
    );

    let config_path = work_dir.join("custom-lint.toml");
    fs::write(
        &config_path,
        "[[config]]\nfiles = [\"src/specs/**\"]\ntest_scope = true\n\n[[config]]\nfiles = [\"tests/prod_override.py\"]\ntest_scope = false\n",
    )
    .unwrap();

    let override_entries = run_index_with_flags(
        &[
            "--root",
            root_text,
            "--config",
            config_path.to_str().unwrap(),
        ],
        &work_dir,
    );
    let custom_after = find_entry(&override_entries, "src/specs/custom.py");
    let prod_after = find_entry(&override_entries, "tests/prod_override.py");
    assert_eq!(custom_after["is_test"], true);
    assert!(custom_after["non_test_ast_hash"].is_null());
    assert_eq!(custom_after["symbols"][0]["in_tests"], true);
    assert_eq!(prod_after["is_test"], false);
    assert!(prod_after["non_test_ast_hash"].is_string());
    assert_eq!(prod_after["symbols"][0]["in_tests"], false);

    let _ = fs::remove_dir_all(&work_dir);
}

fn index_symbol_hashes(file_path: &Path, source: &str) -> Vec<String> {
    fs::write(file_path, source).unwrap();
    let entries = run_index_json(file_path);
    entries[0]["symbols"]
        .as_array()
        .unwrap()
        .iter()
        .map(|symbol| symbol["ast_hash"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn symbol_hashes_capture_decorators_attributes_and_export_modifiers() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-cli-index-symbol-modifiers");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).unwrap();

    let py_path = work_dir.join("routes.py");
    let py_before = index_symbol_hashes(&py_path, "@require_auth\ndef handle():\n    return 1\n");
    assert_eq!(run_index_json(&py_path)[0]["symbols"][0]["line"], 2);
    let py_after = index_symbol_hashes(&py_path, "@public_route\ndef handle():\n    return 1\n");
    assert_ne!(py_before[0], py_after[0]);

    let rs_path = work_dir.join("record.rs");
    let rs_before = index_symbol_hashes(&rs_path, "#[derive(Debug)]\npub struct Record;\n");
    let rs_doc_only = index_symbol_hashes(
        &rs_path,
        "#[derive(Debug)]\n/// doc note\npub struct Record;\n",
    );
    let rs_after = index_symbol_hashes(&rs_path, "#[derive(Debug, Clone)]\npub struct Record;\n");
    assert_eq!(rs_before[0], rs_doc_only[0]);
    assert_ne!(rs_before[0], rs_after[0]);

    let ts_path = work_dir.join("mod.ts");
    let ts_before = index_symbol_hashes(
        &ts_path,
        "export default function run() {}\nexport const alpha = 1, beta = 2;\n",
    );
    let ts_after = index_symbol_hashes(
        &ts_path,
        "export function run() {}\nexport const alpha = 1, beta = 3;\n",
    );
    assert_ne!(ts_before[0], ts_after[0]);
    assert_eq!(ts_before[1], ts_after[1]);
    assert_ne!(ts_before[2], ts_after[2]);
    let ts_let = index_symbol_hashes(&ts_path, "let alpha = 1;\n");
    assert_ne!(ts_before[1], ts_let[0]);

    let _ = fs::remove_dir_all(&work_dir);
}

#[test]
fn returns_exit_code_two_for_missing_index_path() {
    let missing = std::env::temp_dir().join("alterlife-lint-missing-index-target");
    let out = Command::new(bin_path())
        .args(["index"])
        .arg(&missing)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn validates_index_root_before_discovering_ancestor_configs() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-cli-index-invalid-root");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).unwrap();
    fs::write(work_dir.join("alterlife-lint.toml"), "invalid = [[\n").unwrap();
    let sample = work_dir.join("sample.rs");
    fs::write(&sample, "pub fn ok() {}\n").unwrap();

    let missing_root = work_dir.join("nonexistent-root");
    let output = Command::new(bin_path())
        .args(["index", "--root"])
        .arg(&missing_root)
        .arg(&sample)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Root path does not exist"), "{stderr}");

    let _ = fs::remove_dir_all(&work_dir);
}
