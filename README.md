# alterlife-lint

Single static Tree-sitter binary for **code hygiene linting** and **AST symbol/import indexing** across Rust, TypeScript/TSX, JavaScript/JSX, Python, Astro/Svelte, and Markdown -- no Node, Python, or LSP required.

## Two Tools in One Binary

1. **`lint` (CI & Local Quality Gate)** -- catches high complexity, deep nesting, oversized functions, unused/unreachable code, vague naming, debug prints, `TODO`s, and unsafe patterns ([rule reference](docs/rules.md)).
2. **`index` (Polyglot AST Graph)** -- emits top-level symbol definitions and imports per file as JSON for dependency tracing, code search, and LLM agent context.

## Install

```sh
# Nix
nix run github:alterlife/alterlife-lint -- lint .
nix profile add github:alterlife/alterlife-lint

# Cargo
cargo install --git https://github.com/alterlife/alterlife-lint
```

GitHub Actions:

```yaml
- uses: alterlife/alterlife-lint@main
  with:
    paths: "."
```

## Usage

### `lint` (`--profile strict` by default)

```sh
alterlife-lint lint .
alterlife-lint lint --profile standard .
```

```text
src/router.ts:18:1: [complexity/max-cyclomatic] Cyclomatic complexity is 11 (max 10) (error)
src/router.ts:24:3: [hygiene/no-debug-print] Debug print found outside tests (error)
```

Exit codes: `0` clean (or warnings only), `1` errors found, `2` invalid arguments or config.

### `index`

```sh
alterlife-lint index src/
```

```json
[
  {
    "path": "src/router.ts",
    "imports": [{ "module": "./auth", "symbol": "verifyToken", "line": 1 }],
    "symbols": [{ "name": "createRouter", "kind": "function", "line": 12 }]
  }
]
```

## Configuration (`alterlife-lint.toml`)

Auto-discovered in ancestor directories, or passed via `--config`. Unknown keys, unknown rule IDs, unknown presets, unknown parsers, circular `extends`, invalid globs, and invalid regexes exit with code `2`.

```toml
extends = ["preset:strict"]
ignores = ["**/generated/**", "vendor/**"]

[rules]
"hygiene/no-debug-print" = "warn"
"naming/single-letter-id" = "off"

[limits]
max_complexity = 10
max_nesting = 3
max_function_lines = 75
max_cognitive_complexity = 15
max_chain_depth = 5

[naming]
allow_identifiers = ["cfg"]
allow_functions = ["routeHandler"]

[[config]]
files = ["notes/**"]
rules = { "text/ascii" = "warn" }

[[config]]
files = ["**/*.custom"]
parser = "typescript"

[[custom_rules]]
id = "custom/no-marker"
match = "file"
severity = "error"
message = "Forbidden marker"
files = ["notes/*.txt"]
pattern = "forbidden_marker"
```
