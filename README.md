# aspn

Rust bindings for the [ASPN](https://www.aspn.us/) 2023 ICD. The message types
and the LCM codec are generated from the ICD's YAML definitions.

## Ecosystem Map

```mermaid
%%{init: {'theme':'neutral'}}%%
graph TD
    atheris(atheris) --> pntos(pntos)
    atheris --> codecs(device codecs)
    pntos --> pntaspn(pnt-aspn)
    pntos --> aspn("aspn · aspn-lcm")
    pntaspn --> aspn
    pntaspn --> primitives(pnt-primitives)
    aspnmon(aspnmon) --> aspn

    classDef here stroke:#3b82f6,stroke-width:3px;
    class aspn here;
```

## Crates

| Crate | |
|---|---|
| [`aspn`](crates/types) | Message types. `no_std`, no required dependencies. |
| [`aspn-lcm`](crates/lcm) | LCM encoding and decoding, wire-compatible with the upstream `aspn23_lcm` bindings. |
| [`aspn-icd`](crates/icd) | Parser for the ICD YAML, used by the code generator. |
| [`aspn-gen`](crates/gen) | The code generator. Not published. |
