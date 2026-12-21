//! Index reuse has the same opt-in context and input boundary as verification.
//! Keep the diagnostic log with the index, including on cache hits.
mod cache;
mod incremental;
use crate::cli::Failure;
use cache::Saved;
use camino::Utf8Path;
use std::fs;
use std::process::{Command, Stdio};

pub enum Outcome {
    Generated,
    Reused,
    Updated(usize),
}

pub fn prepare(
    workspace: &Utf8Path,
    path: &Utf8Path,
    log: &Utf8Path,
    reuse: Option<(&Utf8Path, &str)>,
    incremental: bool,
) -> Result<Outcome, Failure> {
    ensure_parent(path)?;
    let Some((dir, context)) = reuse else {
        generate(workspace, path, log)?;
        return Ok(Outcome::Generated);
    };
    let saved = Saved::new(workspace, dir, context, incremental)?;
    let snapshot = incremental
        .then(|| incremental::Snapshot::capture(&saved))
        .transpose()?;
    let outcome = prepare_cached(&saved, snapshot.as_ref(), workspace, path, log)?;
    if let Some(snapshot) = snapshot {
        snapshot.publish(&saved)?;
    }
    Ok(outcome)
}

fn prepare_cached(
    saved: &Saved,
    snapshot: Option<&incremental::Snapshot>,
    workspace: &Utf8Path,
    path: &Utf8Path,
    log: &Utf8Path,
) -> Result<Outcome, Failure> {
    if saved.restore(path, log)? {
        Ok(Outcome::Reused)
    } else if let Some((index, diagnostics, changed)) =
        snapshot.and_then(|s| s.update(saved, workspace))
    {
        fs::write(path, index)?;
        fs::write(log, &diagnostics)?;
        saved.write(path, &diagnostics)?;
        Ok(Outcome::Updated(changed))
    } else {
        let diagnostics = generate(workspace, path, log)?;
        saved.write(path, &diagnostics)?;
        Ok(Outcome::Generated)
    }
}

fn ensure_parent(path: &Utf8Path) -> Result<(), Failure> {
    if let Some(directory) = path.parent() {
        fs::create_dir_all(directory)?;
    }
    Ok(())
}

fn generate(workspace: &Utf8Path, path: &Utf8Path, log: &Utf8Path) -> Result<Vec<u8>, Failure> {
    let output = Command::new("rust-analyzer")
        .arg("scip")
        .arg(workspace)
        .arg("--output")
        .arg(path)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()?;
    fs::write(log, &output.stderr)?;
    if !output.status.success() {
        return Err(format!("`rust-analyzer scip` failed; see {log}").into());
    }
    Ok(output.stderr)
}
