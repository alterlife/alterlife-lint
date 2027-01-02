use super::*;
use crate::parsers::ecmascript::TYPESCRIPT;
use crate::parsers::parse_source;
use crate::parsers::python::PYTHON;
use crate::parsers::rust::RUST;

#[test]
fn matches_nist_sha256_vectors() {
    let empty = Sha256::new().finalize_hex();
    assert_eq!(
        empty,
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );

    let mut abc = Sha256::new();
    abc.update(b"abc");
    assert_eq!(
        abc.finalize_hex(),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );

    let mut multi_block = Sha256::new();
    multi_block.update(b"abcdbcdecdefdefgefghfghighij");
    multi_block.update(b"hijkijkljklmklmnlmnomnopnopq");
    assert_eq!(
        multi_block.finalize_hex(),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );
}

#[test]
fn ignores_comments_and_whitespace_across_languages() {
    let py_base = "def add(left, right):\n    return left + right\n";
    let py_formatted = "# header\ndef add(left,  right):\n    # body\n    return left+right\n\n";
    let py_changed = "def add(left, right):\n    return left - right\n";
    assert_eq!(
        hash_ast_node(
            parse_source(&PYTHON, py_base).unwrap().root_node(),
            py_base.as_bytes(),
            false
        ),
        hash_ast_node(
            parse_source(&PYTHON, py_formatted).unwrap().root_node(),
            py_formatted.as_bytes(),
            false
        )
    );
    assert_ne!(
        hash_ast_node(
            parse_source(&PYTHON, py_base).unwrap().root_node(),
            py_base.as_bytes(),
            false
        ),
        hash_ast_node(
            parse_source(&PYTHON, py_changed).unwrap().root_node(),
            py_changed.as_bytes(),
            false
        )
    );

    let ts_base = "export function calc(num: number): number { return num + 1; }\n";
    let ts_formatted =
        "// comment\nexport function calc(\n  num: number\n): number {\n  /* inner */\n  return num+1;\n}\n";
    assert_eq!(
        hash_ast_node(
            parse_source(&TYPESCRIPT, ts_base).unwrap().root_node(),
            ts_base.as_bytes(),
            false
        ),
        hash_ast_node(
            parse_source(&TYPESCRIPT, ts_formatted).unwrap().root_node(),
            ts_formatted.as_bytes(),
            false
        )
    );

    let rs_base = "pub fn calc(num: i32) -> i32 { num + 1 }\n";
    let rs_formatted = "/// doc\npub fn calc(num: i32) -> i32 {\n    /* note */\n    num+1\n}\n";
    assert_eq!(
        hash_ast_node(
            parse_source(&RUST, rs_base).unwrap().root_node(),
            rs_base.as_bytes(),
            false
        ),
        hash_ast_node(
            parse_source(&RUST, rs_formatted).unwrap().root_node(),
            rs_formatted.as_bytes(),
            false
        )
    );
}

#[test]
fn hashes_empty_whitespace_and_comment_only_files_identically() {
    let empty = "";
    let whitespace = "   \n\t\n  ";
    let comment_only = "// comment only\n/* block */\n";
    let empty_hash = hash_ast_node(
        parse_source(&RUST, empty).unwrap().root_node(),
        empty.as_bytes(),
        false,
    );
    let whitespace_hash = hash_ast_node(
        parse_source(&RUST, whitespace).unwrap().root_node(),
        whitespace.as_bytes(),
        false,
    );
    let comment_hash = hash_ast_node(
        parse_source(&RUST, comment_only).unwrap().root_node(),
        comment_only.as_bytes(),
        false,
    );
    assert_eq!(empty_hash, whitespace_hash);
    assert_eq!(empty_hash, comment_hash);
}

#[test]
fn distinguishes_nested_vs_sibling_tree_structure() {
    let nested = "fn run() { if a { if b {} } }\n";
    let sibling = "fn run() { if a {} if b {} }\n";
    assert_ne!(
        hash_ast_node(
            parse_source(&RUST, nested).unwrap().root_node(),
            nested.as_bytes(),
            false
        ),
        hash_ast_node(
            parse_source(&RUST, sibling).unwrap().root_node(),
            sibling.as_bytes(),
            false
        )
    );
}

#[test]
fn hashes_python_strings_with_escapes_fstrings_and_continuations_distinctly() {
    let cases = [
        (
            "query = \"SELECT * FROM users\\nWHERE id = 1\"\n",
            "query = \"\\n\"\n",
        ),
        (
            "msg = f\"hello\\n{user}\"\n",
            "msg = f\"goodbye\\n{user}\"\n",
        ),
        ("msg = f\"hello {{name}}\"\n", "msg = f\"other {{name}}\"\n"),
        (
            "raw = b\"alpha\\x00beta\"\n",
            "raw = b\"gamma\\x00delta\"\n",
        ),
        ("text = \"abc\\\ndef\"\n", "text = \"xyz\\\ndef\"\n"),
    ];
    for (left, right) in cases {
        let left_hash = hash_ast_node(
            parse_source(&PYTHON, left).unwrap().root_node(),
            left.as_bytes(),
            false,
        );
        let right_hash = hash_ast_node(
            parse_source(&PYTHON, right).unwrap().root_node(),
            right.as_bytes(),
            false,
        );
        assert_ne!(left_hash, right_hash, "{left} vs {right}");
    }

    let fstring_compact = "msg = f\"hello\\n{user + 1}\"\n";
    let fstring_spaced = "msg = f\"hello\\n{ user+1 }\"\n";
    assert_eq!(
        hash_ast_node(
            parse_source(&PYTHON, fstring_compact).unwrap().root_node(),
            fstring_compact.as_bytes(),
            false
        ),
        hash_ast_node(
            parse_source(&PYTHON, fstring_spaced).unwrap().root_node(),
            fstring_spaced.as_bytes(),
            false
        )
    );
}

#[test]
fn hashes_python_format_specifiers_and_rust_macro_separators_distinctly() {
    let format_cases = [
        ("out = f\"{value:.2f}\"\n", "out = f\"{value:.3f}\"\n"),
        ("out = f\"{value:}\"\n", "out = f\"{value:.2f}\"\n"),
        ("out = f\"{value: 10d}\"\n", "out = f\"{value:10d}\"\n"),
        (
            "out = f\"{value:0{width}d}\"\n",
            "out = f\"{value:>{width}x}\"\n",
        ),
    ];
    for (left, right) in format_cases {
        assert_ne!(
            hash_ast_node(
                parse_source(&PYTHON, left).unwrap().root_node(),
                left.as_bytes(),
                false
            ),
            hash_ast_node(
                parse_source(&PYTHON, right).unwrap().root_node(),
                right.as_bytes(),
                false
            ),
            "{left} vs {right}"
        );
    }

    let nested_compact = "out = f\"{value:0{width}d}\"\n";
    let nested_spaced = "out = f\"{value:0{ width }d}\"\n";
    assert_eq!(
        hash_ast_node(
            parse_source(&PYTHON, nested_compact).unwrap().root_node(),
            nested_compact.as_bytes(),
            false
        ),
        hash_ast_node(
            parse_source(&PYTHON, nested_spaced).unwrap().root_node(),
            nested_spaced.as_bytes(),
            false
        )
    );

    let macro_comma = "macro_rules! list { ($($item:expr),*) => {}; }\n";
    let macro_comma_spaced = "macro_rules! list { ($($item:expr) , *) => {}; }\n";
    let macro_semi = "macro_rules! list { ($($item:expr);*) => {}; }\n";
    let macro_none = "macro_rules! list { ($($item:expr)*) => {}; }\n";
    let comma_hash = hash_ast_node(
        parse_source(&RUST, macro_comma).unwrap().root_node(),
        macro_comma.as_bytes(),
        false,
    );
    let comma_spaced_hash = hash_ast_node(
        parse_source(&RUST, macro_comma_spaced).unwrap().root_node(),
        macro_comma_spaced.as_bytes(),
        false,
    );
    let semi_hash = hash_ast_node(
        parse_source(&RUST, macro_semi).unwrap().root_node(),
        macro_semi.as_bytes(),
        false,
    );
    let none_hash = hash_ast_node(
        parse_source(&RUST, macro_none).unwrap().root_node(),
        macro_none.as_bytes(),
        false,
    );
    assert_eq!(comma_hash, comma_spaced_hash);
    assert_ne!(comma_hash, semi_hash);
    assert_ne!(comma_hash, none_hash);
    assert_ne!(semi_hash, none_hash);
}
