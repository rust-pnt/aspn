# aspn

Rust types for the [ASPN](https://www.aspn.us/) 2023 messages, generated from
the YAML definitions in
[Open-PNT/ASPN-ICD](https://github.com/Open-PNT/ASPN-ICD).

```rust
use aspn::{MeasurementPosition, Message, Validate};

fn latitude(message: &Message) -> Option<f64> {
    let Message::MeasurementPosition(position) = message else {
        return None;
    };
    position.validate().ok()?;
    position.term1
}
```

| ICD type | Rust type |
|---|---|
| `float64?` | `Option<f64>` |
| `float64[3]` | `[f64; 3]` |
| `float64[n]`, where `n` is a count field | `Box<[f64]>`; the count field is dropped |
| `float64[n, n]` | `SquareMatrix<f64>` |
| several arrays sharing one count | a single array of structs |
| enum | enum, plus an `Unrecognized` variant for reserved ordinals |

## Showing any message

With the `inspect` feature, every message gives its fields with the ICD name,
unit and description. A monitor or a logger needs no code for each type:

```rust
use aspn::Message;
use aspn::inspect::{Inspect, Value};

fn print(message: &Message) {
    for entry in message.entries() {
        if let Value::Float(x) = entry.value {
            println!("{} = {x} {}", entry.field.name, entry.units().unwrap_or(""));
        }
    }
}
```

Where an enum of the message defines a field, the entry has that definition:
`term1` of a geodetic `measurement_position` is a `latitude` in `rad`.

## Fuzzing and property tests

With the `arbitrary` feature, every type implements `arbitrary::Arbitrary`. A
value from it passes `Validate`, has no NaN or empty array in a present
optional, and has no NUL in a string. `aspn::arbitrary::Unchecked<T>` gives
values with any array lengths and no ICD rule applied, for testing that a
reader refuses them.

```rust
use arbitrary::{Arbitrary, Unstructured};
use aspn::{MeasurementImu, Validate};

let bytes = [7; 256];
let value = MeasurementImu::arbitrary(&mut Unstructured::new(&bytes)).unwrap();
assert_eq!(value.validate(), Ok(()));
```
