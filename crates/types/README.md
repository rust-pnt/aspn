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
