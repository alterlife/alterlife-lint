# Text Rules

Back to [README](../../README.md) | [All rules](../rules.md)

## `text/ascii`

`Strict: error` | `Standard: error` | `Tests: enforced`

### What it does
Checks every UTF-8 line for non-ASCII characters. Outside Markdown, it allows ASCII plus emoji/symbol/dingbat blocks (`U+2600..=U+27BF`, `U+1F300..=U+1F3FA`, `U+1F400..=U+1F6FF`, `U+1F780..=U+1F7FF`, `U+1F900..=U+1F9FF`, `U+1FA70..=U+1FAFF`), paired flag indicators (`U+1F1E6..=U+1F1FF`), skin-tone modifiers (`U+1F3FB..=U+1F3FF`) after an emoji base, and `U+FE0F`, `U+200D`, and `U+20E3` only inside emoji sequences. Non-emoji blocks such as Alchemical (`U+1F700..=U+1F77F`), Supplemental Arrows-C (`U+1F800..=U+1F8FF`), and Chess (`U+1FA00..=U+1FA6F`) are rejected. Files with `allow_doc_unicode = true` (default for `**/*.md`) also allow arrows, box-drawing, block elements, geometric shapes, and Braille.

### Why is this bad?
Smart quotes, em-dashes, and zero-width characters enter from copy-paste or editors, break byte-index slicing in string code, and produce lookalike identifiers or hidden diff changes.

### Example

```text
// Bad (contains em-dash U+2014)
const label = "status \u{2014} ready";

// Good
const label = "status - ready";
const badge = "ready ✅";
```

### When not to use it
Set `allow_doc_unicode = true` under `[[config]]` for documentation formats that use arrows or box-drawing glyphs, or set `"text/ascii" = "off"` for localized string catalogs.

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
