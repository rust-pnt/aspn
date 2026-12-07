//! `cargo run -p aspn-gen` writes each crate's generated source from the ICD
//! under `ASPN-ICD/`. The files are in `.gitignore`. A build compiles them,
//! and a release packs them into the published crates.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use aspn_gen::{arbitrary, codec, render::render, rust};
use aspn_icd::Icd;

fn main() -> Result<()> {
    let root = workspace_root();
    let icd_dir = root.join("ASPN-ICD");
    let icd = Icd::load(&icd_dir)?;
    let revision = aspn_icd::icd_commit(&icd_dir).context(
        "ASPN-ICD/ has no git metadata, so the ICD commit is unknown. Check it out as the \
         submodule.",
    )?;

    if revision != aspn_icd::ICD_COMMIT {
        anyhow::bail!(
            "ASPN-ICD/ is at {revision}, and the tables of aspn-icd are for {}. Compare \
             `rules` and `readings` with the new ICD, then set `aspn_icd::ICD_COMMIT`.",
            aspn_icd::ICD_COMMIT
        );
    }

    write(
        &root.join("crates/types/src/generated.rs"),
        render(rust::emit(&icd, &revision).context("aspn")?, &revision),
    )?;
    write(
        &root.join("crates/lcm/src/generated.rs"),
        render(codec::emit(&icd).context("aspn-lcm")?, &revision),
    )?;
    write(
        &root.join("crates/lcm/tests/support/generated.rs"),
        render(arbitrary::emit(&icd).context("aspn-lcm tests")?, &revision),
    )
}

fn write(path: &Path, contents: String) -> Result<()> {
    fs::write(path, contents).with_context(|| format!("writing {}", path.display()))
}

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("crates/gen is two levels below the workspace root")
        .to_path_buf()
}
