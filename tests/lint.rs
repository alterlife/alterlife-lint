use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn bin_path() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_alterlife-lint"))
}

fn lint_json(extra_arguments: &[&str], target: &Path) -> (bool, Vec<serde_json::Value>) {
    let mut command_arguments = vec!["lint", "--format", "json"];
    command_arguments.extend_from_slice(extra_arguments);
    let output = Command::new(bin_path())
        .args(&command_arguments)
        .arg(target)
        .output()
        .unwrap();
    let parsed: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    (output.status.success(), parsed.as_array().unwrap().clone())
}

#[test]
fn enforces_strict_rules_and_emits_text_diagnostics_on_stderr() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-cli-strict");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).unwrap();

    fs::write(
        work_dir.join("bad.rs"),
        "pub struct AuthFactory;\npub fn process_user() -> bool { true }\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("bad.ts"),
        "export function handleData(aa: number, bb: number, cc: number, dd: number, ee: number, ff: number) {\n  // TODO: clean up\n  return aa + bb + cc + dd + ee + ff;\n}\n",
    )
    .unwrap();

    let (ok, diagnostics) = lint_json(&[], &work_dir);
    assert!(!ok);
    for rule in [
        "naming/gof-pattern",
        "naming/vague-function",
        "naming/boolean-predicate",
        "complexity/max-params",
        "hygiene/no-todo",
    ] {
        assert!(
            diagnostics
                .iter()
                .any(|diagnostic| diagnostic["rule"] == rule),
            "missing {rule}: {diagnostics:?}"
        );
    }

    let text_out = Command::new(bin_path())
        .args(["lint"])
        .arg(&work_dir)
        .output()
        .unwrap();
    assert_eq!(text_out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&text_out.stderr).contains("[naming/gof-pattern]"));

    let _ = fs::remove_dir_all(&work_dir);
}

#[test]
fn downgrades_quality_rules_to_warn_under_standard_profile() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-cli-standard");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).unwrap();

    let warn_file = work_dir.join("params.ts");
    fs::write(
        &warn_file,
        "export function sumSix(aa: number, bb: number, cc: number, dd: number, ee: number, ff: number): void {}\n",
    )
    .unwrap();

    let (ok, diagnostics) = lint_json(&["--profile", "standard"], &warn_file);
    assert!(ok);
    assert!(diagnostics.iter().any(|diagnostic| {
        diagnostic["rule"] == "complexity/max-params" && diagnostic["severity"] == "warn"
    }));

    let _ = fs::remove_dir_all(&work_dir);
}

#[test]
fn enforces_test_file_rules_and_ticket_test_names_while_exempting_suppressions() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-cli-test-rules");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(work_dir.join("tests")).unwrap();

    let test_file = work_dir.join("tests/sample.rs");
    fs::write(
        &test_file,
        "\
#[allow(dead_code)]
pub fn test_issue_123() {
    // TODO: fix naming
    let picked = Some(1).unwrap();
    let _ = picked;
}
",
    )
    .unwrap();

    let (ok, diagnostics) = lint_json(&[], &test_file);
    assert!(!ok);
    assert!(diagnostics
        .iter()
        .any(|diagnostic| diagnostic["rule"] == "naming/ticket-test"));
    assert!(diagnostics
        .iter()
        .any(|diagnostic| diagnostic["rule"] == "hygiene/no-todo"));
    assert!(!diagnostics
        .iter()
        .any(|diagnostic| diagnostic["rule"] == "hygiene/no-suppression"));

    let _ = fs::remove_dir_all(&work_dir);
}

#[test]
fn checks_markdown_unicode_allowlist_from_presets() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-cli-docs");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).unwrap();

    fs::write(work_dir.join("ok.md"), "\u{250c}\u{2500}\u{2192}\u{2518}\n").unwrap();
    fs::write(work_dir.join("bad.md"), "em\u{2014}dash\n").unwrap();

    let (ok, diagnostics) = lint_json(&[], &work_dir);
    assert!(!ok);
    assert!(diagnostics.iter().any(|diagnostic| {
        diagnostic["rule"] == "text/ascii"
            && diagnostic["path"]
                .as_str()
                .is_some_and(|path| path.ends_with("bad.md"))
    }));
    assert!(!diagnostics.iter().any(|diagnostic| {
        diagnostic["path"]
            .as_str()
            .is_some_and(|path| path.ends_with("ok.md"))
    }));

    let _ = fs::remove_dir_all(&work_dir);
}

#[test]
fn detects_unused_private_fns_across_languages() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-cli-unused-priv");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).unwrap();

    fs::write(
        work_dir.join("dead.ts"),
        "function staleHelper() {}\nexport function activeFn(): number { return 0; }\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("dead.py"),
        "def _stale_py():\n    return 1\ndef active_py():\n    return 2\n",
    )
    .unwrap();

    let (ok, diagnostics) = lint_json(&[], &work_dir);
    assert!(!ok);
    let unused_count = diagnostics
        .iter()
        .filter(|diagnostic| diagnostic["rule"] == "hygiene/unused-private-fn")
        .count();
    assert_eq!(unused_count, 2, "{diagnostics:?}");

    let _ = fs::remove_dir_all(&work_dir);
}

#[test]
fn catches_suppressions_narration_and_inferred_bool_names() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-cli-reviewability");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).unwrap();

    fs::write(
        work_dir.join("bad.rs"),
        "#[allow(dead_code)]\n// Step 1: compute flag\npub fn fetch_ready() -> i32 { 1 }\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("bad.ts"),
        "// @ts-ignore\n// changed to batch API\nexport function readFlag(items: string[]) {\n  return items.length > 0;\n}\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("bad.py"),
        "# noqa: F401\ndef compute_flag(count):\n    return count > 0\ndef swallow(fn):\n    try:\n        return fn()\n    except ValueError:\n        pass\n",
    )
    .unwrap();

    let (ok, diagnostics) = lint_json(&[], &work_dir);
    assert!(!ok);
    let has = |file_suffix: &str, rule: &str, line: u64| {
        diagnostics.iter().any(|diagnostic| {
            diagnostic["path"]
                .as_str()
                .is_some_and(|file_path| file_path.ends_with(file_suffix))
                && diagnostic["rule"] == rule
                && diagnostic["line"] == line
        })
    };
    let expected = [
        ("bad.rs", "hygiene/no-suppression", 1),
        ("bad.rs", "hygiene/no-narration-comment", 2),
        ("bad.ts", "hygiene/no-suppression", 1),
        ("bad.ts", "hygiene/no-narration-comment", 2),
        ("bad.ts", "naming/boolean-predicate", 3),
        ("bad.py", "hygiene/no-suppression", 1),
        ("bad.py", "naming/boolean-predicate", 2),
    ];
    for (file_suffix, rule, line) in expected {
        assert!(
            has(file_suffix, rule, line),
            "missing {file_suffix}:{line} {rule} in {diagnostics:?}"
        );
    }
    assert!(
        !has("bad.py", "naming/boolean-predicate", 4),
        "{diagnostics:?}"
    );

    let _ = fs::remove_dir_all(&work_dir);
}

#[test]
fn checks_rust_let_condition_and_python_only_tmp_path_exemption() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-cli-round5-naming");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).unwrap();

    fs::write(
        work_dir.join("let_cond.rs"),
        "pub fn inspect(maybe_item: Option<i32>) -> i32 { if let Some(cond) = maybe_item { return cond; } 0 }\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("tmp_path.ts"),
        "export function testTemp(): number { const tmp_path = 1; return tmp_path; }\n",
    )
    .unwrap();

    let (ok, diagnostics) = lint_json(&[], &work_dir);
    assert!(!ok);
    let cond_flagged = diagnostics.iter().any(|diagnostic| {
        diagnostic["rule"] == "naming/abbreviated-id"
            && diagnostic["message"]
                .as_str()
                .is_some_and(|message| message.contains("'cond'"))
    });
    let fixture_name_flagged = diagnostics.iter().any(|diagnostic| {
        diagnostic["rule"] == "naming/transition-id"
            && diagnostic["path"]
                .as_str()
                .is_some_and(|path| path.ends_with("tmp_path.ts"))
    });
    assert!(cond_flagged, "{diagnostics:?}");
    assert!(fixture_name_flagged, "{diagnostics:?}");

    let _ = fs::remove_dir_all(&work_dir);
}
