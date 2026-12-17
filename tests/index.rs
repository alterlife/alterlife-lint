use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn bin_path() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_alterlife-lint"))
}

#[test]
fn indexes_rust_ts_python_astro_and_svelte_ast() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-test-index-full");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).unwrap();

    fs::write(
        work_dir.join("sample.rs"),
        "use clap::{Parser, Subcommand};\nuse crate::rules::check_rule;\nmod helper;\npub struct Engine;\npub fn main() {}\n",
    )
    .unwrap();

    fs::write(
        work_dir.join("sample.ts"),
        "import { calculateKit, type KitSummary } from \"./kit\";\nexport { formatPrice } from \"./price\";\nexport interface CameraSpec { name: string }\nexport const buildArrow = (width: number) => width;\nexport function runCheck() {}\n",
    )
    .unwrap();

    fs::write(
        work_dir.join("sample.py"),
        "from pathlib import Path\nimport json\ndef decorator(fn_ref):\n    return fn_ref\n@decorator\ndef verify_doc():\n    pass\n",
    )
    .unwrap();

    fs::write(
        work_dir.join("page.astro"),
        "---\nimport { calculateKitSummary } from \"./kit\";\nconst label = \"ok\";\n---\n<div>{label}</div>\n<script>\n  import { formatPrice } from \"./price\";\n  function hydrateBench() {}\n</script>\n",
    )
    .unwrap();

    fs::write(
        work_dir.join("widget.svelte"),
        "<script lang=\"ts\">\n  import { loadNotes } from \"./notes\";\n  export function refreshNotes() {}\n</script>\n<p>hi</p>\n",
    )
    .unwrap();

    let output = Command::new(bin_path())
        .args(["index", "--format", "json"])
        .arg(&work_dir)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let arr = json.as_array().unwrap();
    assert_eq!(arr.len(), 5);

    let find_entry = |suffix: &str| {
        arr.iter()
            .find(|entry| entry["path"].as_str().unwrap().ends_with(suffix))
            .unwrap()
    };

    let rs_entry = find_entry("sample.rs");
    assert!(rs_entry["imports"]
        .as_array()
        .unwrap()
        .iter()
        .any(|imp| imp["module"] == "clap" && imp["symbol"] == "Parser"));
    assert!(rs_entry["imports"]
        .as_array()
        .unwrap()
        .iter()
        .any(|imp| imp["module"] == "crate::rules" && imp["symbol"] == "check_rule"));
    assert!(rs_entry["symbols"]
        .as_array()
        .unwrap()
        .iter()
        .any(|sym| sym["name"] == "main" && sym["kind"] == "function"));

    let ts_entry = find_entry("sample.ts");
    assert!(ts_entry["imports"]
        .as_array()
        .unwrap()
        .iter()
        .any(|imp| imp["module"] == "./kit" && imp["symbol"] == "calculateKit"));
    assert!(ts_entry["imports"]
        .as_array()
        .unwrap()
        .iter()
        .any(|imp| imp["module"] == "./price" && imp["symbol"] == "formatPrice"));
    assert!(ts_entry["symbols"]
        .as_array()
        .unwrap()
        .iter()
        .any(|sym| sym["name"] == "CameraSpec" && sym["kind"] == "interface"));
    assert!(ts_entry["symbols"]
        .as_array()
        .unwrap()
        .iter()
        .any(|sym| sym["name"] == "buildArrow" && sym["kind"] == "function"));

    let py_entry = find_entry("sample.py");
    assert!(py_entry["imports"]
        .as_array()
        .unwrap()
        .iter()
        .any(|imp| imp["module"] == "pathlib" && imp["symbol"] == "Path"));
    assert!(py_entry["symbols"]
        .as_array()
        .unwrap()
        .iter()
        .any(|sym| sym["name"] == "verify_doc"));

    let astro_entry = find_entry("page.astro");
    let astro_imports = astro_entry["imports"].as_array().unwrap();
    assert!(astro_imports
        .iter()
        .any(|imp| imp["module"] == "./kit" && imp["line"] == 2));
    assert!(astro_imports
        .iter()
        .any(|imp| imp["module"] == "./price" && imp["line"] == 7));
    assert!(astro_entry["symbols"]
        .as_array()
        .unwrap()
        .iter()
        .any(|sym| sym["name"] == "hydrateBench" && sym["line"] == 8));

    let svelte_entry = find_entry("widget.svelte");
    assert!(svelte_entry["imports"]
        .as_array()
        .unwrap()
        .iter()
        .any(|imp| imp["module"] == "./notes" && imp["line"] == 2));
    assert!(svelte_entry["symbols"]
        .as_array()
        .unwrap()
        .iter()
        .any(|sym| sym["name"] == "refreshNotes" && sym["line"] == 3));

    let _ = fs::remove_dir_all(&work_dir);
}
