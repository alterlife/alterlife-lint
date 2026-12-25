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
        "pub struct AuthFactory;\npub fn process_user() -> bool { unsafe {}; Some(1).unwrap() > 0 }\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("bad.ts"),
        "export function handleData(aa: number, bb: number, cc: number, dd: number, ee: number, ff: number) {\n  if (aa == true) { return 1; } else { console.log(bb); return 2; }\n}\n",
    )
    .unwrap();

    let (ok, diagnostics) = lint_json(&[], &work_dir);
    assert!(!ok);
    for rule in [
        "naming/gof-pattern",
        "naming/vague-function",
        "naming/boolean-predicate",
        "rust/no-unsafe",
        "rust/no-unwrap",
        "complexity/max-params",
        "hygiene/no-redundant-boolean",
        "hygiene/no-else-after-return",
        "hygiene/no-debug-print",
    ] {
        assert!(
            diagnostics
                .iter()
                .any(|diagnostic| diagnostic["rule"] == rule),
            "missing {rule}"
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
fn enforces_test_file_rules_and_ticket_test_names_while_exempting_unwrap() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-cli-test-rules");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(work_dir.join("tests")).unwrap();

    let test_file = work_dir.join("tests/sample.rs");
    fs::write(
        &test_file,
        "\
pub fn test_issue_123() {
    let picked = Some(1).unwrap();
    if picked == 1 { return; } else { let _ = picked; }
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
        .any(|diagnostic| diagnostic["rule"] == "hygiene/no-else-after-return"));
    assert!(!diagnostics
        .iter()
        .any(|diagnostic| diagnostic["rule"] == "rust/no-unwrap"));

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
    assert!(diagnostics
        .iter()
        .any(|diagnostic| diagnostic["rule"] == "text/ascii"
            && diagnostic["path"]
                .as_str()
                .is_some_and(|path| path.ends_with("bad.md"))));
    assert!(!diagnostics.iter().any(|diagnostic| diagnostic["path"]
        .as_str()
        .is_some_and(|path| path.ends_with("ok.md"))));

    let _ = fs::remove_dir_all(&work_dir);
}

#[test]
fn detects_unused_imports_locals_private_fns_and_unreachable_code() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-cli-unused");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).unwrap();

    fs::write(
        work_dir.join("dead.ts"),
        "\
import { staleImport } from './mod';
function staleHelper() {}
export function activeFn(unusedParam: number): number {
  const staleVar = 1;
  return 0;
  const deadStmt = 2;
}
",
    )
    .unwrap();

    let (ok, diagnostics) = lint_json(&[], &work_dir);
    assert!(!ok);
    for rule in [
        "hygiene/unused-import",
        "hygiene/unused-private-fn",
        "hygiene/unused-local",
        "hygiene/unreachable-code",
    ] {
        assert!(
            diagnostics
                .iter()
                .any(|diagnostic| diagnostic["rule"] == rule),
            "missing {rule}"
        );
    }

    let _ = fs::remove_dir_all(&work_dir);
}

#[test]
fn catches_suppressions_swallowed_errors_narration_and_inferred_bool_names() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-cli-reviewability");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).unwrap();

    fs::write(
        work_dir.join("bad.rs"),
        "#[allow(dead_code)]\n// Step 1: compute flag\npub fn fetch_ready() -> i32 {\n    let outer = 1;\n    let outer = 2;\n    let parsed = \"1\".parse::<i32>().expect(\"bad\");\n    \"1\".parse::<i32>().ok();\n    println!(\"{parsed}\");\n    outer\n}\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("bad.ts"),
        "// @ts-ignore\n// changed to batch API\nexport function readFlag(items: string[]) {\n  try { console.warn(items.length); } catch {}\n  return items.length > 0;\n}\n",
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
        ("bad.rs", "hygiene/unused-local", 4),
        ("bad.rs", "rust/no-unwrap", 6),
        ("bad.rs", "hygiene/no-swallowed-error", 7),
        ("bad.rs", "hygiene/no-debug-print", 8),
        ("bad.ts", "hygiene/no-suppression", 1),
        ("bad.ts", "hygiene/no-narration-comment", 2),
        ("bad.ts", "naming/boolean-predicate", 3),
        ("bad.ts", "hygiene/no-debug-print", 4),
        ("bad.ts", "hygiene/no-swallowed-error", 4),
        ("bad.py", "hygiene/no-suppression", 1),
        ("bad.py", "naming/boolean-predicate", 2),
        ("bad.py", "hygiene/no-swallowed-error", 7),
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
fn checks_nonlocal_defaults_and_destructuring_targets() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-cli-scopes");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).unwrap();

    fs::write(
        work_dir.join("nonlocal.py"),
        "\
def make_counter(seed):
    count = seed
    def inc(step=count):
        nonlocal count
        count = count + step
        return count
    return inc
",
    )
    .unwrap();
    fs::write(
        work_dir.join("default_shadow.py"),
        "\
def outer(x_val):
    def inner(x_val=x_val):
        return x_val
    return inner()
",
    )
    .unwrap();
    fs::write(
        work_dir.join("tuple_dead.py"),
        "\
def check_pair():
    stale = 1
    stale, kept = 2, 3
    return kept
",
    )
    .unwrap();
    fs::write(
        work_dir.join("pair_dead.ts"),
        "\
export function readPair(obj: { raw: number }): void {
  const raw = 2;
  const { raw: _kept } = obj;
}
",
    )
    .unwrap();

    let (ok, diagnostics) = lint_json(&[], &work_dir);
    assert!(!ok);
    let unused: Vec<(&str, u64)> = diagnostics
        .iter()
        .filter(|diagnostic| diagnostic["rule"] == "hygiene/unused-local")
        .map(|diagnostic| {
            let name = diagnostic["path"]
                .as_str()
                .and_then(|path| path.rsplit('/').next())
                .unwrap_or("");
            (name, diagnostic["line"].as_u64().unwrap_or(0))
        })
        .collect();
    assert_eq!(
        unused,
        vec![("pair_dead.ts", 2), ("tuple_dead.py", 2)],
        "{diagnostics:?}"
    );

    let _ = fs::remove_dir_all(&work_dir);
}

#[test]
fn checks_nested_destructuring_and_param_defaults() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-cli-nested-defaults");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).unwrap();

    fs::write(
        work_dir.join("nested.ts"),
        "\
export function readNested(items: { pair?: number[] }): number {
  const fallback = 42;
  const { pair: [first = fallback] = [] } = items;
  return first;
}

export function makeReader(outerFallback: { picked?: number }): () => number {
  const nestedFallback = 7;
  function inner({ picked = nestedFallback } = outerFallback): number {
    return picked;
  }
  return inner;
}
",
    )
    .unwrap();

    let (ok, diagnostics) = lint_json(&[], &work_dir);
    assert!(ok, "{diagnostics:?}");
    let unused: Vec<&serde_json::Value> = diagnostics
        .iter()
        .filter(|diagnostic| diagnostic["rule"] == "hygiene/unused-local")
        .collect();
    assert!(unused.is_empty(), "{unused:?}");

    let _ = fs::remove_dir_all(&work_dir);
}

#[test]
fn checks_rust_pattern_shadowing_and_single_nested_block_diagnostic() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-cli-round5-scopes");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).unwrap();

    fs::write(
        work_dir.join("shadow.rs"),
        "pub fn sum_mapped(items: &[i32]) -> i32 { let value = 1; items.iter().map(|&value| value).sum() }\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("nested_block.ts"),
        "export function outer(): void { function inner(flag: boolean): void { if (flag) { const unusedValue = 1; } } inner(true); }\n",
    )
    .unwrap();

    let (ok, diagnostics) = lint_json(&[], &work_dir);
    assert!(!ok);
    let shadow_unused = diagnostics
        .iter()
        .filter(|diagnostic| {
            diagnostic["rule"] == "hygiene/unused-local"
                && diagnostic["path"]
                    .as_str()
                    .is_some_and(|path| path.ends_with("shadow.rs"))
        })
        .count();
    let nested_unused = diagnostics
        .iter()
        .filter(|diagnostic| {
            diagnostic["rule"] == "hygiene/unused-local"
                && diagnostic["path"]
                    .as_str()
                    .is_some_and(|path| path.ends_with("nested_block.ts"))
        })
        .count();
    assert_eq!(shadow_unused, 1, "{diagnostics:?}");
    assert_eq!(nested_unused, 1, "{diagnostics:?}");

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
