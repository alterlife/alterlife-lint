use super::*;

#[test]
fn builds_graph_for_workspace_crates_and_python_src_layout() {
    let base = std::env::temp_dir().join("alterlife-lint-unit-reference-graph");
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(base.join("src")).unwrap();
    fs::create_dir_all(base.join("crates/sub/src")).unwrap();
    fs::create_dir_all(base.join("py/src/mypkg")).unwrap();

    fs::write(base.join("Cargo.toml"), "[workspace]\n").unwrap();
    fs::write(
        base.join("crates/sub/Cargo.toml"),
        "[package]\nname = \"sub\"\n",
    )
    .unwrap();
    fs::write(
        base.join("py/pyproject.toml"),
        "[project]\nname = \"mypkg\"\n",
    )
    .unwrap();

    let root_config = base.join("src/config.rs");
    let member_config = base.join("crates/sub/src/config.rs");
    let py_auth = base.join("py/src/mypkg/auth.py");
    fs::write(&root_config, "pub fn base() {}\n").unwrap();
    fs::write(&member_config, "pub fn sub_cfg() {}\n").unwrap();
    fs::write(base.join("src/main.rs"), "use crate::config::base;\n").unwrap();
    fs::write(
        base.join("crates/sub/src/lib.rs"),
        "use crate::config::sub_cfg;\n",
    )
    .unwrap();
    fs::write(&py_auth, "def login():\n    pass\n").unwrap();
    fs::write(
        base.join("py/src/mypkg/app.py"),
        "from mypkg.auth import login\n",
    )
    .unwrap();

    let graph = ReferenceGraph::build(&base, &GlobSet::empty()).unwrap();
    assert!(graph.has_symbol("base"));
    assert!(graph.has_symbol("login"));
    assert!(!graph.has_symbol("missing_sym"));

    let hits = graph
        .find_importers(&[root_config, member_config, py_auth])
        .unwrap();
    let summary: Vec<(String, String)> = hits
        .iter()
        .map(|hit| {
            (
                hit.target.to_string_lossy().into_owned(),
                hit.caller.to_string_lossy().into_owned(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        vec![
            (
                "crates/sub/src/config.rs".into(),
                "crates/sub/src/lib.rs".into()
            ),
            ("py/src/mypkg/auth.py".into(), "py/src/mypkg/app.py".into()),
            ("src/config.rs".into(), "src/main.rs".into()),
        ]
    );
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn skips_symlinks_and_rejects_missing_or_outside_targets() {
    let base = std::env::temp_dir().join("alterlife-lint-unit-reference-symlinks");
    let outside = std::env::temp_dir().join("alterlife-lint-unit-reference-outside");
    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&outside);
    fs::create_dir_all(base.join("src")).unwrap();
    fs::create_dir_all(&outside).unwrap();

    let target = base.join("src/config.rs");
    let caller = base.join("src/main.rs");
    let external_file = outside.join("shared.rs");
    fs::write(&target, "pub fn base() {}\n").unwrap();
    fs::write(&caller, "use crate::config::base;\n").unwrap();
    fs::write(&external_file, "use crate::config::base;\n").unwrap();
    let external_link = base.join("src/ext_link.rs");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&external_file, &external_link).unwrap();
        std::os::unix::fs::symlink(&caller, base.join("src/alias_main.rs")).unwrap();
    }

    let graph = ReferenceGraph::build(&base, &GlobSet::empty()).unwrap();
    let hits = graph.find_importers(std::slice::from_ref(&target)).unwrap();
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert_eq!(hits[0].caller, PathBuf::from("src/main.rs"));

    let missing_error = graph
        .find_importers(&[PathBuf::from("src/missing.rs")])
        .unwrap_err();
    assert_eq!(missing_error.kind(), io::ErrorKind::NotFound);

    let outside_error = graph.find_importers(&[external_file]).unwrap_err();
    assert_eq!(outside_error.kind(), io::ErrorKind::InvalidInput);
    #[cfg(unix)]
    {
        let link_error = graph.find_importers(&[external_link]).unwrap_err();
        assert_eq!(link_error.kind(), io::ErrorKind::InvalidInput);
    }

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&outside);
}

#[test]
fn isolates_multi_project_python_roots_and_prefers_src_layout() {
    let base = std::env::temp_dir().join("alterlife-lint-unit-reference-python-projects");
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(base.join("services/alpha/src/app")).unwrap();
    fs::create_dir_all(base.join("services/beta/src/app")).unwrap();
    fs::write(
        base.join("services/alpha/pyproject.toml"),
        "[project]\nname = \"alpha\"\n",
    )
    .unwrap();
    fs::write(
        base.join("services/beta/pyproject.toml"),
        "[project]\nname = \"beta\"\n",
    )
    .unwrap();

    let alpha_auth = base.join("services/alpha/src/app/auth.py");
    let beta_auth = base.join("services/beta/src/app/auth.py");
    let alpha_outer_config = base.join("services/alpha/config.py");
    let alpha_src_config = base.join("services/alpha/src/config.py");
    fs::write(&alpha_auth, "def login():\n    pass\n").unwrap();
    fs::write(&beta_auth, "def login():\n    pass\n").unwrap();
    fs::write(&alpha_outer_config, "value = 'outer'\n").unwrap();
    fs::write(&alpha_src_config, "value = 'inner'\n").unwrap();
    fs::write(
        base.join("services/alpha/src/app/main.py"),
        "from app.auth import login\nfrom config import value\n",
    )
    .unwrap();
    fs::write(
        base.join("services/beta/src/app/main.py"),
        "from app.auth import login\n",
    )
    .unwrap();

    let graph = ReferenceGraph::build(&base, &GlobSet::empty()).unwrap();
    let hits = graph
        .find_importers(&[alpha_auth, beta_auth, alpha_outer_config, alpha_src_config])
        .unwrap();
    let summary: Vec<(String, String)> = hits
        .iter()
        .map(|hit| {
            (
                hit.target.to_string_lossy().into_owned(),
                hit.caller.to_string_lossy().into_owned(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        vec![
            (
                "services/alpha/src/app/auth.py".into(),
                "services/alpha/src/app/main.py".into(),
            ),
            (
                "services/alpha/src/config.py".into(),
                "services/alpha/src/app/main.py".into(),
            ),
            (
                "services/beta/src/app/auth.py".into(),
                "services/beta/src/app/main.py".into(),
            ),
        ]
    );
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn skips_binary_files_deduplicates_targets_and_sorts_hits() {
    let base = std::env::temp_dir().join("alterlife-lint-unit-reference-sort-binary");
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(base.join("src")).unwrap();

    let alpha = base.join("src/alpha.py");
    let beta = base.join("src/beta.py");
    fs::write(&alpha, "def alpha():\n    pass\n").unwrap();
    fs::write(&beta, "def beta():\n    pass\n").unwrap();
    fs::write(base.join("src/blob.py"), [0xff_u8, 0xfe, 0x00, 0x80]).unwrap();
    fs::write(
        base.join("src/z_caller.py"),
        "from alpha import alpha\nfrom beta import beta\n",
    )
    .unwrap();
    fs::write(
        base.join("src/a_caller.py"),
        "from beta import beta\nfrom alpha import alpha\nfrom alpha import alpha\n",
    )
    .unwrap();

    let graph = ReferenceGraph::build(&base, &GlobSet::empty()).unwrap();
    let first_order = graph
        .find_importers(&[beta.clone(), alpha.clone(), beta.clone()])
        .unwrap();
    let second_order = graph.find_importers(&[alpha.clone(), beta, alpha]).unwrap();
    assert_eq!(first_order, second_order);

    let summary: Vec<(&str, &str, usize)> = first_order
        .iter()
        .map(|hit| {
            (
                hit.target.to_str().unwrap(),
                hit.caller.to_str().unwrap(),
                hit.line,
            )
        })
        .collect();
    assert_eq!(
        summary,
        vec![
            ("src/alpha.py", "src/a_caller.py", 2),
            ("src/alpha.py", "src/a_caller.py", 3),
            ("src/alpha.py", "src/z_caller.py", 1),
            ("src/beta.py", "src/a_caller.py", 1),
            ("src/beta.py", "src/z_caller.py", 2),
        ]
    );
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn resolves_doc_files_and_deduplicates_uncited_importers() {
    let base = std::env::temp_dir().join("alterlife-lint-unit-reference-doc-helpers");
    let outside = std::env::temp_dir().join("alterlife-lint-unit-reference-doc-outside");
    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&outside);
    fs::create_dir_all(base.join("docs")).unwrap();
    fs::create_dir_all(base.join("src")).unwrap();
    fs::create_dir_all(&outside).unwrap();

    let doc = base.join("docs/spec.md");
    fs::write(&doc, "# Spec\n").unwrap();
    fs::write(base.join("docs/sibling.md"), "# Sibling\n").unwrap();
    fs::write(base.join("src/target.py"), "def run():\n    pass\n").unwrap();
    fs::write(
        base.join("src/caller.py"),
        "from target import run\nfrom target import run\n",
    )
    .unwrap();
    fs::write(outside.join("secret.md"), "nope\n").unwrap();

    let graph = ReferenceGraph::build(&base, &GlobSet::empty()).unwrap();
    assert!(graph.has_file(&doc, "src/target.py"));
    assert!(graph.has_file(&doc, "./sibling.md"));
    assert!(!graph.has_file(
        &doc,
        "../alterlife-lint-unit-reference-doc-outside/secret.md"
    ));
    assert!(!graph.has_file(&doc, "src/missing.py"));

    let mut cited = HashSet::new();
    cited.insert(PathBuf::from("src/target.py"));
    let uncited = graph.find_uncited_importers(&cited);
    assert_eq!(uncited.len(), 1);
    assert_eq!(uncited[0].caller, PathBuf::from("src/caller.py"));
    assert_eq!(uncited[0].line, 1);

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(&outside);
}

#[test]
fn finds_polyglot_symbols_deterministically_and_deduplicates_queries() {
    let base = std::env::temp_dir().join("alterlife-lint-unit-reference-find-symbols");
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(base.join("src")).unwrap();
    fs::create_dir_all(base.join("pages")).unwrap();

    fs::write(
        base.join("src/b.rs"),
        "pub fn shared() {}\npub struct Token {}\n",
    )
    .unwrap();
    fs::write(
        base.join("src/a.ts"),
        "export function shared() {\n  return 1;\n}\n",
    )
    .unwrap();
    fs::write(
        base.join("src/c.py"),
        "def shared():\n    pass\n\nclass Loader:\n    pass\n",
    )
    .unwrap();
    fs::write(
        base.join("pages/home.astro"),
        "---\nfunction renderPage() {\n  return 1;\n}\n---\n<div>hi</div>\n",
    )
    .unwrap();

    let graph = ReferenceGraph::build(&base, &GlobSet::empty()).unwrap();
    assert!(graph.has_symbol("shared"));
    assert!(graph.has_symbol("Token"));
    assert!(graph.has_symbol("Loader"));
    assert!(graph.has_symbol("renderPage"));
    assert!(!graph.has_symbol("absent"));

    let query = vec![
        "shared".to_string(),
        "renderPage".to_string(),
        "shared".to_string(),
        "absent".to_string(),
    ];
    let hits = graph.find_symbols(&query);
    let summary: Vec<(&str, &str, usize)> = hits
        .iter()
        .map(|hit| (hit.name.as_str(), hit.path.to_str().unwrap(), hit.line))
        .collect();
    assert_eq!(
        summary,
        vec![
            ("renderPage", "pages/home.astro", 2),
            ("shared", "src/a.ts", 1),
            ("shared", "src/b.rs", 1),
            ("shared", "src/c.py", 1),
        ]
    );
    assert!(graph.find_symbols(&["absent".to_string()]).is_empty());

    let _ = fs::remove_dir_all(&base);
}
