use std::fmt::Display;

use serde::{Deserialize, Serialize};

use crate::{BsbError, Field, Frame, NamedValue, Value};

/// `FieldValue` contains information about the `Field` (via `field_id`) and the `Value`.
/// Due to the construction, it is guaranteed that the field is supported by this crate.
/// It can be used to render a datapoint
#[derive(Debug, PartialEq, Clone, Serialize, Deserialize)]
pub struct FieldValue {
    field_id: u32,
    value: Value,
}

impl FieldValue {
    /// Create a new `FieldValue` based on a `value` and a `field_id` that is
    /// guaranteed to exist if it returns a `FieldValue`
    pub fn new(field_id: u32, value: Value) -> Result<FieldValue, BsbError> {
        let field = Field::by_id(field_id).ok_or(BsbError::UnsupportedField)?;
        Ok(FieldValue {
            field_id: field.id(),
            value,
        })
    }

    /// Convert a `Frame` to a `FieldValue` if that `Field` is known
    pub fn from_frame(frame: &Frame) -> Result<FieldValue, BsbError> {
        let field = Field::by_id(frame.field_id()).ok_or(BsbError::UnsupportedField)?;
        let value = Value::decode(frame.payload(), field.datatype())?;
        Ok(FieldValue {
            field_id: frame.field_id(),
            value,
        })
    }

    /// Access `FieldValue.field().path` (e.g. for MQTT)
    pub fn path(&self) -> &'static str {
        self.field().path()
    }

    /// Access `FieldValue.field_id`
    pub fn field_id(&self) -> u32 {
        self.field_id
    }

    /// Access `FieldValue.field`
    pub fn field(&self) -> &'static Field {
        Field::by_id(self.field_id).expect("field is expected to exist due to construction")
    }

    /// Access `FieldValue.value`
    pub fn value(&self) -> &Value {
        &self.value
    }

    /// Access a mutable `FieldValue.value` reference
    pub fn value_mut(&mut self) -> &mut Value {
        &mut self.value
    }

    /// Create a `FieldValue` from a string representation based on the datatype.
    /// This is the reverse of Display for `FieldValue` which prints "`<fieldname>: <value_str>`"
    pub fn from_str(s: &str, field_id: u32) -> Result<FieldValue, BsbError> {
        let (name_str, value_str) = s.split_once(':').ok_or(BsbError::InvalidFieldValue)?;
        let field = Field::by_name(name_str.trim()).ok_or(BsbError::UnsupportedField)?;
        if field.id() != field_id {
            return Err(BsbError::InvalidFieldValue);
        }
        let value = Value::from_str(value_str.trim(), field.datatype())?;
        Ok(FieldValue { field_id, value })
    }

    /// Create a `FieldValue` from a string representatino of the value.
    /// This is the reverse of `FieldValue.value_str()`
    pub fn from_value_str(s: &str, field_id: u32) -> Result<FieldValue, BsbError> {
        let field = Field::by_id(field_id).ok_or(BsbError::UnsupportedField)?;
        let value = Value::from_str(s, field.datatype())?;
        Ok(FieldValue { field_id, value })
    }

    /// String representation of `FieldValue.value`
    pub fn value_str(&self) -> String {
        self.value.to_string()
    }

    /// Convert the payload value to byte representation
    pub fn encode(&self) -> Vec<u8> {
        self.value.encode()
    }

    /// Provide a default `FieldValue` for `Field`. The default is the Zero of this datatype
    pub fn default_for_field(field: &'static Field) -> FieldValue {
        FieldValue {
            field_id: field.id(),
            value: Value::default_for_datatype(field.datatype()),
        }
    }

    /// Creates a `NamedValue` from the `FieldValue`
    pub fn to_named_value(&self) -> NamedValue {
        NamedValue::new(self.field().name(), self.value_str())
    }

    /// Create a `FieldValue` from the `NameValue`
    pub fn from_named_value(named_value: &NamedValue) -> Result<FieldValue, BsbError> {
        let field = Field::by_name(named_value.name()).ok_or(BsbError::UnsupportedField)?;
        let value = Value::from_str(named_value.value(), field.datatype())?;
        Ok(FieldValue {
            field_id: field.id(),
            value,
        })
    }
}

impl Display for FieldValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.field(), self.value)
    }
}

#[cfg(test)]
mod tests {
    use crate::{BsbError, Field, Frame, NamedValue, Value};

    use super::FieldValue;

    fn create_test_field_value() -> FieldValue {
        FieldValue {
            field_id: 87890416,
            value: Value::Float {
                flag: 0,
                value: 1.5,
                factor: 10,
            },
        }
    }

    #[test]
    fn test_field_value_from_frame() {
        let frame = Frame::new(66, 0, 7, 87890416, vec![0, 0, 15]);
        let testcase = FieldValue::from_frame(&frame).unwrap();
        let want = create_test_field_value();
        assert_eq!(testcase, want);
    }

    #[test]
    fn test_field_value_from_str() {
        let testcase = FieldValue::from_str("water_pressure: 1.5", 87890416).unwrap();
        let want = create_test_field_value();
        assert_eq!(testcase, want);
    }

    #[test]
    fn test_invalid_field_value_from_str() {
        let testcase = FieldValue::from_str("invalid: 1.5", 87890416).expect_err("not an error");
        assert_eq!(testcase, BsbError::UnsupportedField);
        let testcase =
            FieldValue::from_str("water_pressure: invalid", 87890416).expect_err("not an error");
        assert!(matches!(testcase, BsbError::ParseFloatError(_)));
        let testcase =
            FieldValue::from_str("water_pressure 1.5", 87890416).expect_err("not an error");
        assert_eq!(testcase, BsbError::InvalidFieldValue);
        let testcase =
            FieldValue::from_str("water_pressure: 1.5", 0xdead_beef).expect_err("not an error");
        assert_eq!(testcase, BsbError::InvalidFieldValue);
    }

    #[test]
    fn test_field_value_from_value_str() {
        let testcase = FieldValue::from_value_str("1.5", 87890416).unwrap();
        let want = create_test_field_value();
        assert_eq!(testcase, want);
    }

    #[test]
    fn test_field_value_access_path() {
        let testcase = create_test_field_value().path();
        let want = "system/water_pressure";
        assert_eq!(testcase, want);
    }

    #[test]
    fn test_field_value_access_field() {
        let testcase = create_test_field_value().field();
        let want = Field::by_id(87890416).unwrap();
        assert_eq!(testcase, want);
    }

    #[test]
    fn test_field_value_access_value() {
        let test_field_value = create_test_field_value();
        let testcase = test_field_value.value();
        let want = &Value::Float {
            flag: 0,
            value: 1.5,
            factor: 10,
        };
        assert_eq!(testcase, want);
    }

    #[test]
    fn test_field_value_access_mut_flag() {
        let mut testcase = create_test_field_value();
        testcase.value_mut().set_flag(1);
        let want = Value::Float {
            flag: 1,
            value: 1.5,
            factor: 10,
        };
        assert_eq!(testcase.value, want);
    }

    #[test]
    fn test_field_value_to_value_str() {
        let testcase = create_test_field_value().value_str();
        let want = "1.5";
        assert_eq!(testcase, want);
    }

    #[test]
    fn test_field_value_to_string() {
        let testcase = create_test_field_value().to_string();
        let want = "water_pressure: 1.5".to_string();
        assert_eq!(testcase, want);
    }

    #[test]
    fn test_field_value_encode() {
        let testcase = create_test_field_value().encode();
        let want = vec![0, 0, 15];
        assert_eq!(testcase, want);
    }

    #[test]
    fn test_field_value_default_for_field() {
        let field = Field::by_id(87890416).unwrap();
        let testcase = FieldValue::default_for_field(field);
        let want = FieldValue {
            field_id: field.id(),
            value: Value::Float {
                flag: 0,
                value: 0.0,
                factor: 10,
            },
        };
        assert_eq!(testcase, want);
    }

    #[test]
    fn test_field_value_to_named_value() {
        let testcase = create_test_field_value().to_named_value();
        let want = NamedValue::new("water_pressure", "1.5".to_string());
        assert_eq!(testcase, want);
    }

    #[test]
    fn test_field_value_from_named_value() {
        let named_value = NamedValue::new("water_pressure", "1.5".to_string());
        let testcase = FieldValue::from_named_value(&named_value).unwrap();
        let want = create_test_field_value();
        assert_eq!(testcase, want);
    }

    #[test]
    fn test_field_value_from_named_value_invalid() {
        let named_value = NamedValue::new("invalid", "1.5".to_string());
        let testcase = FieldValue::from_named_value(&named_value).expect_err("not an error");
        assert_eq!(testcase, BsbError::UnsupportedField);
    }

    #[test]
    fn test_field_value_from_frame_invalid() {
        let frame = Frame::new(66, 0, 7, 222103850, vec![0, 3]);
        let testcase = FieldValue::from_frame(&frame).expect_err("not an error");
        assert_eq!(testcase, BsbError::InvalidSetting);
    }

    #[test]
    fn test_empty_schedule_field_roundtrip() {
        // Monday schedule IDs: heating_circuit_1_schedule_monday, heating_circuit_2_schedule_monday, warmwater_schedule_monday
        for field_id in [0x053d_0a8c, 0x063d_0a8c, 0x053d_0aa0] {
            let empty_wire = vec![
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
            let frame = Frame::new(66, 0, 7, field_id, empty_wire.clone());
            let decoded = FieldValue::from_frame(&frame).unwrap();
            assert_eq!(decoded.value(), &Value::Schedule(vec![]));
            assert_eq!(decoded.value_str(), "");

            let named = decoded.to_named_value();
            assert_eq!(named.value(), "");

            let from_named = FieldValue::from_named_value(&named).unwrap();
            assert_eq!(from_named, decoded);
            assert_eq!(from_named.encode(), empty_wire);

            let from_str = FieldValue::from_str(&decoded.to_string(), field_id).unwrap();
            assert_eq!(from_str, decoded);

            let named_from_str = NamedValue::from_str(&named.to_string()).unwrap();
            assert_eq!(named_from_str, named);
            assert_eq!(
                FieldValue::from_named_value(&named_from_str).unwrap(),
                decoded
            );
        }
    }

    #[test]
    fn test_wms24_live_capture_fields() {
        // Verified live payloads from Brötje WMS 24 C (ISR-Plus LMS 15)
        let cases: &[(u32, &[u8], &str, bool)] = &[
            (0x0d3d_093b, &[0, 1, 200, 249, 240], "8319", false), // 8330 burner_operating_hours
            (0x053d_08a5, &[0, 0, 0, 159, 140], "40844", false),  // 8331 burner_starts
            (0x053d_2feb, &[0, 1, 183, 242, 144], "8009", false), // 8338 burner_heating_hours
            (0x053d_2fec, &[0, 0, 34, 183, 128], "632", false),   // 8339 burner_warmwater_hours
            (0x053d_0826, &[0, 72], "72", false),                 // 8308 boiler_pump_speed
            (0x053d_0834, &[1, 0], "0", true),                    // 8326 burner_modulation (disabled)
            (0x093d_120f, &[0, 0, 247], "24.7", false),           // 2441 burner_power_heating_maximum
            (0x253d_0720, &[0, 4, 128], "18", false),             // 5020 warmwater_charging_boost
            (0x313d_071d, &[0, 1, 64], "5", false),               // 5024 warmwater_switching_diff
            (0x223d_0518, &[0, 8, 206], "35.21875", false),       // 8773 heating_circuit_2_flow_temperature
            (
                0x053d_0a8d,
                &[5, 30, 20, 30, 0x18 ^ 0x80, 0, 24, 0, 0x18 ^ 0x80, 0, 24, 0],
                "5:30-20:30",
                false,
            ), // 501 heating_circuit_1_schedule_tuesday
            (
                0x063d_0a8d,
                &[5, 30, 20, 30, 0x18 ^ 0x80, 0, 24, 0, 0x18 ^ 0x80, 0, 24, 0],
                "5:30-20:30",
                false,
            ), // 521 heating_circuit_2_schedule_tuesday
            (
                0x053d_0aa1,
                &[6, 50, 7, 10, 18, 30, 18, 50, 0x18 ^ 0x80, 0, 24, 0],
                "6:50-7:10,18:30-18:50",
                false,
            ), // 561 warmwater_schedule_tuesday
        ];

        for &(field_id, payload, expected_str, expected_disabled) in cases {
            let frame = Frame::new(66, 0, 7, field_id, payload.to_vec());
            let decoded = FieldValue::from_frame(&frame).unwrap();
            assert_eq!(decoded.value_str(), expected_str, "field_id={field_id:#x}");
            assert_eq!(
                decoded.value().is_disabled(),
                expected_disabled,
                "field_id={field_id:#x}"
            );
            assert_eq!(decoded.encode(), payload, "field_id={field_id:#x}");
        }
    }

    #[test]
    fn test_negative_float_field_roundtrip() {
        // heating_circuit_1_curve_shift (Float(64)) with flag=1 and negative offset
        let field_id = 0x2d3d_0610;
        let mut fv = FieldValue::from_value_str("-2.5", field_id).unwrap();
        fv.value_mut().set_flag(1);
        let encoded = fv.encode();
        assert_eq!(encoded, vec![1, 0xff, 0x60]);

        let frame = Frame::new(66, 0, 7, field_id, encoded);
        let decoded = FieldValue::from_frame(&frame).unwrap();
        assert_eq!(decoded, fv);
        assert_eq!(decoded.value_str(), "-2.5");

        let named = decoded.to_named_value();
        assert_eq!(named.value(), "-2.5");
        let from_named = FieldValue::from_named_value(&named).unwrap();
        assert_eq!(
            from_named.value(),
            &Value::Float {
                flag: 0,
                value: -2.5,
                factor: 64,
            }
        );
    }
}
