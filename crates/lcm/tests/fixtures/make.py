"""Write the fixtures with the `aspn23_lcm` Python bindings of
https://github.com/is4s/aspn-generated at b8f1fc0.

    python3 make.py <aspn-generated>/lcm/python

`golden.rs` has each value in Rust.
"""

import importlib
import pathlib
import sys

sys.path.insert(0, sys.argv[1])

NAN = float("nan")


def make(name, **fields):
    value = getattr(importlib.import_module(f"aspn23_lcm.{name}"), name)()
    for field, field_value in fields.items():
        assert field in value.__slots__, (name, field)
        setattr(value, field, field_value)
    return value


def write(value):
    path = pathlib.Path(__file__).with_name(f"{type(value).__name__}.bin")
    path.write_bytes(value.encode())


def integrity(method, value):
    return make("type_integrity", integrity_method=method, integrity_value=value)


header = make(
    "type_header",
    vendor_id=0x4153504E,
    device_id=42,
    context_id=7,
    sequence_id=1001,
)
timestamp = make("type_timestamp", elapsed_nsec=1718200000123456789)

write(timestamp)
write(header)
write(integrity(3, 0.875))
write(
    make(
        "type_metadataheader",
        header=header,
        sensor_description="ASPN test sensor π",
        delta_t_nom=0.01,
        timestamp_clock_id=2,
        digits_of_precision=6,
    )
)
write(
    make(
        "type_satnav_obs",
        satellite_system=make("type_satnav_satellite_system", satellite_system=0),
        signal_descriptor=make("type_satnav_signal_descriptor", signal_descriptor=0),
        prn=17,
        frequency=1575420000.0,
        pseudorange=21034567.89,
        pseudorange_variance=2.5,
        pseudorange_rate_type=0,
        pseudorange_rate=-345.25,
        pseudorange_rate_variance=0.5,
        carrier_phase=110532890.125,
        carrier_phase_variance=0.0625,
        c_n0=45.5,
        lock_count=120,
        iono_correction_source=1,
        iono_correction_applied=True,
        tropo_correction_applied=False,
        signal_bias_correction_applied=True,
        num_integrity=0,
        integrity=[],
    )
)
write(
    make(
        "measurement_position",
        header=header,
        time_of_validity=timestamp,
        reference_frame=1,
        term1=0.6928957,
        term2=-2.0905431,
        term3=123.45,
        num_meas=3,
        covariance=[[1.0, 0.1, 0.2], [0.1, 2.0, 0.3], [0.2, 0.3, 4.0]],
        error_model=0,
        num_error_model_params=0,
        error_model_params=[],
        num_integrity=1,
        integrity=[integrity(3, 0.875)],
    )
)
write(
    make(
        "measurement_velocity",
        header=header,
        time_of_validity=timestamp,
        reference_frame=2,
        x=1.5,
        y=NAN,
        z=0.125,
        num_meas=2,
        covariance=[[0.25, 0.0], [0.0, 0.5]],
        error_model=0,
        num_error_model_params=0,
        error_model_params=[],
        num_integrity=0,
        integrity=[],
    )
)
write(
    make(
        "measurement_position_velocity_attitude",
        header=header,
        time_of_validity=timestamp,
        reference_frame=1,
        p1=0.6928957,
        p2=-2.0905431,
        p3=NAN,
        v1=NAN,
        v2=NAN,
        v3=NAN,
        quaternion=[0.9238795, 0.0, 0.3826834, 0.0],
        num_meas=5,
        covariance=[[float(row * 5 + col) for col in range(5)] for row in range(5)],
        error_model=0,
        num_error_model_params=0,
        error_model_params=[],
        num_integrity=2,
        integrity=[integrity(3, 0.875), integrity(17, 0.5)],
    )
)
write(
    make(
        "measurement_attitude_2d",
        header=header,
        time_of_validity=timestamp,
        reference_frame=0,
        attitude2d=[0.1, 0.2],
        covariance=[[0.01, 0.001], [0.001, 0.02]],
        error_model=1,
        num_error_model_params=2,
        error_model_params=[1.0, 2.0],
        num_integrity=0,
        integrity=[],
    )
)
write(
    make(
        "measurement_image",
        header=header,
        time_of_validity=timestamp,
        height=2,
        width=3,
        is_bigendian=True,
        image_type=0,
        image_data_length=6,
        image_data=bytes([0, 1, 127, 128, 200, 255]),
        camera_model=0,
        num_model_coefficients=2,
        model_coefficients=[1.5, -2.5],
        num_integrity=0,
        integrity=[],
    )
)
