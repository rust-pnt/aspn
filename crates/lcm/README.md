# aspn-lcm

[LCM](https://lcm-proj.github.io/) encoding and decoding for
[`aspn`](https://crates.io/crates/aspn) messages, wire-compatible with the
upstream `aspn23_lcm` bindings.

```rust
use aspn::Message;
use aspn_lcm::Codec;

fn relay(payload: &[u8]) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let message = Message::decode(payload)?;
    Ok(message.encode()?)
}
```

`encode` and `decode` validate messages against the ICD rules. Wrap a type in
`Unvalidated<T>` to skip validation, for example to inspect malformed traffic.
