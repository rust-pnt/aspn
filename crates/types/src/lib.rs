//! Rust types for the [ASPN](https://www.aspn.us/) 2023 messages, generated
//! from the ICD's YAML definitions.
//!
//! | ICD type | Rust type |
//! |---|---|
//! | `float64?` | [`Option<f64>`] |
//! | `float64[3]` | `[f64; 3]` |
//! | `float64[n]`, where `n` is a count field | `Box<[f64]>`; the count field is dropped |
//! | `float64[n, n]` | [`SquareMatrix<f64>`] |
//! | several arrays sharing one count | a single array of structs, e.g. [`MeasurementTimeObs`] |
//! | enum | enum, plus an `Unrecognized` variant for reserved ordinals |
//!
//! Rules that the ICD only states in prose are checked by [`Validate`].
//!
//! [`StreamId`], [`ClockId`], [`Timescale`] and [`VendorId`] come from the
//! ICD's `docs/message_identifiers.md` and `docs/clock_identifiers.md`.
//!
//! With the `inspect` feature, the `inspect` module gives every field of a
//! message with its ICD name, unit and description.
//!
//! With the `arbitrary` feature, every type implements `Arbitrary`; see the
//! `arbitrary` module.
//!
//! The crate is `no_std` and needs `alloc`.
//!
//! Each major version tracks one ICD revision: [`ICD_VERSION`] at commit
//! [`ICD_COMMIT`].

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

#[cfg(test)]
extern crate std;

// `aspn-gen` writes `src/generated.rs`, which is in `.gitignore`. Its docs are
// ICD prose with inline `1) 2)` lists, which the lint reads as lazy lists.
#[allow(clippy::doc_lazy_continuation)]
mod generated {
    include!("generated.rs");
}
#[cfg(feature = "arbitrary")]
pub mod arbitrary;
mod envelope;
#[cfg(feature = "inspect")]
pub mod inspect;
mod matrix;
mod ordinal;
mod protocol;
mod validate;

pub use envelope::{AspnMessage, Category, IcdDefinition, WithErrorModel, WithIntegrity};
pub use generated::*;
pub use matrix::{NotSquare, SquareMatrix};
pub use ordinal::{IcdEnum, UnknownOrdinal, UnreservedOrdinal};
pub use protocol::{ClockId, StreamId, Timescale, VendorId};
pub use validate::{Validate, ValidationError};
