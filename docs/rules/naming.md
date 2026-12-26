# Naming Rules

Back to [README](../../README.md) | [All rules](../rules.md)

Exact word and prefix lists live in [naming_terms.rs](../../src/lint/rules/naming_terms.rs). Allowlist repo-wide conventions under `[naming]` in `alterlife-lint.toml`.

## `naming/vague-function`

`Strict: error` | `Standard: warn` | `Tests: exempt`

### What it does
Flags function names using generic filler verbs (`handle*`, `process*`, `manage*`, `do_*` / `doX*`, `helper*`, `util*`, `misc`, `misc_*`) unless listed in `[naming].allow_functions`.

### Why is this bad?
Call sites such as `processUser(user)` or `handleRequest(request)` do not convey what mutates or returns, forcing readers to inspect the body.

### Example

```ts
// Bad
function handleUser(user: User) {}

// Good
function deactivateUser(user: User) {}
```

### When not to use it
Allowlist framework-mandated names in `[naming].allow_functions`.

## `naming/boolean-predicate`

`Strict: error` | `Standard: warn` | `Tests: exempt`

### What it does
Requires functions with explicit `-> bool` / `: boolean` return annotations (or unannotated non-generator JS/TS/Python functions whose paths all return unambiguous boolean expressions) to start with a word-bounded predicate prefix (`is`, `has`, `can`, `should`, `needs`, `allows`, `contains`, `matches`, `supports`, `exists`, `equals`, `starts`, `ends`, `validate`, `check`, `verify`, `test`, `in`, `looks`).

### Why is this bad?
Non-predicate names like `fetchReady()` or `userStatus()` read as getters returning objects or status strings rather than booleans.

### Example

```rust
// Bad
fn user_access(role: Role) -> bool { role == Role::Admin }

// Good
fn has_admin_access(role: Role) -> bool { role == Role::Admin }
```

## `naming/ticket-test`

`Strict: error` | `Standard: warn` | `Tests: only in tests`

### What it does
Flags test function names containing `issue`, `bug`, `pr`, `gh`, `jira`, or `ticket` IDs (such as `test_issue_123`, `bug_42`, `pr_7`).

### Why is this bad?
When the test fails later, the name identifies when a bug was reported rather than which behavior broke.

### Example

```python
# Bad
def test_issue_123():
    ...

# Good
def test_rejects_expired_tokens():
    ...
```

## `naming/transition-id`

`Strict: error` | `Standard: error` | `Tests: enforced`

### What it does
Flags binding identifiers starting with migration/patch prefixes (`old_`, `v2_`, `temp_`, `tmp_`, `legacy_`, `compat_`, `patch_`). Exempts pytest's `tmp_path` fixture inside tests.

### Why is this bad?
Temporary transition names obscure which code path is canonical and tend to linger after migrations finish.

### Example

```rust
// Bad
let legacy_parser = build_parser();

// Good: migrate callers directly and keep the canonical name
let parser = build_parser();
```

## `naming/gof-pattern`

`Strict: error` | `Standard: error` | `Tests: enforced`

### What it does
Flags binding and type identifiers ending in `Factory`, `Strategy`, `Adapter`, `Manager`, or `Helper`.

### Why is this bad?
Those suffixes describe abstract design patterns rather than what the type or value represents in the domain.

### Example

```ts
// Bad
class TokenManager {}

// Good
class TokenStore {}
```

### When not to use it
Allowlist established external API or library names (such as `ConnectionFactory`) in `[naming].allow_identifiers`.

## `naming/vague-id`

`Strict: error` | `Standard: warn` | `Tests: enforced`

### What it does
Flags placeholder binding names such as `data`, `result`, `item`, `val`, `tmp`, `obj`, `info`, `stuff`, `misc`, `ret`, `res`, `arr`, `str`, `num`, `cb`, `el`, and `mgr`.

### Why is this bad?
Generic placeholders hide what value a variable holds until the reader traces back to its assignment.

### Example

```ts
// Bad
const data = loadConfig();
const res = validateConfig(data);

// Good
const config = loadConfig();
const validationErrors = validateConfig(config);
```

## `naming/abbreviated-id`

`Strict: error` | `Standard: warn` | `Tests: enforced`

### What it does
Flags exact matches against common truncated identifiers such as `diag`, `cfg`, `ctx`, `msg`, `pos`, `src`, `err`, `alt`, `cons`, `stmt`, `cond`, `blk`, `cand`, `pat`, `ch`, `rel`, `seg`, `sym`, `imp`, `attr`, `comp`, `dir`, `ext`, `txt`, and `idx`.

### Why is this bad?
Truncated names require guesswork out of context and split code search between abbreviated and full spellings (`err` vs `error`).

### Example

```rust
// Bad
.map(|diag| diag.message)

// Good
.map(|diagnostic| diagnostic.message)
```

### When not to use it
Allowlist documented repo-wide conventions (such as `ctx` in Go) under `[naming].allow_identifiers`.

## `naming/single-letter-id`

`Strict: error` | `Standard: warn` | `Tests: enforced`

### What it does
Flags one-letter binding identifiers unless named `_` (or allowlisted via `[naming].allow_identifiers`). For `i`, `j`, and `k` declared in a `for` loop header (not in the loop body, `else` clause, closures, or function parameters), emits severity `review` (exits `0`) instead of `error` or `warn`, unless the rule is `"off"`.

### Why is this bad?
Single-letter names carry no domain meaning at the line where they are read. Short index counters (`i`, `j`, `k`) in `for` headers can be clear in small loops, so they surface as `review` for a human or LLM reviewer to judge in context.

### Example

```rust
// Bad (error)
let items: Vec<_> = lines.iter().map(|l| l.trim()).collect();

// Review (for-loop header i, j, k)
for i in 0..rows.len() {
    process_row(&rows[i]);
}

// Good
let items: Vec<_> = lines.iter().map(|line| line.trim()).collect();
```

### When not to use it
Allowlist math/coordinate conventions (such as `x`, `y`) under `[naming].allow_identifiers` in geometry or graphics code.
