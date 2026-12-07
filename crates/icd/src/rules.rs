//! The cross-field rules the ICD gives in prose.
//!
//! The YAML grammar has no place for them, so they are transcribed here by
//! hand, each beside the ICD sentence it comes from. [`Icd::load`] compares
//! every rule with the model, so a rule on a field the ICD no longer has stops
//! the load.
//!
//! The table has a rule for a sentence that limits the values of the fields
//! of one definition: a `shall`, a `must`, a `may be` with a list of values,
//! an `only valid if`, and the count of covariance terms. A sentence that
//! describes a definition has no rule, and neither does one between two
//! messages.

use crate::error::Error;
use crate::lowering::{self, Elem, Kind, Shape};
use crate::model::{Def, FieldKind, Icd};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Rule {
    /// The count `extent` is the number of covariance terms the present
    /// optional fields contribute.
    PresentTerms {
        extent: &'static str,
        components: &'static [Component],
    },
    /// The count `extent` is from `min` to `max`.
    ExtentRange {
        extent: &'static str,
        min: u64,
        max: u64,
    },
    /// The optional `needs` is present where the optional `field` is.
    Requires {
        field: &'static str,
        needs: &'static str,
    },
    /// The unsigned `field` is `max` or less.
    Max { field: &'static str, max: u64 },
    /// The magnitude of the signed `field` is less than `bound`.
    MagnitudeBelow { field: &'static str, bound: u64 },
    /// The signed fields `a` and `b` are not one above zero and one below.
    SameSign { a: &'static str, b: &'static str },
    /// The enum `field` is not `variant` where `flag & mask` is set.
    VariantNeedsFlagClear {
        field: &'static str,
        variant: &'static str,
        flag: &'static str,
        mask: u64,
    },
    /// The enum `model` is `none`, and the array `params` is empty.
    NoModelNoParams {
        model: &'static str,
        none: &'static str,
        params: &'static str,
    },
}

/// An optional field and the number of covariance terms it contributes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Component {
    pub field: &'static str,
    pub terms: usize,
}

const fn one(field: &'static str) -> Component {
    Component { field, terms: 1 }
}

const fn requires(field: &'static str, needs: &'static str) -> Rule {
    Rule::Requires { field, needs }
}

/// "NONE: No additional error model provided (num_error_model_params = 0)."
/// Every definition with an error model has the sentence.
const NO_MODEL_NO_PARAMS: Rule = Rule::NoModelNoParams {
    model: "error_model",
    none: "NONE",
    params: "error_model_params",
};

/// "Must be less than 1e9." "It is mandated to make timediff_nsec and
/// time_diff_attosec the same sign".
const TIME_DIFFERENCE: &[Rule] = &[
    Rule::MagnitudeBelow {
        field: "time_diff_attosec",
        bound: 1_000_000_000,
    },
    Rule::SameSign {
        a: "time_diff_nsec",
        b: "time_diff_attosec",
    },
];

const TABLE: &[(&str, &[Rule])] = &[
    (
        // "Dimension of measurement provided." "In the case of nulled
        // position components, the corresponding error covariance terms are
        // omitted."
        "measurement_position",
        &[Rule::PresentTerms {
            extent: "num_meas",
            components: &[one("term1"), one("term2"), one("term3")],
        }],
    ),
    (
        // "Dimension of measurement provided." "Each direction is optional."
        "measurement_delta_position",
        &[Rule::PresentTerms {
            extent: "num_meas",
            components: &[one("term1"), one("term2"), one("term3")],
        }],
    ),
    (
        // "Dimension of measurement provided." "May be one, two, or three
        // dimensional."
        "measurement_velocity",
        &[
            Rule::PresentTerms {
                extent: "num_meas",
                components: &[one("x"), one("y"), one("z")],
            },
            Rule::ExtentRange {
                extent: "num_meas",
                min: 1,
                max: 3,
            },
        ],
    ),
    (
        // "Dimension of measurement provided. May be 1, 2, or 3."
        "measurement_magnetic_field",
        &[
            Rule::PresentTerms {
                extent: "num_meas",
                components: &[
                    one("x_field_strength"),
                    one("y_field_strength"),
                    one("z_field_strength"),
                ],
            },
            Rule::ExtentRange {
                extent: "num_meas",
                min: 1,
                max: 3,
            },
        ],
    ),
    (
        // "In the case of nulled position, velocity, or attitude, the
        // corresponding error covariance terms are omitted." "Attitude is
        // optional, but if included, must be 3 dimensional": a quaternion
        // contributes the three tilt terms.
        "measurement_position_velocity_attitude",
        &[Rule::PresentTerms {
            extent: "num_meas",
            components: &[
                one("p1"),
                one("p2"),
                one("p3"),
                one("v1"),
                one("v2"),
                one("v3"),
                Component {
                    field: "quaternion",
                    terms: 3,
                },
            ],
        }],
    ),
    ("measurement_time_difference", TIME_DIFFERENCE),
    ("measurement_time_frequency_difference", TIME_DIFFERENCE),
    (
        // "Dimension of measurement for which this metadata is applicable. May
        // be 1, 2, or 3." "Optional, but if provided, b must also be
        // provided." "Optional, but if provided, K must also be provided."
        "metadata_magnetic_field",
        &[
            Rule::ExtentRange {
                extent: "num_meas",
                min: 1,
                max: 3,
            },
            requires("K", "b"),
            requires("b", "K"),
        ],
    ),
    (
        // "Orientation error covariance shall be provided if orientation is
        // provided."
        "type_mounting",
        &[requires(
            "orientation_quaternion",
            "orientation_tilt_error_covariance",
        )],
    ),
    (
        // "0 = no information included (unknown point) 1 = id included
        // (corresponded point) 2 = position included (known point) 3 = id and
        // position included". "NONE: No reference frame. This is only valid if
        // position is not included (included_terms is 0 or 1)." "In the case
        // of nulled position components, the corresponding error covariance
        // terms are omitted."
        "type_remote_point",
        &[
            Rule::Max {
                field: "included_terms",
                max: 3,
            },
            Rule::VariantNeedsFlagClear {
                field: "position_reference_frame",
                variant: "NONE",
                flag: "included_terms",
                mask: 2,
            },
            Rule::PresentTerms {
                extent: "num_position_components",
                components: &[one("position1"), one("position2"), one("position3")],
            },
        ],
    ),
    (
        // "This value must be provided if the pseudorange measurement is
        // provided." The rate and the carrier phase have the same sentence.
        "type_satnav_obs",
        &[
            requires("pseudorange", "pseudorange_variance"),
            requires("pseudorange_rate", "pseudorange_rate_variance"),
            requires("carrier_phase", "carrier_phase_variance"),
        ],
    ),
];

/// The rules on one definition: the transcribed ones, then the one every
/// error model gives.
pub fn rules(def: &Def) -> Vec<Rule> {
    let mut rules: Vec<Rule> = TABLE
        .iter()
        .find(|(name, _)| *name == def.name)
        .map(|(_, rules)| rules.to_vec())
        .unwrap_or_default();
    if has_none_model(def) {
        rules.push(NO_MODEL_NO_PARAMS);
    }
    rules
}

fn has_none_model(def: &Def) -> bool {
    let Rule::NoModelNoParams {
        model,
        none,
        params,
    } = NO_MODEL_NO_PARAMS
    else {
        return false;
    };
    let has_none = def.field(model).is_some_and(|f| match &f.kind {
        FieldKind::Enum { variants, .. } => variants.iter().any(|v| v.name == none),
        FieldKind::Typed(_) => false,
    });
    has_none && def.field(params).is_some()
}

pub(crate) fn check(icd: &Icd) -> Result<(), Error> {
    for (name, rules) in TABLE {
        let def = icd.def(name).ok_or_else(|| {
            Error::invalid("a prose rule is on this definition, and the ICD does not have it.")
                .in_def(name)
        })?;
        let lowered = lowering::lower(def)?;
        for rule in *rules {
            check_rule(&lowered, rule).map_err(|e| e.in_def(name))?;
        }
    }
    Ok(())
}

fn check_rule(lowered: &lowering::Lowered<'_>, rule: &Rule) -> Result<(), Error> {
    let missing = |field: &str, what: &str| {
        Error::invalid(format!("a prose rule needs this field to be {what}.")).in_field(field)
    };
    let optional = |field: &str| match lowered.field(field).map(|f| &f.kind) {
        Some(Kind::Value { optional: true, .. }) => Ok(()),
        _ => Err(missing(field, "optional")),
    };
    let integer = |field: &str| match lowered.field(field).map(|f| &f.kind) {
        Some(
            Kind::Value {
                elem: Elem::Uint(_),
                shape: Shape::Scalar,
                optional: false,
            }
            | Kind::Extent(_),
        ) => Ok(()),
        _ => Err(missing(field, "an unsigned scalar")),
    };
    let signed = |field: &str| match lowered.field(field).map(|f| &f.kind) {
        Some(Kind::Value {
            elem: Elem::Int(_),
            shape: Shape::Scalar,
            optional: false,
        }) => Ok(()),
        _ => Err(missing(field, "a signed scalar")),
    };
    let extent = |field: &str| match lowered.extent(field) {
        Some(_) => Ok(()),
        None => Err(missing(field, "an array count")),
    };

    match rule {
        Rule::PresentTerms {
            extent: count,
            components,
        } => {
            extent(count)?;
            components.iter().try_for_each(|c| optional(c.field))
        }
        Rule::ExtentRange { extent: count, .. } => extent(count),
        Rule::Requires { field, needs } => {
            optional(field)?;
            optional(needs)
        }
        Rule::Max { field, .. } => integer(field),
        Rule::MagnitudeBelow { field, .. } => signed(field),
        Rule::SameSign { a, b } => {
            signed(a)?;
            signed(b)
        }
        Rule::VariantNeedsFlagClear {
            field,
            variant,
            flag,
            ..
        } => {
            integer(flag)?;
            match lowered.field(field).map(|f| &f.kind) {
                Some(Kind::Value {
                    elem: Elem::Enum { variants, .. },
                    ..
                }) if variants.iter().any(|v| v.name == *variant) => Ok(()),
                _ => Err(missing(field, &format!("an enum with `{variant}`"))),
            }
        }
        Rule::NoModelNoParams { .. } => Ok(()),
    }
}
