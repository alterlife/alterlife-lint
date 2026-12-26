use super::*;

#[test]
fn parses_frontmatter_closed_and_unclosed_without_skipping_body_nodes() {
    let doc = "\
---
name: demo
description: test
---

# Title

Body `code` and [link](./other.md).

```text
src/fenced.rs:1
```
";
    let closed = parse_markdown(doc);
    let block = closed.frontmatter.unwrap();
    assert!(block.closed);
    assert_eq!(block.start_line, 1);
    assert!(block.raw.contains("name: demo"));
    assert_eq!(closed.headings.len(), 1);
    assert_eq!(closed.headings[0].text, "Title");
    assert_eq!(closed.inline_code.len(), 1);
    assert_eq!(closed.inline_code[0].text, "code");
    assert_eq!(closed.links.len(), 1);
    assert_eq!(closed.links[0].text, "./other.md");
    assert!(closed
        .prose_lines
        .iter()
        .any(|span| span.text == "Body  and [link](./other.md)."));
    assert!(closed.citations.is_empty(), "{:?}", closed.citations);

    let unclosed = parse_markdown("---\nname: demo\nBody text.\n");
    assert!(!unclosed.frontmatter.unwrap().closed);
    assert!(unclosed.prose_lines.is_empty());

    assert!(parse_markdown("# Title\n\nPlain body.\n")
        .frontmatter
        .is_none());
}

#[test]
fn extracts_prose_headings_inline_code_links_and_skips_code_blocks() {
    let doc = "\
# Intro with `code` and **bold**

> **Why it matters:** check `foo_bar` here.

```rust
// src/ignored.rs:10
```

~~~text
src/tilde_ignored.rs:5
~~~

See [guide](https://example.com/doc) and [local](./other.md).
";
    let parsed = parse_markdown(doc);
    assert_eq!(parsed.headings.len(), 1);
    assert_eq!(parsed.headings[0].line, 1);
    assert_eq!(parsed.headings[0].text, "Intro with code and bold");

    assert!(parsed
        .prose_lines
        .iter()
        .any(|span| span.line == 3 && span.text == "> **Why it matters:** check  here."));
    assert!(!parsed
        .prose_lines
        .iter()
        .any(|span| span.text.contains("src/ignored.rs")));
    assert!(!parsed
        .prose_lines
        .iter()
        .any(|span| span.text.contains("src/tilde_ignored.rs")));

    let codes: Vec<&str> = parsed
        .inline_code
        .iter()
        .map(|span| span.text.as_str())
        .collect();
    assert_eq!(codes, vec!["code", "foo_bar"]);

    let link_urls: Vec<&str> = parsed.links.iter().map(|span| span.text.as_str()).collect();
    assert_eq!(link_urls, vec!["https://example.com/doc", "./other.md"]);
}

#[test]
fn extracts_citations_handles_unicode_whitespace_and_skips_blockquote_fences() {
    let doc = "\
Check src/lib.rs:10 and `src/mod.rs:4-9`.
Skip https://example.com/src/web.rs:12 and http://host.test:8080.
Skip `https://example.com/in_code.rs:5` and foo(src/nested.rs:2).
After\u{00A0}src/nbsp.rs:7
> ```text src/info.rs:1
> src/quoted_fence.rs:2
> ```
";
    let parsed = parse_markdown(doc);
    let summary: Vec<(&str, usize, Option<usize>, usize, usize)> = parsed
        .citations
        .iter()
        .map(|citation| {
            (
                citation.target.as_str(),
                citation.start_line,
                citation.end_line,
                citation.line,
                citation.column,
            )
        })
        .collect();
    assert_eq!(
        summary,
        vec![
            ("src/lib.rs", 10, None, 1, 7),
            ("src/mod.rs", 4, Some(9), 1, 26),
            ("src/nested.rs", 2, None, 3, 49),
            ("src/nbsp.rs", 7, None, 4, 8),
        ]
    );
}

#[test]
fn aligns_inline_code_columns_and_excludes_blockquote_continuations() {
    let doc = "\
Use `alpha` and `` beta ``.

> line one
> `first
> second`
";
    let parsed = parse_markdown(doc);
    let spans: Vec<(&str, usize, usize)> = parsed
        .inline_code
        .iter()
        .map(|span| (span.text.as_str(), span.line, span.column))
        .collect();
    assert_eq!(
        spans,
        vec![("alpha", 1, 6), ("beta", 1, 20), ("first second", 4, 4)]
    );
    assert!(!spans[2].0.contains('>'));
}

#[test]
fn parses_scoped_paths_extensionless_files_and_link_anchors_while_skipping_prose_colons() {
    let doc = "\
Check @scope/pkg/index.ts:10, Makefile:5, scripts/build:3, and src/a+b.rs:2.
Ignore note:1, step:2, [remote](https://example.com/a.rs#L10), and [frag](#L4).
Link [local](src/file.rs#L10-L12) and [single](src/other.rs#L7).
";
    let parsed = parse_markdown(doc);
    let summary: Vec<(&str, usize, Option<usize>)> = parsed
        .citations
        .iter()
        .map(|citation| {
            (
                citation.target.as_str(),
                citation.start_line,
                citation.end_line,
            )
        })
        .collect();
    assert_eq!(
        summary,
        vec![
            ("@scope/pkg/index.ts", 10, None),
            ("Makefile", 5, None),
            ("scripts/build", 3, None),
            ("src/a+b.rs", 2, None),
            ("src/file.rs", 10, Some(12)),
            ("src/other.rs", 7, None),
        ]
    );
}
