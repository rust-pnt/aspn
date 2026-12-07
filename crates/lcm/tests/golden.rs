//! The body layout, byte for byte against payloads the `aspn23_lcm` Python
//! bindings of `is4s/aspn-generated` encode. `fixtures/make.py` has each value
//! and writes the payloads.

use aspn::*;
use aspn_lcm::{Codec, fingerprint_of, message_type_of};

fn header() -> TypeHeader {
    TypeHeader {
        vendor_id: 0x4153_504E,
        device_id: 42,
        context_id: 7,
        sequence_id: 1001,
    }
}

fn timestamp() -> TypeTimestamp {
    TypeTimestamp {
        elapsed_nsec: 1_718_200_000_123_456_789,
    }
}

fn integrity(method: u8, value: f64) -> TypeIntegrity {
    TypeIntegrity {
        integrity_method: TypeIntegrityIntegrityMethod::from_ordinal(method).unwrap(),
        integrity_value: Some(value),
    }
}

#[track_caller]
fn check<M>(value: &M, payload: &[u8])
where
    M: Codec + PartialEq + core::fmt::Debug,
{
    assert_eq!(value.encode().as_deref(), Ok(payload));
    assert_eq!(M::decode(payload).as_ref(), Ok(value));
}

#[test]
fn type_timestamp() {
    check(&timestamp(), include_bytes!("fixtures/type_timestamp.bin"));
}

#[test]
fn type_header() {
    check(&header(), include_bytes!("fixtures/type_header.bin"));
}

/// The ICD defines ordinal 17 of the method and reserves ordinal 3.
#[test]
fn type_integrity() {
    check(
        &integrity(3, 0.875),
        include_bytes!("fixtures/type_integrity.bin"),
    );
}

/// A string with a character of two bytes.
#[test]
fn type_metadataheader() {
    check(
        &TypeMetadataheader {
            header: header(),
            sensor_description: String::from("ASPN test sensor π"),
            delta_t_nom: Some(0.01),
            timestamp_clock_id: 2,
            digits_of_precision: 6,
        },
        include_bytes!("fixtures/type_metadataheader.bin"),
    );
}

#[test]
fn type_satnav_obs() {
    check(
        &TypeSatnavObs {
            satellite_system: TypeSatnavSatelliteSystem {
                satellite_system: TypeSatnavSatelliteSystemSatelliteSystem::from_ordinal(0)
                    .unwrap(),
            },
            signal_descriptor: TypeSatnavSignalDescriptor {
                signal_descriptor: TypeSatnavSignalDescriptorSignalDescriptor::from_ordinal(0)
                    .unwrap(),
            },
            prn: 17,
            frequency: 1_575_420_000.0,
            pseudorange: Some(21_034_567.89),
            pseudorange_variance: Some(2.5),
            pseudorange_rate_type: TypeSatnavObsPseudorangeRateType::PsrRateDoppler,
            pseudorange_rate: Some(-345.25),
            pseudorange_rate_variance: Some(0.5),
            carrier_phase: Some(110_532_890.125),
            carrier_phase_variance: Some(0.0625),
            c_n0: Some(45.5),
            lock_count: 120,
            iono_correction_source: TypeSatnavObsIonoCorrectionSource::Modeled,
            iono_correction_applied: true,
            tropo_correction_applied: false,
            signal_bias_correction_applied: true,
            integrity: Box::new([]),
        },
        include_bytes!("fixtures/type_satnav_obs.bin"),
    );
}

#[test]
fn measurement_position() {
    check(
        &MeasurementPosition {
            header: header(),
            time_of_validity: timestamp(),
            reference_frame: MeasurementPositionReferenceFrame::Geodetic,
            term1: Some(0.6928957),
            term2: Some(-2.0905431),
            term3: Some(123.45),
            covariance: SquareMatrix::from([[1.0, 0.1, 0.2], [0.1, 2.0, 0.3], [0.2, 0.3, 4.0]]),
            error_model: MeasurementPositionErrorModel::None,
            error_model_params: Box::new([]),
            integrity: Box::new([integrity(3, 0.875)]),
        },
        include_bytes!("fixtures/measurement_position.bin"),
    );
}

/// A missing component between two present ones.
#[test]
fn measurement_velocity() {
    check(
        &MeasurementVelocity {
            header: header(),
            time_of_validity: timestamp(),
            reference_frame: MeasurementVelocityReferenceFrame::Ned,
            x: Some(1.5),
            y: None,
            z: Some(0.125),
            covariance: SquareMatrix::from([[0.25, 0.0], [0.0, 0.5]]),
            error_model: MeasurementVelocityErrorModel::None,
            error_model_params: Box::new([]),
            integrity: Box::new([]),
        },
        include_bytes!("fixtures/measurement_velocity.bin"),
    );
}

/// Two positions and a quaternion are five covariance terms. Each element of
/// the covariance is its row-major index.
#[test]
fn measurement_position_velocity_attitude() {
    let covariance: Vec<f64> = (0..25).map(f64::from).collect();
    check(
        &MeasurementPositionVelocityAttitude {
            header: header(),
            time_of_validity: timestamp(),
            reference_frame: MeasurementPositionVelocityAttitudeReferenceFrame::Geodetic,
            p1: Some(0.6928957),
            p2: Some(-2.0905431),
            p3: None,
            v1: None,
            v2: None,
            v3: None,
            quaternion: Some([0.9238795, 0.0, 0.3826834, 0.0]),
            covariance: SquareMatrix::with_dim(5, covariance).unwrap(),
            error_model: MeasurementPositionVelocityAttitudeErrorModel::None,
            error_model_params: Box::new([]),
            integrity: Box::new([integrity(3, 0.875), integrity(17, 0.5)]),
        },
        include_bytes!("fixtures/measurement_position_velocity_attitude.bin"),
    );
}

/// A covariance of a fixed order, and parameters of an error model the ICD
/// reserves.
#[test]
fn measurement_attitude_2d() {
    check(
        &MeasurementAttitude2d {
            header: header(),
            time_of_validity: timestamp(),
            reference_frame: MeasurementAttitude2dReferenceFrame::Ne,
            attitude2d: [0.1, 0.2],
            covariance: [[0.01, 0.001], [0.001, 0.02]],
            error_model: MeasurementAttitude2dErrorModel::from_ordinal(1).unwrap(),
            error_model_params: Box::new([1.0, 2.0]),
            integrity: Box::new([]),
        },
        include_bytes!("fixtures/measurement_attitude_2d.bin"),
    );
}

/// `image_data` is LCM `byte`: one byte for each `uint8`, where a `uint8` is
/// an `int16_t` in every other field.
#[test]
fn measurement_image() {
    check(
        &MeasurementImage {
            header: header(),
            time_of_validity: timestamp(),
            height: 2,
            width: 3,
            is_bigendian: true,
            image_type: MeasurementImageImageType::from_ordinal(0).unwrap(),
            image_data: Box::new([0, 1, 127, 128, 200, 255]),
            camera_model: MeasurementImageCameraModel::from_ordinal(0).unwrap(),
            model_coefficients: Box::new([1.5, -2.5]),
            integrity: Box::new([]),
        },
        include_bytes!("fixtures/measurement_image.bin"),
    );
}

#[test]
fn a_payload_decodes_to_the_message_its_fingerprint_gives() {
    let payload = include_bytes!("fixtures/measurement_position.bin");

    let message = Message::decode(payload).unwrap();
    assert_eq!(message.message_type(), MessageType::MeasurementPosition);
    assert_eq!(message.header(), &header());
    assert_eq!(message.encode().as_deref(), Ok(&payload[..]));

    let fingerprint = u64::from_be_bytes(payload[..8].try_into().unwrap());
    assert_eq!(
        message_type_of(fingerprint),
        Some(MessageType::MeasurementPosition)
    );
    assert_eq!(
        fingerprint_of(MessageType::MeasurementPosition),
        fingerprint
    );
    assert_eq!(message_type_of(0), None);
}
