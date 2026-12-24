use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn bin_path() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_alterlife-lint"))
}

#[test]
fn preserves_toml_overrides_and_defaults_across_cli_profile_and_relative_paths() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-test-config-merge");
    let nested_dir = work_dir.join("src");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&nested_dir).unwrap();

    fs::write(
        work_dir.join("alterlife-lint.toml"),
        "\
profile = \"standard\"

[rules]
no-debug-print = \"off\"

[naming]
allow_identifiers = [\"cfg\"]
",
    )
    .unwrap();

    fs::write(
        nested_dir.join("entry.ts"),
        "\
export function main(): void {
  const cfg = 1;
  console.log(cfg);
}
",
    )
    .unwrap();

    let out = Command::new(bin_path())
        .current_dir(&nested_dir)
        .args([
            "lint",
            "--profile",
            "strict",
            "--format",
            "json",
            "entry.ts",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stdout: {}",
        String::from_utf8_lossy(&out.stdout)
    );
    let diagnostics: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(diagnostics.as_array().unwrap().is_empty());

    let _ = fs::remove_dir_all(&work_dir);
}

#[test]
fn honors_explicit_config_excludes_and_returns_exit_code_two_on_errors() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-test-config-exclude");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(work_dir.join("ignored")).unwrap();

    fs::write(
        work_dir.join("ignored/skip.rs"),
        "pub fn bad_ignored() { unsafe {}; }\n",
    )
    .unwrap();

    let cfg_path = work_dir.join("custom.toml");
    fs::write(&cfg_path, "exclude = [\"ignored/**\"]\n").unwrap();

    let lint_out = Command::new(bin_path())
        .args(["lint", "--format", "json", "--config"])
        .arg(&cfg_path)
        .arg(&work_dir)
        .output()
        .unwrap();
    assert!(lint_out.status.success());
    let diagnostics: serde_json::Value = serde_json::from_slice(&lint_out.stdout).unwrap();
    assert!(diagnostics.as_array().unwrap().is_empty());

    let missing_out = Command::new(bin_path())
        .args(["lint"])
        .arg(work_dir.join("does-not-exist.rs"))
        .output()
        .unwrap();
    assert_eq!(missing_out.status.code(), Some(2));

    let _ = fs::remove_dir_all(&work_dir);
}
