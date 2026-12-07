//! The LCM encoding of each ICD shape.
//!
//! LCM is big-endian, with no padding and no tag on a field. A struct is its
//! members back to back, and an array is bare elements with a count in a
//! sibling field. A string begins with an `int32` length that includes the
//! trailing NUL.
//!
//! LCM has no unsigned types and no optionality, so:
//!
//! - an unsigned ICD integer goes on the wire in the next signed width, and
//!   `uint64` in `int64_t`;
//! - a missing optional float is NaN, and a missing optional array is NaN in
//!   every element.
//!
//! The generated code is one call into this module for each ICD field.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use aspn::SquareMatrix;

use crate::error::{DecodeError, EncodeError};

pub trait Sink {
    fn bytes(&mut self, bytes: &[u8]) -> Result<(), EncodeError>;
}

impl Sink for Vec<u8> {
    #[inline]
    fn bytes(&mut self, bytes: &[u8]) -> Result<(), EncodeError> {
        self.extend_from_slice(bytes);
        Ok(())
    }
}

/// A caller's buffer, filled from the front.
pub struct SliceSink<'a> {
    buf: &'a mut [u8],
    len: usize,
}

impl<'a> SliceSink<'a> {
    pub fn new(buf: &'a mut [u8]) -> Self {
        Self { buf, len: 0 }
    }

    pub fn len(&self) -> usize {
        self.len
    }
}

impl Sink for SliceSink<'_> {
    #[inline]
    fn bytes(&mut self, bytes: &[u8]) -> Result<(), EncodeError> {
        let end = self.len + bytes.len();
        let capacity = self.buf.len();
        let slot = self
            .buf
            .get_mut(self.len..end)
            .ok_or(EncodeError::BufferTooSmall { capacity })?;
        slot.copy_from_slice(bytes);
        self.len = end;
        Ok(())
    }
}

/// A sink that keeps the length and drops the bytes.
pub struct Counter(pub usize);

impl Sink for Counter {
    #[inline]
    fn bytes(&mut self, bytes: &[u8]) -> Result<(), EncodeError> {
        self.0 += bytes.len();
        Ok(())
    }
}

pub struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    #[inline]
    pub fn remaining(&self) -> usize {
        self.data.len() - self.pos
    }

    #[inline]
    pub fn consumed(&self) -> usize {
        self.pos
    }

    #[inline]
    fn take<const N: usize>(&mut self) -> Result<[u8; N], DecodeError> {
        let bytes = self.slice(N)?;
        Ok(bytes.try_into().expect("`slice` gives N bytes"))
    }

    #[inline]
    fn slice(&mut self, n: usize) -> Result<&'a [u8], DecodeError> {
        if self.remaining() < n {
            return Err(DecodeError::Truncated {
                needed: n,
                remaining: self.remaining(),
            });
        }
        let out = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(out)
    }

    pub fn fingerprint(&mut self) -> Result<u64, DecodeError> {
        Ok(u64::from_be_bytes(self.take()?))
    }

    /// Refuse `count` elements of `each` bytes or more where fewer bytes
    /// remain. This bounds an allocation by the payload length.
    fn plausible(
        &self,
        count: usize,
        each: usize,
        def: &'static str,
        field: &'static str,
    ) -> Result<(), DecodeError> {
        let fits = count
            .checked_mul(each)
            .is_some_and(|bytes| bytes <= self.remaining());
        if !fits {
            return Err(DecodeError::ImplausibleExtent {
                def,
                field,
                count,
                remaining: self.remaining(),
            });
        }
        Ok(())
    }
}

/// A value with one LCM encoding. `def` and `field` are the ICD names an error
/// reports.
pub trait Wire: Sized {
    /// The fewest bytes one value has on the wire.
    const MIN_LEN: usize;

    fn put<S: Sink>(
        &self,
        out: &mut S,
        def: &'static str,
        field: &'static str,
    ) -> Result<(), EncodeError>;

    fn get(
        cur: &mut Cursor<'_>,
        def: &'static str,
        field: &'static str,
    ) -> Result<Self, DecodeError>;
}

/// The fields of an ICD definition, with no fingerprint.
pub trait Body: Sized {
    /// The fewest bytes the fields have on the wire: every array empty.
    const MIN_BODY_LEN: usize;

    fn put_body<S: Sink>(&self, out: &mut S) -> Result<(), EncodeError>;
    fn get_body(cur: &mut Cursor<'_>) -> Result<Self, DecodeError>;
}

impl<T: Body> Wire for T {
    const MIN_LEN: usize = T::MIN_BODY_LEN;

    #[inline]
    fn put<S: Sink>(
        &self,
        out: &mut S,
        _: &'static str,
        _: &'static str,
    ) -> Result<(), EncodeError> {
        self.put_body(out)
    }

    #[inline]
    fn get(cur: &mut Cursor<'_>, _: &'static str, _: &'static str) -> Result<Self, DecodeError> {
        Self::get_body(cur)
    }
}

/// A type LCM has: its own bytes, big-endian.
macro_rules! native {
    ($($ty:ty),*) => {$(
        impl Wire for $ty {
            const MIN_LEN: usize = size_of::<$ty>();

            #[inline]
            fn put<S: Sink>(&self, out: &mut S, _: &'static str, _: &'static str) -> Result<(), EncodeError> {
                out.bytes(&self.to_be_bytes())
            }

            #[inline]
            fn get(cur: &mut Cursor<'_>, _: &'static str, _: &'static str) -> Result<Self, DecodeError> {
                Ok(<$ty>::from_be_bytes(cur.take()?))
            }
        }
    )*};
}

native!(i8, i16, i32, i64, f32, f64);

/// An unsigned ICD type in the next signed LCM width. The wire has values the
/// ICD type does not, and a read refuses them.
macro_rules! widened {
    ($($ty:ty => $wide:ty),*) => {$(
        impl Wire for $ty {
            const MIN_LEN: usize = size_of::<$wide>();

            #[inline]
            fn put<S: Sink>(&self, out: &mut S, def: &'static str, field: &'static str) -> Result<(), EncodeError> {
                <$wide>::from(*self).put(out, def, field)
            }

            #[inline]
            fn get(cur: &mut Cursor<'_>, def: &'static str, field: &'static str) -> Result<Self, DecodeError> {
                let wide = <$wide>::get(cur, def, field)?;
                <$ty>::try_from(wide).map_err(|_| DecodeError::OutOfRange {
                    def,
                    field,
                    value: i64::from(wide),
                })
            }
        }
    )*};
}

widened!(u8 => i16, u16 => i32, u32 => i64);

/// `uint64` has no wider signed type. A value above `i64::MAX` reads back
/// negative, so the encoder refuses it.
impl Wire for u64 {
    const MIN_LEN: usize = size_of::<i64>();

    fn put<S: Sink>(
        &self,
        out: &mut S,
        def: &'static str,
        field: &'static str,
    ) -> Result<(), EncodeError> {
        let signed = i64::try_from(*self).map_err(|_| EncodeError::Uint64TooLarge {
            def,
            field,
            value: *self,
        })?;
        signed.put(out, def, field)
    }

    fn get(
        cur: &mut Cursor<'_>,
        def: &'static str,
        field: &'static str,
    ) -> Result<Self, DecodeError> {
        let signed = i64::get(cur, def, field)?;
        u64::try_from(signed).map_err(|_| DecodeError::OutOfRange {
            def,
            field,
            value: signed,
        })
    }
}

/// One byte, 0 or 1.
impl Wire for bool {
    const MIN_LEN: usize = 1;

    #[inline]
    fn put<S: Sink>(
        &self,
        out: &mut S,
        _: &'static str,
        _: &'static str,
    ) -> Result<(), EncodeError> {
        out.bytes(&[u8::from(*self)])
    }

    fn get(
        cur: &mut Cursor<'_>,
        def: &'static str,
        field: &'static str,
    ) -> Result<Self, DecodeError> {
        match cur.take::<1>()?[0] {
            0 => Ok(false),
            1 => Ok(true),
            other => Err(DecodeError::OutOfRange {
                def,
                field,
                value: i64::from(other),
            }),
        }
    }
}

/// An `int32` length that includes the NUL, then the bytes, then the NUL.
/// A C reader stops at the first NUL, so the text has none.
impl Wire for String {
    const MIN_LEN: usize = size_of::<i32>() + 1;

    fn put<S: Sink>(
        &self,
        out: &mut S,
        def: &'static str,
        field: &'static str,
    ) -> Result<(), EncodeError> {
        if self.as_bytes().contains(&0) {
            return Err(EncodeError::StringHasNul { def, field });
        }
        let len = self
            .len()
            .checked_add(1)
            .and_then(|n| i32::try_from(n).ok())
            .ok_or(EncodeError::StringTooLong {
                def,
                field,
                len: self.len(),
            })?;
        len.put(out, def, field)?;
        out.bytes(self.as_bytes())?;
        out.bytes(&[0])
    }

    fn get(
        cur: &mut Cursor<'_>,
        def: &'static str,
        field: &'static str,
    ) -> Result<Self, DecodeError> {
        let malformed = DecodeError::MalformedString { def, field };
        let len = i32::get(cur, def, field)?;
        // The length includes the NUL, and thus is 1 or more.
        let len = usize::try_from(len)
            .ok()
            .filter(|n| *n >= 1)
            .ok_or(malformed.clone())?;
        let bytes = cur.slice(len)?;
        let (&nul, text) = bytes.split_last().expect("the length is 1 or more");
        if nul != 0 || text.contains(&0) {
            return Err(malformed);
        }
        core::str::from_utf8(text)
            .map(String::from)
            .map_err(|_| malformed)
    }
}

/// A float, which is the one ICD type LCM can show as missing.
pub trait Float: Wire + Copy {
    const NAN: Self;
    fn is_nan(self) -> bool;
}

impl Float for f32 {
    const NAN: Self = f32::NAN;
    #[inline]
    fn is_nan(self) -> bool {
        f32::is_nan(self)
    }
}

impl Float for f64 {
    const NAN: Self = f64::NAN;
    #[inline]
    fn is_nan(self) -> bool {
        f64::is_nan(self)
    }
}

pub trait Count: Wire + Copy {
    /// The largest count the wire gives back unchanged.
    const WIRE_MAX: u64;
    fn from_len(len: usize) -> Option<Self>;
    fn to_len(self) -> Option<usize>;
}

macro_rules! count {
    ($($ty:ty => $max:expr),*) => {$(
        impl Count for $ty {
            const WIRE_MAX: u64 = $max;
            #[inline]
            fn from_len(len: usize) -> Option<Self> {
                Self::try_from(len).ok()
            }
            #[inline]
            fn to_len(self) -> Option<usize> {
                usize::try_from(self).ok()
            }
        }
    )*};
}

count!(
    u8 => u8::MAX as u64,
    u16 => u16::MAX as u64,
    u32 => u32::MAX as u64,
    u64 => i64::MAX as u64
);

/// The leading `icd_<name>` byte of every LCM struct, always zero. It gives
/// two ICD types of one structure different fingerprints.
#[inline]
pub fn put_tag<S: Sink>(out: &mut S) -> Result<(), EncodeError> {
    out.bytes(&[0])
}

pub fn get_tag(cur: &mut Cursor<'_>, def: &'static str) -> Result<(), DecodeError> {
    match cur.take::<1>()?[0] {
        0 => Ok(()),
        value => Err(DecodeError::BadTag { def, value }),
    }
}

/// An enum is its ordinal in one byte.
#[inline]
pub fn put_enum<S: Sink>(ordinal: u8, out: &mut S) -> Result<(), EncodeError> {
    out.bytes(&[ordinal])
}

/// `from_ordinal` gives `None` for an ordinal outside the range the ICD
/// reserves for the field.
pub fn get_enum<E>(
    cur: &mut Cursor<'_>,
    def: &'static str,
    field: &'static str,
    from_ordinal: fn(u8) -> Option<E>,
) -> Result<E, DecodeError> {
    let ordinal = cur.take::<1>()?[0];
    from_ordinal(ordinal).ok_or(DecodeError::OutOfRange {
        def,
        field,
        value: i64::from(ordinal),
    })
}

pub fn put_count<C: Count, S: Sink>(
    len: usize,
    out: &mut S,
    def: &'static str,
    extent: &'static str,
) -> Result<(), EncodeError> {
    let overflow = aspn::ValidationError::ExtentOverflow {
        def,
        extent,
        len,
        max: C::WIRE_MAX,
    };
    match C::from_len(len) {
        Some(count) if len as u64 <= C::WIRE_MAX => count.put(out, def, extent),
        _ => Err(EncodeError::Invalid(overflow)),
    }
}

/// A negative count is a sender's length past its signed width. A count above
/// the ICD type's range is one a peer on the ICD type truncates.
pub fn get_count<C: Count>(
    cur: &mut Cursor<'_>,
    def: &'static str,
    extent: &'static str,
) -> Result<(C, usize), DecodeError> {
    let count = C::get(cur, def, extent).map_err(|e| match e {
        DecodeError::OutOfRange { value, .. } if value < 0 => {
            DecodeError::NegativeExtent { def, extent, value }
        }
        DecodeError::OutOfRange { value, .. } => DecodeError::ExtentOverflow {
            def,
            extent,
            count: value as u64,
            max: C::WIRE_MAX,
        },
        other => other,
    })?;
    // A count past `usize` is past the payload too.
    let len = count.to_len().unwrap_or(usize::MAX);
    cur.plausible(len, 1, def, extent)?;
    Ok((count, len))
}

/// A present optional that would read back as missing.
fn absent(def: &'static str, field: &'static str) -> EncodeError {
    EncodeError::PresentOptionalIsAbsent { def, field }
}

pub fn put_opt<T: Float, S: Sink>(
    value: Option<T>,
    out: &mut S,
    def: &'static str,
    field: &'static str,
) -> Result<(), EncodeError> {
    match value {
        Some(v) if v.is_nan() => Err(absent(def, field)),
        Some(v) => v.put(out, def, field),
        None => T::NAN.put(out, def, field),
    }
}

pub fn get_opt<T: Float>(
    cur: &mut Cursor<'_>,
    def: &'static str,
    field: &'static str,
) -> Result<Option<T>, DecodeError> {
    let v = T::get(cur, def, field)?;
    Ok((!v.is_nan()).then_some(v))
}

pub fn put_each<T: Wire, S: Sink>(
    values: &[T],
    out: &mut S,
    def: &'static str,
    field: &'static str,
) -> Result<(), EncodeError> {
    values.iter().try_for_each(|v| v.put(out, def, field))
}

/// A present optional array of `count` elements, or NaN in each of `count`
/// elements.
fn put_opt_each<T: Float, S: Sink>(
    values: Option<&[T]>,
    count: usize,
    out: &mut S,
    def: &'static str,
    field: &'static str,
) -> Result<(), EncodeError> {
    match values {
        // An empty or all-NaN array reads back as missing.
        Some(v) if v.iter().all(|e| e.is_nan()) => Err(absent(def, field)),
        // The wire has the count and no length of the array.
        Some(v) if v.len() != count => Err(EncodeError::LengthMismatch {
            def,
            field,
            len: v.len(),
            count,
        }),
        Some(v) => put_each(v, out, def, field),
        None => (0..count).try_for_each(|_| T::NAN.put(out, def, field)),
    }
}

pub fn get_each<T: Wire>(
    cur: &mut Cursor<'_>,
    count: usize,
    def: &'static str,
    field: &'static str,
) -> Result<Vec<T>, DecodeError> {
    cur.plausible(count, T::MIN_LEN, def, field)?;
    let mut values = Vec::with_capacity(count);
    for _ in 0..count {
        values.push(T::get(cur, def, field)?);
    }
    Ok(values)
}

/// A decoded optional array: missing when empty or NaN in every element.
fn present<T: Float>(values: &[T]) -> bool {
    !values.iter().all(|v| v.is_nan())
}

pub fn get_array<T: Wire + Copy + Default, const N: usize>(
    cur: &mut Cursor<'_>,
    def: &'static str,
    field: &'static str,
) -> Result<[T; N], DecodeError> {
    let mut values = [T::default(); N];
    for slot in &mut values {
        *slot = T::get(cur, def, field)?;
    }
    Ok(values)
}

pub fn put_opt_array<T: Float, S: Sink, const N: usize>(
    values: &Option<[T; N]>,
    out: &mut S,
    def: &'static str,
    field: &'static str,
) -> Result<(), EncodeError> {
    put_opt_each(values.as_ref().map(|v| &v[..]), N, out, def, field)
}

pub fn get_opt_array<T: Float + Default, const N: usize>(
    cur: &mut Cursor<'_>,
    def: &'static str,
    field: &'static str,
) -> Result<Option<[T; N]>, DecodeError> {
    let values: [T; N] = get_array(cur, def, field)?;
    Ok(present(&values).then_some(values))
}

pub fn get_square<T: Wire + Copy + Default, const N: usize>(
    cur: &mut Cursor<'_>,
    def: &'static str,
    field: &'static str,
) -> Result<[[T; N]; N], DecodeError> {
    let mut values = [[T::default(); N]; N];
    for slot in values.as_flattened_mut() {
        *slot = T::get(cur, def, field)?;
    }
    Ok(values)
}

pub fn put_opt_square<T: Float, S: Sink, const N: usize>(
    values: &Option<[[T; N]; N]>,
    out: &mut S,
    def: &'static str,
    field: &'static str,
) -> Result<(), EncodeError> {
    put_opt_each(
        values.as_ref().map(|v| v.as_flattened()),
        N * N,
        out,
        def,
        field,
    )
}

pub fn get_opt_square<T: Float + Default, const N: usize>(
    cur: &mut Cursor<'_>,
    def: &'static str,
    field: &'static str,
) -> Result<Option<[[T; N]; N]>, DecodeError> {
    let values: [[T; N]; N] = get_square(cur, def, field)?;
    Ok(present(values.as_flattened()).then_some(values))
}

pub fn get_slice<T: Wire>(
    cur: &mut Cursor<'_>,
    count: usize,
    def: &'static str,
    field: &'static str,
) -> Result<Box<[T]>, DecodeError> {
    get_each(cur, count, def, field).map(Vec::into_boxed_slice)
}

/// An array the LCM schema gives the type `byte`: one byte for each `uint8`,
/// where a `uint8` is two bytes in every other place.
pub fn put_bytes<S: Sink>(values: &[u8], out: &mut S) -> Result<(), EncodeError> {
    out.bytes(values)
}

pub fn get_bytes(cur: &mut Cursor<'_>, count: usize) -> Result<Box<[u8]>, DecodeError> {
    cur.slice(count).map(Box::from)
}

/// One column of an array of rows: the field `column` gives of each row, in
/// row order.
pub fn put_column<R, T: Wire, S: Sink>(
    rows: &[R],
    column: impl Fn(&R) -> &T,
    out: &mut S,
    def: &'static str,
    field: &'static str,
) -> Result<(), EncodeError> {
    rows.iter()
        .try_for_each(|row| column(row).put(out, def, field))
}

pub fn put_opt_slice<T: Float, S: Sink>(
    values: &Option<Box<[T]>>,
    count: usize,
    out: &mut S,
    def: &'static str,
    field: &'static str,
) -> Result<(), EncodeError> {
    put_opt_each(values.as_deref(), count, out, def, field)
}

pub fn get_opt_slice<T: Float>(
    cur: &mut Cursor<'_>,
    count: usize,
    def: &'static str,
    field: &'static str,
) -> Result<Option<Box<[T]>>, DecodeError> {
    let values = get_each::<T>(cur, count, def, field)?;
    Ok(present(&values).then(|| values.into_boxed_slice()))
}

/// The element count of a square matrix of order `dim`, refused where the
/// remaining bytes are fewer.
fn square_len(
    cur: &Cursor<'_>,
    dim: usize,
    def: &'static str,
    field: &'static str,
) -> Result<usize, DecodeError> {
    dim.checked_mul(dim)
        .filter(|total| *total <= cur.remaining())
        .ok_or(DecodeError::ImplausibleExtent {
            def,
            field,
            count: dim,
            remaining: cur.remaining(),
        })
}

pub fn get_matrix<T: Wire>(
    cur: &mut Cursor<'_>,
    dim: usize,
    def: &'static str,
    field: &'static str,
) -> Result<SquareMatrix<T>, DecodeError> {
    let total = square_len(cur, dim, def, field)?;
    let values = get_each(cur, total, def, field)?;
    Ok(SquareMatrix::with_dim(dim, values).expect("the length is the order squared"))
}

pub fn put_opt_matrix<T: Float, S: Sink>(
    values: &Option<SquareMatrix<T>>,
    dim: usize,
    out: &mut S,
    def: &'static str,
    field: &'static str,
) -> Result<(), EncodeError> {
    put_opt_each(
        values.as_ref().map(SquareMatrix::as_slice),
        dim * dim,
        out,
        def,
        field,
    )
}

pub fn get_opt_matrix<T: Float>(
    cur: &mut Cursor<'_>,
    dim: usize,
    def: &'static str,
    field: &'static str,
) -> Result<Option<SquareMatrix<T>>, DecodeError> {
    let total = square_len(cur, dim, def, field)?;
    let values = get_each::<T>(cur, total, def, field)?;
    Ok(present(&values)
        .then(|| SquareMatrix::with_dim(dim, values).expect("the length is the order squared")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn put<T: Wire>(value: &T) -> Vec<u8> {
        let mut out = Vec::new();
        value.put(&mut out, "d", "f").unwrap();
        out
    }

    fn get<T: Wire>(bytes: &[u8]) -> Result<T, DecodeError> {
        T::get(&mut Cursor::new(bytes), "d", "f")
    }

    #[test]
    fn integers_are_big_endian() {
        assert_eq!(put(&1i32), vec![0, 0, 0, 1]);
    }

    #[test]
    fn an_unsigned_goes_in_the_next_signed_width() {
        assert_eq!(put(&255u8), vec![0, 255]);
        assert_eq!(put(&u16::MAX), vec![0, 0, 255, 255]);
        assert_eq!(get::<u8>(&[0, 255]), Ok(255));
    }

    /// 300 fits the `int16_t` of a `uint8` on the wire, and the ICD type does
    /// not.
    #[test]
    fn a_widened_value_outside_the_icd_type_is_refused() {
        assert_eq!(
            get::<u8>(&300i16.to_be_bytes()),
            Err(DecodeError::OutOfRange {
                def: "d",
                field: "f",
                value: 300
            })
        );
        assert!(matches!(
            get::<u8>(&(-1i16).to_be_bytes()),
            Err(DecodeError::OutOfRange { value: -1, .. })
        ));
    }

    #[test]
    fn a_uint64_above_the_signed_range_is_refused() {
        let mut out = Vec::new();
        assert_eq!(
            (i64::MAX as u64 + 1).put(&mut out, "d", "f"),
            Err(EncodeError::Uint64TooLarge {
                def: "d",
                field: "f",
                value: i64::MAX as u64 + 1
            })
        );
        assert!(matches!(
            get::<u64>(&(-1i64).to_be_bytes()),
            Err(DecodeError::OutOfRange { value: -1, .. })
        ));
    }

    #[test]
    fn a_bool_is_zero_or_one() {
        assert_eq!(get::<bool>(&[0]), Ok(false));
        assert_eq!(get::<bool>(&[1]), Ok(true));
        assert!(matches!(
            get::<bool>(&[2]),
            Err(DecodeError::OutOfRange { value: 2, .. })
        ));
    }

    #[test]
    fn a_byte_array_is_one_byte_for_each_element() {
        let mut out = Vec::new();
        put_bytes(&[1, 200, 255], &mut out).unwrap();
        assert_eq!(out, [1, 200, 255]);
        assert_eq!(
            get_bytes(&mut Cursor::new(&out), 3).as_deref(),
            Ok(&[1, 200, 255][..])
        );
        assert_eq!(
            get_bytes(&mut Cursor::new(&out), 4),
            Err(DecodeError::Truncated {
                needed: 4,
                remaining: 3
            })
        );
    }

    #[test]
    fn a_string_with_a_nul_in_it_is_refused() {
        let mut out = Vec::new();
        assert_eq!(
            String::from("a\0b").put(&mut out, "d", "f"),
            Err(EncodeError::StringHasNul {
                def: "d",
                field: "f"
            })
        );
        assert_eq!(
            get::<String>(&[0, 0, 0, 4, b'a', 0, b'b', 0]),
            Err(DecodeError::MalformedString {
                def: "d",
                field: "f"
            })
        );
    }

    #[test]
    fn a_present_array_of_another_length_than_its_count_is_refused() {
        let mut out = Vec::new();
        assert_eq!(
            put_opt_slice(&Some(Box::from([1.0, 2.0, 3.0])), 2, &mut out, "d", "f"),
            Err(EncodeError::LengthMismatch {
                def: "d",
                field: "f",
                len: 3,
                count: 2
            })
        );
    }

    /// 100 `f64` are 800 bytes. A payload of 100 bytes has the count and not
    /// the elements.
    #[test]
    fn an_allocation_is_bounded_by_the_bytes_of_the_elements() {
        let payload = [0u8; 100];
        assert!(matches!(
            get_slice::<f64>(&mut Cursor::new(&payload), 100, "d", "f"),
            Err(DecodeError::ImplausibleExtent {
                count: 100,
                remaining: 100,
                ..
            })
        ));
        assert!(get_slice::<f64>(&mut Cursor::new(&payload), 12, "d", "f").is_ok());
    }

    #[test]
    fn a_string_has_a_length_that_includes_the_nul() {
        let bytes = put(&String::from("hi"));
        assert_eq!(bytes, vec![0, 0, 0, 3, b'h', b'i', 0]);
        assert_eq!(get::<String>(&bytes).unwrap(), "hi");

        assert_eq!(put(&String::new()), vec![0, 0, 0, 1, 0]);
        assert_eq!(get::<String>(&[0, 0, 0, 1, 0]).unwrap(), "");
    }

    #[test]
    fn a_string_with_no_nul_or_no_length_is_refused() {
        for bytes in [
            &[0, 0, 0, 3, b'h', b'i', b'!'][..],
            &[0, 0, 0, 0][..],
            &[255, 255, 255, 255][..],
            &[0, 0, 0, 2, 0xff, 0][..],
        ] {
            assert_eq!(
                get::<String>(bytes),
                Err(DecodeError::MalformedString {
                    def: "d",
                    field: "f"
                }),
                "{bytes:?}"
            );
        }
    }

    #[test]
    fn a_short_buffer_gives_the_count_it_needed() {
        assert_eq!(
            get::<i32>(&[0, 1]),
            Err(DecodeError::Truncated {
                needed: 4,
                remaining: 2
            })
        );
    }

    #[test]
    fn a_missing_float_is_nan_and_a_present_nan_is_refused() {
        let mut out = Vec::new();
        put_opt::<f64, _>(None, &mut out, "d", "f").unwrap();
        assert!(f64::from_be_bytes(out[..].try_into().unwrap()).is_nan());
        assert_eq!(get_opt::<f64>(&mut Cursor::new(&out), "d", "f"), Ok(None));

        assert_eq!(
            put_opt(Some(f64::NAN), &mut out, "d", "f"),
            Err(EncodeError::PresentOptionalIsAbsent {
                def: "d",
                field: "f"
            })
        );
    }

    #[test]
    fn a_missing_array_is_nan_in_each_element() {
        let mut out = Vec::new();
        put_opt_array::<f64, _, 4>(&None, &mut out, "d", "f").unwrap();
        assert_eq!(out.len(), 32);
        assert_eq!(
            get_opt_array::<f64, 4>(&mut Cursor::new(&out), "d", "f"),
            Ok(None)
        );

        // One element that is a number makes the array present.
        let mut out = Vec::new();
        put_opt_array(&Some([f64::NAN, 1.0]), &mut out, "d", "f").unwrap();
        let kept = get_opt_array::<f64, 2>(&mut Cursor::new(&out), "d", "f")
            .unwrap()
            .expect("present");
        assert!(kept[0].is_nan());
        assert_eq!(kept[1], 1.0);
    }

    #[test]
    fn a_present_array_that_reads_back_as_missing_is_refused() {
        let mut out = Vec::new();
        for values in [Some(Box::from([])), Some(Box::from([f64::NAN, f64::NAN]))] {
            assert_eq!(
                put_opt_slice(&values, 2, &mut out, "d", "f"),
                Err(EncodeError::PresentOptionalIsAbsent {
                    def: "d",
                    field: "f"
                })
            );
        }
    }

    /// A corrupt count must not become a large allocation.
    #[test]
    fn a_count_the_payload_cannot_hold_is_refused_before_the_allocation() {
        let mut bytes = (1i64 << 40).to_be_bytes().to_vec();
        bytes.extend_from_slice(&[0; 16]);
        assert!(matches!(
            get_count::<u32>(&mut Cursor::new(&bytes), "d", "n"),
            Err(DecodeError::ExtentOverflow { .. })
        ));
        assert!(matches!(
            get_count::<u64>(&mut Cursor::new(&bytes), "d", "n"),
            Err(DecodeError::ImplausibleExtent { .. })
        ));

        // A square of order 5 needs 25 elements, and 16 bytes remain.
        let bytes = [0u8; 16];
        assert!(matches!(
            get_matrix::<f64>(&mut Cursor::new(&bytes), 5, "d", "f"),
            Err(DecodeError::ImplausibleExtent { .. })
        ));
        // The order squared must not wrap.
        assert!(matches!(
            get_matrix::<f64>(&mut Cursor::new(&bytes), usize::MAX, "d", "f"),
            Err(DecodeError::ImplausibleExtent { .. })
        ));
    }

    #[test]
    fn a_count_outside_the_icd_type_is_refused() {
        let over = 300i16.to_be_bytes();
        assert_eq!(
            get_count::<u8>(&mut Cursor::new(&over), "d", "n").map(|(c, _)| c),
            Err(DecodeError::ExtentOverflow {
                def: "d",
                extent: "n",
                count: 300,
                max: 255
            })
        );
        let negative = (-2i16).to_be_bytes();
        assert_eq!(
            get_count::<u8>(&mut Cursor::new(&negative), "d", "n").map(|(c, _)| c),
            Err(DecodeError::NegativeExtent {
                def: "d",
                extent: "n",
                value: -2
            })
        );

        let mut out = Vec::new();
        assert!(put_count::<u8, _>(255, &mut out, "d", "n").is_ok());
        assert!(matches!(
            put_count::<u8, _>(256, &mut out, "d", "n"),
            Err(EncodeError::Invalid(
                aspn::ValidationError::ExtentOverflow { len: 256, .. }
            ))
        ));
    }

    #[test]
    fn a_tag_that_is_not_zero_is_refused() {
        assert_eq!(get_tag(&mut Cursor::new(&[0]), "d"), Ok(()));
        assert_eq!(
            get_tag(&mut Cursor::new(&[7]), "d"),
            Err(DecodeError::BadTag { def: "d", value: 7 })
        );
    }

    #[test]
    fn a_slice_sink_stops_at_its_capacity() {
        let mut buf = [0u8; 3];
        let mut sink = SliceSink::new(&mut buf);
        sink.bytes(&[1, 2]).unwrap();
        assert_eq!(
            sink.bytes(&[3, 4]),
            Err(EncodeError::BufferTooSmall { capacity: 3 })
        );
        assert_eq!(sink.len(), 2);
    }
}
