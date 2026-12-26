use super::*;

#[test]
fn parses_frontmatter_closed_and_unclosed() {
    let closed = parse_markdown("---\nname: demo\ndescription: test\n---\n\nBody text.\n");
    let block = closed.frontmatter.unwrap();
    assert!(block.closed);
    assert_eq!(block.start_line, 1);
    assert!(block.raw.contains("name: demo"));
    assert_eq!(closed.prose_lines.last().unwrap().text, "Body text.");

    let unclosed = parse_markdown("---\nname: demo\nBody text.\n");
    let unclosed_block = unclosed.frontmatter.unwrap();
    assert!(!unclosed_block.closed);
    assert!(unclosed.prose_lines.is_empty());

    let none = parse_markdown("# Title\n\nPlain body.\n");
    assert!(none.frontmatter.is_none());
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
fn extracts_citations_and_rejects_urls_and_prefixed_tokens() {
    let doc = "\
Check src/lib.rs:10 and `src/mod.rs:4-9`.
Skip https://example.com/src/web.rs:12 and http://host.test:8080.
Skip `https://example.com/in_code.rs:5` and foo(src/nested.rs:2).
```
src/fenced.rs:1
```
";
    let parsed = parse_markdown(doc);
    let summary: Vec<(&str, usize, Option<usize>, usize)> = parsed
        .citations
        .iter()
        .map(|citation| {
            (
                citation.target.as_str(),
                citation.start_line,
                citation.end_line,
                citation.line,
            )
        })
        .collect();
    assert_eq!(
        summary,
        vec![
            ("src/lib.rs", 10, None, 1),
            ("src/mod.rs", 4, Some(9), 1),
            ("src/nested.rs", 2, None, 3),
        ]
    );
}
