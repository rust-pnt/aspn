//! Every field of a message, with its ICD name, unit and description.
//!
//! A monitor, a logger or an exporter can show any message without code for
//! each type:
//!
//! ```
//! use aspn::inspect::{Inspect, Value};
//!
//! fn dump(of: &dyn Inspect, depth: usize) {
//!     for entry in of.entries() {
//!         print!("{:depth$}{}", "", entry.field.name);
//!         match entry.value {
//!             Value::Struct(inner) => {
//!                 println!();
//!                 dump(inner, depth + 2);
//!             }
//!             Value::Float(x) => println!(" = {x} {}", entry.units().unwrap_or("")),
//!             _ => println!(),
//!         }
//!     }
//! }
//! ```
//!
//! The fields are those of the Rust type. A count that the type drops has no
//! entry, and parallel arrays are one list of rows.
//!
//! Nothing here allocates.

use alloc::boxed::Box;
use alloc::string::String;

use crate::ordinal::Sealed;
use crate::{IcdEnum, SquareMatrix};

/// What the ICD has for one field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Field {
    pub name: &'static str,
    /// The ICD units string, as written. For a field with `various`,
    /// [`Entry::units`] gives the unit in a message.
    pub units: Option<&'static str>,
    pub description: &'static str,
}

/// The name and the unit that an enum variant gives a field beside it.
///
/// `reference_frame = GEODETIC` makes `term1` of a `measurement_position` a
/// `latitude` in `rad`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reading {
    /// The element, where the variant gives each element of an array a
    /// different name.
    pub index: Option<usize>,
    pub name: &'static str,
    pub units: &'static str,
}

/// A value with fields: a message, a `type_*` definition, or one row of
/// parallel arrays. `aspn-gen` writes the implementations.
pub trait Inspect: Sealed {
    /// The fields, in the order of the Rust type.
    fn fields(&self) -> &'static [Field];

    /// The value of field `index` of [`Inspect::fields`]. `None` past the end.
    fn value(&self, index: usize) -> Option<Value<'_>>;

    /// What an enum of this value defines field `index` as. Empty where no
    /// enum gives the field a name and a unit.
    fn readings(&self, index: usize) -> &'static [Reading] {
        let _ = index;
        &[]
    }

    /// Each field with its value.
    fn entries(&self) -> Entries<'_>;
}

/// One value of a message.
#[derive(Clone, Copy)]
pub enum Value<'a> {
    /// An optional field with no value.
    Absent,
    Bool(bool),
    Int(i64),
    Uint(u64),
    Float(f64),
    Text(&'a str),
    Enum(Variant),
    Struct(&'a dyn Inspect),
    List(&'a dyn List),
    Matrix(Matrix<'a>),
}

/// The value of an ICD enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Variant {
    /// The ICD name, for example `GEODETIC`. `None` for an ordinal that this
    /// ICD revision reserves and does not define.
    pub name: Option<&'static str>,
    pub ordinal: u8,
}

impl Variant {
    pub fn of<E: IcdEnum>(value: E) -> Self {
        Self {
            name: value.icd_name(),
            ordinal: value.ordinal(),
        }
    }
}

/// The elements of an array field.
pub trait List: Sealed {
    fn len(&self) -> usize;

    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn get(&self, index: usize) -> Option<Value<'_>>;
}

impl<'a> dyn List + 'a {
    pub fn iter(&self) -> impl Iterator<Item = Value<'_>> {
        (0..self.len()).filter_map(|i| self.get(i))
    }
}

/// A square matrix of `float64`, in row-major order.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Matrix<'a> {
    dim: usize,
    values: &'a [f64],
}

impl<'a> Matrix<'a> {
    /// The count of rows, which is the count of columns.
    pub fn dim(&self) -> usize {
        self.dim
    }

    pub fn as_slice(&self) -> &'a [f64] {
        self.values
    }

    pub fn rows(&self) -> impl ExactSizeIterator<Item = &'a [f64]> {
        // `chunks_exact(0)` panics, and a matrix of order zero has no row.
        self.values.chunks_exact(self.dim.max(1))
    }
}

impl<'a> From<&'a SquareMatrix<f64>> for Matrix<'a> {
    fn from(matrix: &'a SquareMatrix<f64>) -> Self {
        Self {
            dim: matrix.dim(),
            values: matrix.as_slice(),
        }
    }
}

impl<'a, const N: usize> From<&'a [[f64; N]; N]> for Matrix<'a> {
    fn from(matrix: &'a [[f64; N]; N]) -> Self {
        Self {
            dim: N,
            values: matrix.as_flattened(),
        }
    }
}

/// One field of a value, from [`Inspect::entries`].
#[derive(Clone, Copy)]
pub struct Entry<'a> {
    pub field: &'static Field,
    pub value: Value<'a>,
    /// See [`Inspect::readings`].
    pub readings: &'static [Reading],
}

impl Entry<'_> {
    /// The unit of the field in this message: the unit an enum of the message
    /// gives it, or the ICD units string.
    pub fn units(&self) -> Option<&'static str> {
        self.reading(None).map(|r| r.units).or(self.field.units)
    }

    /// What the field is in this message, where an enum of the message
    /// defines it: `latitude` for `term1`.
    pub fn meaning(&self) -> Option<&'static str> {
        self.reading(None).map(|r| r.name)
    }

    /// The reading of the whole field with `None`, or of one element.
    pub fn reading(&self, index: Option<usize>) -> Option<&'static Reading> {
        self.readings.iter().find(|r| r.index == index)
    }
}

/// The iterator of [`Inspect::entries`].
#[derive(Clone)]
pub struct Entries<'a> {
    of: &'a dyn Inspect,
    next: usize,
}

impl<'a> Entries<'a> {
    pub(crate) fn new(of: &'a dyn Inspect) -> Self {
        Self { of, next: 0 }
    }
}

impl<'a> Iterator for Entries<'a> {
    type Item = Entry<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        let index = self.next;
        let field = self.of.fields().get(index)?;
        let value = self.of.value(index)?;
        self.next += 1;
        Some(Entry {
            field,
            value,
            readings: self.of.readings(index),
        })
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let left = self.of.fields().len().saturating_sub(self.next);
        (left, Some(left))
    }
}

impl ExactSizeIterator for Entries<'_> {}

/// A type that is an element of an array field. `aspn-gen` writes the
/// implementation for each struct.
pub(crate) trait Element {
    fn value(&self) -> Value<'_>;
}

macro_rules! elements {
    ($variant:ident($wide:ty): $($ty:ty),*) => {$(
        impl Element for $ty {
            fn value(&self) -> Value<'_> {
                Value::$variant(<$wide>::from(*self))
            }
        }
    )*};
}

elements!(Int(i64): i8, i16, i32, i64);
elements!(Uint(u64): u8, u16, u32, u64);
elements!(Float(f64): f32, f64);

impl Element for bool {
    fn value(&self) -> Value<'_> {
        Value::Bool(*self)
    }
}

impl Element for String {
    fn value(&self) -> Value<'_> {
        Value::Text(self)
    }
}

impl<T: Element> Sealed for Box<[T]> {}

impl<T: Element, const N: usize> Sealed for [T; N] {}

impl<T: Element> List for Box<[T]> {
    fn len(&self) -> usize {
        <[T]>::len(self)
    }

    fn get(&self, index: usize) -> Option<Value<'_>> {
        <[T]>::get(self, index).map(Element::value)
    }
}

impl<T: Element, const N: usize> List for [T; N] {
    fn len(&self) -> usize {
        N
    }

    fn get(&self, index: usize) -> Option<Value<'_>> {
        self.as_slice().get(index).map(Element::value)
    }
}
