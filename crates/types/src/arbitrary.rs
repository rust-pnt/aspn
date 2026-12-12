//! Values of every ASPN type from unstructured bytes, for fuzzing and property
//! tests.
//!
//! With the `arbitrary` feature, every type implements [`Arbitrary`]. A value
//! from it passes [`Validate`](crate::Validate), and it leaves out what the
//! encodings cannot tell apart from a missing value or the end of a string:
//!
//! - a present optional is never NaN, all NaN, or an empty array;
//! - a string has no NUL.
//!
//! A `uint64` takes its whole range, and LCM refuses one above `i64::MAX`.
//!
//! [`Unchecked`] gives values with none of these limits: each array has a
//! length of its own and no ICD rule is applied. Use it to test that a
//! reader or a writer refuses what is not valid.
//!
//! ```
//! use arbitrary::{Arbitrary, Unstructured};
//! use aspn::arbitrary::Unchecked;
//! use aspn::{MeasurementImu, Validate};
//!
//! let bytes = [7; 256];
//! let valid = MeasurementImu::arbitrary(&mut Unstructured::new(&bytes)).unwrap();
//! assert_eq!(valid.validate(), Ok(()));
//!
//! let Unchecked(any) = Unchecked::<MeasurementImu>::arbitrary(&mut Unstructured::new(&bytes)).unwrap();
//! # let _ = any;
//! ```

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use ::arbitrary::{Arbitrary, Result, Unstructured};

use crate::SquareMatrix;

/// A value of `T` with any array lengths and no ICD rule applied.
#[derive(Debug, Clone, PartialEq)]
pub struct Unchecked<T>(pub T);

impl<'a, T: Generate> Arbitrary<'a> for Unchecked<T> {
    fn arbitrary(u: &mut Unstructured<'a>) -> Result<Self> {
        T::generate(u, Mode::Unchecked).map(Unchecked)
    }
}

pub use sealed::Generate;
pub(crate) use sealed::Mode;

mod sealed {
    use ::arbitrary::{Result, Unstructured};

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Mode {
        Valid,
        Unchecked,
    }

    /// The types [`Unchecked`](super::Unchecked) takes: every ASPN type.
    pub trait Generate: Sized {
        #[doc(hidden)]
        fn generate(u: &mut Unstructured<'_>, mode: Mode) -> Result<Self>;

        /// Whether the encodings read the value as a missing optional.
        #[doc(hidden)]
        fn reads_as_missing(&self) -> bool {
            false
        }
    }
}

macro_rules! plain {
    ($($ty:ty),*) => {$(
        impl Generate for $ty {
            fn generate(u: &mut Unstructured<'_>, _: Mode) -> Result<Self> {
                u.arbitrary()
            }
        }
    )*};
}

plain!(bool, u8, u16, u32, u64, i8, i16, i32, i64);

macro_rules! floats {
    ($($ty:ty),*) => {$(
        impl Generate for $ty {
            fn generate(u: &mut Unstructured<'_>, _: Mode) -> Result<Self> {
                u.arbitrary()
            }

            fn reads_as_missing(&self) -> bool {
                self.is_nan()
            }
        }
    )*};
}

floats!(f32, f64);

impl Generate for String {
    fn generate(u: &mut Unstructured<'_>, mode: Mode) -> Result<Self> {
        let mut value: String = u.arbitrary()?;
        if mode == Mode::Valid {
            value.retain(|c| c != '\0');
        }
        Ok(value)
    }
}

impl<T: Generate, const N: usize> Generate for [T; N] {
    fn generate(u: &mut Unstructured<'_>, mode: Mode) -> Result<Self> {
        let items = (0..N)
            .map(|_| T::generate(u, mode))
            .collect::<Result<Vec<T>>>()?;
        Ok(items
            .try_into()
            .unwrap_or_else(|_| unreachable!("the loop makes N items")))
    }

    fn reads_as_missing(&self) -> bool {
        N > 0 && self.iter().all(T::reads_as_missing)
    }
}

impl<T: Generate> Generate for Option<T> {
    fn generate(u: &mut Unstructured<'_>, mode: Mode) -> Result<Self> {
        if !u.arbitrary::<bool>()? {
            return Ok(None);
        }
        let value = T::generate(u, mode)?;
        Ok(present(value, mode))
    }
}

/// `Some(value)`, or `None` where a valid value leaves it out.
pub(crate) fn present<T: Generate>(value: T, mode: Mode) -> Option<T> {
    (mode == Mode::Unchecked || !value.reads_as_missing()).then_some(value)
}

/// `Some(items)` for a present optional array, or `None` where a valid value
/// leaves it out.
pub(crate) fn present_array<T: Generate>(items: Box<[T]>, mode: Mode) -> Option<Box<[T]>> {
    let missing = items.is_empty() || items.iter().all(T::reads_as_missing);
    (mode == Mode::Unchecked || !missing).then_some(items)
}

/// `Some(matrix)` for a present optional matrix, or `None` where a valid value
/// leaves it out.
pub(crate) fn present_matrix<T: Generate>(
    matrix: SquareMatrix<T>,
    mode: Mode,
) -> Option<SquareMatrix<T>> {
    let missing = matrix.is_empty() || matrix.as_slice().iter().all(T::reads_as_missing);
    (mode == Mode::Unchecked || !missing).then_some(matrix)
}

/// A length from 0 to `max`, and no more than the bytes left.
pub(crate) fn len(u: &mut Unstructured<'_>, max: u64) -> Result<usize> {
    let limit = usize::try_from(max).unwrap_or(usize::MAX).min(u.len());
    u.int_in_range(0..=limit)
}

/// A matrix order from 0 to `max`, with no more elements than the bytes left.
pub(crate) fn order(u: &mut Unstructured<'_>, max: u64) -> Result<usize> {
    let limit = usize::try_from(max)
        .unwrap_or(usize::MAX)
        .min(u.len().isqrt());
    u.int_in_range(0..=limit)
}

pub(crate) fn boxed<T: Generate>(
    u: &mut Unstructured<'_>,
    len: usize,
    mode: Mode,
) -> Result<Box<[T]>> {
    (0..len).map(|_| T::generate(u, mode)).collect()
}

pub(crate) fn matrix<T: Generate>(
    u: &mut Unstructured<'_>,
    order: usize,
    mode: Mode,
) -> Result<SquareMatrix<T>> {
    let data = boxed(u, order * order, mode)?;
    Ok(SquareMatrix::with_dim(order, data).expect("the length is the order squared"))
}
