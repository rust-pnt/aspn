use aspn::*;
use aspn_lcm::{
    Codec, DecodeError, EncodeError, Fingerprint, Unvalidated, fingerprint_of, message_type_of,
};

fn header() -> TypeHeader {
    TypeHeader {
        vendor_id: 0x4153_504E,
        device_id: 42,
        context_id: 1,
        sequence_id: 7,
    }
}

fn timestamp() -> TypeTimestamp {
    TypeTimestamp {
        elapsed_nsec: 1_718_200_000_123_456_789,
    }
}

fn position() -> MeasurementPosition {
    MeasurementPosition {
        header: header(),
        time_of_validity: timestamp(),
        reference_frame: MeasurementPositionReferenceFrame::Geodetic,
        term1: Some(-0.61),
        term2: Some(2.03),
        term3: None,
        covariance: SquareMatrix::from_row_major(vec![1.0, 0.0, 0.0, 4.0]).unwrap(),
        error_model: MeasurementPositionErrorModel::None,
        error_model_params: Box::new([]),
        integrity: Box::new([]),
    }
}

fn time(n: usize) -> MeasurementTime {
    let row = MeasurementTimeObs {
        clock_id: 3,
        elapsed_nsec: 7,
        elapsed_attosec: 0,
    };
    MeasurementTime {
        header: header(),
        time_of_validity: timestamp(),
        time_of_validity_attosec: 0,
        obs: vec![row; n].into_boxed_slice(),
        digits_of_precision: 9,
        covariance: SquareMatrix::zeros(n),
        error_model: MeasurementTimeErrorModel::None,
        error_model_params: Box::new([]),
        integrity: Box::new([]),
    }
}

/// The offset of `num_meas` in a position payload: the fingerprint, the tag,
/// the header, the timestamp, the frame and three terms.
const NUM_MEAS: usize = 8 + 1 + (1 + 8 + 8 + 8 + 4) + (1 + 8) + 1 + 8 * 3;

#[test]
fn a_missing_optional_is_missing_after_the_wire() {
    let m = position();
    let decoded = MeasurementPosition::decode(&m.encode().unwrap()).unwrap();
    assert_eq!(decoded.term3, None);
    assert_eq!(decoded, m);
}

#[test]
fn a_present_nan_optional_does_not_encode() {
    let mut m = position();
    m.term2 = Some(f64::NAN);
    assert_eq!(
        m.encode(),
        Err(EncodeError::PresentOptionalIsAbsent {
            def: "measurement_position",
            field: "term2",
        })
    );
}

/// NaN is the missing value only in a field the ICD marks optional.
#[test]
fn a_nan_in_a_mandatory_field_stays_nan() {
    let m = MeasurementAttitude2d {
        header: header(),
        time_of_validity: timestamp(),
        reference_frame: MeasurementAttitude2dReferenceFrame::Ne,
        attitude2d: [f64::NAN, 0.2],
        covariance: [[0.01, 0.0], [0.0, 0.02]],
        error_model: MeasurementAttitude2dErrorModel::None,
        error_model_params: Box::new([]),
        integrity: Box::new([]),
    };

    let decoded = MeasurementAttitude2d::decode(&m.encode().unwrap()).unwrap();
    assert!(decoded.attitude2d[0].is_nan());
    assert_eq!(decoded.attitude2d[1], 0.2);
}

/// One count on the wire is the length of each of the three columns and the
/// order of the covariance.
#[test]
fn the_columns_of_one_count_decode_to_rows() {
    let m = time(2);
    let decoded = MeasurementTime::decode(&m.encode().unwrap()).unwrap();
    assert_eq!(decoded, m);
    assert_eq!(decoded.covariance.dim(), decoded.obs.len());
}

#[test]
fn a_covariance_of_another_order_than_the_rows_does_not_encode() {
    let mut m = time(2);
    m.covariance = SquareMatrix::zeros(3);
    assert!(matches!(
        m.encode(),
        Err(EncodeError::Invalid(ValidationError::ExtentMismatch {
            extent: "num_obs",
            field: "covariance",
            ..
        }))
    ));
}

/// `num_obs` is a `uint8`, and it goes out in an `int16_t`, where 300 fits.
#[test]
fn a_length_past_the_icd_count_does_not_encode() {
    assert!(matches!(
        time(300).encode(),
        Err(EncodeError::Invalid(ValidationError::ExtentOverflow {
            extent: "num_obs",
            len: 300,
            max: 255,
            ..
        }))
    ));
}

/// The same rule on decode. `integrity` is the last field, so the count is
/// the two bytes before the record.
#[test]
fn a_count_past_the_icd_type_does_not_decode() {
    let record = TypeIntegrity {
        integrity_method: TypeIntegrityIntegrityMethod::Reserved,
        integrity_value: Some(1.5),
    };
    let mut with_one = position();
    with_one.integrity = Box::new([record]);
    let with_one = with_one.encode().unwrap();
    let record_len = with_one.len() - position().encode().unwrap().len();

    let mut forged = with_one[..with_one.len() - record_len].to_vec();
    let count = forged.len() - 2;
    forged[count..].copy_from_slice(&300i16.to_be_bytes());

    assert_eq!(
        MeasurementPosition::decode(&forged),
        Err(DecodeError::ExtentOverflow {
            def: "measurement_position",
            extent: "num_integrity",
            count: 300,
            max: 255,
        })
    );
}

#[test]
fn a_uint64_above_the_signed_range_does_not_encode() {
    let mut m = position();
    m.header.device_id = u64::MAX;
    assert_eq!(
        m.encode(),
        Err(EncodeError::Uint64TooLarge {
            def: "type_header",
            field: "device_id",
            value: u64::MAX,
        })
    );

    m.header.device_id = i64::MAX as u64;
    assert!(m.encode().is_ok());
}

#[test]
fn a_count_past_the_payload_does_not_decode() {
    let mut payload = position().encode().unwrap();
    assert_eq!(
        i16::from_be_bytes(payload[NUM_MEAS..NUM_MEAS + 2].try_into().unwrap()),
        2
    );
    payload[NUM_MEAS..NUM_MEAS + 2].copy_from_slice(&255i16.to_be_bytes());
    payload.truncate(NUM_MEAS + 2);

    assert!(matches!(
        Message::decode(&payload),
        Err(DecodeError::ImplausibleExtent { .. })
    ));
}

#[test]
fn a_negative_count_does_not_decode() {
    let mut payload = position().encode().unwrap();
    payload[NUM_MEAS..NUM_MEAS + 2].copy_from_slice(&(-1i16).to_be_bytes());
    assert_eq!(
        Message::decode(&payload),
        Err(DecodeError::NegativeExtent {
            def: "measurement_position",
            extent: "num_meas",
            value: -1,
        })
    );
}

/// The frame is one byte after the timestamp. The ICD reserves 4 ordinals.
#[test]
fn an_enum_ordinal_the_icd_does_not_reserve_does_not_decode() {
    let mut payload = position().encode().unwrap();
    let frame = NUM_MEAS - 8 * 3 - 1;
    assert_eq!(payload[frame], 1, "GEODETIC");
    payload[frame] = 3;
    let reserved = MeasurementPosition::decode(&payload).unwrap();
    assert_eq!(reserved.reference_frame.ordinal(), 3);
    assert_eq!(reserved.encode().unwrap(), payload);

    payload[frame] = 4;
    assert_eq!(
        MeasurementPosition::decode(&payload),
        Err(DecodeError::OutOfRange {
            def: "measurement_position",
            field: "reference_frame",
            value: 4,
        })
    );
}

#[test]
fn a_struct_tag_that_is_not_zero_does_not_decode() {
    let mut payload = position().encode().unwrap();
    payload[8] = 1;
    assert_eq!(
        MeasurementPosition::decode(&payload),
        Err(DecodeError::BadTag {
            def: "measurement_position",
            value: 1,
        })
    );
}

/// A payload that decodes and breaks an ICD rule: two components with a
/// covariance of order one.
#[test]
fn a_payload_that_breaks_an_icd_rule_does_not_decode() {
    let mut one_term = position();
    one_term.term2 = None;
    one_term.covariance = SquareMatrix::zeros(1);
    let mut payload = one_term.encode().unwrap();

    // Make `term2` present. The covariance stays of order one.
    let term2 = NUM_MEAS - 8 * 2;
    payload[term2..term2 + 8].copy_from_slice(&2.03f64.to_be_bytes());
    assert_eq!(
        MeasurementPosition::decode(&payload),
        Err(DecodeError::Invalid(ValidationError::TermCount {
            def: "measurement_position",
            extent: "num_meas",
            present: 2,
            found: 1,
        }))
    );
}

#[test]
fn a_payload_of_another_type_does_not_decode() {
    let payload = position().encode().unwrap();
    assert_eq!(
        MeasurementVelocity::decode(&payload),
        Err(DecodeError::FingerprintMismatch {
            expected: MeasurementVelocity::FINGERPRINT,
            found: MeasurementPosition::FINGERPRINT,
        })
    );
}

#[test]
fn a_fingerprint_of_no_message_does_not_decode() {
    let mut payload = vec![0u8; 32];
    payload[..8].copy_from_slice(&0xDEAD_BEEF_u64.to_be_bytes());
    assert_eq!(
        Message::decode(&payload),
        Err(DecodeError::UnknownFingerprint(0xDEAD_BEEF))
    );
    // A `type_*` definition has a fingerprint and is not a message.
    assert_eq!(
        Message::decode(&header().encode().unwrap()),
        Err(DecodeError::UnknownFingerprint(TypeHeader::FINGERPRINT))
    );
}

#[test]
fn bytes_after_the_message_do_not_decode() {
    let clean = position().encode().unwrap();
    let mut padded = clean.clone();
    padded.extend_from_slice(&[0xFF; 16]);

    assert_eq!(
        MeasurementPosition::decode(&padded),
        Err(DecodeError::TrailingBytes { remaining: 16 })
    );
    assert_eq!(
        MeasurementPosition::decode_prefix(&padded),
        Ok((position(), clean.len()))
    );
}

#[test]
fn a_message_has_the_fingerprint_of_its_type() {
    let message = Message::from(position());
    let bytes = message.encode().unwrap();
    assert_eq!(bytes, position().encode().unwrap());
    assert_eq!(bytes[..8], MeasurementPosition::FINGERPRINT.to_be_bytes());
    assert_eq!(
        fingerprint_of(MessageType::MeasurementPosition),
        MeasurementPosition::FINGERPRINT
    );
    assert_eq!(Message::decode(&bytes), Ok(message));
}

#[test]
fn the_three_sinks_give_one_encoding() {
    let m = position();
    let bytes = m.encode().unwrap();
    assert_eq!(m.encoded_len(), Ok(bytes.len()));

    let mut buf = [0u8; 256];
    let len = m.encode_to_slice(&mut buf).unwrap();
    assert_eq!(&buf[..len], bytes);

    let mut short = [0u8; 16];
    assert_eq!(
        m.encode_to_slice(&mut short),
        Err(EncodeError::BufferTooSmall { capacity: 16 })
    );

    let mut appended = vec![9u8];
    m.encode_into(&mut appended).unwrap();
    assert_eq!(appended[0], 9);
    assert_eq!(&appended[1..], bytes);
}

/// Each message type has a fingerprint of its own, and a `type_*` definition
/// has the fingerprint of no message.
#[test]
fn a_fingerprint_gives_its_message_type() {
    for &ty in MessageType::ALL {
        assert_eq!(message_type_of(fingerprint_of(ty)), Some(ty));
    }
    assert_eq!(message_type_of(TypeHeader::FINGERPRINT), None);
}

/// A velocity with a covariance of no order breaks an ICD rule.
fn invalid() -> MeasurementVelocity {
    MeasurementVelocity {
        header: header(),
        time_of_validity: timestamp(),
        reference_frame: MeasurementVelocityReferenceFrame::from_ordinal(0).unwrap(),
        x: Some(1.0),
        y: Some(2.0),
        z: Some(3.0),
        covariance: SquareMatrix::zeros(0),
        error_model: MeasurementVelocityErrorModel::None,
        error_model_params: Box::new([]),
        integrity: Box::new([]),
    }
}

#[test]
fn an_unvalidated_value_encodes_and_decodes_with_no_rule() {
    let value = invalid();
    assert!(matches!(value.encode(), Err(EncodeError::Invalid(_))));

    let payload = Unvalidated(value.clone()).encode().unwrap();
    assert!(matches!(
        MeasurementVelocity::decode(&payload),
        Err(DecodeError::Invalid(_))
    ));
    assert_eq!(
        Unvalidated::<MeasurementVelocity>::decode(&payload),
        Ok(Unvalidated(value.clone()))
    );
    assert_eq!(
        Unvalidated::<Message>::decode(&payload),
        Ok(Unvalidated(Message::from(value)))
    );
}

/// The wire checks are not ICD rules, and an unvalidated decode has them.
#[test]
fn an_unvalidated_decode_has_the_wire_checks() {
    let mut payload = position().encode().unwrap();
    payload.push(0);
    assert_eq!(
        Unvalidated::<MeasurementPosition>::decode(&payload),
        Err(DecodeError::TrailingBytes { remaining: 1 })
    );
    assert!(matches!(
        Unvalidated::<MeasurementPosition>::decode(&payload[..20]),
        Err(DecodeError::Truncated { .. })
    ));
    assert!(matches!(
        Unvalidated::<MeasurementVelocity>::decode(&payload),
        Err(DecodeError::FingerprintMismatch { .. })
    ));
}

/// The NaN is the second optional of the message, so the encoder writes 40
/// bytes before it finds it.
#[test]
fn a_value_that_does_not_encode_leaves_the_buffer_as_it_was() {
    let mut m = position();
    m.term2 = Some(f64::NAN);

    let mut out = vec![1u8, 2];
    assert_eq!(
        m.encode_into(&mut out),
        Err(EncodeError::PresentOptionalIsAbsent {
            def: "measurement_position",
            field: "term2",
        })
    );
    assert_eq!(out, [1, 2]);
}

#[test]
fn a_string_with_a_nul_does_not_encode() {
    let info = TypeMetadataheader {
        header: header(),
        sensor_description: String::from("an\0imu"),
        delta_t_nom: None,
        timestamp_clock_id: 0,
        digits_of_precision: 9,
    };
    assert_eq!(
        info.encode(),
        Err(EncodeError::StringHasNul {
            def: "type_metadataheader",
            field: "sensor_description",
        })
    );
}

/// 255 clock identifiers are 510 bytes. The payload has the count and 300
/// bytes, and the decoder refuses the count before it allocates.
#[test]
fn a_count_of_rows_the_payload_cannot_have_does_not_decode() {
    let payload = time(1).encode().unwrap();
    // The fingerprint, the tag, the header, the timestamp and its attoseconds.
    let num_obs = 8 + 1 + (1 + 8 + 8 + 8 + 4) + (1 + 8) + 4;
    assert_eq!(
        i16::from_be_bytes(payload[num_obs..num_obs + 2].try_into().unwrap()),
        1
    );
    let mut hostile = payload.clone();
    hostile[num_obs..num_obs + 2].copy_from_slice(&255i16.to_be_bytes());
    hostile.resize(num_obs + 2 + 300, 0);

    assert_eq!(
        Message::decode(&hostile),
        Err(DecodeError::ImplausibleExtent {
            def: "measurement_time",
            field: "clock_id",
            count: 255,
            remaining: 300,
        })
    );
}
