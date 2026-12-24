# Lint Rules Reference

`alterlife-lint` ships two profiles:

- **`strict` (default)**: Safety, suppression, hygiene, file/function size, complexity, chain depth, and naming rules fail the build (`error`).
- **`standard`**: Core correctness, safety, suppression, and hygiene rules remain `error`; size, comment ratio, complexity, chain depth, swallowed-error, narration, debug print, and identifier-hygiene rules downgrade to `warn`.

Test paths (`tests/`, `tests.rs`, `*_test.rs`, `*_test.py`, `*.test.*`, `*.spec.*`, `test_*`) and Rust `#[cfg(test)]` modules are checked for size, complexity, parameter/return limits, `unreachable-code`, `unused-local`, `unused-import`, `no-else-after-return`, `no-redundant-boolean`, `ticket-test-name`, `syntax`, `ascii`, `no-todo`, `section-divider-comment`, `no-commented-code`, `no-narration-comment`, `transition-identifier`, `gof-pattern-name`, `vague-identifier`, `abbreviated-identifier`, and `single-letter-id`, while exempting `unused-private-fn`, `no-unsafe`, `no-unwrap`, `no-suppression`, `no-swallowed-error`, `no-debug-print`, `vague-function-name`, `boolean-predicate-name`, `max-file-lines`, `max-comment-ratio`, and pytest's `tmp_path` fixture.

---

## 1. Core Correctness & Safety

| Rule | Strict | Standard | Applies When |
|---|---|---|---|
| `syntax` | `error` | `error` | Tree-sitter reports `ERROR` / missing syntax nodes |
| `ascii` | `error` | `error` | Non-ASCII byte found (`.md` allows Unicode arrows, box-drawing, block elements, geometric shapes, dingbats, Braille, emoji, and variation selectors) |
| `skill-frontmatter` | `error` | `error` | `SKILL.md` is missing `---` YAML frontmatter or `name:` / `description:` keys |
| `no-unsafe` | `error` | `error` | Rust `unsafe { ... }` block or `unsafe fn` outside tests |
| `no-unwrap` | `error` | `error` | `.unwrap()` or `.expect(...)` call expression in Rust outside tests |
| `no-suppression` | `error` | `error` | Lint or type suppression attributes/directives (`#[allow(...)]`, `#[cfg_attr(..., allow(...))]`, leading `@ts-ignore` / `@ts-expect-error` / `@ts-nocheck` / `eslint-disable` / `noqa` / `type: ignore`) outside tests and doc comments |
| `no-swallowed-error` | `error` | `warn` | Discarded Rust `.ok();` statements, empty JS/TS `catch {}`, or Python `except ...: pass` / `...` outside tests |
| `no-todo` | `error` | `error` | `TODO` or `FIXME` whole word inside comments |
| `section-divider-comment` | `error` | `error` | Comment banners starting with `---` or `===` (length >= 6) |

---

## 2. Terseness & Control-Flow Discipline

| Rule | Strict | Standard | Default Limit | Details |
|---|---|---|---|---|
| `max-file-lines` | `error` | `warn` | `500` | Non-blank lines per code file (exempt in test paths) |
| `max-function-lines` | `error` | `warn` | `75` | Active non-blank, non-comment body lines per function |
| `max-statements` | `error` | `warn` | `30` | Statement nodes inside function body (stops at nested function/closure/lambda boundaries) |
| `max-complexity` | `error` | `warn` | `10` | `1 + decision branches` (`if`, `elif_clause`, loops, `match_arm`, `switch_case`, `catch`/`except`, ternaries, `&&`/`||`/`??`/Python boolean ops) |
| `max-cognitive-complexity` | `error` | `warn` | `15` | Nesting-weighted branching complexity (`+1` per `else`/`else if`/`elif`, `+(1 + depth)` per nested branch/loop/match/catch/ternary, `+1` per logical operator sequence change) |
| `max-nesting` | `error` | `warn` | `3` | Maximum nested control-flow block depth inside a function |
| `max-params` | `error` | `warn` | `5` | Parameter count excluding Rust `self` and Python `self`/`cls` |
| `max-returns` | `error` | `warn` | `4` | Explicit `return` statements/expressions per function |
| `max-chain-depth` | `error` | `warn` | `5` | Consecutive chained method calls inside one expression (unwraps Rust turbofish calls) |
| `max-comment-ratio` | `error` | `warn` | `15%` | Comment lines vs non-blank lines (checked when >= 20 active lines) |
| `no-else-after-return` | `error` | `warn` | -- | `else` branch following an early exit (`return`/`throw`/`raise`/`break`/`continue`); exempts Rust value-producing or tail `if` expressions |
| `no-redundant-boolean` | `error` | `warn` | -- | Comparisons directly against boolean literals (`== true`, `=== false`, `!= True`, etc.) |
| `no-commented-code` | `error` | `warn` | -- | Comments whose trimmed content starts with code keywords (`fn `, `def `, `const `, `if (`, etc.) or ends with `{` / `;` containing `(` |
| `no-narration-comment` | `error` | `warn` | -- | Non-doc comments with numbered step prefixes (`step 1:`) or unambiguous diff-history phrases (`changed to `, `changed from `, `renamed from `, `renamed to `, `switched from `, `switched to `, `migrated from `, `migrated to `, `fix for `, `fixes #`, `per review`) |
| `no-debug-print` | `error` | `warn` | -- | Rust `dbg!(...)`, `println!(...)`/`eprintln!(...)` outside CLI entrypoints (`main.rs`, `src/main.rs`, `src/bin/*.rs`, `build.rs`, `examples/*.rs`), JS/TS `console.{log,warn,debug,info}`, or Python `print(...)` outside `main()` and tests |
| `unreachable-code` | `error` | `warn` | -- | Executable statements following an unconditional exit (`return`/`throw`/`raise`/`break`/`continue`) in the same block |
| `unused-local` | `error` | `warn` | -- | Unreferenced function-local variables and non-`_` parameters tracked via lexical scope frames (handles Rust `let ... else`, JS/TS `var` and `for` headers, and deferred forward captures in JS/TS/Python closures) |
| `unused-import` | `error` | `warn` | -- | Unreferenced explicit TS/JS and Python imports outside `__init__.py` and embedded template scripts (Rust import usage is checked by `rustc`'s type-aware `unused_imports`) |
| `unused-private-fn` | `error` | `warn` | -- | Unreferenced file-private functions outside tests and embedded markup |

---

## 3. Naming Hygiene

| Rule | Strict | Standard | Details |
|---|---|---|---|
| `vague-function-name` | `error` | `warn` | Flags generic filler function names (`handle*`, `process*`, `manage*`, `do_*` / `doX*`, `helper*`, `util*`, `misc*`) unless allowlisted |
| `boolean-predicate-name` | `error` | `warn` | Functions with explicit `-> bool` / `: boolean` return annotations, or unannotated non-generator JS/TS/Python functions whose paths all return unambiguous boolean expressions (no bare `return`, no fallthrough), must start with a word-bounded predicate (`is`, `has`, `can`, `should`, `needs`, `allows`, `contains`, `matches`, `supports`, `exists`, `equals`, `starts`, `ends`, `validate`, `check`, `verify`, `test`, `in`, `looks`) |
| `ticket-test-name` | `error` | `warn` | Test functions must describe behavior rather than ticket/issue/PR IDs (`test_issue_123`, `bug_42`, `pr_7`, `ticket_99`) |
| `transition-identifier` | `error` | `error` | Binding identifiers prefixed with patch/migration markers (`old_`, `v2_`, `temp_`, `tmp_`, `legacy_`, `compat_`, `patch_`), exempting pytest's `tmp_path` fixture inside tests |
| `gof-pattern-name` | `error` | `error` | Binding or type identifiers ending in `Factory`, `Strategy`, `Adapter`, `Manager`, or `Helper` |
| `vague-identifier` | `error` | `warn` | Binding identifiers matching vague placeholders (`data`, `result`, `item`, `val`, `tmp`, `obj`, `info`, `stuff`, `misc`, `ret`, `res`, `arr`, `str`, `num`, `cb`, `el`, `mgr`) in production and test code (exempts `tmp_path` in tests and `[naming] allow_identifiers`) |
| `abbreviated-identifier` | `error` | `warn` | Exact whole-name match against unexplained abbreviated identifiers (`diag`, `diags`, `cfg`, `ctx`, `msg`, `pos`, `src`, `err`, `alt`, `cons`, `stmt`, `cond`, `blk`, `cand`, `pat`, `ch`, `cp`, `rel`, `seg`, `sym`, `imp`, `attr`, `comp`, `dir`, `ext`, `txt`, `idx`, etc.) in production and test code unless allowlisted via `[naming] allow_identifiers` |
| `single-letter-id` | `error` | `warn` | 1-letter binding identifiers outside `for` loops unless `_` (or allowlisted via `[naming] allow_identifiers`), checked in both production and test code including Rust closure parameters |
