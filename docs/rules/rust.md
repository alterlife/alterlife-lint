# Rust Rules

Back to [README](../../README.md) | [All rules](../rules.md)

## `rust/no-unsafe`

`Strict: error` | `Standard: error` | `Tests: exempt`

### What it does
Flags Rust `unsafe { ... }` blocks and `unsafe fn` declarations outside test paths and `#[cfg(test)]` modules.

### Why is this bad?
`unsafe` disables compiler checks for aliasing, lifetimes, and out-of-bounds access. A bug inside an `unsafe` block causes undefined behavior rather than a compile error or clean panic.

### Example

```rust
// Bad
pub fn first_byte(bytes: &[u8]) -> u8 {
    unsafe { *bytes.get_unchecked(0) }
}

// Good
pub fn first_byte(bytes: &[u8]) -> Option<u8> {
    bytes.first().copied()
}
```

### When not to use it
Override to `"warn"` or `"off"` under `[[config]]` strictly on FFI or low-level memory modules that require manual soundness audits.

## `rust/no-unwrap`

`Strict: error` | `Standard: error` | `Tests: exempt`

### What it does
Flags `.unwrap()` and `.expect(...)` calls in Rust source outside test paths and `#[cfg(test)]` modules.

### Why is this bad?
Both methods abort the current thread on `None` or `Err`. On untrusted input or I/O errors, the program crashes instead of returning an error the caller can handle.

### Example

```rust
// Bad
pub fn read_port(raw: &str) -> u16 {
    raw.parse().unwrap()
}

// Good
pub fn read_port(raw: &str) -> Result<u16, std::num::ParseIntError> {
    raw.parse()
}
```

### When not to use it
If a module genuinely cannot fail after a proven invariant (such as a static compile-time constant), override the rule in `[[config]]` for that file or replace `.unwrap()` with a `match` / `let ... else`.
