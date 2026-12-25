# alterlife-lint Guide

`alterlife-lint` is a standalone Rust binary for deterministic linting and AST indexing. It requires no Node, Python, or language server at runtime.

- **`lint`**: parses supported source files with Tree-sitter and checks text files against configurable rules (`text/*`, `rust/*`, `complexity/*`, `hygiene/*`, `naming/*`) and custom regex rules (`[[custom_rules]]`).
- **`index`**: parses supported source files with Tree-sitter and prints top-level symbols and imports as JSON.

---

## Supported Languages & File Types

| Language / Format | Extensions | `parser` name | How it is checked |
|---|---|---|---|
| Rust | `.rs` | `rust` | Tree-sitter Rust AST. Enables `rust/no-unsafe` and `rust/no-unwrap`. Import usage is left to `rustc`. |
| TypeScript | `.ts`, `.mts`, `.cts` | `typescript` | Tree-sitter TypeScript AST. |
| TSX | `.tsx` | `tsx` | Tree-sitter TSX AST. |
| JavaScript / JSX | `.js`, `.mjs`, `.cjs`, `.jsx` | `javascript` | Tree-sitter JavaScript AST. |
| Python | `.py` | `python` | Tree-sitter Python AST. `hygiene/unused-import` is off by default in `**/__init__.py`; pytest's `tmp_path` fixture is exempt in tests. |
| Astro | `.astro` | -- (embedded) | Extracts `---` frontmatter and executable `<script>` blocks (skips `src=` and non-JS/TS `type=` tags), parsed as TypeScript with original line offsets. `hygiene/unused-import` and `hygiene/unused-private-fn` are off by default. |
| Svelte | `.svelte` | -- (embedded) | Extracts executable `<script>` blocks (JavaScript by default, TypeScript for `lang="ts"`) with original line offsets. `hygiene/unused-import` and `hygiene/unused-private-fn` are off by default. |
| Markdown | `.md` | -- (text only) | File-level checks only (`text/ascii`, `[[custom_rules]]`). Permits arrows, box-drawing, block elements, geometric shapes, and Braille via `allow_doc_unicode`. |
| Config / Style | `.json`, `.yml`, `.yaml`, `.toml`, `.css` | -- (text only) | File-level checks only (`text/ascii`, `[[custom_rules]]`). |

Custom extensions can be mapped to an AST parser via `[[config]]` with `parser = "<name>"` (using one of the five `parser` names above).

---

## How It Works

```mermaid
flowchart LR
    Config["Load config (lint only)"] --> Walk["Discover files"]
    Walk --> LintFiles["File checks + custom regex"]
    LintFiles --> Parse["Parse source units (Tree-sitter)"]
    Parse --> AstRules["AST rule checks"]
    AstRules --> Report["stderr text / stdout JSON"]
    Walk --> IndexParse["Parse code files only"]
    IndexParse --> IndexOut["stdout JSON"]
```

- **Single-file AST scope**: Each source unit is parsed in isolation without type checking or a cross-file call graph. Rust import usage is left to `rustc`, and Astro/Svelte scripts turn off `hygiene/unused-import` and `hygiene/unused-private-fn` by default.
- **Discovery and exclusions**: File walking honors `.gitignore`, skips build/cache directories listed in `HARD_IGNORED_DIRS` ([file_discovery.rs](../src/file_discovery.rs)), applies `ignores` globs relative to the config file directory (when running `lint`), and drops binary or non-UTF-8 files.
- **Config precedence (`lint`)**: `extends` (presets and local TOML files, with partial `[limits]` merging) -> `profile` -> default preset blocks (Markdown Unicode, embedded scripts, `__init__.py`, test paths) -> explicit top-level `[rules]` -> user `[[config]]` blocks in order.
- **`lint` vs `index`**: `lint` runs built-in file checks on default text extensions (plus paths matched by `[[config]]` or `parser`), runs `match = "file"` `[[custom_rules]]` independently on matching UTF-8 files, and exits `0` (clean or warnings only), `1` (errors), or `2` (invalid args or config). `index` ignores `alterlife-lint.toml`, skips non-code files (`.md`, `.json`, `.yml`, `.toml`, `.css`), and emits top-level imports and symbols as JSON.

---

## Profiles

- **`strict` (default)**: Fails (`error`) on every rule below.
- **`standard`**: Fails (`error`) on correctness, safety, suppression, and dead-marker rules; reports size, complexity, naming, and hygiene rules as `warn`.

Exact identifier lists, keyword lists, and path globs are defined in [code_presets.rs](../src/config/code_presets.rs) and `src/lint/rules/*.rs`. The tables below cover why each rule exists.

---

## Why These Rules Exist

### 1. Correctness & Safety

| Rule | Strict / Standard | In Tests | Why |
|---|---|---|---|
| `hygiene/syntax` | `error` / `error` | yes | Broken syntax invalidates AST parsing and hides downstream checks in the same file. |
| `text/ascii` | `error` / `error` | yes | Copy-pasted smart quotes, em-dashes, and confusable glyphs break byte-offset slicing and plain-terminal diffs. Emoji sequences are permitted in all files; Markdown (`**/*.md`) additionally permits arrows, box-drawing, block elements, geometric shapes, and Braille via `allow_doc_unicode`. |
| `rust/no-unsafe` | `error` / `error` | exempt | `unsafe` bypasses Rust's memory and aliasing guarantees; keeping it out of normal modules concentrates manual auditing into explicit boundaries. |
| `rust/no-unwrap` | `error` / `error` | exempt | `.unwrap()` and `.expect(...)` crash the process on unexpected input instead of returning an error for the caller to handle. |
| `hygiene/no-suppression` | `error` / `error` | exempt | Inline suppressions (`#[allow(...)]`, `@ts-ignore`, `# noqa`) mask warnings silently for future edits on the same line. Fix the cause or narrow the rule in `alterlife-lint.toml` so exceptions stay visible in review. |
| `hygiene/no-swallowed-error` | `error` / `warn` | exempt | Discarded `.ok();`, empty `catch {}`, and `except ...: pass` erase the failure cause, turning diagnosable bugs into silent corruption downstream. |
| `hygiene/no-todo` | `error` / `error` | yes | Untracked `TODO`/`FIXME` comments linger without an owner or deadline. File an issue for real follow-up work instead. |
| `hygiene/section-divider` | `error` / `error` | yes | Banner comments (`---`, `===`) add visual noise without naming real boundaries. Split the file or group code into named functions. |

### 2. Control Flow, Dead Code & Size

Thresholds under `[limits]` are reviewability budgets, not targets to game by splitting straight-line code into single-caller forwarding functions or stuffing unrelated arguments into a config bag.

| Rule | Strict / Standard | Default | In Tests | Why |
|---|---|---|---|---|
| `text/max-file-lines` | `error` / `warn` | `500` non-blank | exempt | Oversized files mix unrelated responsibilities, making it hard to verify one edit without reading hundreds of unrelated lines. |
| `complexity/max-function-lines` | `error` / `warn` | `75` active body | yes | Long function bodies blend setup, branching, and side effects so readers cannot hold the full flow in view at once. |
| `complexity/max-statements` | `error` / `warn` | `30` statements | yes | High statement counts indicate multiple phases packed into one function. Extract cohesive steps that represent real sub-tasks. |
| `complexity/max-cyclomatic` | `error` / `warn` | `10` branches + 1 | yes | Each branch multiplies the paths a reviewer traces and a test suite covers. |
| `complexity/max-cognitive` | `error` / `warn` | `15` | yes | Nested branches and mixed logical operators (`&&`/`||`) tax working memory more than flat `if`/`else if` sequences. Early returns cut nesting depth. |
| `complexity/max-nesting` | `error` / `warn` | `3` levels | yes | Deep indentation requires holding several active guards in mind to understand the innermost line. |
| `complexity/max-params` | `error` / `warn` | `5` params | yes | Long positional parameter lists invite swapped arguments at call sites and usually indicate fields that belong in a named domain type. |
| `complexity/max-returns` | `error` / `warn` | `4` returns | yes | Scattered exits make it easy to miss cleanup, invariants, or return-value updates when modifying a function. |
| `complexity/max-chain-depth` | `error` / `warn` | `5` calls | yes | Deep fluent chains hide intermediate types and obscure which call failed in a stack trace. |
| `hygiene/max-comment-ratio` | `error` / `warn` | `15%` (>= 20 lines) | exempt | Dense comments compensate for unclear names or structure and drift silently when code changes. Keep comments for external constraints that code and types cannot express. |
| `hygiene/no-else-after-return` | `error` / `warn` | -- | yes | An `else` branch after an early exit adds indentation with no new condition. |
| `hygiene/no-redundant-boolean` | `error` / `warn` | -- | yes | Comparisons like `flag == true` or `flag === false` add visual noise compared to `flag` or `!flag`. |
| `hygiene/no-commented-code` | `error` / `warn` | -- | yes | Disabled snippets rot, clutter searches, and mislead readers about active behavior. Git history preserves deleted code. |
| `hygiene/no-narration-comment` | `error` / `warn` | -- | yes | Comments like `// Step 1:` or `// changed to batch API` repeat the diff or call sequence already visible in code and PR history. |
| `hygiene/no-debug-print` | `error` / `warn` | -- | exempt | Leftover `dbg!`, `println!`, `console.log`, and `print()` calls pollute stdout/logs and risk leaking internal values outside CLI entrypoints. |
| `hygiene/unreachable-code` | `error` / `warn` | -- | yes | Code after an unconditional exit never executes and points to a stale branch or logic mistake. |
| `hygiene/unused-local` | `error` / `warn` | -- | yes | Dead locals and unused parameters add noise and often signal dropped logic (such as ignoring a computed check or input). |
| `hygiene/unused-import` | `error` / `warn` | -- | yes | Unused imports widen module coupling and mislead readers tracing real dependencies. Off by default in `**/__init__.py` and embedded scripts; Rust imports are checked by `rustc`. |
| `hygiene/unused-private-fn` | `error` / `warn` | -- | exempt | Unreferenced private functions stay in the file to be read, updated, and refactored despite serving no caller. |

### 3. Naming

Exact word lists are in [identifier_naming.rs](../src/lint/rules/identifier_naming.rs). Check every name out of context: if a reader sees only the name, what value or action does it denote?

| Rule | Strict / Standard | In Tests | Why |
|---|---|---|---|
| `naming/vague-function` | `error` / `warn` | exempt | Verbs like `handle`, `process`, and `manage` conceal what changes or returns, sending callers into the function body. |
| `naming/boolean-predicate` | `error` / `warn` | exempt | Predicate prefixes (`is_*`, `has_*`, `can_*`) make call sites like `if is_ready()` read unambiguously without checking the return type. |
| `naming/ticket-test` | `error` / `warn` | yes | Names like `test_issue_123` record when a bug was filed, not which behavior breaks when the test fails months later. |
| `naming/transition-id` | `error` / `error` | yes | Prefixes like `old_`, `v2_`, `temp_`, and `legacy_` turn temporary migrations into permanent parallel paths with no removal boundary. Pytest's `tmp_path` fixture is exempt in tests. |
| `naming/gof-pattern` | `error` / `error` | yes | Suffixes like `Factory`, `Strategy`, `Adapter`, `Manager`, and `Helper` describe abstract patterns instead of the domain role. |
| `naming/vague-id` | `error` / `warn` | yes | Generic placeholders (`data`, `result`, `item`, `tmp`) hide what a value holds until readers trace back to its assignment. |
| `naming/abbreviated-id` | `error` / `warn` | yes | Truncated stems (`cfg`, `ctx`, `diag`, `cons`) require guesswork out of context and fragment search (`err` vs `error`). |
| `naming/single-letter-id` | `error` / `warn` | yes | One-letter bindings outside `for` loops (other than `_`) hide what the value represents; spelling out the noun keeps each line self-explanatory. |

---

## When to Override

Repositories often have intentional conventions or narrow exceptions (a documented abbreviation such as `ctx`, a domain suffix, or a script that prints to stdout). Put exceptions in `alterlife-lint.toml` so they are reviewed once in version control rather than hidden in inline suppressions:

```toml
extends = ["preset:strict"]

[naming]
allow_identifiers = ["ctx"]
allow_functions = ["routeHandler"]

[[config]]
files = ["scripts/**"]
rules = { "hygiene/no-debug-print" = "warn" }
```

See [README.md](../README.md) for the full config snippet (`extends`, `ignores`, `[limits]`, `[[config]]`, and `[[custom_rules]]`).
