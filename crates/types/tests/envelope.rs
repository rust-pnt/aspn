use aspn::*;

fn header() -> TypeHeader {
    TypeHeader {
        vendor_id: 0x2353_4143,
        device_id: 7,
        context_id: 1,
        sequence_id: 42,
    }
}

fn position() -> MeasurementPosition {
    MeasurementPosition {
        header: header(),
        time_of_validity: TypeTimestamp {
            elapsed_nsec: 1_234_567_890,
        },
        reference_frame: MeasurementPositionReferenceFrame::Geodetic,
        term1: Some(-0.61),
        term2: Some(2.03),
        term3: Some(112.0),
        covariance: SquareMatrix::zeros(3),
        error_model: MeasurementPositionErrorModel::None,
        error_model_params: Box::new([]),
        integrity: Box::new([]),
    }
}

fn magnetic_metadata() -> MetadataMagneticField {
    MetadataMagneticField {
        info: TypeMetadataheader {
            header: header(),
            sensor_description: String::from("mag0"),
            delta_t_nom: None,
            timestamp_clock_id: 0,
            digits_of_precision: 9,
        },
        time_of_validity: TypeTimestamp { elapsed_nsec: 99 },
        mounting: TypeMounting {
            lever_arm: [0.0; 3],
            lever_arm_sigma: [0.0; 3],
            orientation_quaternion: None,
            orientation_tilt_error_covariance: None,
        },
        num_meas: 3,
        K: None,
        b: None,
    }
}

#[test]
fn every_message_type_has_its_icd_name_and_category() {
    assert_eq!(MessageType::ALL.len(), 49);
    for &ty in MessageType::ALL {
        assert_eq!(MessageType::from_icd_name(ty.icd_name()), Some(ty));
        assert_eq!(ty.to_string(), ty.icd_name());
        let prefix = match ty.category() {
            Category::Metadata => "metadata_",
            Category::Measurement => "measurement_",
            Category::Type => panic!("{ty} is a message"),
        };
        assert!(ty.icd_name().starts_with(prefix), "{ty}");
    }
    assert_eq!(MessageType::from_icd_name("type_header"), None);
}

/// Metadata records, then measurements, each in the byte order of the ICD
/// name: `measurement_IMU` is before `measurement_altitude`.
#[test]
fn the_message_types_are_in_icd_order() {
    let mut sorted = MessageType::ALL.to_vec();
    sorted.sort_by(|a, b| {
        (a.category(), a.icd_name().as_bytes()).cmp(&(b.category(), b.icd_name().as_bytes()))
    });
    assert_eq!(sorted, MessageType::ALL);
    assert!(MessageType::ALL.is_sorted());
    assert!(MessageType::MeasurementImu < MessageType::MeasurementAltitude);
    assert!(MessageType::MetadataGeneric < MessageType::MeasurementImu);
}

#[test]
fn the_tag_cannot_disagree_with_the_payload() {
    let m = Message::from(position());
    assert_eq!(m.message_type(), MessageType::MeasurementPosition);
}

#[test]
fn validation_dispatches_through_the_envelope() {
    Message::from(position()).validate().unwrap();

    let mut bad = position();
    bad.integrity = vec![
        TypeIntegrity {
            integrity_method: TypeIntegrityIntegrityMethod::Reserved,
            integrity_value: None,
        };
        300
    ]
    .into_boxed_slice();

    let err = Message::from(bad).validate().unwrap_err();
    assert!(err.to_string().contains("num_integrity"), "{err}");
}

#[test]
fn typed_extraction_round_trips() {
    let original = position();
    let envelope = Message::from(original.clone());
    let extracted = MeasurementPosition::try_from(envelope).unwrap();
    assert_eq!(extracted, original);
}

#[test]
fn a_message_of_a_different_type_comes_back() {
    let envelope = Message::from(position());
    let back = MeasurementVelocity::try_from(envelope.clone()).unwrap_err();
    assert_eq!(back, envelope);
}

#[test]
fn small_aggregates_are_copy() {
    fn assert_copy<T: Copy>(_: &T) {}

    let m = position();
    assert_copy(&m.time_of_validity);
    assert_copy(&m.header);
    assert_copy(&m.reference_frame);

    let t = m.time_of_validity;
    assert_eq!(t.elapsed_nsec, m.time_of_validity.elapsed_nsec);
}

#[test]
fn a_concrete_message_has_the_header_and_the_time() {
    let m = position();

    assert_eq!(MeasurementPosition::ICD_NAME, "measurement_position");
    assert_eq!(
        MeasurementPosition::MESSAGE_TYPE,
        MessageType::MeasurementPosition
    );
    assert_eq!(m.header(), &header());
    assert_eq!(m.time_of_validity(), m.time_of_validity);

    let enveloped = Message::from(m.clone());
    assert_eq!(enveloped.header(), m.header());
    assert_eq!(enveloped.message_type(), MeasurementPosition::MESSAGE_TYPE);
    assert_eq!(enveloped.time_of_validity(), m.time_of_validity());
}

#[test]
fn generic_code_reads_any_message_without_a_match() {
    fn stream_of<M: AspnMessage>(m: &M) -> (&'static str, u32, MessageType) {
        (M::ICD_NAME, m.header().vendor_id, M::MESSAGE_TYPE)
    }

    assert_eq!(
        stream_of(&position()),
        (
            "measurement_position",
            0x2353_4143,
            MessageType::MeasurementPosition
        )
    );
    // A metadata record has its header in `type_metadataheader`.
    assert_eq!(
        stream_of(&magnetic_metadata()),
        (
            "metadata_magnetic_field",
            0x2353_4143,
            MessageType::MetadataMagneticField
        )
    );
}

#[test]
fn a_component_has_a_name_and_is_not_a_message() {
    assert_eq!(TypeHeader::ICD_NAME, "type_header");
    assert_eq!(TypeHeader::CATEGORY, Category::Type);
    assert_eq!(MeasurementPosition::CATEGORY, Category::Measurement);
    assert_eq!(MetadataMagneticField::CATEGORY, Category::Metadata);
}

#[test]
fn the_optional_halves_of_the_envelope_are_bounds() {
    fn integrity_count<M: WithIntegrity>(m: &M) -> usize {
        m.integrity().len()
    }
    fn model<M: WithErrorModel>(m: &M) -> (M::Model, &[f64]) {
        (m.error_model(), m.error_model_params())
    }

    let m = position();
    assert_eq!(integrity_count(&m), m.integrity.len());
    assert_eq!(
        model(&m),
        (MeasurementPositionErrorModel::None, &*m.error_model_params)
    );
}

#[test]
fn an_enum_is_an_icd_enum() {
    fn names<E: IcdEnum>() -> Vec<&'static str> {
        E::VARIANTS.iter().filter_map(|v| v.icd_name()).collect()
    }
    assert_eq!(
        names::<MeasurementPositionReferenceFrame>(),
        ["ECI", "GEODETIC"]
    );

    fn model_ordinal<M: WithErrorModel>(m: &M) -> u8 {
        m.error_model().ordinal()
    }
    assert_eq!(model_ordinal(&position()), 0);
}

#[test]
fn an_enum_converts_to_and_from_its_ordinal() {
    use MeasurementPositionReferenceFrame as F;
    assert_eq!(F::try_from(1), Ok(F::Geodetic));
    assert_eq!(u8::from(F::Geodetic), 1);
    assert_eq!(
        F::try_from(4),
        Err(UnreservedOrdinal {
            ordinal: 4,
            reserved: 4
        })
    );
    assert_eq!(F::Geodetic.to_string(), "GEODETIC");
    assert_eq!(F::from_ordinal(3).unwrap().to_string(), "3");
}

/// `type_integrity` gives its one variant the ordinal 17, and an ordinal
/// with no variant is before or after it by its number.
#[test]
fn the_order_of_an_enum_is_the_order_of_its_ordinals() {
    use TypeIntegrityIntegrityMethod as M;
    let at = |ordinal: u8| M::from_ordinal(ordinal).unwrap();
    assert!(at(5) < M::Reserved);
    assert!(M::Reserved < at(18));
    let reserved = 0..M::RESERVED as u8;
    let mut all: Vec<M> = reserved.clone().rev().map(at).collect();
    all.sort();
    assert!(all.iter().map(|m| m.ordinal()).eq(reserved));
}
