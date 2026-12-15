use std::fmt::Display;

use chrono::{DateTime, Datelike as _, NaiveDate, NaiveDateTime, NaiveTime, Timelike as _};
use serde::{Deserialize, Serialize};

use crate::{BsbError, Datatype};

/// The Value enum is aligned with the Datatype enum
/// This type stores the actual values together with flags if necessary,
/// It is self sufficient to encode the value into a valid payload
#[derive(Debug, Clone, PartialEq, PartialOrd, Serialize, Deserialize)]
pub enum Value {
    /// Setting value based on u8 representation of the enum for this field
    Setting {
        flag: u8,
        setting: u8,
        max: u8,
    },
    /// Single unsigned byte quantity (e.g. percentage, minutes, days)
    Byte {
        flag: u8,
        value: u8,
    },
    /// A 16-bit integer for e.g. error codes, RPM, minutes
    Number {
        flag: u8,
        value: u16,
    },
    /// A 32-bit unsigned integer with a division factor (e.g. counters, runtime hours/minutes)
    U32 {
        flag: u8,
        value: u32,
        factor: u16,
    },
    /// Float numbers like pressure, slope, temperature
    Float {
        flag: u8,
        value: f32,
        factor: u8,
    },
    DateTime {
        flag: u8,
        datetime: chrono::NaiveDateTime,
    },
    // List of time ranges
    Schedule(Vec<(u8, u8, u8, u8)>),
}

impl Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Value::Setting { setting: v, .. } => write!(f, "{v}"),
            Value::Byte { value: v, .. } => write!(f, "{v}"),
            Value::Number { value: v, .. } => write!(f, "{v}"),
            Value::U32 { value: v, .. } => write!(f, "{v}"),
            Value::Float { value: v, .. } => write!(f, "{v}"),
            Value::DateTime { datetime: v, .. } => write!(f, "{}", v.format("%Y-%m-%dT%H:%M:%S")),
            Value::Schedule(v) => write!(
                f,
                "{}",
                v.iter()
                    .map(|(sh, sm, eh, em)| format!("{sh}:{sm}-{eh}:{em}"))
                    .collect::<Vec<_>>()
                    .join(",")
            ),
        }
    }
}

impl Value {
    /// Encode the `Value` into a `Vec<u8>` that can be used in a BSB protocol payload
    pub fn encode(&self) -> Vec<u8> {
        match &self {
            Value::Setting { flag, setting, .. } => {
                // this is the value for the payload
                vec![*flag, *setting]
            }
            Value::Byte { flag, value } => vec![*flag, *value],
            Value::Number { flag, value } => {
                let mut r = (value).to_be_bytes().to_vec();
                r.insert(0, *flag);
                r
            }
            Value::U32 {
                flag,
                value,
                factor,
            } => {
                let scaled = value.saturating_mul(u32::from((*factor).max(1)));
                let bytes = scaled.to_be_bytes();
                vec![*flag, bytes[0], bytes[1], bytes[2], bytes[3]]
            }
            Value::Float {
                flag,
                value,
                factor,
            } => {
                #[allow(clippy::cast_possible_truncation)]
                let scaled_number = (value * f32::from(*factor)).round() as i16;
                let bytes = scaled_number.to_be_bytes();
                vec![*flag, bytes[0], bytes[1]]
            }
            Value::DateTime { flag, datetime } => {
                let value = datetime;
                vec![
                    *flag,
                    u8::try_from(value.year() - 1900).unwrap_or_default(),
                    u8::try_from(value.month()).unwrap_or_default(),
                    u8::try_from(value.day()).unwrap_or_default(),
                    u8::try_from(value.weekday().number_from_monday()).unwrap_or_default(),
                    u8::try_from(value.hour()).unwrap_or_default(),
                    u8::try_from(value.minute()).unwrap_or_default(),
                    u8::try_from(value.second()).unwrap_or_default(),
                    0, // some timezone flag? seen 1 already
                ]
            }
            Value::Schedule(items) => {
                let mut result = Vec::with_capacity(12);
                for (sh, sm, eh, em) in items.iter().take(3) {
                    result.extend_from_slice(&[*sh, *sm, *eh, *em]);
                }
                // BSB schedules are fixed 12-byte payloads (3 × 4-byte slots); pad unused slots
                while result.len() < 12 {
                    result.extend_from_slice(&[0x18 ^ 0x80, 0, 24, 0]);
                }
                result
            }
        }
    }

    /// Decode the BSB protocol `payload` with the specified `datatype` into a `Value`.
    /// Returns None if invalid settings are encountered
    pub fn decode(payload: &[u8], datatype: Datatype) -> Result<Value, BsbError> {
        let value = match datatype {
            Datatype::Setting(max) => {
                // use the second byte in the payload as the integer value for the enum
                let setting = *payload.get(1).ok_or(BsbError::InvalidPayloadLength)?;
                if setting > max {
                    // this seems to be an invalid setting, don't decode this
                    return Err(BsbError::InvalidSetting);
                }
                Value::Setting {
                    flag: *payload.get(0).ok_or(BsbError::NoFlag)?,
                    setting,
                    max,
                }
            }
            Datatype::Byte => {
                let [flag, value, ..] = *payload else {
                    return Err(BsbError::InvalidPayloadLength);
                };
                Value::Byte { flag, value }
            }
            Datatype::Number => {
                let [flag, b0, b1, ..] = *payload else {
                    return Err(BsbError::InvalidPayloadLength);
                };

                // unclear if this is unsigned
                Value::Number {
                    flag,
                    value: u16::from_be_bytes([b0, b1]),
                }
            }
            Datatype::U32(factor) => {
                let [flag, b0, b1, b2, b3, ..] = *payload else {
                    return Err(BsbError::InvalidPayloadLength);
                };

                let raw = u32::from_be_bytes([b0, b1, b2, b3]);
                let divisor = u32::from(factor.max(1));
                Value::U32 {
                    flag,
                    value: raw / divisor,
                    factor,
                }
            }
            Datatype::Float(factor) => {
                let [flag, b0, b1, ..] = *payload else {
                    return Err(BsbError::InvalidPayloadLength);
                };

                // signed 16bit integer with a division factor
                Value::Float {
                    flag,
                    value: f32::from(i16::from_be_bytes([b0, b1])) / f32::from(factor),
                    factor,
                }
            }
            Datatype::DateTime => {
                let [flag, year, month, day, _dow, hour, minute, second, _unknown_flag, ..] =
                    *payload
                else {
                    return Err(BsbError::InvalidPayloadLength);
                };
                // convert the payload bytes to the right datatypes
                let year = 1900 + i32::from(year);
                let month = u32::from(month);
                let day = u32::from(day);
                let hour = u32::from(hour);
                let minute = u32::from(minute);
                let second = u32::from(second);
                Value::DateTime {
                    flag,
                    datetime: NaiveDateTime::new(
                        NaiveDate::from_ymd_opt(year, month, day)
                            .ok_or(BsbError::InvalidDateTime)?,
                        NaiveTime::from_hms_opt(hour, minute, second)
                            .ok_or(BsbError::InvalidDateTime)?,
                    ),
                }
            }
            Datatype::Schedule => {
                let mut ranges = Vec::new();
                let mut range = payload.chunks_exact(4);
                for chunk in &mut range {
                    let (sh, sm, eh, em) = (chunk[0], chunk[1], chunk[2], chunk[3]);
                    if sh & 0x80 != 0 {
                        break;
                    }
                    // validate correct hour and minute values
                    if sh > 24 || eh > 24 || sm > 59 || em > 59 {
                        return Err(BsbError::InvalidSchedule);
                    }
                    ranges.push((sh, sm, eh, em));
                }
                // if there is remaining data, the schedule was not provided in chunks of 4 bytes
                if !range.remainder().is_empty() {
                    return Err(BsbError::InvalidSchedule);
                }
                Value::Schedule(ranges)
            }
        };
        Ok(value)
    }

    // reverse of Display for Value
    pub fn from_str(s: &str, datatype: Datatype) -> Result<Value, BsbError> {
        /// Helper function to check if the string starts with "set "
        /// and returns a tuple with the flag and the rest of the string.
        /// If the string does not start with "set ", the flag is false and the string is unchanged.
        fn extract_flag(s: &str) -> (u8, &str) {
            if let Some(rest) = s.strip_prefix("set ") {
                return (1, rest);
            }
            (0, s)
        }
        match datatype {
            Datatype::Setting(max) => {
                let (flag, s) = extract_flag(s);
                let setting = s.parse::<u8>()?;
                if setting > max {
                    return Err(BsbError::InvalidSetting);
                }
                Ok(Value::Setting {
                    flag,
                    setting,
                    max,
                })
            }
            Datatype::Byte => {
                let (flag, s) = extract_flag(s);
                let value = s.parse::<u8>()?;
                Ok(Value::Byte { flag, value })
            }
            Datatype::Number => {
                let (flag, s) = extract_flag(s);
                let value = s.parse::<u16>()?;
                Ok(Value::Number { flag, value })
            }
            Datatype::U32(factor) => {
                let (flag, s) = extract_flag(s);
                let value = s.parse::<u32>()?;
                Ok(Value::U32 {
                    flag,
                    value,
                    factor,
                })
            }
            Datatype::Float(factor) => {
                let (flag, s) = extract_flag(s);
                let value = s.parse::<f32>()?;
                Ok(Value::Float {
                    flag,
                    value,
                    factor,
                })
            }
            Datatype::DateTime => {
                let (flag, s) = extract_flag(s);
                let datetime = NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S")?;
                Ok(Value::DateTime { flag, datetime })
            }
            Datatype::Schedule => {
                let mut ranges = Vec::new();
                if s.is_empty() {
                    return Ok(Value::Schedule(ranges));
                }
                // "<range>,<range>,<range>"
                for range in s.split(',') {
                    // "{sh}:{sm}-{eh}:{em}"
                    let (sh, rest) = range.split_once(':').ok_or(BsbError::InvalidSchedule)?;
                    let (sm, rest) = rest.split_once('-').ok_or(BsbError::InvalidSchedule)?;
                    let (eh, em) = rest.split_once(':').ok_or(BsbError::InvalidSchedule)?;
                    let sh = sh.parse::<u8>()?;
                    let sm = sm.parse::<u8>()?;
                    let eh = eh.parse::<u8>()?;
                    let em = em.parse::<u8>()?;
                    // validate correct hour and minute values
                    if sh > 24 || eh > 24 || sm > 59 || em > 59 {
                        return Err(BsbError::InvalidSchedule);
                    }
                    ranges.push((sh, sm, eh, em));
                    if ranges.len() > 3 {
                        return Err(BsbError::InvalidSchedule);
                    }
                }
                Ok(Value::Schedule(ranges))
            }
        }
    }

    /// Access the `flag` if available
    pub fn flag(&self) -> Option<u8> {
        match self {
            Value::Setting { flag, .. }
            | Value::Byte { flag, .. }
            | Value::Number { flag, .. }
            | Value::U32 { flag, .. }
            | Value::Float { flag, .. }
            | Value::DateTime { flag, .. } => Some(*flag),
            Value::Schedule(_) => None,
        }
    }

    /// Returns `true` when the BSB flag byte indicates a disabled/unset value (`flag == 1` on `RET` frames)
    #[must_use]
    pub fn is_disabled(&self) -> bool {
        self.flag() == Some(1)
    }

    /// Set the `flag` of the `Value` for all applicable types
    pub fn set_flag(&mut self, new_flag: u8) {
        match self {
            Value::Setting { flag, .. }
            | Value::Byte { flag, .. }
            | Value::Number { flag, .. }
            | Value::U32 { flag, .. }
            | Value::Float { flag, .. }
            | Value::DateTime { flag, .. } => *flag = new_flag,
            Value::Schedule(..) => {}
        }
    }

    /// Retrieve the datatype of this value
    pub fn datatype(&self) -> Datatype {
        match self {
            Value::Setting { max, .. } => Datatype::Setting(*max),
            Value::Byte { .. } => Datatype::Byte,
            Value::Number { .. } => Datatype::Number,
            Value::U32 { factor, .. } => Datatype::U32(*factor),
            Value::Float { factor, .. } => Datatype::Float(*factor),
            Value::DateTime { .. } => Datatype::DateTime,
            Value::Schedule(_) => Datatype::Schedule,
        }
    }

    /// Retrieve a default (Zero) `Value` for the specified `Datatype`
    pub fn default_for_datatype(datatype: Datatype) -> Value {
        match datatype {
            Datatype::Setting(max) => Value::Setting {
                flag: 0,
                setting: 0,
                max,
            },
            Datatype::Byte => Value::Byte { flag: 0, value: 0 },
            Datatype::Number => Value::Number { flag: 0, value: 0 },
            Datatype::U32(factor) => Value::U32 {
                flag: 0,
                value: 0,
                factor,
            },
            Datatype::Float(factor) => Value::Float {
                flag: 0,
                value: 0.0,
                factor,
            },
            Datatype::DateTime => Value::DateTime {
                flag: 0,
                datetime: DateTime::UNIX_EPOCH.naive_utc(),
            },
            Datatype::Schedule => Value::Schedule(vec![(0, 0, 0, 0)]),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::str::FromStr as _;

    use chrono::{DateTime, NaiveDateTime};

    use crate::{BsbError, Datatype, Value};

    /// a set of successfull testcases with (<datatype>, <encoded_bytes>, <flag>, <decoded_value>, <value_str>)
    fn datatype_value_success_testcases(
    ) -> Vec<(Datatype, Vec<u8>, Option<u8>, Value, &'static str)> {
        vec![
            (
                Datatype::Setting(2),
                vec![0, 1],
                Some(0),
                Value::Setting {
                    flag: 0,
                    setting: 1,
                    max: 2,
                },
                "1",
            ),
            (
                Datatype::Byte,
                vec![0, 72],
                Some(0),
                Value::Byte { flag: 0, value: 72 },
                "72",
            ),
            (
                Datatype::Number,
                vec![0, 0, 15],
                Some(0),
                Value::Number { flag: 0, value: 15 },
                "15",
            ),
            (
                Datatype::U32(1),
                vec![0, 0, 0, 159, 140],
                Some(0),
                Value::U32 {
                    flag: 0,
                    value: 40_844,
                    factor: 1,
                },
                "40844",
            ),
            (
                Datatype::U32(3600),
                vec![0, 1, 200, 249, 240],
                Some(0),
                Value::U32 {
                    flag: 0,
                    value: 8_319,
                    factor: 3600,
                },
                "8319",
            ),
            (
                Datatype::Float(10),
                vec![0, 0, 15],
                Some(0),
                Value::Float {
                    flag: 0,
                    value: 1.5,
                    factor: 10,
                },
                "1.5",
            ),
            (
                Datatype::Float(50),
                vec![0, 0, 35],
                Some(0),
                Value::Float {
                    flag: 0,
                    value: 0.7,
                    factor: 50,
                },
                "0.7",
            ),
            (
                Datatype::Float(64),
                vec![0, 5, 192],
                Some(0),
                Value::Float {
                    flag: 0,
                    value: 23.0,
                    factor: 64,
                },
                "23",
            ),
            (
                Datatype::Float(10),
                vec![0, 0xff, 0xf1],
                Some(0),
                Value::Float {
                    flag: 0,
                    value: -1.5,
                    factor: 10,
                },
                "-1.5",
            ),
            (
                Datatype::Float(50),
                vec![0, 0xff, 0xdd],
                Some(0),
                Value::Float {
                    flag: 0,
                    value: -0.7,
                    factor: 50,
                },
                "-0.7",
            ),
            (
                Datatype::Float(64),
                vec![0, 0xff, 0xa0],
                Some(0),
                Value::Float {
                    flag: 0,
                    value: -1.5,
                    factor: 64,
                },
                "-1.5",
            ),
            (
                Datatype::Float(64),
                vec![0, 0xfa, 0x40],
                Some(0),
                Value::Float {
                    flag: 0,
                    value: -23.0,
                    factor: 64,
                },
                "-23",
            ),
            (
                Datatype::DateTime,
                vec![0, 124, 11, 11, 1, 9, 36, 57, 0],
                Some(0),
                Value::DateTime {
                    flag: 0,
                    datetime: NaiveDateTime::from_str("2024-11-11T09:36:57").unwrap(),
                },
                "2024-11-11T09:36:57",
            ),
            (
                Datatype::Schedule,
                vec![6, 50, 7, 10, 18, 30, 18, 50, 24 ^ 0x80, 0, 24, 0],
                None,
                Value::Schedule(vec![(6, 50, 7, 10), (18, 30, 18, 50)]),
                "6:50-7:10,18:30-18:50",
            ),
            (
                Datatype::Schedule,
                vec![
                    0x18 ^ 0x80,
                    0,
                    24,
                    0,
                    0x18 ^ 0x80,
                    0,
                    24,
                    0,
                    0x18 ^ 0x80,
                    0,
                    24,
                    0,
                ],
                None,
                Value::Schedule(vec![]),
                "",
            ),
            (
                Datatype::Schedule,
                vec![5, 30, 20, 30, 0x18 ^ 0x80, 0, 24, 0, 0x18 ^ 0x80, 0, 24, 0],
                None,
                Value::Schedule(vec![(5, 30, 20, 30)]),
                "5:30-20:30",
            ),
            (
                Datatype::Schedule,
                vec![6, 0, 8, 0, 12, 0, 14, 0, 18, 0, 22, 0],
                None,
                Value::Schedule(vec![(6, 0, 8, 0), (12, 0, 14, 0), (18, 0, 22, 0)]),
                "6:0-8:0,12:0-14:0,18:0-22:0",
            ),
        ]
    }

    #[test]
    fn test_value_decode() {
        for (datatype, bytes, _flag, value, _display_str) in
            datatype_value_success_testcases().into_iter()
        {
            let testcase = Value::decode(&bytes, datatype).unwrap();
            let want = value;
            assert_eq!(testcase, want);
        }
    }

    #[test]
    fn test_value_encode() {
        for (_datatype, bytes, _flag, value, _display_str) in
            datatype_value_success_testcases().into_iter()
        {
            let testcase = value.encode();
            let want = bytes;
            assert_eq!(testcase, want);
        }
    }

    #[test]
    fn test_value_decode_encode_identical() {
        for (datatype, bytes, _flag, _value, _display_str) in
            datatype_value_success_testcases().into_iter()
        {
            let decoded = Value::decode(&bytes, datatype).unwrap();
            let testcase_encoded = decoded.encode();
            assert_eq!(testcase_encoded, bytes);
        }
    }

    #[test]
    fn test_value_encode_decode_identical() {
        for (datatype, _bytes, _flag, value, _display_str) in
            datatype_value_success_testcases().into_iter()
        {
            let want = value;
            let encoded = want.encode();
            let testcase_decoded = Value::decode(&encoded, datatype).unwrap();
            assert_eq!(testcase_decoded, want);
        }
    }

    #[test]
    fn test_value_to_string() {
        for (_datatype, _bytes, _flag, value, display_str) in
            datatype_value_success_testcases().into_iter()
        {
            let testcase = value.to_string();
            let want = display_str.to_string();
            assert_eq!(testcase, want);
        }
    }

    #[test]
    fn test_value_from_string() {
        for (datatype, _bytes, _flag, value, display_str) in
            datatype_value_success_testcases().into_iter()
        {
            let testcase = Value::from_str(display_str, datatype).unwrap();
            let want = value;
            assert_eq!(testcase, want);
        }
    }

    #[test]
    fn test_value_from_to_string_identical() {
        for (datatype, _bytes, _flag, _value, display_str) in
            datatype_value_success_testcases().into_iter()
        {
            let testcase = Value::from_str(display_str, datatype).unwrap().to_string();
            let want = display_str.to_string();
            assert_eq!(testcase, want);
        }
    }

    #[test]
    fn test_value_to_from_string_identical() {
        for (datatype, _bytes, _flag, value, _display_str) in
            datatype_value_success_testcases().into_iter()
        {
            let testcase = Value::from_str(&value.to_string(), datatype).unwrap();
            let want = value;
            assert_eq!(testcase, want);
        }
    }

    #[test]
    fn test_value_access_flag() {
        for (_datatype, _bytes, flag, value, _display_str) in
            datatype_value_success_testcases().into_iter()
        {
            let testcase = value.flag();
            let want = flag;
            assert_eq!(testcase, want);
        }
    }

    #[test]
    fn test_value_set_flag() {
        for (datatype, _bytes, _flag, mut value, _display_str) in
            datatype_value_success_testcases().into_iter()
        {
            value.set_flag(1);
            let testcase = value.flag();
            let want = Some(1);
            if datatype == Datatype::Schedule {
                // schedule does not have a flag
                assert_eq!(value.flag(), None);
            } else {
                assert_eq!(testcase, want);
            }
        }
    }

    #[test]
    fn test_value_from_string_errors() {
        // a set of error testcases for the value from string method (<datatype>, <string>, <error>)
        let from_string_error_testcases = vec![
            (Datatype::Setting(2), "3", BsbError::InvalidSetting),
            (
                Datatype::Schedule,
                "6:50-7:10,18:30-18:60",
                BsbError::InvalidSchedule,
            ),
            (
                Datatype::Schedule,
                "6:50-7:10,18:3018:50",
                BsbError::InvalidSchedule,
            ),
            (Datatype::Schedule, ",", BsbError::InvalidSchedule),
            (
                Datatype::Schedule,
                "6:50-7:10,",
                BsbError::InvalidSchedule,
            ),
            (Datatype::Schedule, " ", BsbError::InvalidSchedule),
            (
                Datatype::Schedule,
                "1:0-2:0,3:0-4:0,5:0-6:0,7:0-8:0",
                BsbError::InvalidSchedule,
            ),
        ];
        for (datatype, string, error) in from_string_error_testcases.into_iter() {
            let testcase = Value::from_str(string, datatype).expect_err("not an error");
            assert_eq!(testcase, error);
        }
    }

    #[test]
    fn test_value_default_for_datatype() {
        assert_eq!(
            Value::default_for_datatype(Datatype::Setting(2)),
            Value::Setting {
                flag: 0,
                setting: 0,
                max: 2
            }
        );
        assert_eq!(
            Value::default_for_datatype(Datatype::Byte),
            Value::Byte { flag: 0, value: 0 }
        );
        assert_eq!(
            Value::default_for_datatype(Datatype::Number),
            Value::Number { flag: 0, value: 0 }
        );
        assert_eq!(
            Value::default_for_datatype(Datatype::U32(3600)),
            Value::U32 {
                flag: 0,
                value: 0,
                factor: 3600
            }
        );
        assert_eq!(
            Value::default_for_datatype(Datatype::Float(10)),
            Value::Float {
                flag: 0,
                value: 0.0,
                factor: 10
            }
        );
        assert_eq!(
            Value::default_for_datatype(Datatype::DateTime),
            Value::DateTime {
                flag: 0,
                datetime: DateTime::from_timestamp(0, 0).unwrap().naive_utc()
            }
        );
        assert_eq!(
            Value::default_for_datatype(Datatype::Schedule),
            Value::Schedule(vec![(0, 0, 0, 0)])
        );
    }

    #[test]
    fn test_value_decode_errors() {
        // a set of error testcases to test the decoder (<datatype>, <encoded>, <error>)
        let error_testcases = vec![
            (Datatype::Setting(2), vec![0, 3], BsbError::InvalidSetting),
            (Datatype::Byte, vec![0], BsbError::InvalidPayloadLength),
            (Datatype::Number, vec![0, 0], BsbError::InvalidPayloadLength),
            (
                Datatype::U32(1),
                vec![0, 0, 0, 0],
                BsbError::InvalidPayloadLength,
            ),
            (
                Datatype::Float(10),
                vec![0, 0],
                BsbError::InvalidPayloadLength,
            ),
            (
                Datatype::DateTime,
                vec![0, 124, 11, 11, 1, 9, 36, 57],
                BsbError::InvalidPayloadLength,
            ),
            (
                Datatype::DateTime,
                vec![0, 124, 11, 11, 1, 25, 36, 57, 0],
                BsbError::InvalidDateTime,
            ),
            (
                Datatype::Schedule,
                vec![6, 50, 7, 10, 18, 30, 18],
                BsbError::InvalidSchedule,
            ),
            (
                Datatype::Schedule,
                vec![6, 50, 7, 10, 18, 30, 18, 60, 24 ^ 0x80, 0, 24, 0],
                BsbError::InvalidSchedule,
            ),
        ];
        for (datatype, bytes, error) in error_testcases.into_iter() {
            let testcase = Value::decode(&bytes, datatype).expect_err("not an error");
            assert_eq!(testcase, error);
        }
    }

    #[test]
    fn test_empty_schedule_multi_slot_wire_roundtrip() {
        // Real BSB controllers often return 3 disabled 4-byte slots for an empty schedule
        let wire = vec![
            0x18 ^ 0x80,
            0,
            24,
            0,
            0x18 ^ 0x80,
            0,
            24,
            0,
            0x18 ^ 0x80,
            0,
            24,
            0,
        ];
        let decoded = Value::decode(&wire, Datatype::Schedule).unwrap();
        assert_eq!(decoded, Value::Schedule(vec![]));
        assert_eq!(decoded.to_string(), "");

        let parsed = Value::from_str("", Datatype::Schedule).unwrap();
        assert_eq!(parsed, Value::Schedule(vec![]));
        assert_eq!(parsed.encode(), wire);
        assert_eq!(
            Value::decode(&parsed.encode(), Datatype::Schedule).unwrap(),
            Value::Schedule(vec![])
        );
        // Short 4-byte terminator payloads still decode cleanly
        assert_eq!(
            Value::decode(&[0x18 ^ 0x80, 0, 24, 0], Datatype::Schedule).unwrap(),
            Value::Schedule(vec![])
        );
    }

    #[test]
    fn test_value_is_disabled() {
        let active = Value::decode(&[0, 72], Datatype::Byte).unwrap();
        assert!(!active.is_disabled());

        let disabled = Value::decode(&[1, 0], Datatype::Byte).unwrap();
        assert!(disabled.is_disabled());
        assert_eq!(disabled.to_string(), "0");

        let sched = Value::Schedule(vec![]);
        assert!(!sched.is_disabled());
    }

    #[test]
    fn test_negative_float_with_flag_and_rounding_roundtrip() {
        // Negative temperature with flag=1 (e.g. set command)
        let parsed = Value::from_str("set -1.5", Datatype::Float(64)).unwrap();
        assert_eq!(
            parsed,
            Value::Float {
                flag: 1,
                value: -1.5,
                factor: 64,
            }
        );
        let encoded = parsed.encode();
        assert_eq!(encoded, vec![1, 0xff, 0xa0]);
        assert_eq!(Value::decode(&encoded, Datatype::Float(64)).unwrap(), parsed);

        // Rounding precision: 1.14_f32 * 50.0 = 56.999996, must round to 57 (not truncate to 56)
        for (factor, raw) in [
            (10_u8, -1_i16),
            (10, -29),
            (10, 29),
            (50, -57),
            (50, 57),
            (64, -1),
            (64, -32768),
            (64, 32767),
        ] {
            let [b0, b1] = raw.to_be_bytes();
            let bytes = vec![1, b0, b1];
            let decoded = Value::decode(&bytes, Datatype::Float(factor)).unwrap();
            assert_eq!(decoded.encode(), bytes, "factor={factor}, raw={raw}");
        }
    }
}
