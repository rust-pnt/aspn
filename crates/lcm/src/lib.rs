//! [LCM](https://lcm-proj.github.io/) encoding and decoding for ASPN 2023
//! messages.
//!
//! ```no_run
//! use aspn::{Message, MeasurementPosition};
//! use aspn_lcm::Codec;
//!
//! # fn demo(payload: &[u8], fix: &MeasurementPosition) -> Result<(), Box<dyn core::error::Error>> {
//! // A payload of a type the fingerprint gives.
//! let message = Message::decode(payload)?;
//!
//! // A payload of one type.
//! let position = MeasurementPosition::decode(payload)?;
//!
//! let bytes = fix.encode()?;
//! # Ok(()) }
//! ```
//!
//! The encoding is wire-compatible with the upstream `aspn23_lcm` bindings in
//! [is4s/aspn-generated](https://github.com/is4s/aspn-generated). LCM has no
//! unsigned or optional types, so:
//!
//! - Unsigned integers are widened to the next signed type. `uint64` is sent
//!   as `int64_t`, and values above `i64::MAX` fail to encode.
//! - A missing optional is sent as NaN, so a present optional can't be NaN.
//! - Count fields are written from the lengths of their arrays.
//!
//! [`Codec`] validates messages with [`aspn::Validate`] on both encode and
//! decode. Wrap a type in [`Unvalidated`] to skip that.
//!
//! The crate is `no_std` and needs `alloc`.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

#[cfg(test)]
extern crate std;

mod error;
// `aspn-gen` writes `src/generated.rs`, which is in `.gitignore`.
mod generated {
    include!("generated.rs");
}
mod wire;

use alloc::vec::Vec;

pub use error::{DecodeError, EncodeError};
pub use generated::{fingerprint_of, message_type_of};

use wire::{Counter, Cursor, SliceSink};

pub trait Fingerprint {
    /// The fingerprint `lcm-gen` gives the definition. It is the first eight
    /// bytes of a payload.
    const FINGERPRINT: u64;
}

/// A value with an LCM payload encoding: each ICD definition,
/// [`aspn::Message`], and an [`Unvalidated`] one of either.
///
/// A `type_*` definition is a payload in `lcm-gen` too. A channel has
/// messages only.
pub trait Codec: payload::Payload {
    /// The payload: the fingerprint, then the fields.
    fn encode(&self) -> Result<Vec<u8>, EncodeError> {
        let mut out = Vec::with_capacity(64);
        self.encode_into(&mut out)?;
        Ok(out)
    }

    /// On an error `out` is unchanged.
    fn encode_into(&self, out: &mut Vec<u8>) -> Result<(), EncodeError> {
        self.check()?;
        let start = out.len();
        let written = self.write(out);
        if written.is_err() {
            out.truncate(start);
        }
        written
    }

    /// The length written. On an error `buf` has a part of the payload.
    fn encode_to_slice(&self, buf: &mut [u8]) -> Result<usize, EncodeError> {
        self.check()?;
        let mut sink = SliceSink::new(buf);
        self.write(&mut sink)?;
        Ok(sink.len())
    }

    fn encoded_len(&self) -> Result<usize, EncodeError> {
        self.check()?;
        let mut counter = Counter(0);
        self.write(&mut counter)?;
        Ok(counter.0)
    }

    /// A payload that is one message and no more.
    fn decode(payload: &[u8]) -> Result<Self, DecodeError> {
        let (value, consumed) = Self::decode_prefix(payload)?;
        match payload.len() - consumed {
            0 => Ok(value),
            remaining => Err(DecodeError::TrailingBytes { remaining }),
        }
    }

    /// The message at the front of `payload`, and the count of bytes it used.
    fn decode_prefix(payload: &[u8]) -> Result<(Self, usize), DecodeError> {
        let mut cur = Cursor::new(payload);
        let value = Self::read(&mut cur)?;
        value.check()?;
        Ok((value, cur.consumed()))
    }
}

/// A value [`Codec`] encodes and decodes with no [`aspn::Validate`] check.
///
/// The wire checks stay: a fingerprint, a count inside its ICD type, an enum
/// ordinal the ICD reserves.
///
/// ```no_run
/// use aspn::{Message, Validate};
/// use aspn_lcm::{Codec, Unvalidated};
///
/// # fn demo(payload: &[u8]) -> Result<(), Box<dyn core::error::Error>> {
/// let Unvalidated(message) = Unvalidated::<Message>::decode(payload)?;
/// if let Err(rule) = message.validate() {
///     println!("{}: {rule}", message.message_type());
/// }
/// # Ok(()) }
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Unvalidated<T>(pub T);

impl<T: Codec> Codec for Unvalidated<T> {}

mod payload {
    use aspn::{Validate, ValidationError};

    use crate::wire::{Body, Cursor, Sink};
    use crate::{DecodeError, EncodeError, Fingerprint, Unvalidated};

    /// A fingerprint and a body. Private, so [`crate::Codec`] has no
    /// implementation outside this crate.
    pub trait Payload: Sized {
        fn check(&self) -> Result<(), ValidationError>;
        fn write<S: Sink>(&self, out: &mut S) -> Result<(), EncodeError>;
        fn read(cur: &mut Cursor<'_>) -> Result<Self, DecodeError>;
    }

    impl<T: Body + Fingerprint + Validate> Payload for T {
        fn check(&self) -> Result<(), ValidationError> {
            self.validate()
        }

        fn write<S: Sink>(&self, out: &mut S) -> Result<(), EncodeError> {
            out.bytes(&T::FINGERPRINT.to_be_bytes())?;
            self.put_body(out)
        }

        fn read(cur: &mut Cursor<'_>) -> Result<Self, DecodeError> {
            let found = cur.fingerprint()?;
            if found != T::FINGERPRINT {
                return Err(DecodeError::FingerprintMismatch {
                    expected: T::FINGERPRINT,
                    found,
                });
            }
            T::get_body(cur)
        }
    }

    impl<T: Payload> Payload for Unvalidated<T> {
        fn check(&self) -> Result<(), ValidationError> {
            Ok(())
        }

        fn write<S: Sink>(&self, out: &mut S) -> Result<(), EncodeError> {
            self.0.write(out)
        }

        fn read(cur: &mut Cursor<'_>) -> Result<Self, DecodeError> {
            T::read(cur).map(Unvalidated)
        }
    }
}
