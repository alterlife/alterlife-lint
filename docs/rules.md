# Lint Rules Reference

`alterlife-lint` ships two profiles (also selectable via `extends = ["preset:strict"]` or `extends = ["preset:core"]`):

- **`strict` (default)**: Safety, suppression, hygiene, file/function size, complexity, chain depth, and naming rules fail the build (`error`).
- **`standard`**: Core correctness, safety, suppression, and hygiene rules remain `error`; size, comment ratio, complexity, chain depth, swallowed-error, narration, debug print, and identifier-hygiene rules downgrade to `warn`.

Test paths (`**/tests/**`, `**/tests.rs`, `**/*_test.rs`, `**/*_test.py`, `**/*.test.*`, `**/*.spec.*`, `**/test_*`) and Rust `#[cfg(test)]` modules check size, complexity, parameter/return limits, `hygiene/unreachable-code`, `hygiene/unused-local`, `hygiene/unused-import`, `hygiene/no-else-after-return`, `hygiene/no-redundant-boolean`, `naming/ticket-test`, `hygiene/syntax`, `text/ascii`, `hygiene/no-todo`, `hygiene/section-divider`, `hygiene/no-commented-code`, `hygiene/no-narration-comment`, `naming/transition-id`, `naming/gof-pattern`, `naming/vague-id`, `naming/abbreviated-id`, and `naming/single-letter-id`, while exempting `hygiene/unused-private-fn`, `rust/no-unsafe`, `rust/no-unwrap`, `hygiene/no-suppression`, `hygiene/no-swallowed-error`, `hygiene/no-debug-print`, `naming/vague-function`, `naming/boolean-predicate`, `text/max-file-lines`, `hygiene/max-comment-ratio`, and pytest's `tmp_path` fixture.

`skill-frontmatter` is removed in this release and returns in the Markdown parser milestone as `markdown/require-frontmatter`.

---

## 1. Core Correctness & Safety

| Rule | Strict | Standard | Applies When |
|---|---|---|---|
| `hygiene/syntax` | `error` | `error` | Tree-sitter reports `ERROR` / missing syntax nodes |
| `text/ascii` | `error` | `error` | Non-ASCII byte found (`**/*.md` sets `allow_doc_unicode = true` in default preset blocks for arrows, box-drawing, block elements, geometric shapes, dingbats, Braille, emoji, and variation selectors) |
| `rust/no-unsafe` | `error` | `error` | Rust `unsafe { ... }` block or `unsafe fn` outside tests |
| `rust/no-unwrap` | `error` | `error` | `.unwrap()` or `.expect(...)` call expression in Rust outside tests |
| `hygiene/no-suppression` | `error` | `error` | Lint or type suppression attributes/directives (`#[allow(...)]`, `#[cfg_attr(..., allow(...))]`, leading `@ts-ignore` / `@ts-expect-error` / `@ts-nocheck` / `eslint-disable` / `noqa` / `type: ignore`) outside tests and doc comments |
| `hygiene/no-swallowed-error` | `error` | `warn` | Discarded Rust `.ok();` statements, empty JS/TS `catch {}`, or Python `except ...: pass` / `...` outside tests |
| `hygiene/no-todo` | `error` | `error` | `TODO` or `FIXME` whole word inside comments |
| `hygiene/section-divider` | `error` | `error` | Comment banners starting with `---` or `===` (length >= 6) |

---

## 2. Terseness & Control-Flow Discipline

| Rule | Strict | Standard | Default Limit | Details |
|---|---|---|---|---|
| `text/max-file-lines` | `error` | `warn` | `500` | Non-blank lines per code file (exempt in test paths) |
| `complexity/max-function-lines` | `error` | `warn` | `75` | Active non-blank, non-comment body lines per function |
| `complexity/max-statements` | `error` | `warn` | `30` | Statement nodes inside function body (stops at nested function/closure/lambda boundaries) |
| `complexity/max-cyclomatic` | `error` | `warn` | `10` | `1 + decision branches` (`if`, `elif_clause`, loops, `match_arm`, `switch_case`, `catch`/`except`, ternaries, `&&`/`||`/`??`/Python boolean ops) |
| `complexity/max-cognitive` | `error` | `warn` | `15` | Nesting-weighted branching complexity (`+1` per `else`/`else if`/`elif`, `+(1 + depth)` per nested branch/loop/match/catch/ternary, `+1` per logical operator sequence change) |
| `complexity/max-nesting` | `error` | `warn` | `3` | Maximum nested control-flow block depth inside a function |
| `complexity/max-params` | `error` | `warn` | `5` | Parameter count excluding Rust `self` and Python `self`/`cls` |
| `complexity/max-returns` | `error` | `warn` | `4` | Explicit `return` statements/expressions per function |
| `complexity/max-chain-depth` | `error` | `warn` | `5` | Consecutive chained method calls inside one expression (unwraps Rust turbofish calls) |
| `hygiene/max-comment-ratio` | `error` | `warn` | `15%` | Comment lines vs non-blank lines (checked when >= 20 active lines) |
| `hygiene/no-else-after-return` | `error` | `warn` | -- | `else` branch following an early exit (`return`/`throw`/`raise`/`break`/`continue`); exempts Rust value-producing or tail `if` expressions |
| `hygiene/no-redundant-boolean` | `error` | `warn` | -- | Comparisons directly against boolean literals (`== true`, `=== false`, `!= True`, etc.) |
| `hygiene/no-commented-code` | `error` | `warn` | -- | Comments whose trimmed content starts with code keywords (`fn `, `def `, `const `, `if (`, etc.) or ends with `{` / `;` containing `(` |
| `hygiene/no-narration-comment` | `error` | `warn` | -- | Non-doc comments with numbered step prefixes (`step 1:`) or unambiguous diff-history phrases (`changed to `, `changed from `, `renamed from `, `renamed to `, `switched from `, `switched to `, `migrated from `, `migrated to `, `fix for `, `fixes #`, `per review`) |
| `hygiene/no-debug-print` | `error` | `warn` | -- | Rust `dbg!(...)`, `println!(...)`/`eprintln!(...)` outside CLI entrypoints (`main.rs`, `src/main.rs`, `src/bin/*.rs`, `build.rs`, `examples/*.rs`), JS/TS `console.{log,warn,debug,info}`, or Python `print(...)` outside `main()` and tests |
| `hygiene/unreachable-code` | `error` | `warn` | -- | Executable statements following an unconditional exit (`return`/`throw`/`raise`/`break`/`continue`) in the same block |
| `hygiene/unused-local` | `error` | `warn` | -- | Unreferenced function-local variables and non-`_` parameters tracked via lexical scope frames (handles Rust `let ... else`, JS/TS `var` and `for` headers, and deferred forward captures in JS/TS/Python closures) |
| `hygiene/unused-import` | `error` | `warn` | -- | Unreferenced explicit TS/JS and Python imports (off by default in `**/__init__.py` and embedded template scripts via preset `[[config]]` blocks; Rust import usage is checked by `rustc`'s type-aware `unused_imports`) |
| `hygiene/unused-private-fn` | `error` | `warn` | -- | Unreferenced file-private functions outside tests and embedded markup |

---

## 3. Naming Hygiene

| Rule | Strict | Standard | Details |
|---|---|---|---|
| `naming/vague-function` | `error` | `warn` | Flags generic filler function names (`handle*`, `process*`, `manage*`, `do_*` / `doX*`, `helper*`, `util*`, `misc*`) unless allowlisted |
| `naming/boolean-predicate` | `error` | `warn` | Functions with explicit `-> bool` / `: boolean` return annotations, or unannotated non-generator JS/TS/Python functions whose paths all return unambiguous boolean expressions (no bare `return`, no fallthrough), must start with a word-bounded predicate (`is`, `has`, `can`, `should`, `needs`, `allows`, `contains`, `matches`, `supports`, `exists`, `equals`, `starts`, `ends`, `validate`, `check`, `verify`, `test`, `in`, `looks`) |
| `naming/ticket-test` | `error` | `warn` | Test functions must describe behavior rather than ticket/issue/PR IDs (`test_issue_123`, `bug_42`, `pr_7`, `ticket_99`) |
| `naming/transition-id` | `error` | `error` | Binding identifiers prefixed with patch/migration markers (`old_`, `v2_`, `temp_`, `tmp_`, `legacy_`, `compat_`, `patch_`), exempting pytest's `tmp_path` fixture inside tests |
| `naming/gof-pattern` | `error` | `error` | Binding or type identifiers ending in `Factory`, `Strategy`, `Adapter`, `Manager`, or `Helper` |
| `naming/vague-id` | `error` | `warn` | Binding identifiers matching vague placeholders (`data`, `result`, `item`, `val`, `tmp`, `obj`, `info`, `stuff`, `misc`, `ret`, `res`, `arr`, `str`, `num`, `cb`, `el`, `mgr`) in production and test code (exempts `tmp_path` in tests and `[naming] allow_identifiers`) |
| `naming/abbreviated-id` | `error` | `warn` | Exact whole-name match against unexplained abbreviated identifiers (`diag`, `diags`, `cfg`, `ctx`, `msg`, `pos`, `src`, `err`, `alt`, `cons`, `stmt`, `cond`, `blk`, `cand`, `pat`, `ch`, `cp`, `rel`, `seg`, `sym`, `imp`, `attr`, `comp`, `dir`, `ext`, `txt`, `idx`, etc.) in production and test code unless allowlisted via `[naming] allow_identifiers` |
| `naming/single-letter-id` | `error` | `warn` | 1-letter binding identifiers outside `for` loops unless `_` (or allowlisted via `[naming] allow_identifiers`), checked in both production and test code including Rust closure parameters |
