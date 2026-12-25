# Complexity Rules

Back to [README](../../README.md) | [All rules](../rules.md)

Default thresholds live under `[limits]` in `alterlife-lint.toml`.

## `complexity/max-function-lines`

`Strict: error` | `Standard: warn` | `Default: 75 lines` | `Tests: enforced`

### What it does
Counts non-blank, non-comment lines inside each function body.

### Why is this bad?
Long bodies typically combine setup, branching, and I/O in one block, making individual invariants harder to verify and test in isolation.

### Example
Extract a cohesive step (such as parsing, validation, or formatting) when it has a clear input and output. Do not wrap single statements in one-caller helpers just to stay under 75 lines.

### When not to use it
Raise `[limits].max_function_lines` for flat dispatch tables or declarative setup routines.

## `complexity/max-statements`

`Strict: error` | `Standard: warn` | `Default: 30 statements` | `Tests: enforced`

### What it does
Counts statement nodes inside a function body, stopping at nested functions, closures, and lambdas.

### Why is this bad?
High statement counts indicate many sequential mutations or checks inside one scope, which makes state at the bottom of the function harder to track.

### When not to use it
Raise `[limits].max_statements` for linear builder or fixture setup functions where splitting hurts clarity.

## `complexity/max-cyclomatic`

`Strict: error` | `Standard: warn` | `Default: 10` | `Tests: enforced`

### What it does
Computes `1 + decision branches` per function (`if`, `elif`, loops, `match` arms, `switch` cases, `catch`/`except`, ternaries, and logical operators).

### Why is this bad?
Each branch adds an execution path that needs coverage and manual tracing when debugging.

### Example

```ts
// Bad: deep branching inside one loop
// Good: extract branch predicates or use a lookup table
const STATUS_LABELS: Record<number, string> = {
  200: "ok",
  404: "not found",
};
```

### When not to use it
Raise `[limits].max_cyclomatic` for exhaustive token/AST `match` statements.

## `complexity/max-cognitive`

`Strict: error` | `Standard: warn` | `Default: 15` | `Tests: enforced`

### What it does
Scores branching complexity weighted by nesting depth: `+1` for `else`/`else if`/`elif`, `+(1 + depth)` for nested branches/loops/matches/catches/ternaries, and `+1` when chaining switches logical operators (`&&` to `||`).

### Why is this bad?
Flat `if` / `else if` checks are straightforward to read top to bottom, while nested branches with mixed boolean operators require holding multiple active conditions in memory simultaneously.

### Example

```rust
// Bad (nested)
fn can_publish(user: &User, post: &Post) -> bool {
    if user.is_active {
        if post.is_ready {
            if user.can_edit(post) {
                return true;
            }
        }
    }
    false
}

// Good (early returns)
fn can_publish(user: &User, post: &Post) -> bool {
    if !user.is_active || !post.is_ready {
        return false;
    }
    user.can_edit(post)
}
```

## `complexity/max-nesting`

`Strict: error` | `Standard: warn` | `Default: 3 levels` | `Tests: enforced`

### What it does
Measures the maximum depth of nested control-flow blocks inside a function.

### Why is this bad?
Each indentation level adds an active precondition. Deeply nested statements are easy to misread as unconditional or guarded by the wrong branch.

### Example
Use guard clauses (`if !valid { return Err(...); }`) or `continue` inside loops to flatten nesting.

## `complexity/max-params`

`Strict: error` | `Standard: warn` | `Default: 5 params` | `Tests: enforced`

### What it does
Counts parameters per function, excluding Rust `self` and Python `self`/`cls`.

### Why is this bad?
Long positional parameter lists cause transposed-argument bugs (especially when adjacent parameters share a type like `string` or `usize`).

### Example

```ts
// Bad
function scheduleRetry(url: string, attempts: number, delayMs: number, jitter: boolean, timeoutMs: number, method: string) {}

// Good: group related parameters into a domain type
interface RetryPolicy {
  attempts: number;
  delayMs: number;
  jitter: boolean;
}
function scheduleRetry(method: string, url: string, timeoutMs: number, policy: RetryPolicy) {}
```

### When not to use it
Avoid replacing clear parameters with an untyped grab-bag (`context`, `options`, `AppConfig`) when a function only needs two fields.

## `complexity/max-returns`

`Strict: error` | `Standard: warn` | `Default: 4 returns` | `Tests: enforced`

### What it does
Counts explicit `return` statements/expressions per function.

### Why is this bad?
Many exit points scattered through a long function make it easy to miss shared post-conditions or formatting steps on one return path.

### When not to use it
Flat guard-clause functions or small `match` dispatchers can raise `[limits].max_returns` if every return is obvious.

## `complexity/max-chain-depth`

`Strict: error` | `Standard: warn` | `Default: 5 calls` | `Tests: enforced`

### What it does
Counts consecutive chained method calls in one expression (including Rust turbofish calls).

### Why is this bad?
Long fluent chains hide intermediate types and make stack traces or debugger breakpoints harder to inspect step by step.

### Example

```rust
// Bad
let output = items.iter().filter(|entry| entry.active).map(|entry| entry.id).rev().take(10).collect::<Vec<_>>();

// Good
let active_ids = items.iter().filter(|entry| entry.active).map(|entry| entry.id);
let output: Vec<_> = active_ids.rev().take(10).collect();
```
