use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

struct Repository(PathBuf);

impl Repository {
    fn new() -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("pion-checks-{}-{stamp}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let repo = Self(root);
        for (path, text) in [
            (
                "Cargo.toml",
                "[workspace]\nmembers = ['app']\nresolver = '2'\n",
            ),
            (
                "app/Cargo.toml",
                "[package]\nname = 'fixture'\nversion = '0.0.0'\n",
            ),
            ("app/src/lib.rs", "pub fn decision() -> bool { true }\n"),
            ("other/model.tla", "Model contents\n"),
            ("other/spec.md", "Specification\n"),
            (".gitignore", "/target/\n/ignored.cfg\n"),
            (
                "checks.toml",
                r#"
[[checks]]
id = "model"
inputs = [
  { kind = "implementation", path = "./app/src/lib.rs" },
  { kind = "model", path = "other/" },
  { kind = "specification", path = "other/spec.md" },
]
"#,
            ),
        ] {
            repo.write(path, text);
        }
        repo.command("cargo", &["generate-lockfile"]);
        repo.command("git", &["init", "-q"]);
        repo.command("git", &["add", "."]);
        repo.command(
            "git",
            &[
                "-c",
                "user.name=Pion",
                "-c",
                "user.email=pion@example.invalid",
                "commit",
                "-qm",
                "Baseline",
            ],
        );
        repo
    }

    fn write(&self, path: &str, contents: &str) {
        let file = self.0.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, contents).unwrap();
    }

    fn command(&self, executable: impl AsRef<Path>, args: &[&str]) -> String {
        let output = Command::new(executable.as_ref())
            .args(args)
            .current_dir(&self.0)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    }

    fn pion(&self, args: &[&str]) -> String {
        self.command(env!("CARGO_BIN_EXE_cargo-pion"), args)
    }

    fn plan(&self, extra: &[&str]) -> Value {
        let mut args = vec![
            "pion",
            "plan",
            "--base",
            "HEAD",
            "--checks",
            "checks.toml",
            "--format",
            "json",
        ];
        args.extend_from_slice(extra);
        serde_json::from_str(&self.pion(&args)).unwrap()
    }
}

impl Drop for Repository {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn declared_checks_explain_matches_and_conservative_fallbacks() {
    let repo = Repository::new();
    let unchanged = repo.plan(&["--head", "HEAD"]);
    assert_eq!(unchanged["checks"]["model"]["selected"], false);
    assert_eq!(
        unchanged["checks"]["model"]["reasons"],
        serde_json::json!([])
    );

    repo.write("app/src/lib.rs", "pub fn decision() -> bool { false }\n");
    let implementation = repo.plan(&[]);
    assert_eq!(
        implementation["checks"]["model"]["reasons"][0]["kind"],
        "implementation"
    );
    repo.command("git", &["restore", "app/src/lib.rs"]);

    repo.write("other/model.tla", "Revised model contents\n");
    let model = repo.plan(&[]);
    assert_eq!(model["checks"]["model"]["selected"], true);
    assert_eq!(model["checks"]["model"]["reasons"][0]["input"], "other");
    assert_eq!(
        model["checks"]["model"]["reasons"][0]["path"],
        "other/model.tla"
    );
    assert_eq!(model["uncovered"], serde_json::json!([]));
    repo.write("target/plan.json", &model.to_string());
    let outputs = repo.pion(&[
        "pion",
        "render",
        "--plan",
        "target/plan.json",
        "--format",
        "github-output",
    ]);
    assert!(outputs.lines().any(|line| line == r#"checks=["model"]"#));
    assert!(outputs.lines().any(|line| line == "any=true"));
    let markdown = repo.pion(&[
        "pion",
        "render",
        "--plan",
        "target/plan.json",
        "--format",
        "github-summary",
    ]);
    assert!(markdown.contains("other/model.tla changed under model input other"));
    repo.command("git", &["restore", "other/model.tla"]);

    repo.write("shared/unknown.sql", "An unclassified input\n");
    let unknown = repo.plan(&[]);
    assert_eq!(
        unknown["checks"]["model"]["reasons"][0]["reason"],
        "unclassified_change"
    );
    fs::remove_file(repo.0.join("shared/unknown.sql")).unwrap();

    fs::remove_file(repo.0.join("other/spec.md")).unwrap();
    let missing = repo.plan(&[]);
    let reasons = missing["checks"]["model"]["reasons"].as_array().unwrap();
    assert!(reasons.iter().any(
        |reason| reason["reason"] == "input_unavailable" && reason["input"] == "other/spec.md"
    ));

    repo.command("git", &["restore", "other/spec.md"]);
    repo.write("ignored.cfg", "Generated on this machine\n");
    repo.write(
        "target/generated.toml",
        r#"
[[checks]]
id = "generated-config"
inputs = [{ kind = "build", path = "ignored.cfg" }]
"#,
    );
    let generated: Value = serde_json::from_str(&repo.pion(&[
        "pion",
        "plan",
        "--base",
        "HEAD",
        "--checks",
        "target/generated.toml",
        "--format",
        "json",
    ]))
    .unwrap();
    assert_eq!(
        generated["checks"]["generated-config"]["reasons"],
        serde_json::json!([
            { "reason": "input_unavailable", "input": "ignored.cfg" }
        ])
    );
}
