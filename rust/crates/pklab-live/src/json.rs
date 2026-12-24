use pklab_data::pyjson::float_repr;
use serde::Serialize;
use serde_json::ser::{Formatter, Serializer};
use serde_json::Value;
use std::io::{self, Write};

struct Python;

fn comma<W: ?Sized + Write>(writer: &mut W, first: bool) -> io::Result<()> {
    writer.write_all(if first { b"" } else { b", " })
}

impl Formatter for Python {
    fn write_f64<W: ?Sized + Write>(&mut self, writer: &mut W, value: f64) -> io::Result<()> {
        writer.write_all(float_repr(value).as_bytes())
    }

    fn begin_array_value<W: ?Sized + Write>(&mut self, out: &mut W, first: bool) -> io::Result<()> {
        comma(out, first)
    }

    fn begin_object_key<W: ?Sized + Write>(&mut self, out: &mut W, first: bool) -> io::Result<()> {
        comma(out, first)
    }

    fn begin_object_value<W: ?Sized + Write>(&mut self, writer: &mut W) -> io::Result<()> {
        writer.write_all(b": ")
    }
}

pub fn dumps(value: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    let written = value.serialize(&mut Serializer::with_formatter(&mut out, Python));
    debug_assert!(written.is_ok());
    out
}

pub fn tenth(value: f64) -> f64 {
    format!("{value:.1}").parse().unwrap_or(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn text_is_the_one_of_python() {
        let value = json!({"a": [1, 2.0, null], "é": "x\"\n\u{1}", "b": {}, "c": [], "d": 1e-7});
        assert_eq!(
            String::from_utf8(dumps(&value)).unwrap(),
            "{\"a\": [1, 2.0, null], \"é\": \"x\\\"\\n\\u0001\", \"b\": {}, \"c\": [], \"d\": 1e-07}"
        );
    }

    #[test]
    fn ties_round_to_even_like_python() {
        let cases = [
            (0.25, 0.2),
            (0.75, 0.8),
            (2.25, 2.2),
            (0.35, 0.3),
            (12.05, 12.1),
        ];
        for (value, rounded) in cases {
            assert_eq!(tenth(value), rounded, "{value}");
        }
    }
}
