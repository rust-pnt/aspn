use core::fmt;

use aspn::ValidationError;

/// Why a value did not encode.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum EncodeError {
    Invalid(ValidationError),

    /// A `uint64` above `i64::MAX`. LCM has no unsigned types and `uint64`
    /// goes in `int64_t`, so a reader sees a negative number.
    Uint64TooLarge {
        def: &'static str,
        field: &'static str,
        value: u64,
    },

    /// A present optional that the wire shows as missing: a NaN scalar, or an
    /// empty or all-NaN array. LCM shows a missing value as NaN.
    PresentOptionalIsAbsent {
        def: &'static str,
        field: &'static str,
    },

    /// A string longer than the `int32` length LCM gives it.
    StringTooLong {
        def: &'static str,
        field: &'static str,
        len: usize,
    },

    /// A string with a NUL in it. LCM ends a string with a NUL, and a C reader
    /// stops at the first one.
    StringHasNul {
        def: &'static str,
        field: &'static str,
    },

    /// A present optional array with a length that is not its count. The wire
    /// has the count and no length of the array.
    LengthMismatch {
        def: &'static str,
        field: &'static str,
        len: usize,
        count: usize,
    },

    BufferTooSmall {
        capacity: usize,
    },
}

impl fmt::Display for EncodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(e) => write!(f, "{e}"),
            Self::Uint64TooLarge { def, field, value } => write!(
                f,
                "{def}.{field}: {value} is above i64::MAX, the largest uint64 on the LCM wire. \
                 Send a smaller value."
            ),
            Self::PresentOptionalIsAbsent { def, field } => write!(
                f,
                "{def}.{field}: the value is NaN or empty, which LCM reads as missing. \
                 Set the field to `None`."
            ),
            Self::StringTooLong { def, field, len } => write!(
                f,
                "{def}.{field}: the string is {len} bytes, above the LCM limit of {}. \
                 Send a shorter string.",
                i32::MAX - 1
            ),
            Self::StringHasNul { def, field } => write!(
                f,
                "{def}.{field}: the string has a NUL, where LCM ends a string. Remove the NUL."
            ),
            Self::LengthMismatch {
                def,
                field,
                len,
                count,
            } => write!(
                f,
                "{def}.{field}: the array has {len} elements and its count is {count}. Give \
                 the array {count} elements."
            ),
            Self::BufferTooSmall { capacity } => write!(
                f,
                "the buffer is {capacity} bytes and the encoding is longer. Give \
                 `encoded_len()` bytes."
            ),
        }
    }
}

impl core::error::Error for EncodeError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Invalid(e) => Some(e),
            _ => None,
        }
    }
}

impl From<ValidationError> for EncodeError {
    fn from(e: ValidationError) -> Self {
        Self::Invalid(e)
    }
}

/// Why a payload did not decode.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum DecodeError {
    /// The payload stops in the middle of a value of `needed` bytes.
    Truncated {
        needed: usize,
        remaining: usize,
    },

    /// The leading fingerprint is not the one of the type the caller named.
    FingerprintMismatch {
        expected: u64,
        found: u64,
    },

    /// The leading fingerprint is the one of no ASPN message. The traffic is
    /// for a different ICD revision, or is not ASPN.
    UnknownFingerprint(u64),

    /// The leading `icd_<name>` byte of a struct is not zero.
    BadTag {
        def: &'static str,
        value: u8,
    },

    /// A count field is negative. LCM has no unsigned types, so a length past
    /// the sender's signed width shows as a negative value.
    NegativeExtent {
        def: &'static str,
        extent: &'static str,
        value: i64,
    },

    /// A count is above the range of its ICD type. LCM widens an unsigned
    /// count, so the wire has values outside the ICD type.
    ExtentOverflow {
        def: &'static str,
        extent: &'static str,
        count: u64,
        max: u64,
    },

    /// The elements a count declares are longer than the remaining bytes. The
    /// decoder refuses the count before it allocates.
    ImplausibleExtent {
        def: &'static str,
        field: &'static str,
        count: usize,
        remaining: usize,
    },

    /// A value is outside its ICD type: an unsigned past its width, a `bool`
    /// that is not 0 or 1, or an enum ordinal the ICD does not reserve.
    OutOfRange {
        def: &'static str,
        field: &'static str,
        value: i64,
    },

    /// A string is not UTF-8, has no NUL at its end, or has one before its
    /// end.
    MalformedString {
        def: &'static str,
        field: &'static str,
    },

    TrailingBytes {
        remaining: usize,
    },

    /// The payload decodes, and the value breaks an ICD rule.
    Invalid(ValidationError),
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated { needed, remaining } => write!(
                f,
                "the next value is {needed} bytes and {remaining} remain."
            ),
            Self::FingerprintMismatch { expected, found } => write!(
                f,
                "the fingerprint is {found:#018x}, and the type has {expected:#018x}."
            ),
            Self::UnknownFingerprint(fp) => {
                write!(
                    f,
                    "the fingerprint {fp:#018x} is the one of no ASPN 2023 message."
                )
            }
            Self::BadTag { def, value } => {
                write!(f, "{def}: the `icd_{def}` byte is {value}. It is always 0.")
            }
            Self::NegativeExtent { def, extent, value } => {
                write!(f, "{def}: the count `{extent}` is {value}, below zero.")
            }
            Self::ExtentOverflow {
                def,
                extent,
                count,
                max,
            } => write!(
                f,
                "{def}: the count `{extent}` is {count}, above the ICD maximum of {max}."
            ),
            Self::ImplausibleExtent {
                def,
                field,
                count,
                remaining,
            } => write!(
                f,
                "{def}.{field}: the count is {count} and {remaining} bytes remain."
            ),
            Self::OutOfRange { def, field, value } => {
                write!(f, "{def}.{field}: {value} is outside the ICD type.")
            }
            Self::MalformedString { def, field } => write!(
                f,
                "{def}.{field}: the string is not UTF-8 with one NUL, at its end."
            ),
            Self::TrailingBytes { remaining } => {
                write!(f, "{remaining} bytes remain after the message.")
            }
            Self::Invalid(e) => write!(f, "{e}"),
        }
    }
}

impl core::error::Error for DecodeError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Invalid(e) => Some(e),
            _ => None,
        }
    }
}

impl From<ValidationError> for DecodeError {
    fn from(e: ValidationError) -> Self {
        Self::Invalid(e)
    }
}
