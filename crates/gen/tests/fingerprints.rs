//! The LCM lowering against upstream's `lcm-gen`.
//!
//! `fingerprints.tsv` has the 65 type fingerprints `lcm-gen` gives the
//! `aspn23_lcm` schemas, and the commit they are from. A fingerprint is a
//! hash of the field names, the primitive types and the array dimensions, so
//! 65 equal fingerprints mean the field order, the leading `icd_` byte, the
//! widened unsigned types, the `byte` arrays and the `int8_t` enums are
//! upstream's.

use std::collections::BTreeMap;
use std::path::PathBuf;

use aspn_gen::lcm;
use aspn_icd::Icd;

fn icd() -> Icd {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
        .join("ASPN-ICD");
    Icd::load(&dir).expect("the ICD loads")
}

fn golden() -> BTreeMap<String, u64> {
    include_str!("fingerprints.tsv")
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|line| {
            let (name, hex) = line.split_once('\t').expect("tab-separated");
            let hex = hex.trim().trim_start_matches("0x");
            (
                name.to_owned(),
                u64::from_str_radix(hex, 16).expect("hex fingerprint"),
            )
        })
        .collect()
}

#[test]
fn every_fingerprint_matches_upstream_lcm_gen() {
    let icd = icd();
    let structs = lcm::lower_all(icd.defs()).expect("the ICD lowers to LCM");
    let golden = golden();

    assert_eq!(golden.len(), 65, "the golden set should cover every type");

    let mut mismatches = Vec::new();
    for (name, expected) in &golden {
        let computed = lcm::fingerprint(&structs, name).unwrap_or_else(|e| panic!("{name}: {e}"));
        if computed != *expected {
            mismatches.push(format!(
                "{name}: computed {computed:#018x}, upstream {expected:#018x}"
            ));
        }
    }

    assert!(
        mismatches.is_empty(),
        "{} of {} fingerprints disagree with upstream lcm-gen:\n  {}",
        mismatches.len(),
        golden.len(),
        mismatches.join("\n  ")
    );
}
