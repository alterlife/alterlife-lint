use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn bin_path() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_alterlife-lint"))
}

#[test]
fn exempts_python_self_rust_cfg_test_and_warns_above_500_lines() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-test-py-rs");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).unwrap();

    fs::write(
        work_dir.join("service.py"),
        "class CatalogService:\n    def is_ready(self, market_code, currency_code, locale_name, tax_mode):\n        return market_code == currency_code and locale_name == tax_mode\n",
    )
    .unwrap();

    fs::write(
        work_dir.join("guarded.rs"),
        "\
#[cfg(test)]
mod unit_tests {
    // TODO: convert fixture
    pub fn noisy_fixture(alpha: i32, beta: i32, gamma: i32, delta: i32, epsilon: i32) {
        let data = alpha + beta + gamma + delta + epsilon;
        let _ = data;
    }
}
",
    )
    .unwrap();

    let long_lines: String = (0..505)
        .map(|idx| format!("export const metric{idx} = {idx};\n"))
        .collect();
    fs::write(work_dir.join("long.ts"), long_lines).unwrap();

    fs::write(
        work_dir.join("ok.md"),
        "# Diagram\n\u{250c}\u{2500}\u{2500}\u{2510}\n\u{2502}ok \u{2192} done\u{2502}\n\u{2514}\u{2500}\u{2500}\u{2518}\n",
    )
    .unwrap();

    let out = Command::new(bin_path())
        .args(["lint", "--format", "json"])
        .arg(&work_dir)
        .output()
        .unwrap();
    assert!(!out.status.success());
    let diags: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let arr = diags.as_array().unwrap();
    assert!(arr
        .iter()
        .any(|diag| diag["rule"] == "max-file-lines" && diag["severity"] == "warn"));
    assert!(arr.iter().any(|diag| {
        diag["path"].as_str().unwrap().ends_with("guarded.rs") && diag["rule"] == "no-todo"
    }));
    assert!(!arr.iter().any(|diag| {
        diag["path"].as_str().unwrap().ends_with("guarded.rs")
            && (diag["rule"] == "vague-identifier" || diag["rule"] == "max-params")
    }));

    let _ = fs::remove_dir_all(&work_dir);
}

#[test]
fn handles_js_python_rust_and_embedded_script_edge_cases() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-test-edge-ast");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).unwrap();

    fs::write(
        work_dir.join("app.js"),
        "function readPair(item, q) {\n  if (q) return item; else return null;\n}\nconst echoValue = q => q;\n",
    )
    .unwrap();

    fs::write(
        work_dir.join("flow.py"),
        "\
def issue_token(code: int, val: int) -> bool:
    q = code
    if code == 1:
        return q == 1
    elif code == 2:
        return q == 2
    elif code == 3:
        return q == 3
    elif code == 4:
        return q == 4
    elif code == 5:
        return q == 5
    elif code == 6:
        return q == 6
    elif code == 7:
        return True
    elif code == 8:
        return val > 0
    return False

def count_dozen(obj: int = 1) -> int:
    s01 = obj
    s02 = s01
    s03 = s02
    s04 = s03
    s05 = s04
    s06 = s05
    s07 = s06
    s08 = s07
    s09 = s08
    s10 = s09
    s11 = s10
    s12 = s11
    return s12
",
    )
    .unwrap();

    fs::write(
        work_dir.join("expr.rs"),
        "\
pub fn choose_value(mut q: i32, data: i32) -> i32 {
    let selected = if q > 0 {
        return 0;
    } else {
        data
    };
    let closure_ref = |first: i32, second: i32| first + second;
    closure_ref(selected, data)
}
",
    )
    .unwrap();

    fs::write(
        work_dir.join("page.astro"),
        "\
---
const marker = \"<script>notATag()</script>\";
---
<script type=\"application/json\">{\"raw\":true}</script>
<script data-src=\"/app.js\">
  const tagText = \"</script>\";
  const quoteRegex = /['\"]/;
  export function isValidText(first: string): boolean { return first.length > 0 && tagText.length > 0 && quoteRegex.source.length > 0; }
</script>
<p>{marker}</p>
",
    )
    .unwrap();

    let lint_out = Command::new(bin_path())
        .args(["lint", "--format", "json"])
        .arg(&work_dir)
        .output()
        .unwrap();
    let diags: serde_json::Value = serde_json::from_slice(&lint_out.stdout).unwrap();
    let arr = diags.as_array().unwrap();
    let has_in_file = |file: &str, rule: &str| {
        arr.iter().any(|diag| {
            diag["path"].as_str().is_some_and(|p| p.ends_with(file)) && diag["rule"] == rule
        })
    };

    assert!(has_in_file("app.js", "vague-identifier"));
    assert!(has_in_file("app.js", "single-letter-id"));
    assert!(has_in_file("app.js", "no-else-after-return"));
    assert!(has_in_file("flow.py", "max-complexity"));
    assert!(!has_in_file("flow.py", "max-statements"));
    assert!(has_in_file("flow.py", "vague-identifier"));
    assert!(has_in_file("flow.py", "single-letter-id"));
    assert!(has_in_file("flow.py", "boolean-predicate-name"));
    assert!(has_in_file("expr.rs", "vague-identifier"));
    assert!(has_in_file("expr.rs", "single-letter-id"));
    assert!(!has_in_file("expr.rs", "no-else-after-return"));
    assert!(!has_in_file("page.astro", "syntax"));

    let astro_idx_out = Command::new(bin_path())
        .args(["index"])
        .arg(work_dir.join("page.astro"))
        .output()
        .unwrap();
    assert!(astro_idx_out.status.success());
    let astro_indexed: serde_json::Value = serde_json::from_slice(&astro_idx_out.stdout).unwrap();
    let astro_symbols = astro_indexed[0]["symbols"].as_array().unwrap();
    assert!(astro_symbols.iter().any(|sym| sym["name"] == "isValidText"));

    let _ = fs::remove_dir_all(&work_dir);
}

#[test]
fn checks_skill_frontmatter_and_comment_hygiene() {
    let work_dir = std::env::temp_dir().join("alterlife-lint-test-docs-hygiene");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).unwrap();

    fs::write(work_dir.join("SKILL.md"), "---\nname: demo\n---\nBody\n").unwrap();
    fs::write(
        work_dir.join("comments.rs"),
        "\
// ----------------
pub fn noisy_comments() -> i32 {
    let alpha = 1;
    let beta = 2;
    let gamma = 3;
    let delta = 4;
    let epsilon = 5;
    let zeta = 6;
    let eta = 7;
    let theta = 8;
    let iota = 9;
    let kappa = 10;
    let lambda_v = 11;
    let mu_val = 12;
    let nu_val = 13;
    // note one
    // note two
    // note three
    // note four
    // note five
    alpha + beta + gamma + delta + epsilon + zeta + eta + theta + iota + kappa + lambda_v + mu_val + nu_val
}
",
    )
    .unwrap();

    let lint_out = Command::new(bin_path())
        .args(["lint", "--format", "json"])
        .arg(&work_dir)
        .output()
        .unwrap();
    assert!(!lint_out.status.success());
    let arr: serde_json::Value = serde_json::from_slice(&lint_out.stdout).unwrap();
    let diags = arr.as_array().unwrap();
    assert!(diags.iter().any(|d| d["rule"] == "skill-frontmatter"));
    assert!(diags.iter().any(|d| d["rule"] == "section-divider-comment"));
    assert!(diags.iter().any(|d| d["rule"] == "max-comment-ratio"));

    let _ = fs::remove_dir_all(&work_dir);
}
