# Markdown Rules

Back to [README](../../README.md) | [All rules](../rules.md)

All Markdown rules are `off` by default and apply to `.md` files parsed with Tree-sitter (`tree-sitter-md`).

## `markdown/require-frontmatter`

`Strict: off` | `Standard: off` | `Tests: enforced`

### What it does
Requires a closed leading YAML frontmatter block (`---` ... `---` or `...`) and verifies that every key listed in `[config.markdown].frontmatter_keys` is present as a top-level YAML key. Leading `---` lines followed by a blank line or non-YAML content are treated as thematic breaks rather than frontmatter.

### Why is this bad?
Specifications, skill definitions, and structured documents that rely on metadata silently lose required fields when frontmatter is missing, unclosed, or incomplete.

### Configuration

```toml
[[config]]
files = ["**/SKILL.md"]
rules = { "markdown/require-frontmatter" = "error" }

[config.markdown]
frontmatter_keys = ["name", "description"]
```

## `markdown/valid-line-refs`

`Strict: off` | `Standard: off` | `Tests: enforced`

### What it does
Extracts `path:line`, `path:start-end`, and local link `#L<start>[-L?<end>]` references from Markdown prose, inline code, and local links (skipping fenced/indented code blocks, URLs, numeric/version literals like `127.0.0.1:8080` or `v1.2.3:4`, and configured skip lists). Supports workspace-relative and doc-relative paths, scoped packages (`@scope/pkg/...`), known extensionless filenames (`Makefile`, `Dockerfile`, ...), and bare dotfiles (`.gitignore`, `.env`). Checks that each target:
- resolves inside the workspace root (no absolute paths, `..` escapes, or symlinks escaping root),
- is tracked (not ignored by `.gitignore` or `ignores`),
- is a regular UTF-8 text file, and
- has valid line bounds (`1 <= start <= line_count`, `end >= start`, `end <= line_count`).

Semantic accuracy of whether the cited lines actually support the surrounding claim is outside deterministic checks.

### Why is this bad?
Refactors move and delete lines silently, leaving stale documentation references that mislead readers and reviewers.

### Configuration

```toml
[rules]
"markdown/valid-line-refs" = "error"

[[config]]
files = ["**/*.md"]

[config.markdown]
line_refs_message = "Broken line reference"
line_refs_skip_extensions = [".png", ".jpg", ".svg", ".lock"]
line_refs_skip_names = ["generated/"]
```

- `line_refs_skip_extensions`: case-insensitive extension suffixes (leading `.` is normalized if omitted; empty entries are ignored).
- `line_refs_skip_names`: substring allowlist (empty entries are ignored).
- `line_refs_message`: optional prefix prepended to diagnostics.
