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
\"hygiene/no-narration-comment\" = \"off\"

[naming]
allow_identifiers = [\"cfg\"]
",
    )
    .unwrap();

    fs::write(
        nested_dir.join("entry.ts"),
        "\
// Step 1: define config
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
fn honors_ignores_extends_config_overrides_and_custom_file_rules() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-test-config-flat");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(work_dir.join("ignored")).unwrap();
    fs::create_dir_all(work_dir.join("notes")).unwrap();

    fs::write(
        work_dir.join("ignored/skip.rs"),
        "// TODO: ignored\npub fn keep_alive() {}\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("notes/draft.txt"),
        "forbidden_marker ok\u{2014}dash forbidden_marker\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("base.toml"),
        "\
extends = [\"preset:strict\"]
ignores = [\"ignored/**\"]
",
    )
    .unwrap();
    let cfg_path = work_dir.join("custom.toml");
    fs::write(
        &cfg_path,
        "\
extends = [\"base.toml\"]

[[config]]
files = [\"notes/**\"]
rules = { \"text/allowed-chars\" = \"warn\" }

[[custom_rules]]
id = \"custom/no-marker\"
match = \"file\"
severity = \"error\"
message = \"Marker forbidden\"
files = [\"notes/*.txt\"]
pattern = \"forbidden_marker\"
",
    )
    .unwrap();

    let lint_out = Command::new(bin_path())
        .args(["lint", "--format", "json", "--config"])
        .arg(&cfg_path)
        .arg(&work_dir)
        .output()
        .unwrap();
    assert_eq!(lint_out.status.code(), Some(1));
    let diagnostics: serde_json::Value = serde_json::from_slice(&lint_out.stdout).unwrap();
    let entries = diagnostics.as_array().unwrap();
    assert_eq!(entries.len(), 3, "{entries:?}");
    let marker_count = entries
        .iter()
        .filter(|entry| entry["rule"] == "custom/no-marker")
        .count();
    assert_eq!(marker_count, 2, "{entries:?}");
    assert!(entries
        .iter()
        .any(|entry| entry["rule"] == "text/allowed-chars" && entry["severity"] == "warn"));

    let _ = fs::remove_dir_all(&work_dir);
}

#[test]
fn exits_two_on_unknown_config_keys_unknown_rules_and_missing_paths() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-test-config-errors");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).unwrap();

    let unknown_key = work_dir.join("unknown_key.toml");
    fs::write(&unknown_key, "bogus_option = true\n").unwrap();
    let unknown_rule = work_dir.join("unknown_rule.toml");
    fs::write(&unknown_rule, "[rules]\n\"fake/rule\" = \"error\"\n").unwrap();
    let unknown_preset = work_dir.join("unknown_preset.toml");
    fs::write(&unknown_preset, "extends = [\"preset:missing\"]\n").unwrap();

    for bad_config in [unknown_key, unknown_rule, unknown_preset] {
        let output = Command::new(bin_path())
            .args(["lint", "--config"])
            .arg(&bad_config)
            .arg(&work_dir)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{}", bad_config.display());
    }

    let missing_out = Command::new(bin_path())
        .args(["lint"])
        .arg(work_dir.join("does-not-exist.rs"))
        .output()
        .unwrap();
    assert_eq!(missing_out.status.code(), Some(2));

    let _ = fs::remove_dir_all(&work_dir);
}

#[test]
fn exits_two_on_circular_extends_bad_glob_bad_regex_bad_parser_and_unsupported_match() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-test-config-validation");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).unwrap();

    let cycle_first = work_dir.join("cycle_first.toml");
    let cycle_second = work_dir.join("cycle_second.toml");
    fs::write(&cycle_first, "extends = [\"cycle_second.toml\"]\n").unwrap();
    fs::write(&cycle_second, "extends = [\"cycle_first.toml\"]\n").unwrap();

    let bad_glob = work_dir.join("bad_glob.toml");
    fs::write(&bad_glob, "ignores = [\"[unclosed\"]\n").unwrap();

    let bad_regex = work_dir.join("bad_regex.toml");
    fs::write(
        &bad_regex,
        "[[custom_rules]]\nid = \"custom/bad\"\nmatch = \"file\"\nseverity = \"error\"\nmessage = \"Bad\"\npattern = \"(unclosed\"\n",
    )
    .unwrap();

    let bad_parser = work_dir.join("bad_parser.toml");
    fs::write(
        &bad_parser,
        "[[config]]\nfiles = [\"**/*.foo\"]\nparser = \"cobol\"\n",
    )
    .unwrap();

    let bad_match = work_dir.join("bad_match.toml");
    fs::write(
        &bad_match,
        "[[custom_rules]]\nid = \"custom/ast\"\nmatch = \"ast_query\"\nseverity = \"error\"\nmessage = \"Unsupported\"\npattern = \"foo\"\n",
    )
    .unwrap();

    let bad_toml = work_dir.join("bad_toml.toml");
    fs::write(&bad_toml, "rules = [unclosed\n").unwrap();

    for invalid_config in [
        cycle_first,
        bad_glob,
        bad_regex,
        bad_parser,
        bad_match,
        bad_toml,
    ] {
        let output = Command::new(bin_path())
            .args(["lint", "--config"])
            .arg(&invalid_config)
            .arg(&work_dir)
            .output()
            .unwrap();
        assert_eq!(
            output.status.code(),
            Some(2),
            "{}",
            invalid_config.display()
        );
    }

    let _ = fs::remove_dir_all(&work_dir);
}

#[test]
fn applies_config_block_precedence_parser_override_and_sibling_rule_isolation() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-test-config-precedence");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(work_dir.join("custom")).unwrap();

    fs::write(
        work_dir.join("custom/script.custom"),
        "// Step 1: check override\nexport function tooMany(first: number, second: number, third: number, fourth: number, fifth: number, sixth: number): void {}\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("comments.rs"),
        "// TODO: later\n// Step 1: fetch batch\npub fn keep_alive() {}\n",
    )
    .unwrap();

    let config_path = work_dir.join("precedence.toml");
    fs::write(
        &config_path,
        "\
[rules]
\"hygiene/no-todo\" = \"off\"
\"complexity/max-cyclomatic\" = \"off\"

[[config]]
files = [\"custom/**\"]
parser = \"typescript\"
rules = { \"hygiene/no-narration-comment\" = \"error\" }

[[config]]
files = [\"custom/*.custom\"]
rules = { \"hygiene/no-narration-comment\" = \"off\" }
",
    )
    .unwrap();

    let output = Command::new(bin_path())
        .args(["lint", "--format", "json", "--config"])
        .arg(&config_path)
        .arg(&work_dir)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let parsed: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let diagnostics = parsed.as_array().unwrap();
    assert!(diagnostics
        .iter()
        .any(|diagnostic| diagnostic["rule"] == "complexity/max-params"));
    assert!(diagnostics.iter().any(|diagnostic| {
        diagnostic["rule"] == "hygiene/no-narration-comment"
            && diagnostic["path"]
                .as_str()
                .is_some_and(|path| path.ends_with("comments.rs"))
    }));
    assert!(!diagnostics.iter().any(|diagnostic| {
        diagnostic["rule"] == "hygiene/no-narration-comment"
            && diagnostic["path"]
                .as_str()
                .is_some_and(|path| path.ends_with("script.custom"))
    }));
    assert!(!diagnostics
        .iter()
        .any(|diagnostic| diagnostic["rule"] == "hygiene/no-todo"));

    let _ = fs::remove_dir_all(&work_dir);
}

#[test]
fn supports_diamond_extends_partial_limits_and_preset_explicit_reset() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-test-config-diamond");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).unwrap();

    fs::write(
        work_dir.join("shared.toml"),
        "[limits]\nmax_params = 2\nmax_nesting = 2\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("branch_a.toml"),
        "extends = [\"shared.toml\"]\n[rules]\n\"hygiene/no-narration-comment\" = \"off\"\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("branch_b.toml"),
        "extends = [\"shared.toml\"]\n[limits]\nmax_complexity = 20\n",
    )
    .unwrap();
    let root_config = work_dir.join("root.toml");
    fs::write(
        &root_config,
        "extends = [\"branch_a.toml\", \"branch_b.toml\", \"preset:strict\"]\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("sample.rs"),
        "// Step 1: test preset reset\npub fn tri(first: i32, second: i32, third: i32) { let _ = (first, second, third); }\n",
    )
    .unwrap();

    let output = Command::new(bin_path())
        .args([
            "lint",
            "--profile",
            "standard",
            "--format",
            "json",
            "--config",
        ])
        .arg(&root_config)
        .arg(work_dir.join("sample.rs"))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    let parsed: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let diagnostics = parsed.as_array().unwrap();
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| diagnostic["rule"] == "complexity/max-params"),
        "{diagnostics:?}"
    );
    assert!(
        diagnostics.iter().any(
            |diagnostic| diagnostic["rule"] == "hygiene/no-narration-comment"
                && diagnostic["severity"] == "warn"
        ),
        "{diagnostics:?}"
    );

    let _ = fs::remove_dir_all(&work_dir);
}

#[test]
fn decouples_custom_rules_and_respects_top_level_rules_and_test_scope_overrides() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-test-config-decouple");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(work_dir.join("tests")).unwrap();
    fs::create_dir_all(work_dir.join("pages")).unwrap();

    fs::write(work_dir.join("notes.csv"), "col\u{2014}val\n").unwrap();
    fs::write(work_dir.join("off.sql"), "select '\u{2014}';\n").unwrap();
    fs::write(
        work_dir.join("pages/index.astro"),
        "---\nfunction unusedPageHelper() {}\n---\n",
    )
    .unwrap();
    let long_test = "pub fn entry() {}\n".repeat(4);
    fs::write(work_dir.join("tests/big.rs"), long_test).unwrap();

    let config_path = work_dir.join("config.toml");
    fs::write(
        &config_path,
        "\
[rules]
\"hygiene/unused-private-fn\" = \"error\"
[limits]
max_file_lines = 2
[[config]]
files = [\"tests/big.rs\"]
test_scope = false
[[custom_rules]]
id = \"custom/global\"
match = \"file\"
severity = \"error\"
message = \"Global hit\"
pattern = \"forbidden\"
[[custom_rules]]
id = \"custom/off\"
match = \"file\"
severity = \"off\"
message = \"Disabled\"
files = [\"*.sql\"]
pattern = \"select\"
",
    )
    .unwrap();

    let output = Command::new(bin_path())
        .args(["lint", "--format", "json", "--config"])
        .arg(&config_path)
        .arg(&work_dir)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let parsed: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let diagnostics = parsed.as_array().unwrap();
    assert!(
        !diagnostics.iter().any(|diagnostic| {
            diagnostic["path"]
                .as_str()
                .is_some_and(|path| path.ends_with("notes.csv") || path.ends_with("off.sql"))
        }),
        "{diagnostics:?}"
    );
    assert!(diagnostics.iter().any(|diagnostic| {
        diagnostic["rule"] == "hygiene/unused-private-fn"
            && diagnostic["path"]
                .as_str()
                .is_some_and(|path| path.ends_with("index.astro"))
    }));
    assert!(diagnostics.iter().any(|diagnostic| {
        diagnostic["rule"] == "text/max-file-lines"
            && diagnostic["path"]
                .as_str()
                .is_some_and(|path| path.ends_with("tests/big.rs"))
    }));

    let _ = fs::remove_dir_all(&work_dir);
}

#[test]
fn ignores_catch_all_config_for_builtin_gating_and_honors_allow_doc_unicode() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-test-config-unicode-catchall");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).unwrap();

    fs::write(work_dir.join("notes.csv"), "col\u{2014}val\n").unwrap();
    fs::write(work_dir.join("arrow.txt"), "flow \u{2192} done\n").unwrap();

    let config_path = work_dir.join("config.toml");
    fs::write(
        &config_path,
        "\
[[config]]
rules = { \"hygiene/no-todo\" = \"warn\" }
[[config]]
files = [\"arrow.txt\"]
[config.allowed_chars]
allow_doc_unicode = true
",
    )
    .unwrap();

    let output = Command::new(bin_path())
        .args(["lint", "--format", "json", "--config"])
        .arg(&config_path)
        .arg(&work_dir)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    let parsed: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(parsed.as_array().unwrap().is_empty(), "{parsed:?}");

    let _ = fs::remove_dir_all(&work_dir);
}

#[test]
fn matches_multiline_custom_file_rules_with_accurate_line_and_column() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-test-config-multiline");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).unwrap();

    fs::write(
        work_dir.join("notes.txt"),
        "header\nstart alpha\nbeta end\n",
    )
    .unwrap();
    let config_path = work_dir.join("multiline.toml");
    fs::write(
        &config_path,
        "\
[[custom_rules]]
id = \"custom/multiline\"
match = \"file\"
severity = \"error\"
message = \"Split sequence\"
files = [\"notes.txt\"]
pattern = \"alpha\\\\nbeta\"
",
    )
    .unwrap();

    let output = Command::new(bin_path())
        .args(["lint", "--format", "json", "--config"])
        .arg(&config_path)
        .arg(&work_dir)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let parsed: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let entries = parsed.as_array().unwrap();
    assert_eq!(entries.len(), 1, "{entries:?}");
    assert_eq!(entries[0]["line"], 2);
    assert_eq!(entries[0]["column"], 7);

    let _ = fs::remove_dir_all(&work_dir);
}

#[test]
fn disables_all_builtin_rules_with_preset_none_even_under_strict_profile() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-test-config-preset-none");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).unwrap();

    fs::write(
        work_dir.join("dirty.py"),
        "# TODO: leave alone\nx = 1\ndef handle_data(a, b, c, d, e, f):\n    return True\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("guide.md"),
        "Ref: dirty.py:1\nBad: dirty.py:99\n",
    )
    .unwrap();
    let config_path = work_dir.join("doc-only.toml");
    fs::write(
        &config_path,
        "\
extends = [\"preset:none\"]

[[config]]
files = [\"**/*.md\"]
rules = { \"markdown/valid-line-refs\" = \"error\" }

[[custom_rules]]
id = \"custom/no-todo-marker\"
match = \"file\"
severity = \"warn\"
message = \"Marker found\"
files = [\"**/*.md\"]
pattern = \"Bad:\"
",
    )
    .unwrap();

    let output = Command::new(bin_path())
        .args([
            "lint",
            "--format",
            "json",
            "--profile",
            "strict",
            "--config",
        ])
        .arg(&config_path)
        .arg(&work_dir)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let parsed: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let entries = parsed.as_array().unwrap();
    assert_eq!(entries.len(), 2, "{entries:?}");
    assert!(entries.iter().all(|entry| entry["path"]
        .as_str()
        .is_some_and(|path| path.ends_with("guide.md"))));
    assert!(entries
        .iter()
        .any(|entry| entry["rule"] == "markdown/valid-line-refs" && entry["severity"] == "error"));
    assert!(entries
        .iter()
        .any(|entry| entry["rule"] == "custom/no-todo-marker" && entry["severity"] == "warn"));

    let _ = fs::remove_dir_all(&work_dir);
}
