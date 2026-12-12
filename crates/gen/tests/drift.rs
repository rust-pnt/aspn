//! The generator is deterministic. No commit has what it writes, so one ICD
//! gives the same bytes on each machine and each run.

use std::path::PathBuf;

use aspn_gen::render::render;
use aspn_gen::{arbitrary, codec, rust};
use aspn_icd::Icd;
use proc_macro2::TokenStream;

/// A fixed commit, so the banner is the same in two runs.
const REVISION: &str = "0000000000000000000000000000000000000000";

fn icd() -> Icd {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("crates/gen is two levels below the workspace root")
        .join("ASPN-ICD");
    Icd::load(&dir).expect("the ICD loads")
}

#[test]
fn two_runs_give_the_same_source() {
    type Emit = fn(&Icd) -> anyhow::Result<TokenStream>;
    let emitters: [(&str, Emit); 3] = [
        ("aspn", |icd| rust::emit(icd, REVISION)),
        ("aspn-lcm", codec::emit),
        ("aspn-lcm tests", |icd| Ok(arbitrary::emit_listing(icd))),
    ];

    for (name, emit) in emitters {
        let first = render(emit(&icd()).expect("the first run"), REVISION);
        let second = render(emit(&icd()).expect("the second run"), REVISION);
        assert!(first == second, "{name}: two runs gave different source");
    }
}
