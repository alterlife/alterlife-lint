# alterlife-lint

`alterlife-lint` is a standalone Rust binary for deterministic linting and AST indexing. It requires no Node, Python, or language server at runtime.

- **`lint`**: parses supported source files and Markdown documents with Tree-sitter, checks files against configurable rules (`text/*`, `complexity/*`, `hygiene/*`, `naming/*`, `markdown/*`, `graph/*`), and runs custom rules (`[[custom_rules]]` with `match = "file"`, `"node_text"`, or `"ast_query"`).
- **`index`**: parses supported source files with Tree-sitter and prints top-level symbols, spans, test-scope tags, imports, and comment-stripped AST hashes as JSON.
- **`find-importers`**: resolves imports across a workspace and prints files that import one or more target files (with optional symbol filtering and caller test-scope tags) as JSON.
- **`find-symbols`**: looks up exact symbol definitions across a workspace and prints matching locations as JSON.
- **`check-citations`**: extracts Markdown `path:line[-end]` and `#L` line references and reports existence and line-bounds status as JSON.

See [docs/rules.md](docs/rules.md) for the rule list and defaults.

## Supported Languages & File Types

| Language / Format | Extensions | `parser` name | Notes |
|---|---|---|---|
| Rust | `.rs` | `rust` | Tree-sitter Rust AST. Safety, unwrap, debug-print, and import checks stay in `rustc`/`clippy`. |
| TypeScript | `.ts`, `.mts`, `.cts` | `typescript` | Tree-sitter TypeScript AST. |
| TSX | `.tsx` | `tsx` | Tree-sitter TSX AST. |
| JavaScript / JSX | `.js`, `.mjs`, `.cjs`, `.jsx` | `javascript` | Tree-sitter JavaScript AST. |
| Python | `.py` | `python` | Tree-sitter Python AST. `tmp_path` is exempt from naming checks in tests. |
| Astro | `.astro` | -- (embedded) | Extracts `---` frontmatter and executable `<script>` tags as TypeScript with original line offsets. `hygiene/unused-private-fn` is off by default. |
| Svelte | `.svelte` | -- (embedded) | Extracts executable `<script>` tags (JS by default, TS for `lang="ts"`) with original line offsets. `hygiene/unused-private-fn` is off by default. |
| Markdown | `.md` | -- (built-in) | Tree-sitter Markdown AST (`tree-sitter-md`) for `markdown/*`, `graph/*`, and `match = "node_text"` custom rules (parsed lazily only when active). Emoji sequences and Unicode letters/marks/digits are allowed globally; `[config.allowed_chars].allow_doc_unicode` adds arrows, box-drawing, block elements, geometric shapes, and Braille. |
| Config / Style | `.json`, `.yml`, `.yaml`, `.toml`, `.css` | -- (text only) | File-level checks only (`text/allowed-chars`, `[[custom_rules]]`). |

Custom extensions can be mapped to an AST parser with `[[config]]` and `parser = "<name>"`.

## Native Linter Equivalents

Checks already covered with full type and control-flow analysis by language compilers and linters are intentionally omitted from `alterlife-lint`. Configure them directly in each project:

| Check | Rust (`Cargo.toml` / `clippy.toml`) | Python (`pyproject.toml` Ruff) | TypeScript / JS (`tsconfig` / ESLint) |
|---|---|---|---|
| No `unsafe` | `unsafe_code = "forbid"` | -- | -- |
| No `.unwrap()` / `.expect()` | `unwrap_used = "deny"`, `expect_used = "deny"` | -- | -- |
| No `dbg!` / debug prints | `dbg_macro = "deny"` (`print_stdout` / `print_stderr` for libs) | `T20` | `no-console` |
| No swallowed errors | `unused_result_ok = "deny"` | `S110`, `BLE001` | `no-empty` |
| No redundant `else` after exit | `needless_else = "deny"` | `RET505` | `no-else-return` |
| No redundant bool compare | `bool_comparison = "deny"` | `E712`, `SIM210` | -- |
| Unreachable code | `unreachable_code = "deny"` | type checker | `allowUnreachableCode: false`, `no-unreachable` |
| Unused locals / params | `unused_variables = "deny"` | `F841`, `ARG` | `noUnusedLocals`, `noUnusedParameters` |
| Unused imports | `unused_imports = "deny"` | `F401` | `no-unused-vars` / unused-imports |

## Install

```sh
# Nix
nix run github:alterlife/alterlife-lint -- lint .
nix profile add github:alterlife/alterlife-lint

# Cargo
cargo install --git https://github.com/alterlife/alterlife-lint
```

## Usage

### `lint`

Checks source files, Markdown documents, and configured text files against built-in and custom rules, reporting diagnostics as text or JSON.

`--profile strict` is the default (`error` on all 22 code/text/hygiene/naming rules). `--profile standard` keeps the 6 core rules (`hygiene/syntax`, `text/allowed-chars`, `hygiene/no-todo`, `hygiene/no-suppression`, `naming/transition-id`, `naming/gof-pattern`) at `error` and downgrades the other 16 rules to `warn`. The 4 `markdown/*` and `graph/*` rules default to `off` in both profiles until explicitly enabled.

```sh
alterlife-lint lint .
alterlife-lint lint --profile standard .
alterlife-lint lint --root . --config rules/doc-standards.toml .
alterlife-lint lint --config path/to/alterlife-lint.toml src/
alterlife-lint lint --format json .
```

Pass `--root <dir>` when `--config` lives outside the target repository root (for example under `rules/` or another directory) so `ignores`, `[[config]].files`, `[[custom_rules]].files`, `markdown/valid-line-refs`, and `graph/*` all resolve against `<dir>`.

```text
src/router.ts:18:1: [complexity/max-cyclomatic] Cyclomatic complexity is 11 (max 10) (error)
src/router.ts:24:3: [hygiene/no-narration-comment] Comment narrates process steps or diff history (error)
```

Exit codes: `0` clean, `warn`, or `review` only; `1` errors found; `2` invalid arguments or config.

Severities in `alterlife-lint.toml`: `error` (fails CI), `warn` (likely issue, exits `0`), `review` (surfaces context-dependent sites for human or LLM review, exits `0`), and `off` (disabled).

### `index`

Parses supported code files with Tree-sitter and prints each file's test-scope flag, syntax status, comment-stripped SHA-256 AST hashes, top-level imports, and symbol definitions (with line spans, test-scope flags, and per-symbol AST hashes) as JSON.

```sh
alterlife-lint index src/
alterlife-lint index --root . --config alterlife-lint.toml src/
```

```json
[
  {
    "path": "src/router.ts",
    "is_test": false,
    "has_syntax_error": false,
    "ast_hash": "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824",
    "non_test_ast_hash": "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824",
    "imports": [{ "module": "./auth", "symbol": "verifyToken", "line": 1 }],
    "symbols": [
      {
        "name": "createRouter",
        "kind": "function",
        "line": 12,
        "end_line": 24,
        "in_tests": false,
        "ast_hash": "82e35a63ceba37e9646434c5dd412ea577147f1e4a41ccde1614253187e3dbf9"
      }
    ]
  }
]
```

- `is_test` resolves from default test globs (`**/tests/**`, `**/__tests__/**`, `**/tests.rs`, `**/*_test.rs`, `**/*_test.go`, `**/*_test.py`, `**/*.test.*`, `**/*.spec.*`, `**/test_*`) and any `[[config]]` `test_scope` overrides in `alterlife-lint.toml` or `--config`.
- `ast_hash` is `null` when `has_syntax_error` is `true`. For `.astro` and `.svelte`, `ast_hash` hashes verbatim non-script markup together with comment-stripped script ASTs.
- `non_test_ast_hash` is `null` when `has_syntax_error` or `is_test` is `true`. For non-test Rust files it skips inline `#[cfg(test)]` modules (and their attached attributes), and for other non-test code files it equals `ast_hash`.
- Each symbol's `in_tests` is `true` when the file is in test scope or the symbol is inside a Rust `#[cfg(test)]` module.

Exits `0` on success or `2` if a path, `--root`, or `--config` is invalid.

### `find-importers`

Scans a workspace under `--root` and prints every supported source file that imports one or more target files as JSON.

```sh
alterlife-lint find-importers --root . src/auth.ts
alterlife-lint find-importers --root . --config alterlife-lint.toml --symbol verifyToken src/auth.ts
```

```json
[
  {
    "target": "src/auth.ts",
    "caller": "src/router.ts",
    "line": 1,
    "module": "./auth",
    "symbol": "verifyToken",
    "is_test": false
  }
]
```

Pass repeatable `--symbol <NAME>` flags to filter hits to imports matching any requested symbol while keeping whole-module, wildcard, ECMAScript default, target module-stem (such as `from pkg import auth` or `use crate::auth`), and Rust nested-path imports (such as `use crate::mode::AuthMode::Strict` when filtering `--symbol AuthMode`). Caller `is_test` uses default test globs plus `alterlife-lint.toml` or `--config` `test_scope` overrides.

Prints `[]` with exit code `0` when no importers match. Exits `2` for a missing or non-directory `--root`, an invalid `--config`, an empty `--symbol`, or a missing, non-file, or outside-root target. Respects `.gitignore` and default ignored directories (not `alterlife-lint.toml` `ignores`), and excludes other passed target files from the results.

### `find-symbols`

Searches supported code files under `--root` for exact symbol definition names and prints matching locations as JSON.

```sh
alterlife-lint find-symbols --root . --name verifyToken --name createRouter
```

```json
[
  { "name": "createRouter", "kind": "function", "path": "src/router.ts", "line": 12 },
  { "name": "verifyToken", "kind": "function", "path": "src/auth.ts", "line": 4 }
]
```

Prints `[]` with exit code `0` when no symbols match. Exits `2` for a missing or non-directory `--root`, or an empty/whitespace `--name`. Respects `.gitignore` and default ignored directories (not `alterlife-lint.toml` `ignores`), and reuses the same Tree-sitter symbol extractors as `index` (top-level declarations in JS/TS/Astro/Svelte and Python; top-level, `impl`, nested items, and `#[cfg(test)]` modules in Rust).

### `check-citations`

Extracts `path:line`, `path:start-end`, and `[label](path#Lstart[-Lend])` references from Markdown prose, inline code, and links (skipping frontmatter, code blocks, and URLs), then checks whether each target resolves to a tracked regular file under `--root` (`exists`) and whether its UTF-8 contents cover the cited line or range (`in_bounds`).

```sh
alterlife-lint check-citations --root . docs/ README.md
```

```json
[
  {
    "doc": "docs/guide.md",
    "line": 12,
    "target": "src/main.rs",
    "start_line": 63,
    "end_line": 92,
    "exists": true,
    "in_bounds": true
  }
]
```

Prints JSON and exits `0` even when citations are missing (`exists: false`) or out of bounds / unreadable (`in_bounds: false`), or when no citations are found (`[]`). Use `lint` with `markdown/valid-line-refs = "error"` as a blocking CI gate. Exits `2` for a missing or non-directory `--root`, or a missing input path. Relative input paths resolve under `--root` first and fall back to the current working directory (so external Markdown files can be checked against `--root`), non-`.md` files and default non-text target extensions (`.png`, `.jpg`, `.jpeg`, `.svg`, `.gif`, `.lock`) are skipped, `.gitignore` and default ignored directories apply (not `alterlife-lint.toml` `ignores`), and duplicate Markdown inputs are deduplicated by canonical path.

## CI (GitHub Actions)

`action.yml` downloads a release tarball for Linux/macOS (`x86_64` or `arm64`), verifies its SHA-256 checksum, and runs `alterlife-lint lint`.

```yaml
- uses: alterlife/alterlife-lint@v0.2.0
  with:
    paths: "src tests"        # space-separated, default "."
    profile: "strict"         # optional: strict or standard
    version: "v0.2.0"         # release tag, default "latest"
    extra-args: "--config alterlife-lint.toml"
```

Pin both the action ref and `version` tag for repeatable CI builds.

## Configuration (`alterlife-lint.toml`)

`lint`, `index`, and `find-importers` auto-discover `alterlife-lint.toml` in ancestor directories or read `--config` (`index` and `find-importers` apply `[[config]]` `test_scope` overrides only, not `ignores`, lint rules, or `[[custom_rules]]`). Unknown keys, unknown rule IDs, unknown presets, unknown parsers, circular `extends`, invalid globs, and invalid TOML exit `2`. Invalid `[[custom_rules]]` regexes exit `2` during `lint`.

Override rules or allowlist repo conventions in `alterlife-lint.toml` (full rule list and details in [docs/rules.md](docs/rules.md)):

```toml
extends = ["preset:strict"]
ignores = ["**/generated/**", "vendor/**"]

[rules]
"hygiene/no-narration-comment" = "warn"
"naming/single-letter-id" = "off"

[limits]
max_file_lines = 500
max_function_lines = 75
max_statements = 30
max_complexity = 10
max_cognitive_complexity = 15
max_nesting = 3
max_params = 5

[naming]
allow_identifiers = ["cfg"]
allow_functions = ["routeHandler"]

[[config]]
files = ["notes/**"]
rules = { "text/allowed-chars" = "warn" }

[[config]]
files = ["**/*.custom"]
parser = "typescript"

[[config]]
files = ["docs/**/*.md"]
rules = { "markdown/valid-line-refs" = "error", "graph/uncited-importers" = "review" }

[config.allowed_chars]
allow_ranges = [[8211, 8211]]
allow_categories = ["So"]

[config.markdown]
frontmatter_keys = ["name", "description"]
line_refs_skip_extensions = [".png", ".jpg", ".svg", ".lock"]
line_refs_skip_names = ["generated/"]

[config.graph]
unresolved_refs_glossary = ["GlossaryTerm"]
unresolved_refs_allow = ["allowed_sym"]

[[custom_rules]]
id = "custom/no-marker"
match = "file"
severity = "error"
message = "Forbidden marker"
files = ["notes/*.txt"]
pattern = "forbidden_marker"

[[custom_rules]]
id = "custom/why-anchor"
match = "node_text"
selector = "prose" # prose | heading | inline_code | link | comment
severity = "warn"
message = "Avoid filler heading"
files = ["**/*.md"]
pattern = "(?i)why it matters"

[[custom_rules]]
id = "custom/no-unsafe-ast"
match = "ast_query"
severity = "error"
message = "Avoid unsafe block"
languages = ["rust"]
query = "(unsafe_block) @match"
```

Precedence order (later entries win):
1. `extends` (`preset:none`, `preset:core`, `preset:strict`, or local TOML files; `preset:none` explicitly sets all built-in rules to `off` so `--profile` does not re-enable them; diamond graphs load each file once, and `[limits]` merges per field)
2. `profile` (fills only non-explicit rules)
3. Default preset blocks (supported code extensions for `text/max-file-lines`, `.md` Unicode, `.astro`/`.svelte` embedded scripts, test paths)
4. Explicit top-level `[rules]` entries
5. User `[[config]]` blocks in file order

Globs in `ignores`, `[[config]].files`, and `[[custom_rules]].files` match relative to `--root` when specified, or the root config file directory otherwise, with `*` and `?` not crossing `/`.

## How It Works

```mermaid
flowchart LR
    Config["Load config (lint, index, find-importers)"] --> Walk["Discover files"]
    Walk --> LintFiles["File checks + custom regex"]
    LintFiles --> Parse["Parse source units (Tree-sitter)"]
    Parse --> AstRules["AST rule checks"]
    AstRules --> Report["stderr text / stdout JSON"]
    Walk --> IndexParse["Parse code files + test_scope"]
    IndexParse --> IndexOut["stdout JSON"]
```

- **Single-file AST scope**: Each file or embedded script unit is parsed in isolation without type checking or a cross-file call graph. Astro/Svelte scripts turn off `hygiene/unused-private-fn` by default.
- **File discovery**: Honors `.gitignore`, skips directories listed in `HARD_IGNORED_DIRS` ([src/file_discovery.rs](src/file_discovery.rs)), applies `ignores` globs during `lint`, and drops binary or non-UTF-8 files.
- **`lint` vs `index`**: `lint` runs built-in rules on default text extensions (plus paths matched by `parser` or explicit `[[config]].files` globs), lazily parses Markdown and builds the file index or `ReferenceGraph` only when active document/graph rules require it, and runs `[[custom_rules]]` (`file`, `node_text`, `ast_query`) on matching UTF-8 files. `index` skips non-code files (`.md`, `.json`, `.yml`, `.yaml`, `.toml`, `.css`) and reads `alterlife-lint.toml` or `--config` only to resolve `test_scope` (not `ignores` or lint rules).
