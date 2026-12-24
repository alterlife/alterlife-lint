use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn bin_path() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_alterlife-lint"))
}

fn lint_json(args: &[&str], target: &Path) -> (bool, Vec<serde_json::Value>) {
    let mut cmd_args = vec!["lint", "--format", "json"];
    cmd_args.extend_from_slice(args);
    let out = Command::new(bin_path())
        .args(&cmd_args)
        .arg(target)
        .output()
        .unwrap();
    let parsed: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    (out.status.success(), parsed.as_array().unwrap().clone())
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

    let (ok, diags) = lint_json(&[], &work_dir);
    assert!(!ok);
    for rule in [
        "gof-pattern-name",
        "vague-function-name",
        "boolean-predicate-name",
        "no-unsafe",
        "no-unwrap",
        "max-params",
        "no-redundant-boolean",
        "no-else-after-return",
        "no-debug-print",
    ] {
        assert!(
            diags.iter().any(|diag| diag["rule"] == rule),
            "missing {rule}"
        );
    }

    let text_out = Command::new(bin_path())
        .args(["lint"])
        .arg(&work_dir)
        .output()
        .unwrap();
    assert_eq!(text_out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&text_out.stderr).contains("[gof-pattern-name]"));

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

    let (ok, diags) = lint_json(&["--profile", "standard"], &warn_file);
    assert!(ok);
    assert!(diags
        .iter()
        .any(|diag| diag["rule"] == "max-params" && diag["severity"] == "warn"));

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

    let (ok, diags) = lint_json(&[], &test_file);
    assert!(!ok);
    assert!(diags.iter().any(|d| d["rule"] == "ticket-test-name"));
    assert!(diags.iter().any(|d| d["rule"] == "no-else-after-return"));
    assert!(!diags.iter().any(|d| d["rule"] == "no-unwrap"));

    let _ = fs::remove_dir_all(&work_dir);
}

#[test]
fn checks_markdown_unicode_and_skill_frontmatter() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-cli-docs");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).unwrap();

    fs::write(work_dir.join("ok.md"), "\u{250c}\u{2500}\u{2192}\u{2518}\n").unwrap();
    fs::write(work_dir.join("SKILL.md"), "---\nname: demo\n---\nBody\n").unwrap();

    let (ok, diags) = lint_json(&[], &work_dir);
    assert!(!ok);
    assert!(diags.iter().any(|d| d["rule"] == "skill-frontmatter"));
    assert!(!diags.iter().any(|d| d["rule"] == "ascii"));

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

    let (ok, diags) = lint_json(&[], &work_dir);
    assert!(!ok);
    for rule in [
        "unused-import",
        "unused-private-fn",
        "unused-local",
        "unreachable-code",
    ] {
        assert!(diags.iter().any(|d| d["rule"] == rule), "missing {rule}");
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
        "\
#[allow(dead_code)]
use std::collections::HashMap;
// First compute flag
pub fn fetch_ready() -> i32 {
    let outer = 1;
    let outer = 2;
    let parsed = \"1\".parse::<i32>().expect(\"bad\");
    \"1\".parse::<i32>().ok();
    println!(\"{parsed}\");
    outer
}
",
    )
    .unwrap();
    fs::write(
        work_dir.join("bad.ts"),
        "\
// @ts-ignore
// changed to batch API
export function readFlag(items: string[]) {
  try { console.warn(items.length); } catch {}
  return items.length > 0;
}
",
    )
    .unwrap();
    fs::write(
        work_dir.join("bad.py"),
        "\
# noqa: F401
def compute_flag(count):
    try:
        return count > 0
    except ValueError:
        pass
",
    )
    .unwrap();

    let (ok, diags) = lint_json(&[], &work_dir);
    assert!(!ok);
    for rule in [
        "no-suppression",
        "no-swallowed-error",
        "no-narration-comment",
        "no-debug-print",
        "unused-import",
        "unused-local",
        "boolean-predicate-name",
    ] {
        assert!(
            diags.iter().any(|diag| diag["rule"] == rule),
            "missing {rule}: {diags:?}"
        );
    }

    let _ = fs::remove_dir_all(&work_dir);
}
