# Lint Rules

Back to [README](../README.md) for install, supported languages, native linter equivalents, CI, config precedence, and overrides. Each rule links to its `What it does` / `Why is this bad?` / `Example` entry under [`docs/rules/`](rules/).

## [Text](rules/text.md)

| Rule | Strict / Standard | Default | In Tests | Summary |
|---|---|---|---|---|
| [`text/allowed-chars`](rules/text.md#textallowed-chars) | `error` / `error` | -- | enforced | Allows ASCII, Unicode letters/marks/digits, and valid emoji sequences (plus doc symbols or configured ranges/categories); rejects typographic punctuation, invisible controls, and stray emoji modifiers |
| [`text/max-file-lines`](rules/text.md#textmax-file-lines) | `error` / `warn` | `500` non-blank | exempt | Caps non-blank lines per code file |

## [Complexity](rules/complexity.md)

| Rule | Strict / Standard | Default | In Tests | Summary |
|---|---|---|---|---|
| [`complexity/max-function-lines`](rules/complexity.md#complexitymax-function-lines) | `error` / `warn` | `75` active body | enforced | Caps non-blank, non-comment lines per function body |
| [`complexity/max-statements`](rules/complexity.md#complexitymax-statements) | `error` / `warn` | `30` statements | enforced | Caps statements per function body (stops at nested functions) |
| [`complexity/max-cyclomatic`](rules/complexity.md#complexitymax-cyclomatic) | `error` / `warn` | `10` | enforced | Caps cyclomatic complexity (`1 + decision branches`) |
| [`complexity/max-cognitive`](rules/complexity.md#complexitymax-cognitive) | `error` / `warn` | `15` | enforced | Caps nesting-weighted branching complexity |
| [`complexity/max-nesting`](rules/complexity.md#complexitymax-nesting) | `error` / `warn` | `3` levels | enforced | Caps nested control-flow depth per function |
| [`complexity/max-params`](rules/complexity.md#complexitymax-params) | `error` / `warn` | `5` params | enforced | Caps parameter count (excludes Rust `self` and Python `self`/`cls`) |

## [Hygiene](rules/hygiene.md)

| Rule | Strict / Standard | Default | In Tests | Summary |
|---|---|---|---|---|
| [`hygiene/syntax`](rules/hygiene.md#hygienesyntax) | `error` / `error` | -- | enforced | Rejects Tree-sitter syntax errors and missing nodes |
| [`hygiene/no-suppression`](rules/hygiene.md#hygieneno-suppression) | `error` / `error` | -- | exempt | Rejects `#[allow]`, `@ts-ignore`, `eslint-disable`, `# noqa`, and `# type: ignore` |
| [`hygiene/no-todo`](rules/hygiene.md#hygieneno-todo) | `error` / `error` | -- | enforced | Rejects whole-word `TODO` and `FIXME` comments |
| [`hygiene/no-commented-code`](rules/hygiene.md#hygieneno-commented-code) | `error` / `warn` | -- | enforced | Rejects comments matching code prefixes or trailing `;`/`{` with `(` |
| [`hygiene/no-narration-comment`](rules/hygiene.md#hygieneno-narration-comment) | `error` / `warn` | -- | enforced | Rejects `Step N:` and diff-history phrases in non-doc comments |
| [`hygiene/unused-private-fn`](rules/hygiene.md#hygieneunused-private-fn) | `error` / `warn` | -- | exempt | Flags unreferenced file-private functions |

## [Naming](rules/naming.md)

| Rule | Strict / Standard | Default | In Tests | Summary |
|---|---|---|---|---|
| [`naming/vague-function`](rules/naming.md#namingvague-function) | `error` / `warn` | -- | exempt | Flags `handle*`, `process*`, `manage*`, `do_*`, `helper*`, `util*`, `misc`, and `misc_*` functions |
| [`naming/boolean-predicate`](rules/naming.md#namingboolean-predicate) | `error` / `warn` | -- | exempt | Requires predicate prefixes (`is`, `has`, `can`, ...) on boolean-returning functions |
| [`naming/ticket-test`](rules/naming.md#namingticket-test) | `error` / `warn` | -- | only in tests | Flags test names containing `issue`, `bug`, `pr`, `gh`, `jira`, or `ticket` IDs |
| [`naming/transition-id`](rules/naming.md#namingtransition-id) | `error` / `error` | -- | enforced | Flags `old_`, `v2_`, `temp_`, `tmp_`, `legacy_`, `compat_`, and `patch_` prefixes |
| [`naming/gof-pattern`](rules/naming.md#naminggof-pattern) | `error` / `error` | -- | enforced | Flags `*Factory`, `*Strategy`, `*Adapter`, `*Manager`, and `*Helper` names |
| [`naming/vague-id`](rules/naming.md#namingvague-id) | `error` / `warn` | -- | enforced | Flags placeholder names (`data`, `result`, `item`, `val`, `tmp`, `obj`, ...) |
| [`naming/abbreviated-id`](rules/naming.md#namingabbreviated-id) | `error` / `warn` | -- | enforced | Flags abbreviated names (`cfg`, `ctx`, `diag`, `err`, `msg`, ...) |
| [`naming/single-letter-id`](rules/naming.md#namingsingle-letter-id) | `error` / `warn` | -- | enforced | Flags 1-letter bindings except `_`; emits `review` for `i`/`j`/`k` in `for` loop headers |

## [Markdown](rules/markdown.md)

| Rule | Strict / Standard | Default | In Tests | Summary |
|---|---|---|---|---|
| [`markdown/require-frontmatter`](rules/markdown.md#markdownrequire-frontmatter) | `off` / `off` | -- | enforced | Requires closed YAML frontmatter and configured `frontmatter_keys` |
| [`markdown/valid-line-refs`](rules/markdown.md#markdownvalid-line-refs) | `off` / `off` | -- | enforced | Checks `path:line[-end]` and `#L` link anchors stay inside root, tracked, UTF-8, and in bounds |

## [Graph](rules/graph.md)

| Rule | Strict / Standard | Default | In Tests | Summary |
|---|---|---|---|---|
| [`graph/uncited-importers`](rules/graph.md#graphuncited-importers) | `off` / `off` | -- | enforced | Flags workspace files that import a cited code file without being cited in the same document |
| [`graph/unresolved-refs`](rules/graph.md#graphunresolved-refs) | `off` / `off` | -- | enforced | Flags inline-code path and symbol tokens missing from the workspace `ReferenceGraph` |
