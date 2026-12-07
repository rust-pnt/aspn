//! How an enum variant gives units to the fields beside it.
//!
//! 62 ICD fields have `units: various`, and the variant of a sibling enum
//! gives the unit in its description. Each [`Reading`] here is one variant
//! and the fields it defines, transcribed by hand from that description.
//! [`Icd::load`](crate::Icd::load) compares the table with the model.
//!
//! A covariance, a variance and `error_model_params` have no entry: their
//! terms have more than one unit.

use crate::error::Error;
use crate::lowering::{self, Elem, Kind, Shape};
use crate::model::{Def, Icd};

/// One enum variant, and the fields it gives a name and a unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reading {
    /// The enum field, for example `reference_frame`.
    pub discriminant: &'static str,
    /// The ICD variant name, for example `GEODETIC`.
    pub variant: &'static str,
    pub terms: &'static [Term],
}

/// One field, or one element of a fixed array, under one variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Term {
    pub field: &'static str,
    /// The element, where the variant gives the elements of an array
    /// different names.
    pub index: Option<usize>,
    /// What the variant defines the field as, for example `latitude`.
    pub name: &'static str,
    /// The unit, in the ICD's own notation: `m`, `rad`, `m/s`, `rad/s`,
    /// `m/s^2`, or `m/m` for a ratio.
    pub units: &'static str,
}

const fn term(field: &'static str, name: &'static str, units: &'static str) -> Term {
    Term {
        field,
        index: None,
        name,
        units,
    }
}

const fn element(
    field: &'static str,
    index: usize,
    name: &'static str,
    units: &'static str,
) -> Term {
    Term {
        field,
        index: Some(index),
        name,
        units,
    }
}

const fn reading(
    discriminant: &'static str,
    variant: &'static str,
    terms: &'static [Term],
) -> Reading {
    Reading {
        discriminant,
        variant,
        terms,
    }
}

const TABLE: &[(&str, &[Reading])] = &[
    (
        // "term1, term2, and term3 are the x, y, and z components of ECI
        // position in meters". "term1 as geodetic latitude in radians, term2
        // as longitude in radians, and term3 as geodetic altitude ... in
        // meters".
        "measurement_position",
        &[
            reading(
                "reference_frame",
                "ECI",
                &[
                    term("term1", "x", "m"),
                    term("term2", "y", "m"),
                    term("term3", "z", "m"),
                ],
            ),
            reading(
                "reference_frame",
                "GEODETIC",
                &[
                    term("term1", "latitude", "rad"),
                    term("term2", "longitude", "rad"),
                    term("term3", "altitude", "m"),
                ],
            ),
        ],
    ),
    (
        // "p1, p2, and p3 are the x, y, and z components of ECI position in
        // meters". "p1 is the geodetic latitude in radians, p2 is the
        // longitude in radians, and p3 is the geodetic altitude ... in
        // meters". The YAML gives p1 and p2 `rad` for both frames.
        "measurement_position_attitude",
        &[
            reading(
                "reference_frame",
                "ECI",
                &[
                    term("p1", "x", "m"),
                    term("p2", "y", "m"),
                    term("p3", "z", "m"),
                ],
            ),
            reading(
                "reference_frame",
                "GEODETIC",
                &[
                    term("p1", "latitude", "rad"),
                    term("p2", "longitude", "rad"),
                    term("p3", "altitude", "m"),
                ],
            ),
        ],
    ),
    (
        // The same positions, and "v1, v2, and v3 are the x, y, and z
        // components of velocity with respect to the ECi frame in m/s", "v1 is
        // the north velocity component in m/s, v2 is the east velocity
        // component in m/s, and v3 is the down velocity component in m/s".
        "measurement_position_velocity_attitude",
        &[
            reading(
                "reference_frame",
                "ECI",
                &[
                    term("p1", "x", "m"),
                    term("p2", "y", "m"),
                    term("p3", "z", "m"),
                    term("v1", "velocity_x", "m/s"),
                    term("v2", "velocity_y", "m/s"),
                    term("v3", "velocity_z", "m/s"),
                ],
            ),
            reading(
                "reference_frame",
                "GEODETIC",
                &[
                    term("p1", "latitude", "rad"),
                    term("p2", "longitude", "rad"),
                    term("p3", "altitude", "m"),
                    term("v1", "velocity_north", "m/s"),
                    term("v2", "velocity_east", "m/s"),
                    term("v3", "velocity_down", "m/s"),
                ],
            ),
        ],
    ),
    (
        // "Specific force integrated over last measurement period expressed as
        // delta_v array in m/s. Angular rate integrated over last measurement
        // period expressed as delta_theta array in radians." "Specific force
        // is sampled expressed as an array in m/s/s. Angular rate is sampled
        // and expressed as an array in rad/s."
        "measurement_IMU",
        &[
            reading(
                "IMU_type",
                "INTEGRATED",
                &[
                    term("meas_accel", "delta_v", "m/s"),
                    term("meas_gyro", "delta_theta", "rad"),
                ],
            ),
            reading(
                "IMU_type",
                "SAMPLED",
                &[
                    term("meas_accel", "specific_force", "m/s^2"),
                    term("meas_gyro", "angular_rate", "rad/s"),
                ],
            ),
        ],
    ),
    (
        // "Angular rate integrated over last measurement period expressed in
        // radians." "Angular rate is sampled and expressed in rad/s."
        "measurement_angular_velocity",
        &[
            reading(
                "IMU_type",
                "INTEGRATED",
                &[term("meas", "delta_theta", "rad")],
            ),
            reading(
                "IMU_type",
                "SAMPLED",
                &[term("meas", "angular_rate", "rad/s")],
            ),
        ],
    ),
    (
        // "expressed as delta rotation in radians". "sampled expressed in
        // rad/s".
        "measurement_angular_velocity_1d",
        &[
            reading(
                "sensor_type",
                "INTEGRATED",
                &[term("obs", "delta_theta", "rad")],
            ),
            reading(
                "sensor_type",
                "SAMPLED",
                &[term("obs", "angular_rate", "rad/s")],
            ),
        ],
    ),
    (
        // "expressed as delta velocity in m/s". "sampled expressed in m/s/s".
        "measurement_specific_force_1d",
        &[
            reading(
                "sensor_type",
                "INTEGRATED",
                &[term("obs", "delta_v", "m/s")],
            ),
            reading(
                "sensor_type",
                "SAMPLED",
                &[term("obs", "specific_force", "m/s^2")],
            ),
        ],
    ),
    (
        // "position1 as geodetic latitude in radians, position2 as longitude
        // in radians, and position3 as geodetic altitude ... in meters".
        "type_remote_point",
        &[reading(
            "position_reference_frame",
            "GEODETIC",
            &[
                term("position1", "latitude", "rad"),
                term("position2", "longitude", "rad"),
                term("position3", "altitude", "m"),
            ],
        )],
    ),
    (
        // "Azimuth (first component of obs) ... Elevation (second component of
        // obs) ... Units for the observation are in rad". "components y and z
        // of the sensor frame normalized by the boresight distance ... m/m".
        // "normalized by the range to the point ... m/m". `PIXEL` is in
        // pixels, which is no unit of a quantity.
        "type_direction_3d_to_point",
        &[
            reading(
                "reference_frame",
                "AZ_EL",
                &[
                    element("obs", 0, "azimuth", "rad"),
                    element("obs", 1, "elevation", "rad"),
                ],
            ),
            reading(
                "reference_frame",
                "NORMALIZED_IMAGE",
                &[element("obs", 0, "y", "m/m"), element("obs", 1, "z", "m/m")],
            ),
            reading(
                "reference_frame",
                "SINE_SPACE",
                &[element("obs", 0, "y", "m/m"), element("obs", 1, "z", "m/m")],
            ),
        ],
    ),
];

/// The readings of one definition. Empty where no enum of the definition
/// gives a field its unit.
pub fn readings(def: &Def) -> &'static [Reading] {
    TABLE
        .iter()
        .find(|(name, _)| *name == def.name)
        .map_or(&[], |(_, readings)| readings)
}

pub(crate) fn check(icd: &Icd) -> Result<(), Error> {
    for (name, readings) in TABLE {
        let def = icd.def(name).ok_or_else(|| {
            Error::invalid("a reading is on this definition, and the ICD does not have it.")
                .in_def(name)
        })?;
        let lowered = lowering::lower(def)?;
        for reading in *readings {
            check_reading(&lowered, reading).map_err(|e| e.in_def(name))?;
        }
    }
    Ok(())
}

fn check_reading(lowered: &lowering::Lowered<'_>, reading: &Reading) -> Result<(), Error> {
    let wrong = |field: &str, what: String| {
        Error::invalid(format!("a reading needs this field to be {what}.")).in_field(field)
    };

    match lowered.field(reading.discriminant).map(|f| &f.kind) {
        Some(Kind::Value {
            elem: Elem::Enum { variants, .. },
            ..
        }) if variants.iter().any(|v| v.name == reading.variant) => {}
        _ => {
            return Err(wrong(
                reading.discriminant,
                format!("an enum with `{}`", reading.variant),
            ));
        }
    }

    for term in reading.terms {
        let shape = match lowered.field(term.field).map(|f| &f.kind) {
            Some(Kind::Value {
                elem: Elem::Float(64),
                shape,
                ..
            }) => *shape,
            _ => return Err(wrong(term.field, String::from("a `float64`"))),
        };
        let fits = match (shape, term.index) {
            (Shape::Scalar | Shape::Fixed(_), None) => true,
            (Shape::Fixed(n), Some(index)) => index < n,
            _ => false,
        };
        if !fits {
            return Err(wrong(
                term.field,
                String::from("a scalar, or a fixed array as long as the reading"),
            ));
        }
    }
    Ok(())
}
