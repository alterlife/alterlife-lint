use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn bin_path() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_alterlife-lint"))
}

#[test]
fn exits_two_for_invalid_unicode_and_custom_rule_configs() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-test-md-invalid");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).unwrap();

    let cases = [
        (
            "reversed_range.toml",
            "[[config]]\nfiles = [\"**/*.md\"]\n[config.allowed_chars]\nallow_ranges = [[8212, 8211]]\n",
        ),
        (
            "overflow_range.toml",
            "[[config]]\nfiles = [\"**/*.md\"]\n[config.allowed_chars]\nallow_ranges = [[0, 2000000]]\n",
        ),
        (
            "bad_category.toml",
            "[[config]]\nfiles = [\"**/*.md\"]\n[config.allowed_chars]\nallow_categories = [\"Xx\"]\n",
        ),
        (
            "flat_legacy_key.toml",
            "[[config]]\nfiles = [\"**/*.md\"]\nfrontmatter_keys = [\"name\"]\n",
        ),
        (
            "bogus_match.toml",
            "[[custom_rules]]\nid = \"c/bogus\"\nmatch = \"bogus\"\nseverity = \"error\"\nmessage = \"x\"\n",
        ),
        (
            "bad_selector.toml",
            "[[custom_rules]]\nid = \"c/sel\"\nmatch = \"node_text\"\nseverity = \"warn\"\nmessage = \"x\"\nselector = \"table\"\npattern = \"a\"\n",
        ),
        (
            "missing_langs.toml",
            "[[custom_rules]]\nid = \"c/nolangs\"\nmatch = \"ast_query\"\nseverity = \"error\"\nmessage = \"x\"\nquery = \"(unsafe_block) @match\"\n",
        ),
        (
            "missing_query.toml",
            "[[custom_rules]]\nid = \"c/noquery\"\nmatch = \"ast_query\"\nseverity = \"error\"\nmessage = \"x\"\nlanguages = [\"rust\"]\n",
        ),
        (
            "bad_scm.toml",
            "[[custom_rules]]\nid = \"c/badscm\"\nmatch = \"ast_query\"\nseverity = \"error\"\nmessage = \"x\"\nlanguages = [\"rust\"]\nquery = \"(unsafe_block\"\n",
        ),
        (
            "pattern_with_ast.toml",
            "[[custom_rules]]\nid = \"c/patast\"\nmatch = \"ast_query\"\nseverity = \"error\"\nmessage = \"x\"\nlanguages = [\"rust\"]\nquery = \"(unsafe_block) @match\"\npattern = \"foo\"\n",
        ),
    ];

    for (name, body) in cases {
        let config_path = work_dir.join(name);
        fs::write(&config_path, body).unwrap();
        let output = Command::new(bin_path())
            .args(["lint", "--config"])
            .arg(&config_path)
            .arg(&work_dir)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "case {name}");
    }

    let _ = fs::remove_dir_all(&work_dir);
}

const E2E_CONFIG: &str = "\
[rules]
\"markdown/valid-line-refs\" = \"error\"
\"graph/uncited-importers\" = \"warn\"
\"graph/unresolved-refs\" = \"warn\"

[[config]]
files = [\"**/*.md\"]
[config.allowed_chars]
allow_ranges = [[8211, 8211]]
allow_categories = [\"So\"]
[config.graph]
unresolved_refs_glossary = [\"GlossaryTerm\"]
unresolved_refs_allow = [\"allowed_sym\"]

[[config]]
files = [\"**/SKILL.md\"]
rules = { \"markdown/require-frontmatter\" = \"error\" }
[config.markdown]
frontmatter_keys = [\"name\", \"description\"]

[[custom_rules]]
id = \"custom/why-anchor\"
match = \"node_text\"
selector = \"prose\"
severity = \"warn\"
message = \"Remove filler heading\"
files = [\"**/*.md\"]
pattern = \"(?i)^\\\\s*(?:>\\\\s*)?(?:#+|\\\\*\\\\*|[-*]\\\\s+\\\\*\\\\*)?\\\\s*why\\\\s+it\\\\s+matters\\\\b\"

[[custom_rules]]
id = \"custom/no-unsafe-ast\"
match = \"ast_query\"
severity = \"error\"
message = \"Avoid unsafe block\"
languages = [\"rust\"]
query = \"(unsafe_block) @match\"

[[custom_rules]]
id = \"custom/no-debugger-astro\"
match = \"ast_query\"
severity = \"error\"
message = \"Avoid debugger\"
languages = [\"typescript\"]
query = \"(debugger_statement) @match\"
";

fn write_e2e_workspace(work_dir: &std::path::Path) -> PathBuf {
    let _ = fs::remove_dir_all(work_dir);
    fs::create_dir_all(work_dir.join("src")).unwrap();
    fs::create_dir_all(work_dir.join("pages")).unwrap();

    fs::write(work_dir.join("Cargo.toml"), "[package]\nname = \"demo\"\n").unwrap();
    fs::write(
        work_dir.join("src/lib.rs"),
        "pub mod helper;\npub fn public_entry() {\n    helper::run_work();\n}\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("src/helper.rs"),
        "pub fn run_work() {\n    unsafe {}\n}\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("pages/index.astro"),
        "---\ndebugger;\n---\n<div>ok</div>\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("SKILL.md"),
        "---\nname: sample\n---\n\nBody.\n",
    )
    .unwrap();
    fs::write(
        work_dir.join("docs.md"),
        "\
# Guide

> **Why it matters:** inspect `src/helper.rs:1`, `GlossaryTerm`, `allowed_sym`, and `missing_symbol`.
Bad cite: src/helper.rs:99
Unicode range \u{2013} and symbol \u{00A9} pass; em-dash \u{2014} fails.
",
    )
    .unwrap();

    let config_path = work_dir.join("lint.toml");
    fs::write(&config_path, E2E_CONFIG).unwrap();
    config_path
}

#[test]
fn runs_document_graph_node_text_and_ast_query_rules_end_to_end() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-test-md-e2e");
    let config_path = write_e2e_workspace(&work_dir);

    let output = Command::new(bin_path())
        .args(["lint", "--format", "json", "--config"])
        .arg(&config_path)
        .arg(&work_dir)
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(1),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let entries = parsed.as_array().unwrap();
    let rules_hit: Vec<&str> = entries
        .iter()
        .filter_map(|entry| entry["rule"].as_str())
        .collect();
    for expected in [
        "markdown/require-frontmatter",
        "markdown/valid-line-refs",
        "graph/uncited-importers",
        "graph/unresolved-refs",
        "text/allowed-chars",
        "custom/why-anchor",
        "custom/no-unsafe-ast",
        "custom/no-debugger-astro",
    ] {
        assert!(
            rules_hit.contains(&expected),
            "missing {expected} in {entries:?}"
        );
    }

    let unresolved_hits: Vec<&serde_json::Value> = entries
        .iter()
        .filter(|entry| entry["rule"] == "graph/unresolved-refs")
        .collect();
    assert_eq!(unresolved_hits.len(), 1, "{unresolved_hits:?}");
    assert!(unresolved_hits[0]["message"]
        .as_str()
        .is_some_and(|message| message.contains("missing_symbol")));

    let allowed_char_hits: Vec<&serde_json::Value> = entries
        .iter()
        .filter(|entry| entry["rule"] == "text/allowed-chars")
        .collect();
    assert_eq!(allowed_char_hits.len(), 1, "{allowed_char_hits:?}");
    assert!(allowed_char_hits[0]["message"]
        .as_str()
        .is_some_and(|message| message.contains("U+2014")));

    let astro_hit = entries
        .iter()
        .find(|entry| entry["rule"] == "custom/no-debugger-astro")
        .unwrap();
    assert_eq!(astro_hit["line"], 2);

    let _ = fs::remove_dir_all(&work_dir);
}

fn write_file_index_fixture(work_dir: &std::path::Path, outside_dir: &std::path::Path) -> PathBuf {
    let _ = fs::remove_dir_all(work_dir);
    let _ = fs::remove_dir_all(outside_dir);
    fs::create_dir_all(work_dir.join("src")).unwrap();
    fs::create_dir_all(work_dir.join("ignored")).unwrap();
    fs::create_dir_all(outside_dir).unwrap();

    fs::write(work_dir.join("src/tracked.rs"), "pub fn ok() {}\n").unwrap();
    fs::write(work_dir.join("ignored/secret.rs"), "pub fn hidden() {}\n").unwrap();
    fs::write(outside_dir.join("escape.rs"), "pub fn secret() {}\n").unwrap();
    #[cfg(unix)]
    let symlink_line = {
        std::os::unix::fs::symlink(outside_dir.join("escape.rs"), work_dir.join("src/link.rs"))
            .unwrap();
        "Symlink ref: src/link.rs:1\n"
    };
    #[cfg(not(unix))]
    let symlink_line = "";
    fs::write(
        work_dir.join("README.md"),
        format!("Tracked ref: src/tracked.rs:1\nIgnored ref: ignored/secret.rs:1\n{symlink_line}"),
    )
    .unwrap();
    let config_path = work_dir.join("lint.toml");
    fs::write(
        &config_path,
        "ignores = [\"ignored/**\"]\n\n[rules]\n\"markdown/valid-line-refs\" = \"error\"\n",
    )
    .unwrap();
    config_path
}

#[test]
fn validates_line_refs_with_file_index_only_when_graph_rules_are_off() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-test-md-file-index-only");
    let outside_dir = std::env::temp_dir().join("alterlife-lint-test-md-file-index-outside");
    let config_path = write_file_index_fixture(&work_dir, &outside_dir);

    let output = Command::new(bin_path())
        .args(["lint", "--format", "json", "--config"])
        .arg(&config_path)
        .arg(&work_dir)
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(1),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let line_ref_hits: Vec<&serde_json::Value> = parsed
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| entry["rule"] == "markdown/valid-line-refs")
        .collect();
    let ignored_hit = line_ref_hits
        .iter()
        .find(|entry| entry["line"] == 2)
        .expect("ignored/secret.rs should be flagged");
    assert!(ignored_hit["message"]
        .as_str()
        .is_some_and(|message| message.contains("ignored or excluded")));
    #[cfg(unix)]
    {
        assert_eq!(line_ref_hits.len(), 2, "{line_ref_hits:?}");
        let symlink_hit = line_ref_hits
            .iter()
            .find(|entry| entry["line"] == 3)
            .expect("src/link.rs should be flagged");
        assert!(symlink_hit["message"]
            .as_str()
            .is_some_and(|message| message.contains("outside the workspace root")));
    }
    #[cfg(not(unix))]
    assert_eq!(line_ref_hits.len(), 1, "{line_ref_hits:?}");

    let _ = fs::remove_dir_all(&work_dir);
    let _ = fs::remove_dir_all(&outside_dir);
}

#[test]
fn resolves_doc_relative_line_refs_when_cwd_differs_from_workspace_root() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-test-md-relative-cwd");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(work_dir.join("docs/sub")).unwrap();
    fs::write(work_dir.join("docs/sub/sibling.rs"), "pub fn ok() {}\n").unwrap();
    fs::write(work_dir.join("docs/sub/spec.md"), "See `sibling.rs:1`\n").unwrap();
    let config_body =
        "[rules]\n\"markdown/valid-line-refs\" = \"error\"\n\"graph/unresolved-refs\" = \"error\"\n";
    fs::write(work_dir.join("lint.toml"), config_body).unwrap();
    fs::write(work_dir.join("docs/lint.toml"), config_body).unwrap();

    let from_root = Command::new(bin_path())
        .current_dir(&work_dir)
        .args([
            "lint",
            "--format",
            "json",
            "--config",
            "docs/lint.toml",
            "docs",
        ])
        .output()
        .unwrap();
    assert_eq!(
        from_root.status.code(),
        Some(0),
        "from_root stdout={} stderr={}",
        String::from_utf8_lossy(&from_root.stdout),
        String::from_utf8_lossy(&from_root.stderr)
    );

    let from_subdir = Command::new(bin_path())
        .current_dir(work_dir.join("docs/sub"))
        .args([
            "lint",
            "--format",
            "json",
            "--config",
            "../../lint.toml",
            "spec.md",
        ])
        .output()
        .unwrap();
    assert_eq!(
        from_subdir.status.code(),
        Some(0),
        "from_subdir stdout={} stderr={}",
        String::from_utf8_lossy(&from_subdir.stdout),
        String::from_utf8_lossy(&from_subdir.stderr)
    );

    let _ = fs::remove_dir_all(&work_dir);
}

#[test]
fn overrides_workspace_root_and_glob_base_with_lint_root_flag() {
    let repo_dir = std::env::temp_dir().join("alterlife-lint-test-lint-root-repo");
    let config_dir = std::env::temp_dir().join("alterlife-lint-test-lint-root-config");
    let _ = fs::remove_dir_all(&repo_dir);
    let _ = fs::remove_dir_all(&config_dir);
    fs::create_dir_all(repo_dir.join("src")).unwrap();
    fs::create_dir_all(repo_dir.join("docs/ignored")).unwrap();
    fs::create_dir_all(&config_dir).unwrap();

    fs::write(repo_dir.join("src/auth.rs"), "pub fn verify_token() {}\n").unwrap();
    fs::write(
        repo_dir.join("docs/guide.md"),
        "Ref: src/auth.rs:1\nBad: src/auth.rs:99\nSymbol: `verify_token`\nMarker\n",
    )
    .unwrap();
    fs::write(
        repo_dir.join("docs/ignored/skip.md"),
        "Bad: src/auth.rs:99\nMarker\n",
    )
    .unwrap();
    let config_path = config_dir.join("doc-rules.toml");
    fs::write(
        &config_path,
        "\
ignores = [\"docs/ignored/**\"]

[[config]]
files = [\"docs/**/*.md\"]
rules = { \"markdown/valid-line-refs\" = \"error\", \"graph/unresolved-refs\" = \"error\" }

[[custom_rules]]
id = \"custom/marker\"
match = \"file\"
severity = \"warn\"
message = \"Marker found\"
files = [\"docs/**/*.md\"]
pattern = \"Marker\"
",
    )
    .unwrap();

    let output = Command::new(bin_path())
        .args(["lint", "--format", "json", "--root"])
        .arg(&repo_dir)
        .arg("--config")
        .arg(&config_path)
        .arg(&repo_dir)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        output.status.code(),
        Some(1),
        "stdout={stdout} stderr={stderr}"
    );
    let entries: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let list = entries.as_array().unwrap();
    assert_eq!(list.len(), 2, "entries={list:?}");
    assert!(list.iter().all(|entry| entry["path"]
        .as_str()
        .is_some_and(|path| std::path::Path::new(path).ends_with("docs/guide.md"))));
    assert!(list
        .iter()
        .any(|entry| { entry["rule"] == "markdown/valid-line-refs" && entry["line"] == 2 }));
    assert!(list.iter().any(|entry| entry["rule"] == "custom/marker"));

    let _ = fs::remove_dir_all(&repo_dir);
    let _ = fs::remove_dir_all(&config_dir);
}

#[test]
fn exits_two_for_missing_or_non_directory_lint_root() {
    let repo_dir = std::env::temp_dir().join("alterlife-lint-test-lint-root-invalid");
    let _ = fs::remove_dir_all(&repo_dir);
    fs::create_dir_all(&repo_dir).unwrap();
    let file_path = repo_dir.join("file.toml");
    fs::write(&file_path, "").unwrap();

    let missing_root = Command::new(bin_path())
        .args(["lint", "--root"])
        .arg(repo_dir.join("missing"))
        .arg(&repo_dir)
        .output()
        .unwrap();
    assert_eq!(missing_root.status.code(), Some(2));

    let file_root = Command::new(bin_path())
        .args(["lint", "--root"])
        .arg(&file_path)
        .arg(&repo_dir)
        .output()
        .unwrap();
    assert_eq!(file_root.status.code(), Some(2));

    let _ = fs::remove_dir_all(&repo_dir);
}
