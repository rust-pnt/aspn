//! `docs/message_identifiers.md` and `docs/clock_identifiers.md` of the ICD.

use crate::{
    MeasurementFrequencyDifference, MeasurementTimeDifference, MeasurementTimeFrequencyDifference,
    MeasurementTimeObs, TypeHeader, TypeMetadataheader,
};

/// A logical stream of data: the vendor, device and context of a header.
///
/// "The first three identifiers `vendor_id, device_id, context_id` combine to
/// uniquely identify a logical stream of data".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StreamId {
    pub vendor_id: u32,
    pub device_id: u64,
    pub context_id: u32,
}

impl StreamId {
    #[must_use]
    pub const fn header(self, sequence_id: u16) -> TypeHeader {
        TypeHeader {
            vendor_id: self.vendor_id,
            device_id: self.device_id,
            context_id: self.context_id,
            sequence_id,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct VendorId(pub u32);

impl VendorId {
    /// "Vendor IDs `0x23 00 00 00` through `0x23 FF FF FF` inclusive are
    /// reserved and shall not be chosen as user-selected vendor IDs."
    pub const RESERVED: core::ops::RangeInclusive<u32> = 0x2300_0000..=0x23FF_FFFF;

    #[must_use]
    pub const fn is_reserved(self) -> bool {
        *Self::RESERVED.start() <= self.0 && self.0 <= *Self::RESERVED.end()
    }
}

/// A `clock_id`: one clock or timing source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ClockId(pub u8);

impl ClockId {
    pub const ASPN_SYSTEM: Self = Self(0);
    pub const TAI: Self = Self(1);
    pub const UTC: Self = Self(2);
    pub const GPS: Self = Self(3);
    pub const GALILEO: Self = Self(4);
    pub const GLONASS: Self = Self(5);
    pub const BEIDOU: Self = Self(6);

    /// The row of the ICD table this identifier is in.
    #[must_use]
    pub const fn timescale(self) -> Timescale {
        match self.0 {
            0 => Timescale::AspnSystem,
            1 => Timescale::Tai,
            2 => Timescale::Utc,
            3 => Timescale::Gps,
            4 => Timescale::Galileo,
            5 => Timescale::Glonass,
            6 => Timescale::Beidou,
            7..=50 => Timescale::Reserved,
            _ => Timescale::UserDefined,
        }
    }
}

/// The rows of the `clock_id` table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Timescale {
    /// Elapsed time from a zero epoch the ASPN system defines.
    AspnSystem,
    /// Elapsed time since 00:00:10 TAI on 1 Jan 1970.
    Tai,
    /// The same epoch as TAI, with a jump of -1 second at the end of each leap
    /// second.
    Utc,
    /// Elapsed time since 00:00:00 UTC on 6 Jan 1980.
    Gps,
    /// Elapsed time since 00:00:19 TAI on 22 Aug 1999.
    Galileo,
    /// Elapsed time since 00:00:00 UTC on 6 Jan 1980, with the jumps of UTC.
    Glonass,
    /// Elapsed time since 00:00:00 UTC on 1 Jan 2006.
    Beidou,
    /// 7 through 50, which the ICD keeps for scales it has yet to define.
    Reserved,
    /// 51 through 255, which a system defines for itself.
    UserDefined,
}

impl Timescale {
    /// `TAI Time ~= GPS System Time + 315964809 seconds`.
    pub const TAI_MINUS_GPS_SECONDS: i64 = 315_964_809;
    /// `TAI Time ~= Galileo System Time + 935280009 seconds`.
    pub const TAI_MINUS_GALILEO_SECONDS: i64 = 935_280_009;
    /// `TAI Time ~= BeiDou System Time + 1136073623 seconds`.
    pub const TAI_MINUS_BEIDOU_SECONDS: i64 = 1_136_073_623;
    /// `UTC Time ~= GLONASS System Time + 315964800 seconds`.
    pub const UTC_MINUS_GLONASS_SECONDS: i64 = 315_964_800;

    /// The scale the ICD relates this one to, and the seconds to add to a
    /// count on this scale to get a count on that one.
    ///
    /// TAI, GPS, Galileo and BeiDou relate to [`Timescale::Tai`]. UTC and
    /// GLONASS relate to [`Timescale::Utc`]. The other rows have no relation
    /// in the ICD. `TAI Time = UTC Time + accumulated leap seconds since
    /// 1 Jan 1970` joins the two groups, and the ICD gives no leap second
    /// table.
    #[must_use]
    pub const fn reference(self) -> Option<(Self, i64)> {
        match self {
            Self::Tai => Some((Self::Tai, 0)),
            Self::Gps => Some((Self::Tai, Self::TAI_MINUS_GPS_SECONDS)),
            Self::Galileo => Some((Self::Tai, Self::TAI_MINUS_GALILEO_SECONDS)),
            Self::Beidou => Some((Self::Tai, Self::TAI_MINUS_BEIDOU_SECONDS)),
            Self::Utc => Some((Self::Utc, 0)),
            Self::Glonass => Some((Self::Utc, Self::UTC_MINUS_GLONASS_SECONDS)),
            Self::AspnSystem | Self::Reserved | Self::UserDefined => None,
        }
    }
}

impl TypeHeader {
    #[must_use]
    pub const fn stream(&self) -> StreamId {
        StreamId {
            vendor_id: self.vendor_id,
            device_id: self.device_id,
            context_id: self.context_id,
        }
    }

    #[must_use]
    pub const fn vendor(&self) -> VendorId {
        VendorId(self.vendor_id)
    }

    /// Whether this header is the next one after `previous` in one stream.
    ///
    /// "Sequential messages from each data source shall increment by exactly 1
    /// and rollover to 0 after an overflow."
    #[must_use]
    pub fn sequence_follows(&self, previous: &Self) -> bool {
        self.stream() == previous.stream()
            && self.sequence_id == previous.sequence_id.wrapping_add(1)
    }
}

impl TypeMetadataheader {
    /// The clock of the timestamps of the stream.
    #[must_use]
    pub const fn clock(&self) -> ClockId {
        ClockId(self.timestamp_clock_id)
    }
}

impl MeasurementTimeObs {
    /// The clock of this observation.
    #[must_use]
    pub const fn clock(&self) -> ClockId {
        ClockId(self.clock_id)
    }
}

macro_rules! clocks {
    ($($message:ty),*) => {$(
        impl $message {
            /// `clock_id1` and `clock_id2`. The difference is the first less
            /// the second.
            #[must_use]
            pub const fn clocks(&self) -> [ClockId; 2] {
                [ClockId(self.clock_id1), ClockId(self.clock_id2)]
            }
        }
    )*};
}

clocks!(
    MeasurementFrequencyDifference,
    MeasurementTimeDifference,
    MeasurementTimeFrequencyDifference
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clock_field_is_a_clock_id() {
        let obs = MeasurementTimeObs {
            clock_id: 3,
            elapsed_nsec: 0,
            elapsed_attosec: 0,
        };
        assert_eq!(obs.clock(), ClockId::GPS);
        assert_eq!(obs.clock().timescale(), Timescale::Gps);
    }

    fn stream() -> StreamId {
        StreamId {
            vendor_id: 1,
            device_id: 7,
            context_id: 3,
        }
    }

    #[test]
    fn the_reserved_vendor_range_is_the_icd_block() {
        assert!(VendorId(0x2300_0000).is_reserved());
        assert!(VendorId(0x23FF_FFFF).is_reserved());
        assert!(!VendorId(0x22FF_FFFF).is_reserved());
        assert!(!VendorId(0x2400_0000).is_reserved());
    }

    #[test]
    fn a_stream_does_not_include_the_sequence() {
        assert_eq!(stream().header(10).stream(), stream().header(99).stream());
        let other = StreamId {
            vendor_id: 2,
            ..stream()
        };
        assert_ne!(stream().header(10).stream(), other.header(10).stream());
    }

    #[test]
    fn the_next_sequence_follows_and_wraps() {
        let other = StreamId {
            vendor_id: 2,
            ..stream()
        };
        assert!(stream().header(6).sequence_follows(&stream().header(5)));
        assert!(
            stream()
                .header(0)
                .sequence_follows(&stream().header(u16::MAX))
        );
        assert!(!stream().header(7).sequence_follows(&stream().header(5)));
        assert!(!stream().header(6).sequence_follows(&other.header(5)));
    }

    #[test]
    fn the_clock_table_has_the_rows_of_the_icd() {
        assert_eq!(ClockId::ASPN_SYSTEM.timescale(), Timescale::AspnSystem);
        assert_eq!(ClockId::GPS.timescale(), Timescale::Gps);
        assert_eq!(ClockId::BEIDOU.timescale(), Timescale::Beidou);
        assert_eq!(ClockId(7).timescale(), Timescale::Reserved);
        assert_eq!(ClockId(50).timescale(), Timescale::Reserved);
        assert_eq!(ClockId(51).timescale(), Timescale::UserDefined);
        assert_eq!(ClockId(255).timescale(), Timescale::UserDefined);
    }

    /// GPS and GLONASS start at one instant, and TAI was 9 seconds ahead of
    /// UTC plus the 10 of the 1970 epoch.
    #[test]
    fn the_gps_and_glonass_constants_differ_by_the_1980_leap_count() {
        assert_eq!(
            Timescale::TAI_MINUS_GPS_SECONDS - Timescale::UTC_MINUS_GLONASS_SECONDS,
            9
        );
    }

    #[test]
    fn a_scale_with_no_icd_relation_has_no_reference() {
        assert_eq!(Timescale::AspnSystem.reference(), None);
        assert_eq!(Timescale::Reserved.reference(), None);
        assert_eq!(Timescale::UserDefined.reference(), None);
        assert_eq!(
            Timescale::Gps.reference(),
            Some((Timescale::Tai, 315_964_809))
        );
        assert_eq!(
            Timescale::Glonass.reference(),
            Some((Timescale::Utc, 315_964_800))
        );
    }
}
