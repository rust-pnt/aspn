//! The emitters that turn the ICD model into Rust source.
//!
//! [`rust`] writes the `aspn` types, [`codec`] the `aspn-lcm` codec, and
//! [`arbitrary`] the value generators the codec's property tests use. Each
//! reads [`aspn_icd`], builds a token stream, and [`render`] formats it.

pub mod arbitrary;
pub mod codec;
pub mod inspect;
pub mod lcm;
pub mod render;
pub mod rust;
