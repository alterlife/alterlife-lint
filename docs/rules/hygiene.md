# Hygiene Rules

Back to [README](../../README.md) | [All rules](../rules.md)

## `hygiene/syntax`

`Strict: error` | `Standard: error` | `Tests: enforced`

### What it does
Reports Tree-sitter `ERROR` or missing syntax nodes.

### Why is this bad?
Syntax errors break AST parsing and suppress downstream lint and index results for the rest of the file.

## `hygiene/no-suppression`

`Strict: error` | `Standard: error` | `Tests: exempt`

### What it does
Flags `#[allow(...)]`, `#[cfg_attr(..., allow(...))]`, `@ts-ignore`, `@ts-expect-error`, `@ts-nocheck`, `eslint-disable`, `# noqa`, and `# type: ignore` outside tests and doc comments.

### Why is this bad?
Inline suppressions stay silently attached to lines as code changes, hiding real new issues alongside the original one. Put narrow exceptions in `alterlife-lint.toml` so they remain visible in one config file.

### Example

```python
# Bad
value = parse_payload(raw)  # type: ignore

# Good: fix the type mismatch, or configure an explicit override
```

## `hygiene/no-todo`

`Strict: error` | `Standard: error` | `Tests: enforced`

### What it does
Flags whole-word `TODO` or `FIXME` markers in comments.

### Why is this bad?
Comments have no owner, priority, or status. Track deferred work in an issue tracker where it can be scheduled and closed.

## `hygiene/no-commented-code`

`Strict: error` | `Standard: warn` | `Tests: enforced`

### What it does
Flags comments that start with code keywords (`fn `, `def `, `const `, `if (`, etc.) or end with `;` or `{` and contain `(`. Ignores `http://` and `https://` URLs.

### Why is this bad?
Commented-out snippets look active during searches and fall out of sync with refactoring. Git history already stores deleted code.

## `hygiene/no-narration-comment`

`Strict: error` | `Standard: warn` | `Tests: enforced`

### What it does
Flags non-doc comments with numbered step prefixes (`Step 1:`) or diff-history phrases (`changed to`, `renamed from`, `switched to`, `migrated from`, `fix for`, `fixes #`, `per review`).

### Why is this bad?
Step narration repeats the code order directly below it, and diff-history notes belong in commit messages and pull requests rather than permanent source comments.

## `hygiene/unused-private-fn`

`Strict: error` | `Standard: warn` | `Tests: exempt`

### What it does
Flags file-private functions with no references inside the file. Off by default in embedded Astro/Svelte scripts.

### Why is this bad?
Unreferenced private functions remain in the file to be maintained and updated even though nothing calls them.
