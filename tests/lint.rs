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
        diagnostic["rule"] == "text/allowed-chars"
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

#[test]
fn parses_and_emits_review_severity_with_exit_zero() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-cli-review-severity");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).unwrap();

    fs::write(
        work_dir.join("alterlife-lint.toml"),
        "\
profile = \"strict\"

[rules]
\"hygiene/no-todo\" = \"review\"

[[custom_rules]]
id = \"custom/check-note\"
match = \"file\"
pattern = \"REVIEW_ME\"
severity = \"review\"
message = \"Confirm this marker\"
",
    )
    .unwrap();
    fs::write(
        work_dir.join("sample.rs"),
        "pub fn walk(rows: &[u8]) {\n    for i in 0..rows.len() {\n        let _ = rows[i];\n    }\n    // TODO: confirm wording\n    // REVIEW_ME\n}\n",
    )
    .unwrap();

    let (ok, diagnostics) = lint_json(&[], &work_dir);
    assert!(ok, "review-only output must exit 0: {diagnostics:?}");
    for expected_rule in [
        "naming/single-letter-id",
        "hygiene/no-todo",
        "custom/check-note",
    ] {
        assert!(
            diagnostics.iter().any(|diagnostic| {
                diagnostic["rule"] == expected_rule && diagnostic["severity"] == "review"
            }),
            "missing review diagnostic for {expected_rule}: {diagnostics:?}"
        );
    }

    let text_out = Command::new(bin_path())
        .args(["lint", work_dir.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(text_out.status.success());
    let stderr = String::from_utf8_lossy(&text_out.stderr);
    assert!(stderr.contains("(review)"), "{stderr}");

    let _ = fs::remove_dir_all(&work_dir);
}

fn single_letter_sites(
    diagnostics: &[serde_json::Value],
    file_suffix: &str,
) -> Vec<(u64, u64, String, String, String)> {
    let mut rows: Vec<(u64, u64, String, String, String)> = diagnostics
        .iter()
        .filter(|diagnostic| {
            diagnostic["path"]
                .as_str()
                .is_some_and(|path| path.ends_with(file_suffix))
                && diagnostic["rule"] == "naming/single-letter-id"
        })
        .map(|diagnostic| {
            let message = diagnostic["message"].as_str().unwrap();
            let quoted = message
                .split('\'')
                .nth(1)
                .unwrap_or_else(|| panic!("missing quoted identifier in {message}"));
            (
                diagnostic["line"].as_u64().unwrap(),
                diagnostic["column"].as_u64().unwrap(),
                diagnostic["rule"].as_str().unwrap().to_string(),
                diagnostic["severity"].as_str().unwrap().to_string(),
                quoted.to_string(),
            )
        })
        .collect();
    rows.sort_by_key(|row| (row.0, row.1));
    rows
}

fn expected_single_letter_sites(
    sites: &[(u64, u64, &str, &str)],
) -> Vec<(u64, u64, String, String, String)> {
    sites
        .iter()
        .map(|(line, column, severity, name)| {
            (
                *line,
                *column,
                "naming/single-letter-id".to_string(),
                (*severity).to_string(),
                (*name).to_string(),
            )
        })
        .collect()
}

fn write_loop_header_fixtures(work_dir: &std::path::Path) {
    fs::write(
        work_dir.join("loop.rs"),
        "\
fn demo(rows: &[Vec<u8>], maybe_limit: Option<usize>) {
    for i in 0..rows.len() {
        let i = rows[i].len();
        let _ = i;
    }
    for row in { let i = 1; 0..i } { let _ = row; }
    for row in if let Some(j) = maybe_limit { 0..j } else { 0..1 } { let _ = row; }
    for row in rows.iter().map(|k| k) { let _ = row; }
    for x in rows { let _ = x; }
}
",
    )
    .unwrap();
    fs::write(
        work_dir.join("loop.py"),
        "\
def demo(rows, pairs):
    for k in range(len(rows)):
        z = k
    else:
        i = 0
    for i, *j in pairs:
        pass
    for (x, y) in pairs:
        pass
    for [j, k] in pairs:
        pass
",
    )
    .unwrap();
    fs::write(
        work_dir.join("loop.ts"),
        "\
function demo(items: number[], record: Record<string, number>): void {
    for (let i = 0; i < items.length; i++) { const q = i; void q; }
    for (const j of items) { void j; }
    for (const k in record) { void k; }
    for (let i = (() => { const j = 1; return j; })(); i < 1; i++) { void i; }
}
",
    )
    .unwrap();
}

#[test]
fn emits_review_for_ijk_in_for_headers_only_and_respects_off() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-cli-loop-header-review");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).unwrap();
    write_loop_header_fixtures(&work_dir);

    let (ok, diagnostics) = lint_json(&[], &work_dir);
    assert!(!ok);
    assert_eq!(
        single_letter_sites(&diagnostics, "loop.rs"),
        expected_single_letter_sites(&[
            (2, 9, "review", "i"),
            (3, 13, "error", "i"),
            (6, 22, "error", "i"),
            (7, 28, "error", "j"),
            (8, 33, "error", "k"),
            (9, 9, "error", "x"),
        ])
    );
    assert_eq!(
        single_letter_sites(&diagnostics, "loop.py"),
        expected_single_letter_sites(&[
            (2, 9, "review", "k"),
            (3, 9, "error", "z"),
            (5, 9, "error", "i"),
            (6, 9, "review", "i"),
            (6, 13, "review", "j"),
            (8, 10, "error", "x"),
            (8, 13, "error", "y"),
            (10, 10, "review", "j"),
            (10, 13, "review", "k"),
        ])
    );
    assert_eq!(
        single_letter_sites(&diagnostics, "loop.ts"),
        expected_single_letter_sites(&[
            (2, 14, "review", "i"),
            (2, 52, "error", "q"),
            (3, 16, "review", "j"),
            (4, 16, "review", "k"),
            (5, 14, "review", "i"),
            (5, 33, "error", "j"),
        ])
    );

    fs::write(
        work_dir.join("alterlife-lint.toml"),
        "profile = \"strict\"\n\n[rules]\n\"naming/single-letter-id\" = \"off\"\n",
    )
    .unwrap();
    let (_, off_diagnostics) = lint_json(&[], &work_dir);
    assert!(single_letter_sites(&off_diagnostics, "loop.rs").is_empty());
    assert!(single_letter_sites(&off_diagnostics, "loop.py").is_empty());
    assert!(single_letter_sites(&off_diagnostics, "loop.ts").is_empty());

    let _ = fs::remove_dir_all(&work_dir);
}
