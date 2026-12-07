use alloc::boxed::Box;
use core::fmt;

/// A rule a value breaks.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ValidationError {
    /// Two fields with one ICD count have different lengths.
    ExtentMismatch {
        def: &'static str,
        extent: &'static str,
        /// The field that set the length.
        first: &'static str,
        expected: usize,
        /// The field with a different one.
        field: &'static str,
        found: usize,
    },
    /// An array is longer than the largest value of its ICD count type.
    ExtentOverflow {
        def: &'static str,
        extent: &'static str,
        len: usize,
        max: u64,
    },
    /// A count is outside the range the ICD gives it.
    ExtentRange {
        def: &'static str,
        extent: &'static str,
        found: usize,
        min: u64,
        max: u64,
    },
    /// A covariance does not have one term for each component that is
    /// present. The ICD omits the terms of a missing component.
    TermCount {
        def: &'static str,
        extent: &'static str,
        /// The terms the present components contribute.
        present: usize,
        found: usize,
    },
    /// A field is present, and a field the ICD requires with it is missing.
    Requires {
        def: &'static str,
        field: &'static str,
        needs: &'static str,
    },
    /// An integer is above the largest value the ICD defines for it.
    AboveMax {
        def: &'static str,
        field: &'static str,
        found: u64,
        max: u64,
    },
    /// The magnitude of an integer is not below the bound the ICD gives it.
    MagnitudeNotBelow {
        def: &'static str,
        field: &'static str,
        found: i64,
        bound: u64,
    },
    /// One of two integers the ICD gives one sign is above zero, and the other
    /// is below.
    SignMismatch {
        def: &'static str,
        a: &'static str,
        b: &'static str,
    },
    /// An enum has a variant the ICD allows only while a flag is clear.
    VariantWithFlag {
        def: &'static str,
        field: &'static str,
        variant: &'static str,
        flag: &'static str,
    },
    /// The error model is `NONE`, and it has parameters.
    ParamsWithoutModel { def: &'static str, found: usize },
    /// A nested value breaks a rule.
    Nested {
        def: &'static str,
        field: &'static str,
        /// The index, where the nested value is in an array.
        index: Option<usize>,
        source: Box<ValidationError>,
    },
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ExtentMismatch {
                def,
                extent,
                first,
                expected,
                field,
                found,
            } if first == extent => write!(
                f,
                "{def}: `{field}` has length {found} and the count `{extent}` is {expected}. \
                 Set the count to the length."
            ),
            Self::ExtentMismatch {
                def,
                first,
                expected,
                field,
                found,
                ..
            } => write!(
                f,
                "{def}: `{field}` has length {found} and `{first}` has {expected}. Give both \
                 one length."
            ),
            Self::ExtentOverflow {
                def,
                extent,
                len,
                max,
            } => write!(
                f,
                "{def}: the length {len} is above {max}, the largest value of `{extent}`. \
                 Send {max} elements or fewer."
            ),
            Self::ExtentRange {
                def,
                extent,
                found,
                min,
                max,
            } => write!(
                f,
                "{def}: `{extent}` is {found}. The ICD allows {min} to {max}."
            ),
            Self::TermCount {
                def,
                extent,
                present,
                found,
            } => write!(
                f,
                "{def}: `{extent}` is {found} and the present components have {present} \
                 terms. Give the covariance order {present}."
            ),
            Self::Requires { def, field, needs } => write!(
                f,
                "{def}: `{field}` is present and `{needs}` is missing. Give `{needs}` too."
            ),
            Self::AboveMax {
                def,
                field,
                found,
                max,
            } => write!(
                f,
                "{def}: `{field}` is {found}. The ICD defines 0 to {max}."
            ),
            Self::MagnitudeNotBelow {
                def,
                field,
                found,
                bound,
            } => write!(
                f,
                "{def}: `{field}` is {found}. Give a magnitude below {bound}."
            ),
            Self::SignMismatch { def, a, b } => write!(
                f,
                "{def}: `{a}` and `{b}` have different signs. Give both one sign."
            ),
            Self::VariantWithFlag {
                def,
                field,
                variant,
                flag,
            } => write!(
                f,
                "{def}: `{field}` is `{variant}`, which the ICD allows only where `{flag}` \
                 does not include the fields. Give the frame of the fields."
            ),
            Self::ParamsWithoutModel { def, found } => write!(
                f,
                "{def}: the error model is `NONE` and it has {found} parameters. Send no \
                 parameters."
            ),
            Self::Nested {
                def,
                field,
                index,
                source,
            } => match index {
                Some(i) => write!(f, "{def}.{field}[{i}]: {source}"),
                None => write!(f, "{def}.{field}: {source}"),
            },
        }
    }
}

impl core::error::Error for ValidationError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Nested { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// Examine the ICD rules between the fields of a value.
///
/// Every field of a generated type is public, so a value made by hand can
/// break a rule. `aspn-lcm` runs this on encode and on decode.
pub trait Validate {
    fn validate(&self) -> Result<(), ValidationError>;
}

/// The one length of the arrays with one ICD count. Each entry is an array
/// and its length, or `None` where the array is missing. With no array
/// present the length is zero.
pub(crate) fn agreed(
    def: &'static str,
    extent: &'static str,
    lens: &[(&'static str, Option<usize>)],
) -> Result<usize, ValidationError> {
    let mut present = lens
        .iter()
        .filter_map(|(field, len)| Some((*field, (*len)?)));
    let Some((first, expected)) = present.next() else {
        return Ok(0);
    };
    match present.find(|(_, len)| *len != expected) {
        None => Ok(expected),
        Some((field, found)) => Err(ValidationError::ExtentMismatch {
            def,
            extent,
            first,
            expected,
            field,
            found,
        }),
    }
}

pub(crate) fn fits(
    def: &'static str,
    extent: &'static str,
    len: usize,
    max: u64,
) -> Result<(), ValidationError> {
    if len as u64 > max {
        return Err(ValidationError::ExtentOverflow {
            def,
            extent,
            len,
            max,
        });
    }
    Ok(())
}

pub(crate) fn in_range(
    def: &'static str,
    extent: &'static str,
    found: usize,
    min: u64,
    max: u64,
) -> Result<(), ValidationError> {
    if (min..=max).contains(&(found as u64)) {
        return Ok(());
    }
    Err(ValidationError::ExtentRange {
        def,
        extent,
        found,
        min,
        max,
    })
}

pub(crate) fn term_count(
    def: &'static str,
    extent: &'static str,
    present: usize,
    found: usize,
) -> Result<(), ValidationError> {
    if present == found {
        return Ok(());
    }
    Err(ValidationError::TermCount {
        def,
        extent,
        present,
        found,
    })
}

pub(crate) fn requires(
    def: &'static str,
    field: &'static str,
    needs: &'static str,
    present: bool,
    needs_present: bool,
) -> Result<(), ValidationError> {
    if present && !needs_present {
        return Err(ValidationError::Requires { def, field, needs });
    }
    Ok(())
}

pub(crate) fn at_most(
    def: &'static str,
    field: &'static str,
    found: u64,
    max: u64,
) -> Result<(), ValidationError> {
    if found <= max {
        return Ok(());
    }
    Err(ValidationError::AboveMax {
        def,
        field,
        found,
        max,
    })
}

pub(crate) fn magnitude_below(
    def: &'static str,
    field: &'static str,
    found: i64,
    bound: u64,
) -> Result<(), ValidationError> {
    if found.unsigned_abs() < bound {
        return Ok(());
    }
    Err(ValidationError::MagnitudeNotBelow {
        def,
        field,
        found,
        bound,
    })
}

/// Zero has the sign of the other value.
pub(crate) fn same_sign(
    def: &'static str,
    a: &'static str,
    b: &'static str,
    left: i64,
    right: i64,
) -> Result<(), ValidationError> {
    if left.signum() * right.signum() < 0 {
        return Err(ValidationError::SignMismatch { def, a, b });
    }
    Ok(())
}

pub(crate) fn variant_needs_clear(
    def: &'static str,
    field: &'static str,
    variant: &'static str,
    flag: &'static str,
    is_variant: bool,
    set: bool,
) -> Result<(), ValidationError> {
    if is_variant && set {
        return Err(ValidationError::VariantWithFlag {
            def,
            field,
            variant,
            flag,
        });
    }
    Ok(())
}

pub(crate) fn no_model_no_params(
    def: &'static str,
    is_none: bool,
    params: usize,
) -> Result<(), ValidationError> {
    if is_none && params != 0 {
        return Err(ValidationError::ParamsWithoutModel { def, found: params });
    }
    Ok(())
}

pub(crate) fn nested(
    def: &'static str,
    field: &'static str,
    index: Option<usize>,
) -> impl Fn(ValidationError) -> ValidationError {
    move |source| ValidationError::Nested {
        def,
        field,
        index,
        source: Box::new(source),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;

    #[test]
    fn arrays_of_one_length_agree() {
        assert_eq!(agreed("d", "n", &[("a", Some(3)), ("b", Some(3))]), Ok(3));
        assert_eq!(agreed("d", "n", &[("a", None), ("b", Some(2))]), Ok(2));
        assert_eq!(agreed("d", "n", &[("a", None), ("b", None)]), Ok(0));
        assert_eq!(agreed("d", "n", &[]), Ok(0));
    }

    #[test]
    fn a_mismatch_gives_both_fields() {
        let err = agreed("d", "n", &[("a", Some(3)), ("b", None), ("c", Some(2))]).unwrap_err();
        assert_eq!(
            err,
            ValidationError::ExtentMismatch {
                def: "d",
                extent: "n",
                first: "a",
                expected: 3,
                field: "c",
                found: 2,
            }
        );
        let msg = format!("{err}");
        assert!(msg.contains("`a`") && msg.contains("`c`"), "{msg}");
    }

    #[test]
    fn a_kept_count_is_the_first_length() {
        let err = agreed("d", "num_meas", &[("num_meas", Some(2)), ("K", Some(3))]).unwrap_err();
        assert_eq!(
            format!("{err}"),
            "d: `K` has length 3 and the count `num_meas` is 2. Set the count to the length."
        );
    }

    #[test]
    fn an_overflow_is_against_the_count_width() {
        let err = fits("measurement_position", "num_integrity", 300, u8::MAX as u64).unwrap_err();
        assert!(matches!(
            err,
            ValidationError::ExtentOverflow { len: 300, .. }
        ));
        assert!(fits("d", "n", 255, u8::MAX as u64).is_ok());
    }

    #[test]
    fn a_requirement_has_one_direction() {
        assert!(requires("d", "K", "b", true, true).is_ok());
        assert!(requires("d", "K", "b", false, true).is_ok());
        assert!(requires("d", "K", "b", false, false).is_ok());
        assert_eq!(
            requires("d", "K", "b", true, false),
            Err(ValidationError::Requires {
                def: "d",
                field: "K",
                needs: "b"
            })
        );
    }

    #[test]
    fn a_magnitude_is_below_its_bound() {
        assert!(magnitude_below("d", "f", 999_999_999, 1_000_000_000).is_ok());
        assert!(magnitude_below("d", "f", -999_999_999, 1_000_000_000).is_ok());
        assert!(magnitude_below("d", "f", 1_000_000_000, 1_000_000_000).is_err());
        assert!(magnitude_below("d", "f", i64::MIN, 1_000_000_000).is_err());
    }

    #[test]
    fn zero_has_either_sign() {
        assert!(same_sign("d", "a", "b", 5, 7).is_ok());
        assert!(same_sign("d", "a", "b", -5, -7).is_ok());
        assert!(same_sign("d", "a", "b", 0, -7).is_ok());
        assert!(same_sign("d", "a", "b", 5, 0).is_ok());
        assert!(same_sign("d", "a", "b", 5, -7).is_err());
        assert!(same_sign("d", "a", "b", i64::MIN, i64::MAX).is_err());
    }

    #[test]
    fn a_nested_error_gives_a_path() {
        let inner = ValidationError::ExtentOverflow {
            def: "type_integrity",
            extent: "n",
            len: 9,
            max: 8,
        };
        let outer = nested("measurement_position", "integrity", Some(2))(inner);
        assert!(format!("{outer}").starts_with("measurement_position.integrity[2]: "));
    }
}
