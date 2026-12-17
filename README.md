# alterlife-lint

Fast polyglot linter and AST symbol indexer packaged as a single static binary -- no Node, Python, or per-language runtime needed in CI.

Checks **Rust**, **TypeScript/TSX**, **JavaScript/JSX**, **Python**, **Astro/Svelte** (`<script>` and frontmatter), and **Markdown/config** files for control-flow complexity, safety, naming hygiene, and comment discipline.

## Install

### Nix

```sh
nix run github:alterlife/alterlife-lint -- lint .
# or add to your profile:
nix profile add github:alterlife/alterlife-lint
```

### Cargo

```sh
cargo install --git https://github.com/alterlife/alterlife-lint
```

### GitHub Actions

```yaml
- uses: alterlife/alterlife-lint@main
  with:
    paths: "."
```

## Usage

### Lint (`--profile strict` by default)

```sh
alterlife-lint lint .
```

```text
src/router.ts:18:1: [max-complexity] Cyclomatic complexity is 9 (max 7) (error)
src/router.ts:24:3: [no-debug-print] Debug print found outside tests (error)
```

Use `--profile standard` to downgrade size, complexity, and naming checks to warnings while keeping safety and correctness errors:

```sh
alterlife-lint lint --profile standard .
```

Exit codes: `0` clean (or warnings only), `1` error diagnostics found, `2` invalid arguments or unreadable config.

See [docs/rules.md](docs/rules.md) for all rule IDs, defaults, and test exemptions.

### AST Index

Extracts top-level symbols and imports per file as JSON:

```sh
alterlife-lint index src/
```

## Configuration (`alterlife-lint.toml`)

Discovered automatically in ancestor directories, or passed via `--config`:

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
allow_functions = ["routeHandler"]
```
