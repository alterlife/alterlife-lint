# Lint Rules

Back to [README](../README.md) for install, supported languages, CI, config precedence, and overrides. Each rule links to its `What it does` / `Why is this bad?` / `Example` entry under [`docs/rules/`](rules/).

## [Text](rules/text.md)

| Rule | Strict / Standard | Default | In Tests | Summary |
|---|---|---|---|---|
| [`text/ascii`](rules/text.md#textascii) | `error` / `error` | -- | enforced | ASCII plus valid emoji sequences (`allow_doc_unicode` adds doc symbols) |
| [`text/max-file-lines`](rules/text.md#textmax-file-lines) | `error` / `warn` | `500` non-blank | exempt | Non-blank lines per code file |

## [Rust](rules/rust.md)

| Rule | Strict / Standard | Default | In Tests | Summary |
|---|---|---|---|---|
| [`rust/no-unsafe`](rules/rust.md#rustno-unsafe) | `error` / `error` | -- | exempt | `unsafe` blocks and functions |
| [`rust/no-unwrap`](rules/rust.md#rustno-unwrap) | `error` / `error` | -- | exempt | `.unwrap()` and `.expect(...)` calls |

## [Complexity](rules/complexity.md)

| Rule | Strict / Standard | Default | In Tests | Summary |
|---|---|---|---|---|
| [`complexity/max-function-lines`](rules/complexity.md#complexitymax-function-lines) | `error` / `warn` | `75` active body | enforced | Non-blank, non-comment lines per function body |
| [`complexity/max-statements`](rules/complexity.md#complexitymax-statements) | `error` / `warn` | `30` statements | enforced | Statement nodes per function body |
| [`complexity/max-cyclomatic`](rules/complexity.md#complexitymax-cyclomatic) | `error` / `warn` | `10` | enforced | Decision branches + 1 per function |
| [`complexity/max-cognitive`](rules/complexity.md#complexitymax-cognitive) | `error` / `warn` | `15` | enforced | Nesting-weighted branch complexity |
| [`complexity/max-nesting`](rules/complexity.md#complexitymax-nesting) | `error` / `warn` | `3` levels | enforced | Maximum nested control-flow depth |
| [`complexity/max-params`](rules/complexity.md#complexitymax-params) | `error` / `warn` | `5` params | enforced | Parameters per function (excludes `self`/`cls`) |
| [`complexity/max-returns`](rules/complexity.md#complexitymax-returns) | `error` / `warn` | `4` returns | enforced | Explicit `return` nodes per function |
| [`complexity/max-chain-depth`](rules/complexity.md#complexitymax-chain-depth) | `error` / `warn` | `5` calls | enforced | Consecutive chained method calls |

## [Hygiene](rules/hygiene.md)

| Rule | Strict / Standard | Default | In Tests | Summary |
|---|---|---|---|---|
| [`hygiene/syntax`](rules/hygiene.md#hygienesyntax) | `error` / `error` | -- | enforced | Tree-sitter parse errors |
| [`hygiene/no-suppression`](rules/hygiene.md#hygieneno-suppression) | `error` / `error` | -- | exempt | Inline lint/type suppressions |
| [`hygiene/no-swallowed-error`](rules/hygiene.md#hygieneno-swallowed-error) | `error` / `warn` | -- | exempt | Discarded `.ok();`, empty `catch {}`, `except: pass` |
| [`hygiene/no-todo`](rules/hygiene.md#hygieneno-todo) | `error` / `error` | -- | enforced | `TODO` and `FIXME` comment markers |
| [`hygiene/section-divider`](rules/hygiene.md#hygienesection-divider) | `error` / `error` | -- | enforced | `---` and `===` divider comments |
| [`hygiene/max-comment-ratio`](rules/hygiene.md#hygienemax-comment-ratio) | `error` / `warn` | `15%` (>= 20 lines) | exempt | Comment lines as share of non-blank lines |
| [`hygiene/no-else-after-return`](rules/hygiene.md#hygieneno-else-after-return) | `error` / `warn` | -- | enforced | `else` branch after an unconditional exit |
| [`hygiene/no-redundant-boolean`](rules/hygiene.md#hygieneno-redundant-boolean) | `error` / `warn` | -- | enforced | Direct comparisons to `true` or `false` |
| [`hygiene/no-commented-code`](rules/hygiene.md#hygieneno-commented-code) | `error` / `warn` | -- | enforced | Commented-out code snippets |
| [`hygiene/no-narration-comment`](rules/hygiene.md#hygieneno-narration-comment) | `error` / `warn` | -- | enforced | Step-narration and diff-history comments |
| [`hygiene/no-debug-print`](rules/hygiene.md#hygieneno-debug-print) | `error` / `warn` | -- | exempt | `dbg!`, `println!`/`eprintln!`, `console.*`, `print()` outside entrypoints |
| [`hygiene/unreachable-code`](rules/hygiene.md#hygieneunreachable-code) | `error` / `warn` | -- | enforced | Statements after an unconditional exit |
| [`hygiene/unused-local`](rules/hygiene.md#hygieneunused-local) | `error` / `warn` | -- | enforced | Unread local bindings and non-`_` parameters |
| [`hygiene/unused-import`](rules/hygiene.md#hygieneunused-import) | `error` / `warn` | -- | enforced | Unused JS/TS and Python imports |
| [`hygiene/unused-private-fn`](rules/hygiene.md#hygieneunused-private-fn) | `error` / `warn` | -- | exempt | Unreferenced file-private functions |

## [Naming](rules/naming.md)

| Rule | Strict / Standard | Default | In Tests | Summary |
|---|---|---|---|---|
| [`naming/vague-function`](rules/naming.md#namingvague-function) | `error` / `warn` | -- | exempt | Generic filler function verbs (`handle*`, `process*`, ...) |
| [`naming/boolean-predicate`](rules/naming.md#namingboolean-predicate) | `error` / `warn` | -- | exempt | Boolean functions missing predicate prefixes |
| [`naming/ticket-test`](rules/naming.md#namingticket-test) | `error` / `warn` | -- | only in tests | Test names referencing issue, bug, PR, or ticket IDs |
| [`naming/transition-id`](rules/naming.md#namingtransition-id) | `error` / `error` | -- | enforced | Migration/patch prefixes (`old_`, `v2_`, `legacy_`, ...) |
| [`naming/gof-pattern`](rules/naming.md#naminggof-pattern) | `error` / `error` | -- | enforced | Suffixes `Factory`, `Strategy`, `Adapter`, `Manager`, `Helper` |
| [`naming/vague-id`](rules/naming.md#namingvague-id) | `error` / `warn` | -- | enforced | Placeholder names (`data`, `result`, `item`, `tmp`, ...) |
| [`naming/abbreviated-id`](rules/naming.md#namingabbreviated-id) | `error` / `warn` | -- | enforced | Truncated stems (`cfg`, `ctx`, `diag`, `err`, ...) |
| [`naming/single-letter-id`](rules/naming.md#namingsingle-letter-id) | `error` / `warn` | -- | enforced | One-letter bindings outside `for` loops (except `_`) |
