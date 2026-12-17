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
