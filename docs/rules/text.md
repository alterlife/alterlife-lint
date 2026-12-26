# Text Rules

Back to [README](../../README.md) | [All rules](../rules.md)

## `text/allowed-chars`

`Strict: error` | `Standard: error` | `Tests: enforced`

### What it does
Checks every UTF-8 line against the allowed character set. By default, it allows:
- ASCII characters
- Unicode letters, combining marks, and decimal digits (`Lu`, `Ll`, `Lt`, `Lm`, `Lo`, `Mn`, `Mc`, `Me`, `Nd`) across human languages, **excluding** emoji control/selector marks (`U+200D`, `U+20E3`, `U+FE00..=U+FE0F`, `U+E0100..=U+E01EF`) outside valid emoji sequences
- Emoji/symbol/dingbat blocks (`U+2600..=U+27BF`, `U+1F300..=U+1F3FA`, `U+1F400..=U+1F6FF`, `U+1F780..=U+1F7FF`, `U+1F900..=U+1F9FF`, `U+1FA70..=U+1FAFF`), paired flag indicators (`U+1F1E6..=U+1F1FF`), skin-tone modifiers (`U+1F3FB..=U+1F3FF`) after an emoji base, and `U+FE0F`, `U+200D`, and `U+20E3` inside valid emoji sequences

Non-emoji blocks such as Alchemical (`U+1F700..=U+1F77F`), Supplemental Arrows-C (`U+1F800..=U+1F8FF`), and Chess (`U+1FA00..=U+1FA6F`), as well as typographic punctuation (em-dashes, smart quotes, non-breaking spaces) and invisible control/format characters (such as `U+200B`), are rejected unless allowed by config. Files with `[config.allowed_chars].allow_doc_unicode = true` (default for `**/*.md`) also allow arrows, box-drawing, block elements, geometric shapes, and Braille.

### Why is this bad?
Smart quotes, em-dashes, non-breaking spaces, and zero-width characters slip in from copy-paste or editors, break string matching and slicing assumptions, and create hidden diff noise.

### Example

```text
// Bad (contains em-dash U+2014)
const label = "status \u{2014} ready";

// Good
const label = "status - ready";
const greeting = "café नमस्ते 日本語";
const badge = "ready ✅";
```

### When not to use it
Configure `[config.allowed_chars]` inside a `[[config]]` block for formats that intentionally contain additional symbols or punctuation, or set `"text/allowed-chars" = "off"`:
- `allow_doc_unicode = true`: adds arrows, box-drawing, block elements, geometric shapes, and Braille.
- `allow_ranges = [[start, end], ...]`: inclusive Unicode scalar codepoint pairs (for example, `[[8211, 8211]]` allows en-dash `U+2013`). Each pair must satisfy `start <= end <= 0x10FFFF`.
- `allow_categories = ["So", ...]`: 2-letter Unicode General Category codes (all 30 standard abbreviations such as `Lu`, `Ll`, `Pd`, `Po`, `Sm`, `So`).

## `text/max-file-lines`

`Strict: error` | `Standard: warn` | `Default: 500 non-blank lines` | `Tests: exempt`

### What it does
Counts non-blank lines in code files (and files assigned a `parser` override).

### Why is this bad?
Very large files tend to accumulate unrelated functions, increasing the amount of unrelated code a reader must scroll through to trace one feature or review one change.

### Example
Split distinct responsibilities into cohesive modules (for example, `src/config/settings.rs` for limit/naming structs and `src/config/mod.rs` for loading and resolution).

### When not to use it
Disable or raise `[limits].max_file_lines` for generated files, exhaustive match tables, or static lookup data.
