//! Each prose rule, against a value that keeps it and a value that breaks it.
//!
//! The values here are written by hand from the ICD, with no use of the
//! `aspn_icd::rules` table. A rule that changes in the table, or that the
//! generator stops writing a check for, fails a test here.

use std::path::PathBuf;

use aspn::*;
use aspn_icd::Icd;
use aspn_icd::rules::{self, Component, Rule};

/// One rule of one definition, with the error a value that breaks it gives.
struct Example {
    def: &'static str,
    rule: Rule,
    keeps: fn() -> Result<(), ValidationError>,
    breaks: fn() -> Result<(), ValidationError>,
    error: fn(&ValidationError) -> bool,
}

const fn one(field: &'static str) -> Component {
    Component { field, terms: 1 }
}

fn header() -> TypeHeader {
    TypeHeader {
        vendor_id: 0,
        device_id: 0,
        context_id: 0,
        sequence_id: 0,
    }
}

fn timestamp() -> TypeTimestamp {
    TypeTimestamp { elapsed_nsec: 0 }
}

fn position(terms: [Option<f64>; 3], order: usize) -> MeasurementPosition {
    MeasurementPosition {
        header: header(),
        time_of_validity: timestamp(),
        reference_frame: MeasurementPositionReferenceFrame::Geodetic,
        term1: terms[0],
        term2: terms[1],
        term3: terms[2],
        covariance: SquareMatrix::zeros(order),
        error_model: MeasurementPositionErrorModel::None,
        error_model_params: Box::new([]),
        integrity: Box::new([]),
    }
}

fn delta_position(terms: [Option<f64>; 3], order: usize) -> MeasurementDeltaPosition {
    MeasurementDeltaPosition {
        header: header(),
        time_of_validity: timestamp(),
        reference_frame: MeasurementDeltaPositionReferenceFrame::Ned,
        delta_t: 1.0,
        term1: terms[0],
        term2: terms[1],
        term3: terms[2],
        covariance: SquareMatrix::zeros(order),
        error_model: MeasurementDeltaPositionErrorModel::None,
        error_model_params: Box::new([]),
        integrity: Box::new([]),
    }
}

fn velocity(terms: [Option<f64>; 3], order: usize) -> MeasurementVelocity {
    MeasurementVelocity {
        header: header(),
        time_of_validity: timestamp(),
        reference_frame: MeasurementVelocityReferenceFrame::from_ordinal(0).unwrap(),
        x: terms[0],
        y: terms[1],
        z: terms[2],
        covariance: SquareMatrix::zeros(order),
        error_model: MeasurementVelocityErrorModel::None,
        error_model_params: Box::new([]),
        integrity: Box::new([]),
    }
}

fn magnetic_field(terms: [Option<f64>; 3], order: usize) -> MeasurementMagneticField {
    MeasurementMagneticField {
        header: header(),
        time_of_validity: timestamp(),
        x_field_strength: terms[0],
        y_field_strength: terms[1],
        z_field_strength: terms[2],
        covariance: SquareMatrix::zeros(order),
        error_model: MeasurementMagneticFieldErrorModel::None,
        error_model_params: Box::new([]),
        integrity: Box::new([]),
    }
}

/// Two positions, and an attitude where `quaternion` is true.
fn pva(quaternion: bool, order: usize) -> MeasurementPositionVelocityAttitude {
    MeasurementPositionVelocityAttitude {
        header: header(),
        time_of_validity: timestamp(),
        reference_frame: MeasurementPositionVelocityAttitudeReferenceFrame::Geodetic,
        p1: Some(0.1),
        p2: Some(0.2),
        p3: None,
        v1: None,
        v2: None,
        v3: None,
        quaternion: quaternion.then_some([1.0, 0.0, 0.0, 0.0]),
        covariance: SquareMatrix::zeros(order),
        error_model: MeasurementPositionVelocityAttitudeErrorModel::None,
        error_model_params: Box::new([]),
        integrity: Box::new([]),
    }
}

fn time_difference(nsec: i64, attosec: i32) -> MeasurementTimeDifference {
    MeasurementTimeDifference {
        header: header(),
        time_of_validity: timestamp(),
        time_of_validity_attosec: 0,
        clock_id1: 0,
        clock_id2: 1,
        time_diff_nsec: nsec,
        time_diff_attosec: attosec,
        digits_of_precision: 9,
        variance: 1.0,
        error_model: MeasurementTimeDifferenceErrorModel::None,
        error_model_params: Box::new([]),
        integrity: Box::new([]),
    }
}

fn time_frequency_difference(nsec: i64, attosec: i32) -> MeasurementTimeFrequencyDifference {
    MeasurementTimeFrequencyDifference {
        header: header(),
        time_of_validity: timestamp(),
        time_of_validity_attosec: 0,
        clock_id1: 0,
        clock_id2: 1,
        time_diff_nsec: nsec,
        time_diff_attosec: attosec,
        digits_of_precision: 9,
        freq_diff: 0.0,
        covariance: [[1.0, 0.0], [0.0, 1.0]],
        error_model: MeasurementTimeFrequencyDifferenceErrorModel::None,
        error_model_params: Box::new([]),
        integrity: Box::new([]),
    }
}

fn mounting(quaternion: bool, covariance: bool) -> TypeMounting {
    TypeMounting {
        lever_arm: [0.0; 3],
        lever_arm_sigma: [0.0; 3],
        orientation_quaternion: quaternion.then_some([1.0, 0.0, 0.0, 0.0]),
        orientation_tilt_error_covariance: covariance.then_some([[0.0; 3]; 3]),
    }
}

fn magnetic_calibration(num_meas: u8, k: bool, b: bool) -> MetadataMagneticField {
    MetadataMagneticField {
        info: TypeMetadataheader {
            header: header(),
            sensor_description: String::new(),
            delta_t_nom: None,
            timestamp_clock_id: 0,
            digits_of_precision: 9,
        },
        time_of_validity: timestamp(),
        mounting: mounting(false, false),
        num_meas,
        K: k.then(|| SquareMatrix::zeros(num_meas.into())),
        b: b.then(|| vec![0.0; num_meas.into()].into_boxed_slice()),
    }
}

fn remote_point(
    included_terms: u8,
    frame: TypeRemotePointPositionReferenceFrame,
    order: usize,
) -> TypeRemotePoint {
    TypeRemotePoint {
        included_terms,
        id: 0,
        position_reference_frame: frame,
        position1: Some(0.1),
        position2: Some(0.2),
        position3: None,
        position_covariance: SquareMatrix::zeros(order),
    }
}

/// Each measurement with its variance, and then with the variance of
/// `without` missing.
fn satnav_obs(without: Option<&str>) -> TypeSatnavObs {
    let variance = |field: &str| (without != Some(field)).then_some(1.0);
    TypeSatnavObs {
        satellite_system: TypeSatnavSatelliteSystem {
            satellite_system: TypeSatnavSatelliteSystemSatelliteSystem::SysGps,
        },
        signal_descriptor: TypeSatnavSignalDescriptor {
            signal_descriptor: TypeSatnavSignalDescriptorSignalDescriptor::L1c,
        },
        prn: 1,
        frequency: 1_575_420_000.0,
        pseudorange: Some(22_000_000.0),
        pseudorange_variance: variance("pseudorange_variance"),
        pseudorange_rate_type: TypeSatnavObsPseudorangeRateType::PsrRateDoppler,
        pseudorange_rate: Some(-1234.5),
        pseudorange_rate_variance: variance("pseudorange_rate_variance"),
        carrier_phase: Some(115_000_000.0),
        carrier_phase_variance: variance("carrier_phase_variance"),
        c_n0: None,
        lock_count: 0,
        iono_correction_source: TypeSatnavObsIonoCorrectionSource::Unknown,
        iono_correction_applied: false,
        tropo_correction_applied: false,
        signal_bias_correction_applied: false,
        integrity: Box::new([]),
    }
}

const XYZ: [Option<f64>; 3] = [Some(1.0), Some(2.0), None];
const NONE: [Option<f64>; 3] = [None, None, None];

fn term_count(e: &ValidationError) -> bool {
    matches!(e, ValidationError::TermCount { .. })
}

fn extent_range(e: &ValidationError) -> bool {
    matches!(e, ValidationError::ExtentRange { min: 1, max: 3, .. })
}

fn requires(e: &ValidationError) -> bool {
    matches!(e, ValidationError::Requires { .. })
}

const ONE_TO_THREE: Rule = Rule::ExtentRange {
    extent: "num_meas",
    min: 1,
    max: 3,
};
const ATTOSEC_BELOW_1E9: Rule = Rule::MagnitudeBelow {
    field: "time_diff_attosec",
    bound: 1_000_000_000,
};
const ONE_SIGN: Rule = Rule::SameSign {
    a: "time_diff_nsec",
    b: "time_diff_attosec",
};

fn magnitude(e: &ValidationError) -> bool {
    matches!(
        e,
        ValidationError::MagnitudeNotBelow {
            field: "time_diff_attosec",
            bound: 1_000_000_000,
            ..
        }
    )
}

fn sign(e: &ValidationError) -> bool {
    matches!(e, ValidationError::SignMismatch { .. })
}

const EXAMPLES: &[Example] = &[
    Example {
        def: "measurement_position",
        rule: Rule::PresentTerms {
            extent: "num_meas",
            components: &[one("term1"), one("term2"), one("term3")],
        },
        keeps: || position(XYZ, 2).validate(),
        breaks: || position(XYZ, 3).validate(),
        error: term_count,
    },
    Example {
        def: "measurement_delta_position",
        rule: Rule::PresentTerms {
            extent: "num_meas",
            components: &[one("term1"), one("term2"), one("term3")],
        },
        keeps: || delta_position(NONE, 0).validate(),
        breaks: || delta_position(XYZ, 1).validate(),
        error: term_count,
    },
    Example {
        def: "measurement_velocity",
        rule: Rule::PresentTerms {
            extent: "num_meas",
            components: &[one("x"), one("y"), one("z")],
        },
        keeps: || velocity(XYZ, 2).validate(),
        breaks: || velocity(XYZ, 3).validate(),
        error: term_count,
    },
    Example {
        def: "measurement_velocity",
        rule: ONE_TO_THREE,
        keeps: || velocity([Some(1.0), None, None], 1).validate(),
        breaks: || velocity(NONE, 0).validate(),
        error: extent_range,
    },
    Example {
        def: "measurement_magnetic_field",
        rule: Rule::PresentTerms {
            extent: "num_meas",
            components: &[
                one("x_field_strength"),
                one("y_field_strength"),
                one("z_field_strength"),
            ],
        },
        keeps: || magnetic_field(XYZ, 2).validate(),
        breaks: || magnetic_field(XYZ, 1).validate(),
        error: term_count,
    },
    Example {
        def: "measurement_magnetic_field",
        rule: ONE_TO_THREE,
        keeps: || magnetic_field([Some(1.0), Some(2.0), Some(3.0)], 3).validate(),
        breaks: || magnetic_field(NONE, 0).validate(),
        error: extent_range,
    },
    Example {
        def: "measurement_position_velocity_attitude",
        rule: Rule::PresentTerms {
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
        },
        keeps: || pva(true, 5).validate(),
        // A quaternion is three terms: the tilt errors.
        breaks: || pva(true, 6).validate(),
        error: term_count,
    },
    Example {
        def: "measurement_time_difference",
        rule: ATTOSEC_BELOW_1E9,
        keeps: || time_difference(-5, -999_999_999).validate(),
        breaks: || time_difference(5, 1_000_000_000).validate(),
        error: magnitude,
    },
    Example {
        def: "measurement_time_difference",
        rule: ONE_SIGN,
        keeps: || time_difference(0, -7).validate(),
        breaks: || time_difference(5, -7).validate(),
        error: sign,
    },
    Example {
        def: "measurement_time_frequency_difference",
        rule: ATTOSEC_BELOW_1E9,
        keeps: || time_frequency_difference(5, 999_999_999).validate(),
        breaks: || time_frequency_difference(-5, -1_000_000_000).validate(),
        error: magnitude,
    },
    Example {
        def: "measurement_time_frequency_difference",
        rule: ONE_SIGN,
        keeps: || time_frequency_difference(-5, 0).validate(),
        breaks: || time_frequency_difference(-5, 7).validate(),
        error: sign,
    },
    Example {
        def: "metadata_magnetic_field",
        rule: ONE_TO_THREE,
        keeps: || magnetic_calibration(1, false, false).validate(),
        breaks: || magnetic_calibration(4, false, false).validate(),
        error: extent_range,
    },
    Example {
        def: "metadata_magnetic_field",
        rule: Rule::Requires {
            field: "K",
            needs: "b",
        },
        keeps: || magnetic_calibration(3, true, true).validate(),
        breaks: || magnetic_calibration(3, true, false).validate(),
        error: |e| {
            matches!(
                e,
                ValidationError::Requires {
                    field: "K",
                    needs: "b",
                    ..
                }
            )
        },
    },
    Example {
        def: "metadata_magnetic_field",
        rule: Rule::Requires {
            field: "b",
            needs: "K",
        },
        keeps: || magnetic_calibration(3, false, false).validate(),
        breaks: || magnetic_calibration(3, false, true).validate(),
        error: |e| {
            matches!(
                e,
                ValidationError::Requires {
                    field: "b",
                    needs: "K",
                    ..
                }
            )
        },
    },
    Example {
        def: "type_mounting",
        rule: Rule::Requires {
            field: "orientation_quaternion",
            needs: "orientation_tilt_error_covariance",
        },
        // An antenna has a covariance of no orientation, and the ICD has no
        // rule in that direction.
        keeps: || {
            mounting(true, true).validate()?;
            mounting(false, true).validate()
        },
        breaks: || mounting(true, false).validate(),
        error: requires,
    },
    Example {
        def: "type_remote_point",
        rule: Rule::Max {
            field: "included_terms",
            max: 3,
        },
        keeps: || remote_point(3, TypeRemotePointPositionReferenceFrame::Geodetic, 2).validate(),
        breaks: || remote_point(4, TypeRemotePointPositionReferenceFrame::Geodetic, 2).validate(),
        error: |e| {
            matches!(
                e,
                ValidationError::AboveMax {
                    found: 4,
                    max: 3,
                    ..
                }
            )
        },
    },
    Example {
        def: "type_remote_point",
        rule: Rule::VariantNeedsFlagClear {
            field: "position_reference_frame",
            variant: "NONE",
            flag: "included_terms",
            mask: 2,
        },
        keeps: || remote_point(1, TypeRemotePointPositionReferenceFrame::None, 2).validate(),
        breaks: || remote_point(3, TypeRemotePointPositionReferenceFrame::None, 2).validate(),
        error: |e| {
            matches!(
                e,
                ValidationError::VariantWithFlag {
                    variant: "NONE",
                    ..
                }
            )
        },
    },
    Example {
        def: "type_remote_point",
        rule: Rule::PresentTerms {
            extent: "num_position_components",
            components: &[one("position1"), one("position2"), one("position3")],
        },
        keeps: || remote_point(2, TypeRemotePointPositionReferenceFrame::Geodetic, 2).validate(),
        breaks: || remote_point(2, TypeRemotePointPositionReferenceFrame::Geodetic, 3).validate(),
        error: term_count,
    },
    Example {
        def: "type_satnav_obs",
        rule: Rule::Requires {
            field: "pseudorange",
            needs: "pseudorange_variance",
        },
        keeps: || satnav_obs(None).validate(),
        breaks: || satnav_obs(Some("pseudorange_variance")).validate(),
        error: requires,
    },
    Example {
        def: "type_satnav_obs",
        rule: Rule::Requires {
            field: "pseudorange_rate",
            needs: "pseudorange_rate_variance",
        },
        keeps: || satnav_obs(None).validate(),
        breaks: || satnav_obs(Some("pseudorange_rate_variance")).validate(),
        error: requires,
    },
    Example {
        def: "type_satnav_obs",
        rule: Rule::Requires {
            field: "carrier_phase",
            needs: "carrier_phase_variance",
        },
        keeps: || satnav_obs(None).validate(),
        breaks: || satnav_obs(Some("carrier_phase_variance")).validate(),
        error: requires,
    },
    Example {
        def: "measurement_position",
        rule: NO_MODEL_NO_PARAMS,
        keeps: || position(XYZ, 2).validate(),
        breaks: || {
            let mut m = position(XYZ, 2);
            m.error_model_params = Box::new([1.0]);
            m.validate()
        },
        error: |e| matches!(e, ValidationError::ParamsWithoutModel { found: 1, .. }),
    },
];

/// The rule of every definition with an error model. The one example is on
/// `measurement_position`.
const NO_MODEL_NO_PARAMS: Rule = Rule::NoModelNoParams {
    model: "error_model",
    none: "NONE",
    params: "error_model_params",
};

fn icd() -> Icd {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("crates/gen is two levels below the workspace root")
        .join("ASPN-ICD");
    Icd::load(&dir).expect("the ICD loads")
}

#[test]
fn every_rule_in_the_table_has_an_example() {
    let icd = icd();
    for def in icd.defs() {
        for rule in rules::rules(def) {
            if rule == NO_MODEL_NO_PARAMS {
                continue;
            }
            assert!(
                EXAMPLES.iter().any(|e| e.def == def.name && e.rule == rule),
                "{}: {rule:?} has no example",
                def.name
            );
        }
    }
}

#[test]
fn every_example_is_a_rule_in_the_table() {
    let icd = icd();
    for example in EXAMPLES {
        let def = icd.def(example.def).expect("a definition of the ICD");
        assert!(
            rules::rules(def).contains(&example.rule),
            "{}: {:?} is not in the table",
            example.def,
            example.rule
        );
    }
}

#[test]
fn a_value_that_keeps_a_rule_is_valid() {
    for example in EXAMPLES {
        assert_eq!(
            (example.keeps)(),
            Ok(()),
            "{}: {:?}",
            example.def,
            example.rule
        );
    }
}

#[test]
fn a_value_that_breaks_a_rule_gives_the_error_of_the_rule() {
    for example in EXAMPLES {
        let error = (example.breaks)().expect_err(example.def);
        assert!(
            (example.error)(&error),
            "{}: {:?} gave {error}",
            example.def,
            example.rule
        );
    }
}

/// The ICD has no sentence that requires a component of a position, a
/// position where `included_terms` has the position bit, or no position
/// where it does not.
#[test]
fn a_sentence_the_icd_does_not_have_is_no_rule() {
    assert_eq!(position(NONE, 0).validate(), Ok(()));

    let mut flag_and_no_position =
        remote_point(2, TypeRemotePointPositionReferenceFrame::Geodetic, 0);
    flag_and_no_position.position1 = None;
    flag_and_no_position.position2 = None;
    assert_eq!(flag_and_no_position.validate(), Ok(()));

    let position_and_no_flag = remote_point(1, TypeRemotePointPositionReferenceFrame::Geodetic, 2);
    assert_eq!(position_and_no_flag.validate(), Ok(()));
}
