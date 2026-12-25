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

## `hygiene/no-swallowed-error`

`Strict: error` | `Standard: warn` | `Tests: exempt`

### What it does
Flags discarded Rust `.ok();` statements, empty JS/TS `catch {}` blocks, and Python `except ...: pass` / `...` handlers outside tests.

### Why is this bad?
Dropping an error leaves the caller assuming the operation succeeded, turning an obvious failure into silent data loss or a confusing crash later.

### Example

```ts
// Bad
try {
  saveState(nextState);
} catch {}

// Good
try {
  saveState(nextState);
} catch (error) {
  throw new Error(`Failed to save state: ${String(error)}`);
}
```

## `hygiene/no-todo`

`Strict: error` | `Standard: error` | `Tests: enforced`

### What it does
Flags whole-word `TODO` or `FIXME` markers in comments.

### Why is this bad?
Comments have no owner, priority, or status. Track deferred work in an issue tracker where it can be scheduled and closed.

## `hygiene/section-divider`

`Strict: error` | `Standard: error` | `Tests: enforced`

### What it does
Flags comment banners starting with `---` or `===` of length 6 or more.

### Why is this bad?
ASCII banners mark sections visually without creating real module or function boundaries. Use blank lines, named functions, or separate modules.

## `hygiene/max-comment-ratio`

`Strict: error` | `Standard: warn` | `Default: 15%` | `Tests: exempt`

### What it does
Flags source units with at least 20 non-blank lines where comment lines exceed 15% of non-blank lines.

### Why is this bad?
Heavy comment blocks often compensate for unclear code and drift out of date when behavior changes without updating nearby prose.

### When not to use it
Raise `[limits].max_comment_pct` for files that legitimately carry large doc-comment API specs.

## `hygiene/no-else-after-return`

`Strict: error` | `Standard: warn` | `Tests: enforced`

### What it does
Flags an `else` branch immediately after an unconditional exit (`return`, `throw`, `raise`, `break`, or `continue`). Exempts Rust value-producing or tail `if` expressions.

### Why is this bad?
The `else` block cannot run when the `if` branch matches, so it adds an unnecessary indentation level.

### Example

```ts
// Bad
if (!isValid) {
  return null;
} else {
  return buildOutput(input);
}

// Good
if (!isValid) {
  return null;
}
return buildOutput(input);
```

## `hygiene/no-redundant-boolean`

`Strict: error` | `Standard: warn` | `Tests: enforced`

### What it does
Flags direct comparisons against boolean literals (`== true`, `=== false`, `!= True`).

### Why is this bad?
Comparing a boolean to `true` or `false` adds extra syntax with no change in semantics.

### Example

```python
# Bad
if is_ready == True:
    start()

# Good
if is_ready:
    start()
```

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

## `hygiene/no-debug-print`

`Strict: error` | `Standard: warn` | `Tests: exempt`

### What it does
Flags Rust `dbg!`, `println!`/`eprintln!` outside CLI entrypoints (`main.rs`, `src/main.rs`, `src/bin/*.rs`, `src/bin/*/main.rs`, `build.rs`, `examples/*.rs`, `examples/*/main.rs`), JS/TS `console.{log,warn,debug,info}`, and Python `print()` outside `main()` and tests.

### Why is this bad?
Leftover print calls spam stdout/stderr in library code, break structured JSON output, and risk leaking request payloads or secrets.

### When not to use it
Override to `"off"` under `[[config]]` for standalone CLI scripts outside `main()`.

## `hygiene/unreachable-code`

`Strict: error` | `Standard: warn` | `Tests: enforced`

### What it does
Flags executable statements placed after an unconditional exit (`return`, `throw`, `raise`, `break`, or `continue`) in the same block.

### Why is this bad?
Those statements never execute, indicating either a leftover edit or a control-flow bug.

## `hygiene/unused-local`

`Strict: error` | `Standard: warn` | `Tests: enforced`

### What it does
Tracks lexical scope frames to flag local bindings and non-`_` parameters that are declared and never read (handles Rust `let ... else`, JS/TS `var` / `for` headers, and closure forward captures in JS/TS/Python).

### Why is this bad?
Unread locals clutter scopes and often reveal a forgotten check or ignored function input.

## `hygiene/unused-import`

`Strict: error` | `Standard: warn` | `Tests: enforced`

### What it does
Flags explicit JS/TS and Python imports that are never referenced in the file. Off by default in `**/__init__.py` and embedded Astro/Svelte scripts. Rust imports are left to `rustc`.

### Why is this bad?
Dead imports add unnecessary module coupling and slow down tracing what a file actually depends on.

### When not to use it
Disable under `[[config]]` for barrel/re-export files that import symbols solely for downstream consumers.

## `hygiene/unused-private-fn`

`Strict: error` | `Standard: warn` | `Tests: exempt`

### What it does
Flags file-private functions with no references inside the file. Off by default in embedded Astro/Svelte scripts.

### Why is this bad?
Unreferenced private functions remain in the file to be maintained and updated even though nothing calls them.
