#![allow(dead_code)]

use aspn::SquareMatrix;

// `prettyplease` formats the file, and a generated repair is one `if` for each
// rule, nested in the mode check. A repair casts each integer to `i64`.
#[rustfmt::skip]
#[allow(clippy::collapsible_if, clippy::unnecessary_cast)]
#[macro_use]
mod generated;

/// Bytes to make values from. A source past its end gives zeros, so every
/// byte string makes a value, and a shorter one makes a smaller value.
pub struct Source<'a> {
    bytes: &'a [u8],
    /// Give values that keep every ICD rule and that LCM encodes: one length
    /// for the arrays of one count, no NaN, no `uint64` above `i64::MAX`.
    pub consistent: bool,
}

impl<'a> Source<'a> {
    pub fn consistent(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            consistent: true,
        }
    }

    pub fn unconstrained(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            consistent: false,
        }
    }

    pub fn byte(&mut self) -> u8 {
        match self.bytes.split_first() {
            Some((first, rest)) => {
                self.bytes = rest;
                *first
            }
            None => 0,
        }
    }

    fn array<const N: usize>(&mut self) -> [u8; N] {
        core::array::from_fn(|_| self.byte())
    }

    pub fn bool(&mut self) -> bool {
        self.byte() & 1 == 1
    }

    pub fn len(&mut self, max: usize) -> usize {
        usize::from(self.byte()) % (max + 1)
    }

    pub fn boxed<T: Arbitrary>(&mut self, len: usize) -> Box<[T]> {
        (0..len).map(|_| T::arbitrary(self)).collect()
    }

    pub fn matrix<T: Arbitrary>(&mut self, dim: usize) -> SquareMatrix<T> {
        let data: Vec<T> = (0..dim * dim).map(|_| T::arbitrary(self)).collect();
        SquareMatrix::with_dim(dim, data).expect("the length is the order squared")
    }

    /// Whether an optional array of `len` elements is present. An empty one
    /// reads back as missing, so the consistent mode leaves it out.
    pub fn present(&mut self, len: usize) -> bool {
        let wanted = self.bool();
        wanted && (!self.consistent || len > 0)
    }
}

pub trait Arbitrary: Sized {
    fn arbitrary(src: &mut Source<'_>) -> Self;
}

macro_rules! integers {
    ($($ty:ty),*) => {$(
        impl Arbitrary for $ty {
            fn arbitrary(src: &mut Source<'_>) -> Self {
                <$ty>::from_be_bytes(src.array())
            }
        }
    )*};
}

integers!(u8, u16, u32, i8, i16, i32, i64);

impl Arbitrary for u64 {
    fn arbitrary(src: &mut Source<'_>) -> Self {
        let value = u64::from_be_bytes(src.array());
        if src.consistent { value >> 1 } else { value }
    }
}

impl Arbitrary for bool {
    fn arbitrary(src: &mut Source<'_>) -> Self {
        src.bool()
    }
}

macro_rules! floats {
    ($($ty:ty),*) => {$(
        impl Arbitrary for $ty {
            fn arbitrary(src: &mut Source<'_>) -> Self {
                let value = <$ty>::from_be_bytes(src.array());
                if src.consistent && value.is_nan() { 0.0 } else { value }
            }
        }
    )*};
}

floats!(f32, f64);

impl Arbitrary for String {
    fn arbitrary(src: &mut Source<'_>) -> Self {
        let len = src.len(8);
        (0..len)
            .map(|_| char::from(b' ' + src.byte() % 95))
            .collect()
    }
}

impl<T: Arbitrary> Arbitrary for Option<T> {
    fn arbitrary(src: &mut Source<'_>) -> Self {
        src.bool().then(|| T::arbitrary(src))
    }
}

impl<T: Arbitrary, const N: usize> Arbitrary for [T; N] {
    fn arbitrary(src: &mut Source<'_>) -> Self {
        core::array::from_fn(|_| T::arbitrary(src))
    }
}
