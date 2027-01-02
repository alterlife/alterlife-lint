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

fn run_check_citations_json(
    root: &Path,
    paths: &[&Path],
    cwd: Option<&Path>,
) -> Vec<serde_json::Value> {
    let mut command = Command::new(bin_path());
    command.args(["check-citations", "--root"]).arg(root);
    for path in paths {
        command.arg(path);
    }
    if let Some(working_directory) = cwd {
        command.current_dir(working_directory);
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
    assert!(hits.iter().all(|hit| hit["is_test"] == false));

    let _ = fs::remove_dir_all(&work_dir);
}

fn write_symbol_filter_fixture(work_dir: &Path) -> PathBuf {
    fs::create_dir_all(work_dir.join("pkg")).unwrap();
    fs::create_dir_all(work_dir.join("src/__tests__")).unwrap();
    fs::create_dir_all(work_dir.join("custom_checks")).unwrap();
    fs::write(
        work_dir.join("pkg/auth.py"),
        "def login():\n    pass\n\ndef logout():\n    pass\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("src/caller_login.py"),
        "from pkg.auth import login\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("src/caller_logout.py"),
        "from pkg.auth import logout\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("src/caller_wildcard.py"),
        "from pkg.auth import *\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("src/caller_stem.py"),
        "from pkg import auth\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("src/__tests__/auth_test.py"),
        "from pkg.auth import login\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("custom_checks/verify.py"),
        "from pkg.auth import logout\n",
    )
    .unwrap();
    let config_path = work_dir.join("rules.toml");
    fs::write(
        &config_path,
        "[[config]]\nfiles = [\"custom_checks/**\"]\ntest_scope = true\n",
    )
    .unwrap();
    config_path
}

fn run_find_importers_filtered(
    root: &Path,
    config_path: &Path,
    symbols: &[&str],
    target: &str,
) -> Vec<serde_json::Value> {
    let mut command = Command::new(bin_path());
    command
        .args(["find-importers", "--root"])
        .arg(root)
        .arg("--config")
        .arg(config_path);
    for symbol in symbols {
        command.args(["--symbol", symbol]);
    }
    let output = command.arg(target).output().unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn filters_importers_by_symbol_fails_closed_and_tags_test_callers() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-cli-find-importers-symbols");
    let _ = fs::remove_dir_all(&work_dir);
    let config_path = write_symbol_filter_fixture(&work_dir);

    let login_hits =
        run_find_importers_filtered(&work_dir, &config_path, &["login"], "pkg/auth.py");
    let callers: Vec<(&str, bool)> = login_hits
        .iter()
        .map(|hit| {
            (
                hit["caller"].as_str().unwrap(),
                hit["is_test"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        callers,
        vec![
            ("src/__tests__/auth_test.py", true),
            ("src/caller_login.py", false),
            ("src/caller_stem.py", false),
            ("src/caller_wildcard.py", false),
        ]
    );

    let multi_hits =
        run_find_importers_filtered(&work_dir, &config_path, &["login", "logout"], "pkg/auth.py");
    assert!(multi_hits
        .iter()
        .any(|hit| hit["caller"] == "custom_checks/verify.py" && hit["is_test"] == true));
    assert!(multi_hits
        .iter()
        .any(|hit| hit["caller"] == "src/caller_logout.py" && hit["is_test"] == false));

    let empty_symbol = Command::new(bin_path())
        .args(["find-importers", "--root"])
        .arg(&work_dir)
        .args(["--symbol", "   ", "pkg/auth.py"])
        .output()
        .unwrap();
    assert_eq!(empty_symbol.status.code(), Some(2));

    let _ = fs::remove_dir_all(&work_dir);
}

fn write_default_and_nested_fixture(work_dir: &Path) {
    fs::create_dir_all(work_dir.join("src")).unwrap();
    fs::write(
        work_dir.join("src/auth.ts"),
        "export default function verifyToken() { return true; }\nexport function other() {}\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("src/default_caller.ts"),
        "import myVerifier from './auth';\nmyVerifier();\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("src/named_default_caller.ts"),
        "import { default as check } from './auth';\ncheck();\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("src/other_caller.ts"),
        "import { other } from './auth';\nother();\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("src/mode.rs"),
        "pub enum AuthMode { Strict }\npub fn unused_helper() {}\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("src/variant_caller.rs"),
        "use crate::mode::AuthMode::Strict;\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("src/helper_caller.rs"),
        "use crate::mode::unused_helper;\n",
    )
    .unwrap();
}

#[test]
fn keeps_ts_default_imports_and_rust_nested_path_imports_when_filtering_by_symbol() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-cli-find-importers-fail-closed");
    let _ = fs::remove_dir_all(&work_dir);
    write_default_and_nested_fixture(&work_dir);

    let query_callers = |symbol: &str, target: &str| -> Vec<String> {
        let output = Command::new(bin_path())
            .args(["find-importers", "--root"])
            .arg(&work_dir)
            .args(["--symbol", symbol, target])
            .output()
            .unwrap();
        assert!(output.status.success());
        let hits: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
        hits.iter()
            .map(|hit| hit["caller"].as_str().unwrap().to_string())
            .collect()
    };

    assert_eq!(
        query_callers("verifyToken", "src/auth.ts"),
        vec!["src/default_caller.ts", "src/named_default_caller.ts"]
    );
    assert_eq!(
        query_callers("AuthMode", "src/mode.rs"),
        vec!["src/variant_caller.rs"]
    );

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

fn write_citation_schema_fixture(work_dir: &Path, secret: &Path) {
    fs::create_dir_all(work_dir.join(".git")).unwrap();
    fs::create_dir_all(work_dir.join("src")).unwrap();
    fs::create_dir_all(work_dir.join("docs")).unwrap();
    fs::write(work_dir.join(".gitignore"), "ignored.rs\n").unwrap();
    fs::write(work_dir.join("src/a.rs"), "line1\nline2\nline3\n").unwrap();
    fs::write(work_dir.join("ignored.rs"), "ignored\n").unwrap();
    fs::write(work_dir.join("docs/notes.txt"), "src/missing.rs:1\n").unwrap();
    fs::write(secret, "secret\n").unwrap();
    fs::write(
        work_dir.join("docs/guide.md"),
        format!(
            "\
src/a.rs:2
src/a.rs:1-3
[anchor](src/a.rs#L1-L3)
src/a.rs:9
src/a.rs:3-1
src/missing.rs:1
ignored.rs:1
{}:1
diagram.png:1
Cargo.lock:1
",
            secret.display()
        ),
    )
    .unwrap();
}

#[test]
fn checks_citations_with_expected_schema_and_filters_skipped_extensions() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-cli-check-citations-basic");
    let outside_dir = std::env::temp_dir().join("alterlife-lint-cli-check-citations-outside");
    let _ = fs::remove_dir_all(&work_dir);
    let _ = fs::remove_dir_all(&outside_dir);
    fs::create_dir_all(&outside_dir).unwrap();
    let secret = outside_dir.join("secret.rs");
    write_citation_schema_fixture(&work_dir, &secret);

    let hits = run_check_citations_json(&work_dir, &[Path::new("docs")], None);
    let expected = [
        serde_json::json!({ "doc": "docs/guide.md", "line": 1, "target": "src/a.rs", "start_line": 2, "end_line": null, "exists": true, "in_bounds": true }),
        serde_json::json!({ "doc": "docs/guide.md", "line": 2, "target": "src/a.rs", "start_line": 1, "end_line": 3, "exists": true, "in_bounds": true }),
        serde_json::json!({ "doc": "docs/guide.md", "line": 3, "target": "src/a.rs", "start_line": 1, "end_line": 3, "exists": true, "in_bounds": true }),
        serde_json::json!({ "doc": "docs/guide.md", "line": 4, "target": "src/a.rs", "start_line": 9, "end_line": null, "exists": true, "in_bounds": false }),
        serde_json::json!({ "doc": "docs/guide.md", "line": 5, "target": "src/a.rs", "start_line": 3, "end_line": 1, "exists": true, "in_bounds": false }),
        serde_json::json!({ "doc": "docs/guide.md", "line": 6, "target": "src/missing.rs", "start_line": 1, "end_line": null, "exists": false, "in_bounds": false }),
        serde_json::json!({ "doc": "docs/guide.md", "line": 7, "target": "ignored.rs", "start_line": 1, "end_line": null, "exists": false, "in_bounds": false }),
    ];
    assert_eq!(hits.len(), 8, "{hits:?}");
    assert_eq!(&hits[..7], &expected);
    assert_eq!(hits[7]["exists"], false);
    assert_eq!(hits[7]["in_bounds"], false);

    let _ = fs::remove_dir_all(&work_dir);
    let _ = fs::remove_dir_all(&outside_dir);
}

#[test]
fn checks_external_docs_and_cross_cwd_root_precedence() {
    let repo_dir = std::env::temp_dir().join("alterlife-lint-cli-check-citations-repo");
    let other_cwd = std::env::temp_dir().join("alterlife-lint-cli-check-citations-cwd");
    let _ = fs::remove_dir_all(&repo_dir);
    let _ = fs::remove_dir_all(&other_cwd);
    fs::create_dir_all(repo_dir.join("src")).unwrap();
    fs::create_dir_all(repo_dir.join("docs")).unwrap();
    fs::create_dir_all(&other_cwd).unwrap();

    fs::write(repo_dir.join("src/lib.rs"), "pub fn ok() {}\n").unwrap();
    fs::write(repo_dir.join("README.md"), "src/lib.rs:1\n").unwrap();
    fs::write(repo_dir.join("docs/a.md"), "src/lib.rs:1\n").unwrap();
    fs::write(other_cwd.join("README.md"), "src/wrong.rs:99\n").unwrap();
    let external_doc = other_cwd.join("external.md");
    fs::write(&external_doc, "src/lib.rs:1\n").unwrap();

    let from_dot = run_check_citations_json(&repo_dir, &[Path::new(".")], Some(&other_cwd));
    let from_dot_docs: Vec<&str> = from_dot
        .iter()
        .filter_map(|entry| entry["doc"].as_str())
        .collect();
    assert_eq!(from_dot_docs, vec!["README.md", "docs/a.md"]);

    let from_readme =
        run_check_citations_json(&repo_dir, &[Path::new("README.md")], Some(&other_cwd));
    assert_eq!(from_readme.len(), 1, "{from_readme:?}");
    assert_eq!(
        (
            from_readme[0]["target"].as_str(),
            from_readme[0]["exists"].as_bool()
        ),
        (Some("src/lib.rs"), Some(true))
    );

    let external = run_check_citations_json(&repo_dir, &[&external_doc], None);
    assert_eq!(
        (
            external.len(),
            external[0]["doc"].as_str(),
            external[0]["in_bounds"].as_bool()
        ),
        (
            1,
            Some(external_doc.to_string_lossy().replace('\\', "/").as_str()),
            Some(true)
        )
    );

    let relative_external =
        run_check_citations_json(&repo_dir, &[Path::new("external.md")], Some(&other_cwd));
    assert_eq!(
        (
            relative_external.len(),
            relative_external[0]["doc"].as_str(),
            relative_external[0]["in_bounds"].as_bool()
        ),
        (1, Some("external.md"), Some(true))
    );

    let _ = fs::remove_dir_all(&repo_dir);
    let _ = fs::remove_dir_all(&other_cwd);
}

#[test]
fn deduplicates_check_citations_inputs_by_canonical_path() {
    let repo_dir = std::env::temp_dir().join("alterlife-lint-cli-check-citations-dedup");
    let _ = fs::remove_dir_all(&repo_dir);
    fs::create_dir_all(repo_dir.join("src")).unwrap();
    fs::create_dir_all(repo_dir.join("docs")).unwrap();
    fs::write(repo_dir.join("src/lib.rs"), "pub fn ok() {}\n").unwrap();
    fs::write(repo_dir.join("docs/a.md"), "src/lib.rs:1\n").unwrap();

    let deduped = run_check_citations_json(
        &repo_dir,
        &[
            Path::new("./docs/a.md"),
            Path::new("docs/a.md"),
            Path::new("docs"),
        ],
        None,
    );
    assert_eq!(deduped.len(), 1, "{deduped:?}");
    assert_eq!(deduped[0]["doc"], "docs/a.md");

    let _ = fs::remove_dir_all(&repo_dir);
}

#[test]
fn returns_exit_code_two_for_invalid_check_citations_arguments() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-cli-check-citations-errors");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).unwrap();

    let sample_doc = work_dir.join("README.md");
    fs::write(&sample_doc, "# ok\n").unwrap();

    let missing_root = Command::new(bin_path())
        .args(["check-citations", "--root"])
        .arg(work_dir.join("missing"))
        .arg("README.md")
        .output()
        .unwrap();
    assert_eq!(missing_root.status.code(), Some(2));

    let file_root = Command::new(bin_path())
        .args(["check-citations", "--root"])
        .arg(&sample_doc)
        .arg("README.md")
        .output()
        .unwrap();
    assert_eq!(file_root.status.code(), Some(2));

    let missing_doc = Command::new(bin_path())
        .args(["check-citations", "--root"])
        .arg(&work_dir)
        .arg("missing.md")
        .output()
        .unwrap();
    assert_eq!(missing_doc.status.code(), Some(2));

    let _ = fs::remove_dir_all(&work_dir);
}
