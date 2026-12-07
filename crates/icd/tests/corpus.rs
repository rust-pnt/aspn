use std::path::PathBuf;

use aspn_icd::lowering::{self, Kind, Member, Shape, Source};
use aspn_icd::model::{Category, Icd};
use aspn_icd::rules::{self, Rule};

fn icd_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("crates/icd is two levels below the workspace root")
        .join("ASPN-ICD")
}

fn icd() -> Icd {
    Icd::load(&icd_dir()).expect("the ICD loads")
}

#[test]
fn the_icd_has_65_definitions() {
    let icd = icd();
    let count = |c: Category| icd.defs().iter().filter(|d| d.category == c).count();
    assert_eq!(icd.defs().len(), 65);
    assert_eq!(count(Category::Measurement), 37);
    assert_eq!(count(Category::Metadata), 12);
    assert_eq!(count(Category::Type), 16);
    assert_eq!(icd.version(), "2023");
}

/// Metadata records, then measurements, each in the byte order of the name:
/// an upper-case letter is before a lower-case one.
#[test]
fn the_messages_are_metadata_then_measurements_in_byte_order() {
    let icd = icd();
    let names: Vec<&str> = icd.messages().iter().map(|d| d.name.as_str()).collect();
    assert_eq!(names.len(), 49);
    assert_eq!(names[0], "metadata_BeiDou_ephemeris");
    assert_eq!(names[12], "measurement_IMU");
    let imu = names.iter().position(|n| *n == "measurement_IMU").unwrap();
    let altitude = names
        .iter()
        .position(|n| *n == "measurement_altitude")
        .unwrap();
    assert!(imu < altitude);
}

/// A count is elided where a mandatory array gives it, and kept where every
/// array it controls is optional.
#[test]
fn a_count_is_kept_only_where_no_array_gives_it() {
    let icd = icd();

    let position = lowering::lower(icd.def("measurement_position").unwrap()).unwrap();
    let num_meas = position.extent("num_meas").expect("a count");
    assert!(!num_meas.kept);
    assert_eq!(num_meas.source, Source::Dim("covariance"));
    assert_eq!(num_meas.bits, 8);
    assert!(position.member_names().all(|name| name != "num_meas"));

    let magnetic = lowering::lower(icd.def("metadata_magnetic_field").unwrap()).unwrap();
    let kept = magnetic.extent("num_meas").expect("a count");
    assert!(kept.kept);
    assert_eq!(kept.source, Source::Field);
    assert_eq!(kept.controls, ["K", "b"]);

    let time = lowering::lower(icd.def("measurement_time").unwrap()).unwrap();
    let num_obs = time.extent("num_obs").expect("a count");
    assert_eq!(
        num_obs.controls,
        ["clock_id", "elapsed_nsec", "elapsed_attosec", "covariance"]
    );
    assert_eq!(num_obs.source, Source::Rows("obs"));
}

/// Three arrays have the count `num_obs`, and a binding has one array of rows
/// for them.
#[test]
fn parallel_arrays_are_one_member_of_rows() {
    let icd = icd();
    let time = lowering::lower(icd.def("measurement_time").unwrap()).unwrap();
    assert_eq!(time.rows.len(), 1);
    let rows = &time.rows[0];
    assert_eq!(rows.field, "obs");
    assert_eq!(lowering::row_name(time.def, rows), "MeasurementTimeObs");
    assert_eq!(
        rows.members,
        ["clock_id", "elapsed_nsec", "elapsed_attosec"]
    );

    let names: Vec<&str> = time.member_names().collect();
    assert_eq!(
        names[..5],
        [
            "header",
            "time_of_validity",
            "time_of_validity_attosec",
            "obs",
            "digits_of_precision"
        ]
    );
    assert!(time.members().any(|m| matches!(m, Member::Rows(_))));

    let grouped: Vec<&str> = icd
        .defs()
        .iter()
        .filter(|d| !lowering::lower(d).unwrap().rows.is_empty())
        .map(|d| d.name.as_str())
        .collect();
    assert_eq!(
        grouped,
        ["measurement_satnav_with_sv_data", "measurement_time"]
    );
}

/// The variant of a sibling enum gives a `various` field its unit.
#[test]
fn a_reading_gives_a_various_field_its_unit() {
    use aspn_icd::readings::readings;

    let icd = icd();
    let position = readings(icd.def("measurement_position").unwrap());
    let geodetic = position
        .iter()
        .find(|r| r.variant == "GEODETIC")
        .expect("a geodetic reading");
    assert_eq!(geodetic.discriminant, "reference_frame");
    let units: Vec<(&str, &str, &str)> = geodetic
        .terms
        .iter()
        .map(|t| (t.field, t.name, t.units))
        .collect();
    assert_eq!(
        units,
        [
            ("term1", "latitude", "rad"),
            ("term2", "longitude", "rad"),
            ("term3", "altitude", "m"),
        ]
    );
    assert!(readings(icd.def("type_header").unwrap()).is_empty());
}

#[test]
fn every_array_is_one_dimension_or_a_square() {
    let icd = icd();
    let mut squares = 0;
    for def in icd.defs() {
        for field in lowering::lower(def).unwrap().fields {
            if let Kind::Value { shape, .. } = field.kind {
                match shape {
                    Shape::Fixed(n) | Shape::FixedSquare(n) => assert_ne!(n, 0),
                    Shape::Dyn(count) | Shape::DynSquare(count) => {
                        assert!(def.field(count).is_some());
                    }
                    Shape::Scalar => {}
                }
                squares +=
                    usize::from(matches!(shape, Shape::FixedSquare(_) | Shape::DynSquare(_)));
            }
        }
    }
    assert!(squares > 0);
}

/// The counts the envelope traits of `aspn` cover.
#[test]
fn most_messages_have_integrity_and_an_error_model() {
    let icd = icd();
    let with = |name: &str| {
        icd.messages()
            .iter()
            .filter(|d| d.field(name).is_some())
            .count()
    };
    assert_eq!(with("integrity"), 35);
    assert_eq!(with("error_model_params"), 31);
}

#[test]
fn the_prose_rules_are_on_the_definitions_the_icd_gives_them() {
    let icd = icd();
    let position = rules::rules(icd.def("measurement_position").unwrap());
    assert!(
        position
            .iter()
            .any(|r| matches!(r, Rule::NoModelNoParams { .. }))
    );
    assert!(position.iter().any(|r| matches!(
        r,
        Rule::PresentTerms {
            extent: "num_meas",
            components
        } if components.len() == 3
    )));

    // `metadata_IMU` has an error model with no `NONE`.
    assert!(rules::rules(icd.def("metadata_IMU").unwrap()).is_empty());
    assert!(rules::rules(icd.def("type_header").unwrap()).is_empty());
}

/// A copy of the ICD with one file changed, in a fresh directory.
fn broken(name: &str, file: &str, from: &str, to: &str) -> aspn_icd::Error {
    let dir = std::env::temp_dir().join(format!("aspn-icd-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for sub in ["types", "metadata", "measurements"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
        for entry in std::fs::read_dir(icd_dir().join(sub)).unwrap() {
            let path = entry.unwrap().path();
            let target = dir.join(sub).join(path.file_name().unwrap());
            let mut text = std::fs::read_to_string(&path).unwrap();
            if path.ends_with(file) {
                assert!(text.contains(from), "{file} has no `{from}`");
                text = text.replacen(from, to, 1);
            }
            std::fs::write(target, text).unwrap();
        }
    }
    let error = Icd::load(&dir).expect_err("the changed ICD does not load");
    std::fs::remove_dir_all(&dir).unwrap();
    error
}

#[test]
fn an_error_gives_the_file_the_definition_and_the_field() {
    let error = broken(
        "shape",
        "measurements/measurement_position.yaml",
        "float64[num_meas, num_meas]",
        "float64[num_meas, 3]",
    );
    assert!(
        error
            .path
            .as_ref()
            .is_some_and(|p| p.ends_with("measurement_position.yaml")),
        "{error}"
    );
    assert_eq!(error.def.as_deref(), Some("measurement_position"));
    assert_eq!(error.field.as_deref(), Some("covariance"));
}

#[test]
fn a_count_that_is_not_an_unsigned_scalar_is_refused() {
    let error = broken(
        "count",
        "measurements/measurement_position.yaml",
        "- name: num_meas\n  type: uint8",
        "- name: num_meas\n  type: float64",
    );
    assert_eq!(error.field.as_deref(), Some("num_meas"), "{error}");
}

#[test]
fn a_named_type_the_icd_does_not_have_is_refused() {
    let error = broken(
        "named",
        "measurements/measurement_position.yaml",
        "type: type_timestamp",
        "type: type_instant",
    );
    assert_eq!(error.field.as_deref(), Some("time_of_validity"), "{error}");
}

/// A prose rule is on `term1`. A revision that renames it stops the load.
#[test]
fn a_rule_on_a_field_the_icd_no_longer_has_is_refused() {
    let error = broken(
        "rule",
        "measurements/measurement_position.yaml",
        "- name: term1",
        "- name: first_term",
    );
    assert_eq!(error.def.as_deref(), Some("measurement_position"));
    assert_eq!(error.field.as_deref(), Some("term1"), "{error}");
}

/// The wire has no length but the count, so a reader has the count first.
#[test]
fn a_count_after_its_array_is_refused() {
    let error = broken(
        "order",
        "measurements/measurement_altitude.yaml",
        "- name: num_error_model_params\n  type: uint16\n  description: >\n    Number of \
         parameters required for the error model chosen.\n- name: error_model_params\n  \
         type: float64[num_error_model_params]\n  units: various\n  description: Error \
         model parameters that characterize the optional error model.\n",
        "- name: error_model_params\n  type: float64[num_error_model_params]\n  units: \
         various\n  description: The parameters.\n- name: num_error_model_params\n  type: \
         uint16\n  description: The count.\n",
    );
    assert_eq!(
        error.field.as_deref(),
        Some("error_model_params"),
        "{error}"
    );
    assert!(
        error.to_string().contains("Declare the count first"),
        "{error}"
    );
}

#[test]
fn a_field_with_the_name_of_a_keyword_is_refused() {
    let error = broken(
        "keyword",
        "measurements/measurement_position.yaml",
        "- name: term1",
        "- name: type",
    );
    assert_eq!(error.field.as_deref(), Some("type"), "{error}");
}

#[test]
fn a_fixed_array_of_no_elements_is_refused() {
    let error = broken(
        "empty",
        "types/type_mounting.yaml",
        "float64[3]",
        "float64[0]",
    );
    assert_eq!(error.def.as_deref(), Some("type_mounting"), "{error}");
}

/// The ordinal after the largest `uint32` has no value. The load gives an
/// error and does not overflow.
#[test]
fn an_ordinal_at_the_end_of_its_type_is_refused() {
    let error = broken(
        "ordinal",
        "measurements/measurement_position.yaml",
        "- ECI:",
        "- ECI = 4294967295:",
    );
    assert_eq!(
        error.def.as_deref(),
        Some("measurement_position"),
        "{error}"
    );
}

#[test]
fn a_directory_that_is_not_the_icd_is_refused() {
    let error = Icd::load(&std::env::temp_dir().join("aspn-icd-nothing-here")).unwrap_err();
    assert!(matches!(error.problem, aspn_icd::Problem::NotAnIcd));
}
