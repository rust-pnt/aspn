//! `aspn::inspect` against the ICD.

use std::path::PathBuf;

use aspn::MessageType;
use aspn_icd::Icd;
use aspn_icd::lowering::{Member, lower};

fn icd() -> Icd {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("crates/gen is two levels below the workspace root")
        .join("ASPN-ICD");
    Icd::load(&dir).expect("the ICD loads")
}

#[test]
fn every_message_has_the_fields_of_its_definition() {
    let icd = icd();
    assert_eq!(icd.messages().len(), MessageType::ALL.len());

    for (def, ty) in icd.messages().iter().zip(MessageType::ALL) {
        assert_eq!(ty.icd_name(), def.name);
        assert_eq!(ty.description(), def.description.trim());

        let lowered = lower(def).expect("the definition lowers");
        let members: Vec<Member<'_, '_>> = lowered.members().collect();
        assert_eq!(ty.fields().len(), members.len(), "{}", def.name);

        for (field, member) in ty.fields().iter().zip(members) {
            match member {
                Member::Field(f) => {
                    assert_eq!(field.name, f.field.name);
                    assert_eq!(field.units, f.field.units.as_deref());
                    assert_eq!(field.description, f.field.description.trim());
                }
                Member::Rows(rows) => assert_eq!(field.name, rows.field),
            }
        }
    }
}
