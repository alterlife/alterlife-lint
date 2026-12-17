use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn bin_path() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_alterlife-lint"))
}

#[test]
fn enforces_strict_defaults_and_standard_profile_severities() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-test-strict-suite");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).unwrap();

    fs::write(
        work_dir.join("bad.ts"),
        "\
// const deadCode = 1;
export function handleData(aa: number, bb: number, cc: number, dd: number, ee: number): boolean {
  const legacy_flag = aa == true;
  if (aa > 0 && bb > 0 && cc > 0 && dd > 0 && ee > 0 && aa < 9 && bb < 9 && cc < 9) {
    return legacy_flag;
  } else {
    console.log(aa);
    return false;
  }
}
export function fetchStatus(flag: boolean): boolean {
  if (flag) { return true; }
  if (!flag) { return false; }
  if (flag) { return true; }
  if (!flag) { return false; }
  return false;
}
",
    )
    .unwrap();

    let bad_rs = work_dir.join("bad.rs");
    fs::write(
        &bad_rs,
        "pub struct AuthFactory;\npub fn process_user() -> bool { unsafe {}; Some(1).unwrap() > 0 }\n",
    )
    .unwrap();

    let strict_out = Command::new(bin_path())
        .args(["lint", "--format", "json"])
        .arg(&work_dir)
        .output()
        .unwrap();
    assert!(!strict_out.status.success());

    let diags: serde_json::Value = serde_json::from_slice(&strict_out.stdout).unwrap();
    let arr = diags.as_array().unwrap();
    let has_rule = |rule: &str, severity: &str| {
        arr.iter()
            .any(|diag| diag["rule"] == rule && diag["severity"] == severity)
    };

    assert!(has_rule("no-commented-code", "error"));
    assert!(has_rule("vague-function-name", "error"));
    assert!(has_rule("boolean-predicate-name", "error"));
    assert!(has_rule("max-params", "error"));
    assert!(has_rule("max-complexity", "error"));
    assert!(has_rule("no-else-after-return", "error"));
    assert!(has_rule("no-redundant-boolean", "error"));
    assert!(has_rule("no-debug-print", "error"));
    assert!(has_rule("transition-identifier", "error"));
    assert!(has_rule("max-returns", "error"));
    assert!(has_rule("gof-pattern-name", "error"));
    assert!(has_rule("no-unsafe", "error"));
    assert!(has_rule("no-unwrap", "error"));

    let warn_only_ts = work_dir.join("warn_only.ts");
    fs::write(
        &warn_only_ts,
        "export function checkWarnOnly(alpha: number, beta: number, gamma: number, delta: number, epsilon: number): void {}\n",
    )
    .unwrap();

    let standard_warn_out = Command::new(bin_path())
        .args(["lint", "--profile", "standard", "--format", "json"])
        .arg(&warn_only_ts)
        .output()
        .unwrap();
    assert!(
        standard_warn_out.status.success(),
        "standard profile should exit 0 when only style/size warnings exist"
    );
    let std_diags: serde_json::Value = serde_json::from_slice(&standard_warn_out.stdout).unwrap();
    assert!(std_diags
        .as_array()
        .unwrap()
        .iter()
        .any(|diag| diag["rule"] == "max-params" && diag["severity"] == "warn"));

    let standard_err_out = Command::new(bin_path())
        .args(["lint", "--profile", "standard", "--format", "json"])
        .arg(&bad_rs)
        .output()
        .unwrap();
    assert!(!standard_err_out.status.success());
    let std_err_diags: serde_json::Value =
        serde_json::from_slice(&standard_err_out.stdout).unwrap();
    assert!(std_err_diags
        .as_array()
        .unwrap()
        .iter()
        .any(|diag| diag["rule"] == "gof-pattern-name" && diag["severity"] == "error"));

    let _ = fs::remove_dir_all(&work_dir);
}
