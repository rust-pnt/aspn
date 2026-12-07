# aspn-icd

Parses the ASPN 2023 ICD YAML into a data model for code generators.

```rust
use aspn_icd::{Icd, lowering, rules};

let icd = Icd::load("ASPN-ICD".as_ref())?;
for def in icd.defs() {
    let lowered = lowering::lower(def)?;
    let rules = rules::rules(def);
}
```

The ICD isn't bundled. Point `Icd::load` at a checkout of
[Open-PNT/ASPN-ICD](https://github.com/Open-PNT/ASPN-ICD).
