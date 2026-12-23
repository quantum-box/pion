//! Changes that once selected more, or other, tests than they can affect.
//! The records are written by hand, in the shape `pion-rustc` writes them.
mod support;

use serde_json::{Value, json};
use support::Fixture;

fn manifest(name: &str, rest: &str) -> String {
    format!("[package]\nname='{name}'\nversion='0.1.0'\nedition='2024'\n{rest}")
}

/// Commits what `setup` writes and returns the plan for what `change` writes.
fn plan(repo: &Fixture, change: impl FnOnce(&Fixture), extra: &[&str]) -> Value {
    change(repo);
    let mut args = vec!["plan", "--base", "HEAD", "--format", "json"];
    args.extend(extra);
    repo.json(&args, 0)
}

fn selected(plan: &Value) -> Vec<&str> {
    plan["crates"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect()
}

fn commit(repo: &Fixture) {
    repo.run("cargo", &["generate-lockfile", "--offline"]);
    repo.commit();
}

/// A root package, a member that uses a `[patch]`ed crate and one that does not.
fn vendored() -> Fixture {
    let repo = Fixture::new();
    repo.write(
        "Cargo.toml",
        &manifest(
            "sample",
            "[workspace]\nmembers=['user','other']\n\
             exclude=['vendor']\n[patch.crates-io]\nshim={path='vendor/shim'}\n",
        ),
    );
    repo.write(
        "user/Cargo.toml",
        &manifest("user", "[dependencies]\nshim={path='../vendor/shim'}\n"),
    );
    repo.write("user/src/lib.rs", "pub use shim::value;\n");
    repo.write("other/Cargo.toml", &manifest("other", ""));
    repo.write("other/src/lib.rs", "");
    repo.write("vendor/shim/Cargo.toml", &manifest("shim", "[workspace]\n"));
    repo.write(
        "vendor/shim/src/lib.rs",
        "#![doc=include_str!(\"../README.md\")]\npub fn value()->u32{1}\n",
    );
    repo.write("vendor/shim/README.md", "shim\n");
    repo.write("README.md", "sample\n");
    repo.write("docs/guide.md", "guide\n");
    commit(&repo);
    repo
}

#[test]
fn a_change_in_a_local_dependency_selects_the_crates_built_from_it() {
    for file in ["vendor/shim/src/lib.rs", "vendor/shim/README.md"] {
        let repo = vendored();
        let plan = plan(
            &repo,
            |repo| repo.write(file, "pub fn value()->u32{2}\n"),
            &[],
        );
        assert_eq!(selected(&plan), ["user"], "{file}");
        assert_eq!(plan["crates"]["user"]["selection"], "all");
        assert_eq!(
            plan["crates"]["user"]["reasons"][0]["reason"],
            "path_dependency_changed"
        );
    }
}

#[test]
fn documents_nothing_reads_do_not_select_the_root_package() {
    let repo = vendored();
    let plan = plan(
        &repo,
        |repo| {
            repo.write("README.md", "new\n");
            repo.write("docs/guide.md", "new\n");
        },
        &[],
    );
    assert!(selected(&plan).is_empty(), "{plan}");
    assert_eq!(plan["documentation"], json!(["README.md", "docs/guide.md"]));
    assert_eq!(plan["uncovered"], json!([]));
}

#[test]
fn documents_a_source_may_read_still_select_the_root_package() {
    for source in [
        "pub const GUIDE:&str=include_str!(\"../docs/guide.md\");\n",
        "#[test]\nfn all(){std::fs::read_dir(concat!(env!(\"CARGO_MANIFEST_DIR\"),\"/docs\")).unwrap();}\n",
        "#[cfg_attr(doctest, doc = include_str!(\"../docs/guide.md\"))]\npub struct Guide;\n",
        "const GUIDE:&str=\"docs/guide.md\";\n#[test]\nfn read(){std::fs::read_to_string(GUIDE).unwrap();}\n",
        "#[test]\nfn read(){let p=std::path::Path::new(env!(\"CARGO_MANIFEST_DIR\")).join(\"docs/guide.md\");assert!(p.exists());}\n",
    ] {
        let repo = vendored();
        repo.write("src/lib.rs", source);
        commit(&repo);
        let plan = plan(&repo, |repo| repo.write("docs/guide.md", "new\n"), &[]);
        assert_eq!(selected(&plan), ["sample"], "{source}");
    }
}

const APP: &str = "\
mod cli;
fn main() {
    cli::run();
}
#[cfg(test)]
mod tests {
    #[test]
    fn existing() {
        super::cli::run();
    }
}
";

/// `app` has a library and a binary; `user` depends on the library.
fn application() -> Fixture {
    let repo = Fixture::new();
    repo.write("Cargo.toml", "[workspace]\nmembers=['app','user']\n");
    repo.write(
        "app/Cargo.toml",
        &manifest("app", "[[bin]]\nname='tool'\npath='src/main.rs'\n"),
    );
    repo.write("app/src/lib.rs", "pub fn shared() {}\n");
    repo.write("app/src/main.rs", APP);
    repo.write("app/src/cli.rs", "pub fn run() {}\n");
    repo.write(
        "user/Cargo.toml",
        &manifest("user", "[dependencies]\napp={path='../app'}\n"),
    );
    repo.write(
        "user/src/lib.rs",
        "pub fn call() {\n    app::shared();\n}\n",
    );
    std::fs::remove_dir_all(repo.0.join("src")).unwrap();
    repo.write(".gitignore", "/target/\n/refs/\n");

    let definition = |id: &str, file: &str, first: u32, last: u32, test: Option<&str>| {
        json!({"id": id, "name": id.rsplit("::").next(), "callable": test.is_none(),
            "test": test, "file": file, "first_line": first, "last_line": last})
    };
    let record = |name: &str, package: &str, definitions: Value| {
        let record = json!({"package": package, "definitions": definitions,
            "mentions": [], "affects": [["tool::cli::run", "tool::tests::existing#1"],
                ["tool::tests::existing#1", "tool::tests::existing"]]});
        repo.write(&format!("refs/{name}.json"), &record.to_string());
    };
    record(
        "lib",
        "app",
        json!([definition("app::shared", "app/src/lib.rs", 1, 1, None)]),
    );
    record(
        "bin",
        "app",
        json!([
            definition("tool::main", "app/src/main.rs", 2, 4, None),
            definition(
                "tool::tests::existing",
                "app/src/main.rs",
                7,
                7,
                Some("tests::existing")
            ),
            definition("tool::tests::existing#1", "app/src/main.rs", 8, 10, None),
            definition("tool::cli::run", "app/src/cli.rs", 1, 1, None),
        ]),
    );
    commit(&repo);
    repo
}

const REFS: [&str; 4] = ["--refs", "refs", "--refs-revision", "base"];

#[test]
fn an_added_test_runs_by_name_without_widening_its_crate() {
    let repo = application();
    let added = APP.replace(
        "    #[test]\n    fn existing",
        "    #[tokio::test]\n    async fn added() {\n        super::cli::run();\n    }\n\n    #[test]\n    fn existing",
    );
    let plan = plan(&repo, |repo| repo.write("app/src/main.rs", &added), &REFS);
    assert_eq!(selected(&plan), ["app"], "{plan}");
    assert_eq!(
        plan["crates"]["app"]["selection"],
        json!({"tests": ["tests::added"]})
    );
}

#[test]
fn an_insertion_that_can_change_other_code_still_widens() {
    for inserted in [
        "    fn helper() {}\n\n",
        // Shadows nothing only while the name appears once.
        "    #[test]\n    fn run() {}\n\n",
        "    #[test]\n    fn added() {\n        impl Default for super::Outer {\n            fn default() -> Self {\n                loop {}\n            }\n        }\n    }\n\n",
        "    #[wrapped]\n    #[test]\n    fn added() {}\n\n",
    ] {
        let repo = application();
        let source = APP.replace(
            "    #[test]\n    fn existing",
            &format!("{inserted}    #[test]\n    fn existing"),
        );
        // `run` is already written in this module.
        let plan = plan(&repo, |repo| repo.write("app/src/main.rs", &source), &REFS);
        assert_eq!(plan["crates"]["app"]["selection"], "all", "{inserted}");
    }
}

#[test]
fn an_inserted_test_that_takes_over_an_attribute_still_widens() {
    let repo = application();
    let ignored = APP.replace("    #[test]\n", "    #[ignore]\n    #[test]\n");
    repo.write("app/src/main.rs", &ignored);
    repo.commit();
    // `#[ignore]` now belongs to the new test and no longer to `existing`.
    let source = ignored.replace(
        "    #[ignore]\n",
        "    #[ignore]\n    #[test]\n    fn added() {}\n\n",
    );
    let plan = plan(&repo, |repo| repo.write("app/src/main.rs", &source), &REFS);
    assert_eq!(plan["crates"]["app"]["selection"], "all", "{plan}");
}

#[test]
fn a_module_of_the_build_script_reaches_library_dependents() {
    let repo = application();
    repo.write("app/build.rs", "mod generate;\nfn main() {}\n");
    repo.write("app/generate.rs", "pub fn run() {}\n");
    let record = json!({"package": "app", "mentions": [], "affects": [], "definitions": [
        {"id": "build_script_build::generate::run", "name": "run", "callable": true,
            "test": null, "file": "app/generate.rs", "first_line": 1, "last_line": 1}]});
    repo.write("refs/build.json", &record.to_string());
    commit(&repo);
    let plan = plan(
        &repo,
        |repo| repo.write("app/generate.rs", "pub mod more {}\npub fn run() {}\n"),
        &REFS,
    );
    assert_eq!(selected(&plan), ["app", "user"], "{plan}");
}

#[test]
fn a_fallback_confined_to_a_binary_does_not_reach_library_dependents() {
    let repo = application();
    let plan = plan(
        &repo,
        |repo| {
            repo.write(
                "app/src/main.rs",
                &APP.replace("mod cli;", "mod cli;\nmod extra;"),
            );
            repo.write("app/src/extra.rs", "pub fn more() {}\n");
            // New files join the Git line diff once they are tracked.
            repo.run("git", &["add", "-N", "."]);
        },
        &REFS,
    );
    assert_eq!(selected(&plan), ["app"], "{plan}");
    assert_eq!(plan["crates"]["app"]["selection"], "all");
}

#[test]
fn a_fallback_that_touches_the_library_reaches_its_dependents() {
    for (file, text) in [
        ("app/src/lib.rs", "pub mod more {}\npub fn shared() {}\n"),
        // A new library root, or a file no record places, proves nothing.
        ("app/src/cli.rs", "pub fn run() {}\nuse std as _;\n"),
    ] {
        let repo = application();
        if file == "app/src/cli.rs" {
            std::fs::remove_file(repo.0.join("refs/bin.json")).unwrap();
        }
        let plan = plan(&repo, |repo| repo.write(file, text), &REFS);
        assert_eq!(selected(&plan), ["app", "user"], "{file}: {plan}");
    }
}

#[test]
fn the_reusable_workflow_installs_the_release_it_names() {
    let workflow = include_str!("../.github/workflows/pion-plan.yml");
    let version = workflow
        .lines()
        .find_map(|line| line.trim().strip_prefix("PION_VERSION: "))
        .unwrap();
    let pinned: Vec<_> = workflow
        .lines()
        .filter(|line| line.contains("uses: quantum-box/pion@"))
        .collect();
    assert!(!pinned.is_empty());
    for line in pinned {
        assert!(line.ends_with(&format!("# {version}")), "{line}");
    }
}
