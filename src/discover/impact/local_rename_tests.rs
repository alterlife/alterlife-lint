use crate::parsers::{lint_language_for, parse_source, ParserKind};

use super::is_pure_local_rename;

fn is_rename(kind: ParserKind, before: &str, after: &str) -> bool {
    let language = lint_language_for(kind);
    let before_tree = parse_source(language, before).unwrap();
    let after_tree = parse_source(language, after).unwrap();
    assert!(!before_tree.root_node().has_error(), "before parse error");
    assert!(!after_tree.root_node().has_error(), "after parse error");
    is_pure_local_rename(
        kind,
        &before_tree,
        before.as_bytes(),
        &after_tree,
        after.as_bytes(),
    )
}

#[test]
fn allows_valid_python_local_renames() {
    let cases = [
        (
            "def compute(limit: int) -> int:\n    total = limit + 1\n    return total * 2\n",
            "def compute(limit: int) -> int:\n    summed = limit + 1\n    return summed * 2\n",
        ),
        (
            "def scan(pairs):\n    for left, right in pairs:\n        if (seen := left + right):\n            return seen\n",
            "def scan(pairs):\n    for first, second in pairs:\n        if (found := first + second):\n            return found\n",
        ),
        (
            "def read_item(path):\n    try:\n        with open(path) as handle:\n            return handle.read()\n    except OSError as exc:\n        return str(exc)\n",
            "def read_item(path):\n    try:\n        with open(path) as stream:\n            return stream.read()\n    except OSError as failure:\n        return str(failure)\n",
        ),
        (
            "class Service:\n    def run(self, base):\n        offset = base + 1\n        return f'{offset}'\n",
            "class Service:\n    def run(self, base):\n        delta = base + 1\n        return f'{delta}'\n",
        ),
    ];
    for (before, after) in cases {
        assert!(is_rename(ParserKind::Python, before, after), "{before}");
    }
}

#[test]
fn rejects_unsafe_python_renames() {
    let cases = [
        (
            "def compute(limit: int) -> int:\n    return limit + 1\n",
            "def compute(bound: int) -> int:\n    return bound + 1\n",
        ),
        (
            "existing = 10\ndef compute(limit):\n    total = limit\n    return total\n",
            "existing = 10\ndef compute(limit):\n    existing = limit\n    return existing\n",
        ),
        (
            "def compute(holder):\n    total = holder.total\n    return total\n",
            "def compute(holder):\n    summed = holder.total\n    return summed\n",
        ),
        (
            "def compute(holder):\n    total = 1\n    return send(total=total)\n",
            "def compute(holder):\n    summed = 1\n    return send(total=summed)\n",
        ),
        (
            "def compute():\n    global counter\n    counter = 1\n    return counter\n",
            "def compute():\n    global active\n    active = 1\n    return active\n",
        ),
        (
            "def compute():\n    total = 1\n    return locals()\n",
            "def compute():\n    summed = 1\n    return locals()\n",
        ),
        (
            "def compute():\n    total = 1\n    return eval('total')\n",
            "def compute():\n    summed = 1\n    return eval('total')\n",
        ),
        (
            "def compute():\n    total = 1\n    return f'{total=}'\n",
            "def compute():\n    summed = 1\n    return f'{summed=}'\n",
        ),
        (
            "def outer():\n    def inner(param):\n        return param\n    return inner(1)\n",
            "def outer():\n    def inner(renamed):\n        return renamed\n    return inner(1)\n",
        ),
        (
            "def make_config():\n    class Config:\n        timeout = 10\n    return Config\n",
            "def make_config():\n    class Config:\n        deadline = 10\n    return Config\n",
        ),
        (
            "def load():\n    import json\n    return json\n",
            "def load():\n    import codec\n    return codec\n",
        ),
        (
            "def shadow(raw):\n    first = raw\n    raw = 2\n    return first + raw\n",
            "def shadow(raw):\n    first = cleaned\n    cleaned = 2\n    return first + cleaned\n",
        ),
        (
            "def comp_shadow(items):\n    mapped = [len for len in items]\n    return len(mapped)\n",
            "def comp_shadow(items):\n    mapped = [elem for elem in items]\n    return elem(mapped)\n",
        ),
        (
            "def debug_expr():\n    total = 1\n    return f'{total + 1=}'\n",
            "def debug_expr():\n    summed = 1\n    return f'{summed + 1=}'\n",
        ),
        (
            "def multi_comp(matrix):\n    return [cell for row in matrix[:len(matrix)] for len in row]\n",
            "def multi_comp(matrix):\n    return [cell for row in matrix[:elem(matrix)] for elem in row]\n",
        ),
        (
            "def check_point(point):\n    coord = 1\n    match point:\n        case Point(coord=1):\n            return coord\n    return 0\n",
            "def check_point(point):\n    axis = 1\n    match point:\n        case Point(axis=1):\n            return axis\n    return 0\n",
        ),
    ];
    for (before, after) in cases {
        assert!(!is_rename(ParserKind::Python, before, after), "{before}");
    }
}

#[test]
fn allows_valid_script_local_renames() {
    let ts_cases = [
        (
            "export function calc(limit: number): number {\n  const total = limit + 1;\n  return total * 2;\n}\n",
            "export function calc(limit: number): number {\n  const summed = limit + 1;\n  return summed * 2;\n}\n",
        ),
        (
            "export const run = (entries: Array<[string, number]>) => {\n  const { key: localKey } = readCfg();\n  for (const [label, count] of entries) {\n    if (label === localKey) return count;\n  }\n  return 0;\n};\n",
            "export const run = (entries: Array<[string, number]>) => {\n  const { key: mappedKey } = readCfg();\n  for (const [tag, amount] of entries) {\n    if (tag === mappedKey) return amount;\n  }\n  return 0;\n};\n",
        ),
    ];
    for (before, after) in ts_cases {
        assert!(is_rename(ParserKind::TypeScript, before, after), "{before}");
    }
    let tsx_before = "export function Card(props: { count: number }) {\n  const label = props.count + 1;\n  return <div title=\"ok\">{label}</div>;\n}\n";
    let tsx_after = "export function Card(props: { count: number }) {\n  const heading = props.count + 1;\n  return <div title=\"ok\">{heading}</div>;\n}\n";
    assert!(is_rename(ParserKind::Tsx, tsx_before, tsx_after));

    let js_before = "function parse(raw) {\n  try {\n    return JSON.parse(raw);\n  } catch (caught) {\n    return caught;\n  }\n}\n";
    let js_after = "function parse(raw) {\n  try {\n    return JSON.parse(raw);\n  } catch (failure) {\n    return failure;\n  }\n}\n";
    assert!(is_rename(ParserKind::JavaScript, js_before, js_after));
}

#[test]
fn rejects_unsafe_script_renames() {
    let ts_cases = [
        (
            "export function calc(limit: number) { return limit + 1; }\n",
            "export function calc(bound: number) { return bound + 1; }\n",
        ),
        (
            "export function build(id: number) {\n  const user = lookup(id);\n  return { user };\n}\n",
            "export function build(id: number) {\n  const account = lookup(id);\n  return { account };\n}\n",
        ),
        (
            "export function build(raw: { user: string }) {\n  const { user } = raw;\n  return user;\n}\n",
            "export function build(raw: { user: string }) {\n  const { account } = raw;\n  return account;\n}\n",
        ),
        (
            "const existing = 1;\nexport function calc() {\n  const total = 2;\n  return total + existing;\n}\n",
            "const existing = 1;\nexport function calc() {\n  const existing = 2;\n  return existing + existing;\n}\n",
        ),
        (
            "export function calc(holder: { total: number }) {\n  const total = holder.total;\n  return total;\n}\n",
            "export function calc(holder: { total: number }) {\n  const summed = holder.total;\n  return summed;\n}\n",
        ),
        (
            "export function calc() {\n  const total = 1;\n  return eval('total');\n}\n",
            "export function calc() {\n  const summed = 1;\n  return eval('total');\n}\n",
        ),
        (
            "export function fail(flag: boolean) {\n  if (flag) { const Error = 0; console.log(Error); }\n  throw new Error('bad');\n}\n",
            "export function fail(flag: boolean) {\n  if (flag) { const Code = 0; console.log(Code); }\n  throw new Code('bad');\n}\n",
        ),
        (
            "export function make() {\n  const fnVal = function namedFn() { return 1; };\n  return fnVal;\n}\n",
            "export function make() {\n  const fnVal = function renamedFn() { return 1; };\n  return fnVal;\n}\n",
        ),
        (
            "export function makeGen() {\n  const gen = 1;\n  const iter = function* gen() { yield 1; };\n  return [gen, iter];\n}\n",
            "export function makeGen() {\n  const seq = 1;\n  const iter = function* seq() { yield 1; };\n  return [seq, iter];\n}\n",
        ),
        (
            "export function genVarShadow() {\n  const iter = function* () { var Error = 1; yield Error; };\n  if (!iter) throw new Error('missing');\n}\n",
            "export function genVarShadow() {\n  const iter = function* () { var Code = 1; yield Code; };\n  if (!iter) throw new Code('missing');\n}\n",
        ),
        (
            "export function formatDate(opts: Intl.DateTimeFormatOptions) {\n  const Intl = 1;\n  const copy: Intl.DateTimeFormatOptions = opts;\n  return [Intl, copy];\n}\n",
            "export function formatDate(opts: Intl.DateTimeFormatOptions) {\n  const Locale = 1;\n  const copy: Locale.DateTimeFormatOptions = opts;\n  return [Locale, copy];\n}\n",
        ),
        (
            "export function compute(limit: number) {\n  const total = limit + 1;\n  return total;\n}\n",
            "export function compute(limit: number) {\n  const arguments = limit + 1;\n  return arguments;\n}\n",
        ),
        (
            "export function compute(limit: number) {\n  const total = limit + 1;\n  return total;\n}\n",
            "export function compute(limit: number) {\n  const eval = limit + 1;\n  return eval;\n}\n",
        ),
    ];
    for (before, after) in ts_cases {
        assert!(
            !is_rename(ParserKind::TypeScript, before, after),
            "{before}"
        );
    }
}

#[test]
fn rejects_unsafe_js_and_jsx_renames() {
    let js_cases = [
        (
            "function calc(scope) {\n  with (scope) {\n    const total = 1;\n    return total;\n  }\n}\n",
            "function calc(scope) {\n  with (scope) {\n    const summed = 1;\n    return summed;\n  }\n}\n",
        ),
        (
            "function calc() {\n  var arguments = 1;\n  return arguments;\n}\n",
            "function calc() {\n  var summed = 1;\n  return summed;\n}\n",
        ),
        (
            "function calc() {\n  var eval = 1;\n  return eval;\n}\n",
            "function calc() {\n  var summed = 1;\n  return summed;\n}\n",
        ),
    ];
    for (before, after) in js_cases {
        assert!(
            !is_rename(ParserKind::JavaScript, before, after),
            "{before}"
        );
    }

    let jsx_before = "export function Card(props: { count: number }) {\n  return <div title={props.count} />;\n}\n";
    let jsx_after = "export function Card(props: { count: number }) {\n  return <div heading={props.count} />;\n}\n";
    assert!(!is_rename(ParserKind::Tsx, jsx_before, jsx_after));
}

#[test]
fn allows_valid_rust_local_renames() {
    let cases = [
        (
            "pub fn calc(limit: usize) -> usize {\n    let total = limit + 1;\n    total * 2\n}\n",
            "pub fn calc(limit: usize) -> usize {\n    let summed = limit + 1;\n    summed * 2\n}\n",
        ),
        (
            "pub fn pick(opt: Option<usize>) -> usize {\n    if let Some(found) = opt {\n        return found;\n    }\n    0\n}\n",
            "pub fn pick(opt: Option<usize>) -> usize {\n    if let Some(chosen) = opt {\n        return chosen;\n    }\n    0\n}\n",
        ),
        (
            "struct User { name: String }\npub fn read_name(user: User) -> String {\n    let User { name: local_name } = user;\n    local_name\n}\n",
            "struct User { name: String }\npub fn read_name(user: User) -> String {\n    let User { name: display_name } = user;\n    display_name\n}\n",
        ),
    ];
    for (before, after) in cases {
        assert!(is_rename(ParserKind::Rust, before, after), "{before}");
    }
}

#[test]
fn rejects_unsafe_rust_renames() {
    let cases = [
        (
            "pub fn calc(limit: usize) -> usize { limit + 1 }\n",
            "pub fn calc(bound: usize) -> usize { bound + 1 }\n",
        ),
        (
            "struct User { name: String }\npub fn build(raw: String) -> User {\n    let name = raw;\n    User { name }\n}\n",
            "struct User { name: String }\npub fn build(raw: String) -> User {\n    let label = raw;\n    User { label }\n}\n",
        ),
        (
            "struct User { name: String }\npub fn read(user: User) -> String {\n    let User { name } = user;\n    name\n}\n",
            "struct User { name: String }\npub fn read(user: User) -> String {\n    let User { label } = user;\n    label\n}\n",
        ),
        (
            "const EXISTING: usize = 1;\npub fn calc() -> usize {\n    let total = 2;\n    total + EXISTING\n}\n",
            "const EXISTING: usize = 1;\npub fn calc() -> usize {\n    let EXISTING = 2;\n    EXISTING + EXISTING\n}\n",
        ),
        (
            "pub fn log_total() -> String {\n    let total = 1;\n    format!(\"{total}\")\n}\n",
            "pub fn log_total() -> String {\n    let summed = 1;\n    format!(\"{summed}\")\n}\n",
        ),
        (
            "pub fn log_total() -> String {\n    let total = 1;\n    format!(\"{}\", total)\n}\n",
            "pub fn log_total() -> String {\n    let summed = 1;\n    format!(\"{}\", summed)\n}\n",
        ),
        (
            "pub fn check(opt: Option<usize>) -> usize {\n    match opt {\n        None => 0,\n        Some(count) => count,\n    }\n}\n",
            "pub fn check(opt: Option<usize>) -> usize {\n    match opt {\n        Other => 0,\n        Some(count) => count,\n    }\n}\n",
        ),
        (
            "pub fn shadow(raw: &str) -> usize {\n    let raw = raw.trim();\n    raw.len()\n}\n",
            "pub fn shadow(raw: &str) -> usize {\n    let cleaned = cleaned.trim();\n    cleaned.len()\n}\n",
        ),
        (
            "pub fn log_raw() -> String {\n    let total = 1;\n    format!(r#\"{total}\"#)\n}\n",
            "pub fn log_raw() -> String {\n    let summed = 1;\n    format!(r#\"{total}\"#)\n}\n",
        ),
        (
            "pub fn block_shadow(input: String) {\n    { let drop = 1; let _ = drop; }\n    drop(input);\n}\n",
            "pub fn block_shadow(input: String) {\n    { let count = 1; let _ = count; }\n    count(input);\n}\n",
        ),
        (
            "pub fn use_before_let(input: String) {\n    drop(input);\n    let drop = 1;\n    let _ = drop;\n}\n",
            "pub fn use_before_let(input: String) {\n    count(input);\n    let count = 1;\n    let _ = count;\n}\n",
        ),
        (
            "pub fn self_init(input: String) {\n    let drop = drop(input);\n    let _ = drop;\n}\n",
            "pub fn self_init(input: String) {\n    let count = count(input);\n    let _ = count;\n}\n",
        ),
        (
            "pub fn nested_item() {\n    let drop = 1;\n    fn release(value: String) { drop(value); }\n    let _ = drop;\n    release(String::new());\n}\n",
            "pub fn nested_item() {\n    let count = 1;\n    fn release(value: String) { count(value); }\n    let _ = count;\n    release(String::new());\n}\n",
        ),
        (
            "pub fn match_to_variant(opt: Option<Option<usize>>) -> bool {\n    match opt {\n        Some(inner) => true,\n        _ => false,\n    }\n}\n",
            "pub fn match_to_variant(opt: Option<Option<usize>>) -> bool {\n    match opt {\n        Some(None) => true,\n        _ => false,\n    }\n}\n",
        ),
        (
            "pub fn let_else_to_variant(opt: Option<Option<usize>>) -> bool {\n    let Some(inner) = opt else { return false; };\n    let _ = inner;\n    true\n}\n",
            "pub fn let_else_to_variant(opt: Option<Option<usize>>) -> bool {\n    let Some(None) = opt else { return false; };\n    let _ = None;\n    true\n}\n",
        ),
        (
            "pub fn attr_rename() -> usize {\n    let allow = 1;\n    #[allow(unused)]\n    let kept = allow;\n    kept\n}\n",
            "pub fn attr_rename() -> usize {\n    let cfg = 1;\n    #[cfg(unused)]\n    let kept = cfg;\n    kept\n}\n",
        ),
        (
            "pub fn format_shadow() -> String {\n    let count = 1;\n    let _ = count;\n    format!(\"{summed}\")\n}\n",
            "pub fn format_shadow() -> String {\n    let summed = 1;\n    let _ = summed;\n    format!(\"{summed}\")\n}\n",
        ),
    ];
    for (before, after) in cases {
        assert!(!is_rename(ParserKind::Rust, before, after), "{before}");
    }
}
