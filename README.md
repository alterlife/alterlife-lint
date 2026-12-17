# alterlife-lint

Fast, deterministic native Rust binary providing **Tree-sitter AST indexing** (`index`) and **aggressive polyglot code hygiene linting** (`lint`) without requiring Node, Python, or per-language runtime toolchains in CI.

Designed for standalone CI pipelines and `devkit` workflows (`diff_manifest.py` / `code_index`).

---

## Quick Start

### Install via Nix Flake

```sh
nix profile add github:alterlife/alterlife-lint
```

### Build with Cargo

```sh
cargo build --release
```

### GitHub Actions Composite Action

```yaml
- uses: alterlife/alterlife-lint@main
  with:
    paths: "."
    profile: "strict"
```

---

## Architecture & Language Plugins

Language support uses two complementary patterns in `src/languages/mod.rs`:
1. **`Analyzer` Strategy Trait**: Behavior per language (Tree-sitter grammar, AST extraction, safety checks, debug print detection, `self` parameter check, `#[cfg(test)]` module recognition, binding rules).
2. **`SyntaxKinds` Metadata Table**: Declarative AST node classifications per language (`functions`, `statements`, `branches`, `nesting`, `exits`, `blocks`, `loops`, `logical_operators`), keeping `src/lint/` free of hardcoded language grammar names.

```
src/
  main.rs              CLI parser (`index`, `lint`), exit codes, and text/JSON formatters
  config.rs            Strict/standard profiles, thresholds, naming allowlists, and ancestor TOML discovery
  walker.rs            Gitignore-respecting file discovery with build-dir & glob exclusions
  index.rs             AST symbol & import graph extraction (`FileAnalysisOutput` JSON)
  languages/
    mod.rs             `Analyzer` trait, `SyntaxKinds` table, extension registry, and source-unit dispatch
    rust.rs            `Rust` analyzer: `use`/item indexing, `unsafe`/`.unwrap()`/`dbg!`, `#[cfg(test)]`, value `if` guard
    script.rs          `TypeScript` / `Tsx` / `JavaScript` analyzer: ESM/dynamic imports, `console.log`, params/bindings
    python.rs          `Python` analyzer: `import`/`from`/decorated defs, `print`, `self`/`cls`, untyped & typed bindings
    markup.rs          Embedded `.astro` frontmatter and executable `<script>` adapter (`SourceUnit`s)
  lint/
    mod.rs             Orchestrator, `Diagnostic` / `LintReport` / `LintSession`, and AST traversal
    text.rs            Cheap text & doc gates (`ascii`, `SKILL.md` frontmatter, `max-file-lines`)
    complexity.rs      Function limits (`max-function-lines`, `statements`, `complexity`, `nesting`, `params`, `returns`)
    hygiene.rs         Comments (`TODO`, dividers, commented code, ratio), safety, `no-else-after-return`, booleans
    naming.rs          Generic verb filler, predicates, GoF suffixes, transition markers, vague & 1-letter IDs
tests/
  index.rs             Multi-language & embedded Astro/Svelte/decorated Python symbol indexing
  lint_strict.rs       Core strict/standard severity defaults and rule enforcement
  config.rs            Ancestor discovery, `--profile` + `[rules]`/`[naming]` merging, `exclude` & exit code 2
  docs_and_edges.rs    Markdown arrows/Unicode, `SKILL.md`, `#[cfg(test)]`, JS/Python/Rust/Astro edge cases
```

### What Each Language Plugin Provides

| Language / Container | Extensions | Symbols & Imports Indexed | Language-Specific Lint Semantics |
|---|---|---|---|
| **Rust** (`languages/rust.rs`) | `.rs` | `use` trees (scoped, lists, wildcards, aliases), external `mod`, `fn`, `struct`, `enum`, `trait`, `type`, `const` | `unsafe` blocks/fns (`no-unsafe`), `.unwrap()` (`no-unwrap`), `dbg!` (`no-debug-print`), `#[cfg(test)]` exemption, `&self`/`self` exemption, value-position `if_expression` exemption for `no-else-after-return`, Rust binding detection |
| **TypeScript / TSX / JS** (`languages/script.rs`) | `.ts`, `.mts`, `.cts`, `.tsx`, `.js`, `.mjs`, `.cjs`, `.jsx` | Static ESM `import` / `export` re-exports, dynamic `import("...")`, functions, arrow/function vars, classes, interfaces, types, enums | `console.log` (`no-debug-print`), brace-less `if (...) return; else ...` detection, TS `required_parameter`/`optional_parameter`, JS `formal_parameters` & single-arg `arrow_function` bindings |
| **Python** (`languages/python.rs`) | `.py` | `import`, `from ... import`, top-level & `@decorated` functions/classes | `print()` (`no-debug-print`), `#` comment stripping, `elif_clause` branching, `self`/`cls` exemption, untyped `parameters`, `typed_parameter`, `default_parameter`, and assignment targets |
| **Astro / Svelte** (`languages/markup.rs`) | `.astro`, `.svelte` | Astro frontmatter (`---`) + inline executable `<script>` blocks (ignoring `src=`, `type="application/json"`, `importmap`) mapped to TS/JS plugins | Full AST linting on extracted frontmatter and `<script>` blocks with host-file line offsets |
| **Markdown & Config** (`lint/mod.rs`) | `.md`, `.json`, `.yml`, `.yaml`, `.toml`, `.css` | -- | ASCII hygiene (`.md` permits box-drawing, block elements, arrows, symbols & emoji), plus required `name:` / `description:` YAML frontmatter on `SKILL.md` |

---

## CLI Reference

### `alterlife-lint index`

Outputs a JSON array of per-file AST imports and top-level symbols:

```sh
alterlife-lint index --format json src/
```

```json
[
  {
    "path": "src/main.rs",
    "imports": [
      { "module": "config", "symbol": "Profile", "line": 6 }
    ],
    "symbols": [
      { "name": "main", "kind": "function", "line": 56 }
    ]
  }
]
```

### `alterlife-lint lint`

Runs text gates and Tree-sitter AST quality rules (`--profile strict` by default):

```sh
alterlife-lint lint [--profile strict|standard] [--format text|json] [--config path/to/alterlife-lint.toml] <paths...>
```

Exit codes:
- `0`: No `error`-level diagnostics (warnings may still be emitted).
- `1`: One or more `error`-level diagnostics found.
- `2`: Invalid usage, unreadable path, or malformed config.

See [docs/rules.md](docs/rules.md) for the complete rule catalog, defaults, and test exemptions.

---

## Configuration (`alterlife-lint.toml`)

If `--config` is omitted, `alterlife-lint` walks up ancestor directories from each resolved target path until it finds `alterlife-lint.toml`.

CLI `--profile` sets baseline defaults while preserving any explicit `[rules]` overrides defined in `alterlife-lint.toml`. Custom `[naming]` allowlists append onto built-in entrypoint exemptions (`main`, `getStaticPaths`, `load`).

```toml
profile = "strict"
exclude = ["**/generated/**", "vendor/**"]

[rules]
no-debug-print = "warn"
single-letter-id = "off"

[limits]
max_file_lines = 500
max_function_lines = 50
max_statements = 20
max_complexity = 7
max_nesting = 3
max_params = 4
max_returns = 4
max_comment_pct = 15

[naming]
allow_identifiers = ["cfg"]
allow_functions = ["handler"]
```

---

## Development

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo run -- lint --profile strict .
```
