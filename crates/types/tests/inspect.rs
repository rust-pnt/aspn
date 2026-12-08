#![cfg(feature = "inspect")]

use aspn::inspect::{Inspect, Value};
use aspn::*;

fn header() -> TypeHeader {
    TypeHeader {
        vendor_id: 0,
        device_id: 7,
        context_id: 0,
        sequence_id: 0,
    }
}

fn position(frame: MeasurementPositionReferenceFrame) -> MeasurementPosition {
    MeasurementPosition {
        header: header(),
        time_of_validity: TypeTimestamp { elapsed_nsec: 5 },
        reference_frame: frame,
        term1: Some(0.5),
        term2: Some(1.5),
        term3: None,
        covariance: SquareMatrix::from_diagonal(&[4.0, 9.0]),
        error_model: MeasurementPositionErrorModel::None,
        error_model_params: Box::new([]),
        integrity: Box::new([]),
    }
}

fn time() -> MeasurementTime {
    let row = |clock_id| MeasurementTimeObs {
        clock_id,
        elapsed_nsec: -3,
        elapsed_attosec: 0,
    };
    MeasurementTime {
        header: header(),
        time_of_validity: TypeTimestamp { elapsed_nsec: 0 },
        time_of_validity_attosec: 0,
        obs: Box::new([row(1), row(3)]),
        digits_of_precision: 9,
        covariance: SquareMatrix::zeros(2),
        error_model: MeasurementTimeErrorModel::None,
        error_model_params: Box::new([]),
        integrity: Box::new([]),
    }
}

fn entry<'a>(of: &'a dyn Inspect, name: &str) -> inspect::Entry<'a> {
    of.entries()
        .find(|e| e.field.name == name)
        .unwrap_or_else(|| panic!("no field {name}"))
}

#[test]
fn the_fields_are_those_of_the_type_in_its_order() {
    let names: Vec<&str> = position(MeasurementPositionReferenceFrame::Eci)
        .entries()
        .map(|e| e.field.name)
        .collect();
    assert_eq!(
        names,
        [
            "header",
            "time_of_validity",
            "reference_frame",
            "term1",
            "term2",
            "term3",
            "covariance",
            "error_model",
            "error_model_params",
            "integrity",
        ]
    );
}

#[test]
fn a_field_past_the_last_has_no_value() {
    let position = position(MeasurementPositionReferenceFrame::Eci);
    let count = position.fields().len();
    assert!(Inspect::value(&position, count - 1).is_some());
    assert!(Inspect::value(&position, count).is_none());
    assert_eq!(position.entries().len(), count);
}

#[test]
fn the_reference_frame_gives_a_term_its_name_and_its_unit() {
    let geodetic = position(MeasurementPositionReferenceFrame::Geodetic);
    let term1 = entry(&geodetic, "term1");
    assert_eq!(term1.field.units, Some("various"));
    assert_eq!(term1.meaning(), Some("latitude"));
    assert_eq!(term1.units(), Some("rad"));

    let eci = position(MeasurementPositionReferenceFrame::Eci);
    let term1 = entry(&eci, "term1");
    assert_eq!(term1.meaning(), Some("x"));
    assert_eq!(term1.units(), Some("m"));
}

#[test]
fn a_field_no_enum_defines_has_its_icd_unit() {
    let timestamp = TypeTimestamp { elapsed_nsec: 5 };
    let elapsed = entry(&timestamp, "elapsed_nsec");
    assert_eq!(elapsed.units(), Some("nanoseconds"));
    assert_eq!(elapsed.meaning(), None);
    assert!(matches!(elapsed.value, Value::Int(5)));
}

#[test]
fn an_optional_field_with_no_value_is_absent() {
    let position = position(MeasurementPositionReferenceFrame::Eci);
    assert!(matches!(entry(&position, "term2").value, Value::Float(x) if x == 1.5));
    assert!(matches!(entry(&position, "term3").value, Value::Absent));
}

#[test]
fn an_enum_has_its_icd_name_and_its_ordinal() {
    let position = position(MeasurementPositionReferenceFrame::Geodetic);
    let Value::Enum(frame) = entry(&position, "reference_frame").value else {
        panic!("the reference frame is an enum");
    };
    assert_eq!(frame.name, Some("GEODETIC"));
    assert_eq!(frame.ordinal, 1);
}

#[test]
fn a_nested_definition_is_a_value_with_fields() {
    let position = position(MeasurementPositionReferenceFrame::Eci);
    let Value::Struct(header) = entry(&position, "header").value else {
        panic!("the header is a struct");
    };
    assert!(matches!(entry(header, "device_id").value, Value::Uint(7)));
}

#[test]
fn a_matrix_has_its_rows() {
    let position = position(MeasurementPositionReferenceFrame::Eci);
    let Value::Matrix(covariance) = entry(&position, "covariance").value else {
        panic!("the covariance is a matrix");
    };
    assert_eq!(covariance.dim(), 2);
    let rows: Vec<&[f64]> = covariance.rows().collect();
    assert_eq!(rows, [[4.0, 0.0], [0.0, 9.0]]);
}

#[test]
fn a_matrix_of_order_zero_has_no_row() {
    let empty = SquareMatrix::<f64>::zeros(0);
    assert_eq!(inspect::Matrix::from(&empty).rows().len(), 0);
}

#[test]
fn parallel_arrays_are_one_list_of_rows() {
    let time = time();
    let Value::List(obs) = entry(&time, "obs").value else {
        panic!("the observations are a list");
    };
    assert_eq!(obs.len(), 2);
    assert!(obs.get(2).is_none());

    let clocks: Vec<u64> = obs
        .iter()
        .map(|row| match row {
            Value::Struct(row) => match entry(row, "clock_id").value {
                Value::Uint(id) => id,
                _ => panic!("a clock identifier is unsigned"),
            },
            _ => panic!("a row is a struct"),
        })
        .collect();
    assert_eq!(clocks, [1, 3]);
    assert!(time.entries().all(|e| e.field.name != "num_obs"));
}

#[test]
fn a_message_in_the_envelope_has_the_fields_of_its_type() {
    let message = Message::from(time());
    assert_eq!(message.fields(), MessageType::MeasurementTime.fields());
    assert_eq!(message.fields(), MeasurementTime::FIELDS);
    assert_eq!(message.entries().len(), MeasurementTime::FIELDS.len());
}
