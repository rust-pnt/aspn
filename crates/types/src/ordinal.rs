use core::fmt;
use core::hash::Hash;

/// An ordinal inside the range an ICD enum reserves, with no variant in this
/// ICD revision.
///
/// Only `from_ordinal` on a generated enum makes one, so an `Unrecognized`
/// variant never has the ordinal of a defined variant, and two values of an
/// enum are equal exactly when their ordinals are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct UnknownOrdinal(u8);

impl UnknownOrdinal {
    pub(crate) const fn new(ordinal: u8) -> Self {
        Self(ordinal)
    }

    pub const fn get(self) -> u8 {
        self.0
    }
}

/// An ordinal outside the range an ICD enum reserves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct UnreservedOrdinal {
    pub ordinal: u8,
    /// The count of ordinals the ICD reserves for the field.
    pub reserved: u16,
}

impl fmt::Display for UnreservedOrdinal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "the ordinal is {} and the ICD reserves {} for the field. Give an ordinal below {}.",
            self.ordinal, self.reserved, self.reserved
        )
    }
}

impl core::error::Error for UnreservedOrdinal {}

/// Only this crate implements [`IcdEnum`].
pub trait Sealed {}

/// An enum an ICD field declares. `aspn-gen` writes the implementations.
///
/// Each enum has the same items as inherent `const` items. The order of two
/// values is the order of their ordinals.
pub trait IcdEnum:
    Copy + Eq + Ord + Hash + fmt::Debug + fmt::Display + Into<u8> + TryFrom<u8> + Sealed + 'static
{
    /// The count of ordinals the ICD reserves for the field.
    const RESERVED: u16;

    /// The variants this ICD revision defines, in the order of the ICD.
    const VARIANTS: &'static [Self];

    /// The value for an ordinal. `None` for an ordinal outside the range the
    /// ICD reserves.
    fn from_ordinal(ordinal: u8) -> Option<Self>;

    fn ordinal(self) -> u8;

    /// The ICD name of the variant, for example `GEODETIC`. `None` for an
    /// ordinal this revision does not define.
    fn icd_name(self) -> Option<&'static str>;
}

/// The ICD name, or the ordinal where this revision has no name for it.
pub(crate) fn display<E: IcdEnum>(value: E, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    match value.icd_name() {
        Some(name) => f.write_str(name),
        None => write!(f, "{}", value.ordinal()),
    }
}

pub(crate) fn try_from<E: IcdEnum>(ordinal: u8) -> Result<E, UnreservedOrdinal> {
    E::from_ordinal(ordinal).ok_or(UnreservedOrdinal {
        ordinal,
        reserved: E::RESERVED,
    })
}
