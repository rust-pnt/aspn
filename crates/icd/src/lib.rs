//! Parses the ASPN 2023 ICD YAML into a data model for code generators.
//!
//! | Module | |
//! |---|---|
//! | [`model`] | The definitions as written in the YAML. |
//! | [`lowering`] | Resolved field types, array shapes and count fields. |
//! | [`rules`] | Cross-field rules that the ICD only states in prose. |
//! | [`readings`] | Units for `units: various` fields, which depend on an enum variant. |
//!
//! The ICD isn't bundled. Point [`Icd::load`] at a checkout of
//! [Open-PNT/ASPN-ICD](https://github.com/Open-PNT/ASPN-ICD). The [`rules`] and
//! [`readings`] tables were written against [`ICD_COMMIT`], and loading fails
//! if the checkout doesn't match them.

mod error;
pub mod lowering;
pub mod model;
pub mod readings;
pub mod rules;

pub use error::{Error, Problem};
pub use model::Icd;

use std::path::Path;

/// The commit of Open-PNT/ASPN-ICD the hand-written tables are for.
pub const ICD_COMMIT: &str = "151b5034d445bc44bf402b4f398c0aa07e6da892";

/// The commit of an ICD checkout: 40 hex digits.
///
/// This reads the git directory and does not run `git`. A directory with no
/// git metadata, such as a tarball, gives `None`.
pub fn icd_commit(icd_dir: &Path) -> Option<String> {
    let commit = head_commit(icd_dir)?;
    let is_hash = commit.len() == 40 && commit.bytes().all(|b| b.is_ascii_hexdigit());
    is_hash.then_some(commit)
}

/// In a submodule checkout, `.git` is a file with `gitdir: <path>` into
/// the parent's `.git/modules/`. In a plain clone it is a directory.
fn head_commit(icd_dir: &Path) -> Option<String> {
    let dot_git = icd_dir.join(".git");
    let git_dir = if dot_git.is_dir() {
        dot_git
    } else {
        let text = std::fs::read_to_string(&dot_git).ok()?;
        let rel = text.lines().find_map(|l| l.strip_prefix("gitdir:"))?;
        icd_dir.join(rel.trim())
    };

    let head = std::fs::read_to_string(git_dir.join("HEAD")).ok()?;
    let head = head.trim();
    // A detached HEAD is the commit. On a branch it is a ref to resolve.
    match head.strip_prefix("ref:") {
        None => Some(head.to_owned()),
        Some(reference) => {
            let reference = reference.trim();
            // A linked worktree has its refs in the directory `commondir` gives.
            let refs_dir = match std::fs::read_to_string(git_dir.join("commondir")) {
                Ok(common) => git_dir.join(common.trim()),
                Err(_) => git_dir,
            };
            if let Ok(text) = std::fs::read_to_string(refs_dir.join(reference)) {
                return Some(text.trim().to_owned());
            }
            // A new clone leaves refs packed.
            let packed = std::fs::read_to_string(refs_dir.join("packed-refs")).ok()?;
            packed.lines().find_map(|line| {
                let (commit, name) = line.split_once(' ')?;
                (name.trim() == reference).then(|| commit.trim().to_owned())
            })
        }
    }
}
