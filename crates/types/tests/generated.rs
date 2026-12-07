//! `crates/gen/tests/rules.rs` has an example of each prose rule.

use aspn::*;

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

fn metadata_header() -> TypeMetadataheader {
    TypeMetadataheader {
        header: header(),
        sensor_description: String::new(),
        delta_t_nom: None,
        timestamp_clock_id: 0,
        digits_of_precision: 9,
    }
}

fn mounting() -> TypeMounting {
    TypeMounting {
        lever_arm: [0.0; 3],
        lever_arm_sigma: [0.0; 3],
        orientation_quaternion: None,
        orientation_tilt_error_covariance: None,
    }
}

fn position() -> MeasurementPosition {
    MeasurementPosition {
        header: header(),
        time_of_validity: timestamp(),
        reference_frame: MeasurementPositionReferenceFrame::Eci,
        term1: Some(1.0),
        term2: None,
        term3: None,
        covariance: SquareMatrix::zeros(1),
        error_model: MeasurementPositionErrorModel::None,
        error_model_params: Box::new([]),
        integrity: Box::new([]),
    }
}

#[test]
fn defined_ordinals_round_trip() {
    use MeasurementPositionReferenceFrame as F;
    for f in [F::Eci, F::Geodetic] {
        assert_eq!(F::from_ordinal(f.ordinal()), Some(f));
    }
    assert_eq!(F::Eci.ordinal(), 0);
    assert_eq!(F::Geodetic.ordinal(), 1);
    assert_eq!(F::Geodetic.icd_name(), Some("GEODETIC"));
}

/// A sender on a later ICD revision uses an ordinal this one reserves. The
/// value keeps the ordinal.
#[test]
fn a_reserved_ordinal_keeps_its_value() {
    use MeasurementPositionReferenceFrame as F;
    let defined: Vec<u8> = (0..=255)
        .filter(|o| F::from_ordinal(*o).is_some_and(|f| f.icd_name().is_some()))
        .collect();
    for ordinal in (0..F::RESERVED as u8).filter(|o| !defined.contains(o)) {
        let value = F::from_ordinal(ordinal).expect("inside the reserved range");
        assert!(matches!(value, F::Unrecognized(o) if o.get() == ordinal));
        assert_eq!(value.ordinal(), ordinal);
        assert_eq!(value.icd_name(), None);
    }
}

#[test]
fn an_ordinal_outside_the_reserved_range_is_no_value() {
    use MeasurementPositionReferenceFrame as F;
    assert_eq!(F::RESERVED, 4);
    assert_eq!(F::from_ordinal(4), None);
    assert_eq!(F::from_ordinal(255), None);
}

/// Two values of an enum are equal exactly when their ordinals are: no
/// `Unrecognized` has the ordinal of a defined variant.
#[test]
fn equality_is_equality_of_ordinals() {
    use TypeIntegrityIntegrityMethod as M;
    for a in 0..=255u8 {
        for b in [0u8, 16, 17, 18, 255] {
            let (Some(x), Some(y)) = (M::from_ordinal(a), M::from_ordinal(b)) else {
                continue;
            };
            assert_eq!(x == y, a == b, "{a} {b}");
        }
    }
}

#[test]
fn an_ordinal_the_icd_writes_is_the_ordinal() {
    use TypeIntegrityIntegrityMethod as M;
    assert_eq!(M::Reserved.ordinal(), 17);
    assert_eq!(M::from_ordinal(17), Some(M::Reserved));
    assert!(matches!(M::from_ordinal(0), Some(M::Unrecognized(_))));
}

/// The `UNKNOWN` of the ICD is a defined variant, and `Unrecognized` is not.
#[test]
fn the_icd_unknown_is_not_the_catch_all() {
    use TypeSatnavObsIonoCorrectionSource as S;
    assert_eq!(S::from_ordinal(0), Some(S::Unknown));
    assert_eq!(S::Unknown.icd_name(), Some("UNKNOWN"));
}

#[test]
fn icd_optionality_becomes_option() {
    let mut m = position();
    m.reference_frame = MeasurementPositionReferenceFrame::Geodetic;
    m.term1 = Some(0.5);
    m.term2 = Some(-1.2);
    m.term3 = None; // the altitude is missing, with no sentinel
    m.covariance = SquareMatrix::from_row_major(vec![1.0, 0.0, 0.0, 1.0]).unwrap();

    assert_eq!(m.term3, None);
    assert_eq!(m.covariance.dim(), 2);
    m.validate().unwrap();
}

/// The type has no `num_meas`: the order of the covariance is the count.
#[test]
fn a_count_an_array_gives_is_not_a_field() {
    let mut m = position();
    m.term2 = Some(2.0);
    m.term3 = Some(3.0);
    m.covariance = SquareMatrix::zeros(3);
    assert_eq!(m.covariance.dim(), 3);
    m.validate().unwrap();
}

/// "In the case of nulled position components, the corresponding error
/// covariance terms are omitted."
#[test]
fn a_covariance_has_one_term_for_each_present_component() {
    let mut m = position();
    m.covariance = SquareMatrix::zeros(3);
    assert_eq!(
        m.validate(),
        Err(ValidationError::TermCount {
            def: "measurement_position",
            extent: "num_meas",
            present: 1,
            found: 3,
        })
    );
}

/// "NONE: No additional error model provided (num_error_model_params = 0)."
#[test]
fn the_error_model_none_has_no_parameters() {
    let mut m = position();
    m.error_model_params = Box::new([1.0]);
    assert_eq!(
        m.validate(),
        Err(ValidationError::ParamsWithoutModel {
            def: "measurement_position",
            found: 1,
        })
    );
}

/// A quaternion contributes the three tilt terms.
#[test]
fn an_attitude_has_three_covariance_terms() {
    let mut m = MeasurementPositionVelocityAttitude {
        header: header(),
        time_of_validity: timestamp(),
        reference_frame: MeasurementPositionVelocityAttitudeReferenceFrame::Geodetic,
        p1: Some(0.1),
        p2: Some(0.2),
        p3: None,
        v1: None,
        v2: None,
        v3: None,
        quaternion: Some([1.0, 0.0, 0.0, 0.0]),
        covariance: SquareMatrix::zeros(5),
        error_model: MeasurementPositionVelocityAttitudeErrorModel::None,
        error_model_params: Box::new([]),
        integrity: Box::new([]),
    };
    m.validate().unwrap();
    m.quaternion = None;
    assert!(matches!(
        m.validate(),
        Err(ValidationError::TermCount {
            present: 2,
            found: 5,
            ..
        })
    ));
}

/// Where every array of a count is optional, a value with none of them has
/// no length to give the count, and the type keeps the field.
#[test]
fn a_count_of_optional_arrays_is_a_field() {
    let m = MetadataMagneticField {
        info: metadata_header(),
        time_of_validity: timestamp(),
        mounting: mounting(),
        num_meas: 3,
        K: None,
        b: None,
    };
    assert_eq!(m.num_meas, 3);
    m.validate().unwrap();
}

fn time_message(obs: usize, cov: usize) -> MeasurementTime {
    let row = MeasurementTimeObs {
        clock_id: 0,
        elapsed_nsec: 0,
        elapsed_attosec: 0,
    };
    MeasurementTime {
        header: header(),
        time_of_validity: timestamp(),
        time_of_validity_attosec: 0,
        obs: vec![row; obs].into_boxed_slice(),
        digits_of_precision: 9,
        covariance: SquareMatrix::zeros(cov),
        error_model: MeasurementTimeErrorModel::None,
        error_model_params: Box::new([]),
        integrity: Box::new([]),
    }
}

/// `num_obs` is the length of `clock_id`, `elapsed_nsec` and
/// `elapsed_attosec`. The type has one array of rows for the three, so they
/// have one length.
#[test]
fn parallel_arrays_are_one_array_of_rows() {
    time_message(2, 2).validate().unwrap();
    time_message(0, 0).validate().unwrap();
}

/// `num_obs` is also the order of the covariance.
#[test]
fn the_covariance_has_the_order_of_the_row_count() {
    assert_eq!(
        time_message(2, 5).validate(),
        Err(ValidationError::ExtentMismatch {
            def: "measurement_time",
            extent: "num_obs",
            first: "obs",
            expected: 2,
            field: "covariance",
            found: 5,
        })
    );
}

#[test]
fn lengths_exceeding_the_count_width_are_rejected() {
    let mut m = time_message(0, 0);
    m.integrity = vec![
        TypeIntegrity {
            integrity_method: TypeIntegrityIntegrityMethod::Reserved,
            integrity_value: None,
        };
        300
    ]
    .into_boxed_slice();

    let err = m.validate().unwrap_err();
    assert!(
        matches!(
            err,
            ValidationError::ExtentOverflow {
                extent: "num_integrity",
                len: 300,
                max: 255,
                ..
            }
        ),
        "{err}"
    );
}

#[test]
fn kept_count_must_agree_with_present_arrays() {
    let m = MetadataMagneticField {
        info: metadata_header(),
        time_of_validity: timestamp(),
        mounting: mounting(),
        num_meas: 2,
        K: Some(SquareMatrix::zeros(3)),
        b: Some(vec![0.0; 3].into_boxed_slice()),
    };
    let err = m.validate().unwrap_err();
    assert!(err.to_string().contains("num_meas"), "{err}");
}

#[test]
fn nested_failures_report_a_path() {
    let bad_point = TypeDirection2dToPoint {
        remote_point: TypeRemotePoint {
            included_terms: 0,
            id: 0,
            position_reference_frame: TypeRemotePointPositionReferenceFrame::Geodetic,
            position1: None,
            position2: None,
            position3: None,
            // `num_position_components` is a `uint8`, and it does not hold 300.
            position_covariance: SquareMatrix::zeros(300),
        },
        reference: TypeDirection2dToPointReference::NeTo,
        obs: 0.0,
        variance: 1.0,
        has_observation_characteristics: false,
        observation_characteristics: TypeImageFeature {
            response: 0.0,
            orientation: 0.0,
            size: 0.0,
            class_id: 0,
            octave: 0,
            descriptor: Box::new([]),
        },
        error_model: TypeDirection2dToPointErrorModel::None,
        error_model_params: Box::new([]),
        integrity: Box::new([]),
    };

    let m = MeasurementDirection2dToPoints {
        header: header(),
        time_of_validity: timestamp(),
        obs: vec![bad_point].into_boxed_slice(),
    };

    let err = m.validate().unwrap_err();
    let msg = err.to_string();
    assert!(
        msg.starts_with("measurement_direction_2d_to_points.obs[0]:"),
        "error should locate the offending element: {msg}"
    );
    assert!(msg.contains("num_position_components"), "{msg}");
}
