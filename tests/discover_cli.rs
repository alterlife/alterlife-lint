use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn bin_path() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_alterlife-lint"))
}

fn run_find_importers_json(root: &Path, targets: &[&str]) -> Vec<serde_json::Value> {
    let mut command = Command::new(bin_path());
    command.args(["find-importers", "--root"]).arg(root);
    for target in targets {
        command.arg(target);
    }
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn run_find_symbols_json(root: &Path, names: &[&str]) -> Vec<serde_json::Value> {
    let mut command = Command::new(bin_path());
    command.args(["find-symbols", "--root"]).arg(root);
    for name in names {
        command.args(["--name", name]);
    }
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn finds_polyglot_and_embedded_script_importers_with_expected_schema() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-cli-find-importers-polyglot");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(work_dir.join("src/auth")).unwrap();
    fs::create_dir_all(work_dir.join("pkg")).unwrap();
    fs::create_dir_all(work_dir.join("pages")).unwrap();

    fs::write(work_dir.join("src/auth/mod.rs"), "pub fn verify() {}\n").unwrap();
    fs::write(
        work_dir.join("src/service.rs"),
        "use crate::auth::verify;\npub fn handle() { verify(); }\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("src/kit.ts"),
        "export const calc = (n: number) => n;\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("pages/home.astro"),
        "---\nimport { calc } from \"../src/kit\";\n---\n<div>{calc(1)}</div>\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("pkg/__init__.py"),
        "def run_job():\n    pass\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("src/worker.py"),
        "from pkg import run_job\nrun_job()\n",
    )
    .unwrap();

    let hits = run_find_importers_json(
        &work_dir,
        &["src/auth/mod.rs", "src/kit.ts", "pkg/__init__.py"],
    );
    assert_eq!(hits.len(), 3, "{hits:?}");

    assert_eq!(hits[0]["target"], "pkg/__init__.py");
    assert_eq!(hits[0]["caller"], "src/worker.py");
    assert_eq!(hits[0]["line"], 1);
    assert_eq!(hits[0]["module"], "pkg");
    assert_eq!(hits[0]["symbol"], "run_job");

    assert_eq!(hits[1]["target"], "src/auth/mod.rs");
    assert_eq!(hits[1]["caller"], "src/service.rs");
    assert_eq!(hits[1]["line"], 1);
    assert_eq!(hits[1]["module"], "crate::auth");
    assert_eq!(hits[1]["symbol"], "verify");

    assert_eq!(hits[2]["target"], "src/kit.ts");
    assert_eq!(hits[2]["caller"], "pages/home.astro");
    assert_eq!(hits[2]["line"], 2);
    assert_eq!(hits[2]["module"], "../src/kit");
    assert_eq!(hits[2]["symbol"], "calc");

    let _ = fs::remove_dir_all(&work_dir);
}

#[test]
fn resolves_caller_relative_imports_and_ignores_external_stdlib_collisions() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-cli-find-importers-relative");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(work_dir.join("src/app")).unwrap();
    fs::create_dir_all(work_dir.join("pkg")).unwrap();

    fs::write(work_dir.join("src/io.rs"), "pub fn read() {}\n").unwrap();
    fs::write(
        work_dir.join("src/main.rs"),
        "use std::io::Error;\npub fn run() {}\n",
    )
    .unwrap();
    fs::write(work_dir.join("src/app/index.ts"), "export const ok = 1;\n").unwrap();
    fs::write(
        work_dir.join("src/app/page.ts"),
        "import { ok } from \".\";\nconsole.log(ok);\n",
    )
    .unwrap();
    fs::write(work_dir.join("pkg/auth.py"), "def login():\n    pass\n").unwrap();
    fs::write(work_dir.join("pkg/app.py"), "from . import auth\n").unwrap();

    let hits =
        run_find_importers_json(&work_dir, &["src/io.rs", "src/app/index.ts", "pkg/auth.py"]);
    assert_eq!(hits.len(), 2, "{hits:?}");
    assert_eq!(hits[0]["target"], "pkg/auth.py");
    assert_eq!(hits[0]["caller"], "pkg/app.py");
    assert_eq!(hits[1]["target"], "src/app/index.ts");
    assert_eq!(hits[1]["caller"], "src/app/page.ts");

    let _ = fs::remove_dir_all(&work_dir);
}

#[test]
fn excludes_other_targets_and_skips_non_code_targets_even_when_stems_collide() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-cli-find-importers-exclude");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(work_dir.join("src")).unwrap();
    fs::create_dir_all(work_dir.join("docs")).unwrap();

    fs::write(work_dir.join("src/a.py"), "def alpha():\n    pass\n").unwrap();
    fs::write(work_dir.join("src/b.py"), "from src.a import alpha\n").unwrap();
    fs::write(work_dir.join("src/rules.rs"), "pub fn check() {}\n").unwrap();
    fs::write(work_dir.join("src/main.rs"), "mod rules;\n").unwrap();
    fs::write(work_dir.join("docs/rules.md"), "# rules\n").unwrap();

    let excluded = run_find_importers_json(&work_dir, &["src/a.py", "src/b.py"]);
    assert!(excluded.is_empty(), "{excluded:?}");

    let doc_hits = run_find_importers_json(&work_dir, &["docs/rules.md"]);
    assert!(doc_hits.is_empty(), "{doc_hits:?}");

    let _ = fs::remove_dir_all(&work_dir);
}

#[test]
fn returns_exit_code_two_for_invalid_root_or_target_paths() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-cli-find-importers-errors");
    let outside_dir = std::env::temp_dir().join("alterlife-lint-cli-find-importers-outside");
    let _ = fs::remove_dir_all(&work_dir);
    let _ = fs::remove_dir_all(&outside_dir);
    fs::create_dir_all(&work_dir).unwrap();
    fs::create_dir_all(&outside_dir).unwrap();

    let inside_file = work_dir.join("inside.rs");
    let outside_file = outside_dir.join("outside.rs");
    fs::write(&inside_file, "pub fn inside() {}\n").unwrap();
    fs::write(&outside_file, "pub fn outside() {}\n").unwrap();

    let missing_root = Command::new(bin_path())
        .args(["find-importers", "--root"])
        .arg(work_dir.join("missing"))
        .arg("inside.rs")
        .output()
        .unwrap();
    assert_eq!(missing_root.status.code(), Some(2));

    let file_root = Command::new(bin_path())
        .args(["find-importers", "--root"])
        .arg(&inside_file)
        .arg("inside.rs")
        .output()
        .unwrap();
    assert_eq!(file_root.status.code(), Some(2));

    let missing_target = Command::new(bin_path())
        .args(["find-importers", "--root"])
        .arg(&work_dir)
        .arg("missing.rs")
        .output()
        .unwrap();
    assert_eq!(missing_target.status.code(), Some(2));

    let outside_target = Command::new(bin_path())
        .args(["find-importers", "--root"])
        .arg(&work_dir)
        .arg(&outside_file)
        .output()
        .unwrap();
    assert_eq!(outside_target.status.code(), Some(2));

    let _ = fs::remove_dir_all(&work_dir);
    let _ = fs::remove_dir_all(&outside_dir);
}

#[test]
fn finds_polyglot_symbols_with_expected_schema_and_empty_matches() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-cli-find-symbols-polyglot");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(work_dir.join("src")).unwrap();
    fs::create_dir_all(work_dir.join("pages")).unwrap();

    fs::write(work_dir.join("src/auth.rs"), "pub fn verify() {}\n").unwrap();
    fs::write(
        work_dir.join("src/client.ts"),
        "export function verify() {\n  return true;\n}\n",
    )
    .unwrap();
    fs::write(work_dir.join("src/worker.py"), "class Runner:\n    pass\n").unwrap();
    fs::write(
        work_dir.join("pages/home.astro"),
        "---\nfunction buildPage() {\n  return 1;\n}\n---\n<main />\n",
    )
    .unwrap();

    let hits = run_find_symbols_json(&work_dir, &["verify", "Runner", "buildPage", "verify"]);
    assert_eq!(hits.len(), 4, "{hits:?}");

    assert_eq!(hits[0]["name"], "Runner");
    assert_eq!(hits[0]["kind"], "class");
    assert_eq!(hits[0]["path"], "src/worker.py");
    assert_eq!(hits[0]["line"], 1);

    assert_eq!(hits[1]["name"], "buildPage");
    assert_eq!(hits[1]["kind"], "function");
    assert_eq!(hits[1]["path"], "pages/home.astro");
    assert_eq!(hits[1]["line"], 2);

    assert_eq!(hits[2]["name"], "verify");
    assert_eq!(hits[2]["kind"], "function");
    assert_eq!(hits[2]["path"], "src/auth.rs");
    assert_eq!(hits[2]["line"], 1);

    assert_eq!(hits[3]["name"], "verify");
    assert_eq!(hits[3]["kind"], "function");
    assert_eq!(hits[3]["path"], "src/client.ts");
    assert_eq!(hits[3]["line"], 1);

    let missing = run_find_symbols_json(&work_dir, &["doesNotExist"]);
    assert!(missing.is_empty(), "{missing:?}");

    let _ = fs::remove_dir_all(&work_dir);
}

#[test]
fn returns_exit_code_two_for_invalid_find_symbols_arguments() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-cli-find-symbols-errors");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).unwrap();

    let sample_file = work_dir.join("sample.rs");
    fs::write(&sample_file, "pub fn sample() {}\n").unwrap();

    let missing_root = Command::new(bin_path())
        .args(["find-symbols", "--root"])
        .arg(work_dir.join("missing"))
        .args(["--name", "sample"])
        .output()
        .unwrap();
    assert_eq!(missing_root.status.code(), Some(2));

    let file_root = Command::new(bin_path())
        .args(["find-symbols", "--root"])
        .arg(&sample_file)
        .args(["--name", "sample"])
        .output()
        .unwrap();
    assert_eq!(file_root.status.code(), Some(2));

    let empty_name = Command::new(bin_path())
        .args(["find-symbols", "--root"])
        .arg(&work_dir)
        .args(["--name", ""])
        .output()
        .unwrap();
    assert_eq!(empty_name.status.code(), Some(2));

    let blank_name = Command::new(bin_path())
        .args(["find-symbols", "--root"])
        .arg(&work_dir)
        .args(["--name", "   "])
        .output()
        .unwrap();
    assert_eq!(blank_name.status.code(), Some(2));

    let _ = fs::remove_dir_all(&work_dir);
}
