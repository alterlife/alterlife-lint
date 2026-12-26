# Graph Rules

Back to [README](../../README.md) | [All rules](../rules.md)

All graph rules are `off` by default and apply to `.md` files. Enabling any graph rule builds the workspace `ReferenceGraph` once for the run to inspect cross-file imports, tracked files, and extracted symbols.

## `graph/uncited-importers`

`Strict: off` | `Standard: off` | `Tests: enforced`

### What it does
Collects every supported code file referenced by line references in the Markdown document and checks the workspace `ReferenceGraph` for other code files that import a cited file without also being cited in the same document.

### Why is this bad?
Design docs and change plans that inspect a module without noting its callers can miss downstream contract breakage or consumer assumptions.

### Configuration

```toml
[rules]
"graph/uncited-importers" = "review"

[[config]]
files = ["docs/**/*.md"]

[config.graph]
uncited_importers_message = "Review importer coverage"
```

## `graph/unresolved-refs`

`Strict: off` | `Standard: off` | `Tests: enforced`

### What it does
Scans inline code spans in Markdown documents for tokens that look like file paths (containing `/`, or a known code/doc/config extension, stripping `:line[-end]` and `#L<start>[-L?<end>]` suffixes) or symbol references (containing `::`, `_`, or mixed upper/lower case). Flags path tokens that do not resolve to a tracked file inside the workspace root and symbol tokens whose leaf name is absent from the workspace `ReferenceGraph`.

### Why is this bad?
Renamed functions, moved modules, and typoed identifiers linger in prose docs without failing compilers.

### Configuration

```toml
[rules]
"graph/unresolved-refs" = "warn"

[[config]]
files = ["docs/**/*.md"]

[config.graph]
unresolved_refs_message = "Check doc reference"
unresolved_refs_glossary = ["GlossaryTerm"]
unresolved_refs_allow = ["allowed_sym"]
```

- `unresolved_refs_glossary`: exact inline-code tokens exempted as domain terms.
- `unresolved_refs_allow`: exact inline-code tokens exempted as intentional non-workspace names.
- `unresolved_refs_message`: optional prefix prepended to diagnostics.
