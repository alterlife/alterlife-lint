# Lint Rules

See [README.md](../README.md) for supported languages, install, CI, config precedence, and overrides. Exact identifier lists, keyword lists, and path globs live in [code_presets.rs](../src/config/code_presets.rs) and `src/lint/rules/*.rs`.

## 1. Correctness & Safety

| Rule | Strict / Standard | In Tests | Why |
|---|---|---|---|
| `hygiene/syntax` | `error` / `error` | yes | Syntax errors break Tree-sitter parsing and hide other checks in the file. |
| `text/ascii` | `error` / `error` | yes | Rejects smart quotes, em-dashes, and confusable non-ASCII glyphs. Allows emoji/symbol/dingbat blocks (`U+2600..=U+27BF`, `U+1F300..=U+1FAFF`), paired flag indicators (`U+1F1E6..=U+1F1FF`), and `U+FE0F`/`U+200D`/`U+20E3` only inside emoji sequences; Markdown (`**/*.md`) also allows arrows, box-drawing, block elements, geometric shapes, and Braille via `allow_doc_unicode`. |
| `rust/no-unsafe` | `error` / `error` | exempt | `unsafe` bypasses Rust memory and aliasing checks. Keep it out of regular modules or override explicitly. |
| `rust/no-unwrap` | `error` / `error` | exempt | `.unwrap()` and `.expect(...)` panic on unexpected input instead of returning an error. |
| `hygiene/no-suppression` | `error` / `error` | exempt | Inline suppressions (`#[allow(...)]`, `@ts-ignore`, `# noqa`) silence warnings on that line for future edits. Configure exceptions in `alterlife-lint.toml` instead. |
| `hygiene/no-swallowed-error` | `error` / `warn` | exempt | Discarded `.ok();`, empty `catch {}`, and `except ...: pass` drop the failure instead of handling or propagating it. |
| `hygiene/no-todo` | `error` / `error` | yes | `TODO`/`FIXME` comments have no owner or tracking state. Track follow-up work in issues instead. |
| `hygiene/section-divider` | `error` / `error` | yes | Flags `---`/`===` separator comments. Use blank lines, functions, or modules to group code. |

## 2. Control Flow, Dead Code & Size

Defaults are set under `[limits]`. Raise a limit when code is genuinely flat (such as a match table or CLI parser) instead of adding single-caller wrappers or generic options structs.

| Rule | Strict / Standard | Default | In Tests | Why |
|---|---|---|---|---|
| `text/max-file-lines` | `error` / `warn` | `500` non-blank | exempt | Large files mix unrelated code and slow down locating what changed. |
| `complexity/max-function-lines` | `error` / `warn` | `75` active body | yes | Long functions mix unrelated steps; split out cohesive sub-tasks when present. |
| `complexity/max-statements` | `error` / `warn` | `30` statements | yes | Many statements in one body usually combine several sequential phases. |
| `complexity/max-cyclomatic` | `error` / `warn` | `10` branches + 1 | yes | Each branch adds another execution path to trace and test. |
| `complexity/max-cognitive` | `error` / `warn` | `15` | yes | Weights nested branches and operator switches (`&&`/`||`) higher than flat `if`/`else if` chains. Early returns lower nesting. |
| `complexity/max-nesting` | `error` / `warn` | `3` levels | yes | Deep indentation requires tracking several active conditions at once. |
| `complexity/max-params` | `error` / `warn` | `5` params | yes | Long positional argument lists increase swapped-argument bugs; group related fields into a domain type. |
| `complexity/max-returns` | `error` / `warn` | `4` returns | yes | Many exits make cleanup and invariant checks easy to miss on edits. |
| `complexity/max-chain-depth` | `error` / `warn` | `5` calls | yes | Deep method chains obscure intermediate types and which call failed in a stack trace. |
| `hygiene/max-comment-ratio` | `error` / `warn` | `15%` (>= 20 lines) | exempt | High comment ratios often explain unclear code and go stale after edits. |
| `hygiene/no-else-after-return` | `error` / `warn` | -- | yes | An `else` after an early exit adds unnecessary indentation. |
| `hygiene/no-redundant-boolean` | `error` / `warn` | -- | yes | Use `flag` or `!flag` instead of comparing against `true` or `false`. |
| `hygiene/no-commented-code` | `error` / `warn` | -- | yes | Delete dead code instead of commenting it out; git keeps removed lines. |
| `hygiene/no-narration-comment` | `error` / `warn` | -- | yes | Flags `// Step 1:` and diff-history phrases (`changed to`, `per review`) that duplicate code order or PR history. |
| `hygiene/no-debug-print` | `error` / `warn` | -- | exempt | Leftover `dbg!`, `println!`, `console.log`, and `print()` pollute stdout/logs outside CLI entrypoints. |
| `hygiene/unreachable-code` | `error` / `warn` | -- | yes | Statements after an unconditional exit never run. |
| `hygiene/unused-local` | `error` / `warn` | -- | yes | Unused locals and parameters indicate dead code or ignored inputs. |
| `hygiene/unused-import` | `error` / `warn` | -- | yes | Unused imports add unnecessary dependencies. Off by default in `**/__init__.py` and embedded scripts; Rust imports are checked by `rustc`. |
| `hygiene/unused-private-fn` | `error` / `warn` | -- | exempt | Unreferenced private functions are dead code that still gets read and updated during refactors. |

## 3. Naming

Exact word lists live in [identifier_naming.rs](../src/lint/rules/identifier_naming.rs). Allowlist repo-wide conventions under `[naming]`.

| Rule | Strict / Standard | In Tests | Why |
|---|---|---|---|
| `naming/vague-function` | `error` / `warn` | exempt | Names like `handle`, `process`, and `manage` do not state what the function does. |
| `naming/boolean-predicate` | `error` / `warn` | exempt | Predicate prefixes (`is_*`, `has_*`, `can_*`) clarify boolean return values at call sites. |
| `naming/ticket-test` | `error` / `warn` | tests only | Names like `test_issue_123` omit which behavior failed. |
| `naming/transition-id` | `error` / `error` | yes | Prefixes like `old_`, `v2_`, `temp_`, and `legacy_` leave temporary migrations in place. `tmp_path` is exempt in Python tests. |
| `naming/gof-pattern` | `error` / `error` | yes | Suffixes like `Factory`, `Strategy`, `Adapter`, `Manager`, and `Helper` name patterns instead of the domain role. |
| `naming/vague-id` | `error` / `warn` | yes | Names like `data`, `result`, `item`, and `tmp` do not describe the value held. |
| `naming/abbreviated-id` | `error` / `warn` | yes | Truncated names (`cfg`, `ctx`, `diag`, `cons`) are ambiguous out of context and split search results (`err` vs `error`). |
| `naming/single-letter-id` | `error` / `warn` | yes | Flags one-letter bindings outside `for` loops (other than `_`). Spell out the noun so lines read standalone. |
