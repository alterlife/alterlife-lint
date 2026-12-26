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
            "[[config]]\nfiles = [\"**/*.md\"]\nallow_char_ranges = [[8212, 8211]]\n",
        ),
        (
            "overflow_range.toml",
            "[[config]]\nfiles = [\"**/*.md\"]\nallow_char_ranges = [[0, 2000000]]\n",
        ),
        (
            "bad_category.toml",
            "[[config]]\nfiles = [\"**/*.md\"]\nallow_char_categories = [\"Xx\"]\n",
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
allow_char_ranges = [[8211, 8211]]
allow_char_categories = [\"So\"]

[[config]]
files = [\"**/SKILL.md\"]
rules = { \"markdown/require-frontmatter\" = \"error\" }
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

> **Why it matters:** inspect `src/helper.rs:1` and `missing_symbol`.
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

    let ascii_hits: Vec<&serde_json::Value> = entries
        .iter()
        .filter(|entry| entry["rule"] == "text/allowed-chars")
        .collect();
    assert_eq!(ascii_hits.len(), 1, "{ascii_hits:?}");
    assert!(ascii_hits[0]["message"]
        .as_str()
        .is_some_and(|message| message.contains("U+2014")));

    let astro_hit = entries
        .iter()
        .find(|entry| entry["rule"] == "custom/no-debugger-astro")
        .unwrap();
    assert_eq!(astro_hit["line"], 2);

    let _ = fs::remove_dir_all(&work_dir);
}
