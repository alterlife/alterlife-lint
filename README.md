# alterlife-lint

Native Tree-sitter AST indexer and deterministic polyglot linter for `devkit` and standalone CI workflows.

## Commands

```sh
alterlife-lint index --format json <paths...>
alterlife-lint lint [--format text|json] [--config alterlife-lint.toml] <paths...>
```

## Supported Languages

- Index & Lint: Rust (`.rs`), TypeScript/TSX (`.ts`, `.mts`, `.cts`, `.tsx`), JavaScript/JSX (`.js`, `.mjs`, `.cjs`, `.jsx`), Python (`.py`), Astro (`.astro`), Svelte (`.svelte`)
- Document & Config Lint: `.md` (with visual-art/emoji whitelist and `SKILL.md` frontmatter gate), `.json`, `.yml`, `.yaml`, `.toml`, `.css`
