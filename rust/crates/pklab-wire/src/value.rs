use std::collections::HashMap;

use pklab_data::pyjson::float_repr;

use crate::error::{Error, Result};

const HTTP_DEPTH: usize = 985;
const STREAM_DEPTH: usize = 984;
const MAX_INT_DIGITS: usize = 4300;

#[derive(Clone, Debug, Default)]
pub enum Value {
    #[default]
    Null,
    Bool(bool),
    Int(i64),
    Big(String),
    Float(f64),
    Str(String),
    Odd(Vec<u32>),
    List(Vec<Value>),
    Dict(Dict),
}

#[derive(Clone, Debug, Default)]
pub struct Dict(Vec<(String, Value)>);

static NULL: Value = Value::Null;

impl Dict {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with(mut self, key: &str, value: impl Into<Value>) -> Self {
        self.set(key, value);
        self
    }

    pub fn set(&mut self, key: &str, value: impl Into<Value>) {
        let value = value.into();
        match self.0.iter_mut().find(|(name, _)| name == key) {
            Some(entry) => entry.1 = value,
            None => self.0.push((key.to_string(), value)),
        }
    }

    pub fn find(&self, key: &str) -> Option<&Value> {
        self.0
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value)
    }

    pub fn get(&self, key: &str) -> &Value {
        self.find(key).unwrap_or(&NULL)
    }

    pub fn has(&self, key: &str) -> bool {
        self.find(key).is_some()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.0.iter().map(|(key, value)| (key.as_str(), value))
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn merge(mut self, other: Dict) -> Self {
        for (key, value) in other.0 {
            self.set(&key, value);
        }
        self
    }

    pub fn str(&self, key: &str) -> Result<&str> {
        self.get(key).as_str().ok_or(Error::Crash("column type"))
    }

    pub fn int(&self, key: &str) -> Result<i64> {
        self.get(key).as_int().ok_or(Error::Crash("column type"))
    }

    pub fn float(&self, key: &str) -> Result<f64> {
        match self.get(key) {
            Value::Float(value) => Ok(*value),
            Value::Int(value) => Ok(*value as f64),
            _ => Err(Error::Crash("column type")),
        }
    }
}

impl From<bool> for Value {
    fn from(value: bool) -> Self {
        Value::Bool(value)
    }
}

impl From<i64> for Value {
    fn from(value: i64) -> Self {
        Value::Int(value)
    }
}

impl From<f64> for Value {
    fn from(value: f64) -> Self {
        Value::Float(value)
    }
}

impl From<&str> for Value {
    fn from(value: &str) -> Self {
        Value::Str(value.to_string())
    }
}

impl From<String> for Value {
    fn from(value: String) -> Self {
        Value::Str(value)
    }
}

impl From<Dict> for Value {
    fn from(value: Dict) -> Self {
        Value::Dict(value)
    }
}

impl<T: Into<Value>> From<Vec<T>> for Value {
    fn from(value: Vec<T>) -> Self {
        Value::List(value.into_iter().map(Into::into).collect())
    }
}

impl<T: Into<Value>> From<Option<T>> for Value {
    fn from(value: Option<T>) -> Self {
        value.map_or(Value::Null, Into::into)
    }
}

impl Value {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(text) => Some(text),
            _ => None,
        }
    }

    pub fn as_int(&self) -> Option<i64> {
        match self {
            Value::Int(value) => Some(*value),
            _ => None,
        }
    }

    pub fn int_in(&self, low: i64, high: i64) -> Option<i64> {
        self.as_int().filter(|value| (low..=high).contains(value))
    }

    pub fn as_dict(&self) -> Option<&Dict> {
        match self {
            Value::Dict(dict) => Some(dict),
            _ => None,
        }
    }

    pub fn as_list(&self) -> Option<&[Value]> {
        match self {
            Value::List(items) => Some(items),
            _ => None,
        }
    }

    pub fn is_null(&self) -> bool {
        matches!(self, Value::Null)
    }

    pub fn is_true(&self) -> bool {
        matches!(self, Value::Bool(true))
    }

    pub fn truthy(&self) -> bool {
        match self {
            Value::Null => false,
            Value::Bool(flag) => *flag,
            Value::Int(value) => *value != 0,
            Value::Big(_) | Value::Odd(_) => true,
            Value::Float(value) => *value != 0.0,
            Value::Str(text) => !text.is_empty(),
            Value::List(items) => !items.is_empty(),
            Value::Dict(dict) => !dict.is_empty(),
        }
    }

    pub fn equals_int(&self, other: i64) -> bool {
        match self {
            Value::Int(value) => *value == other,
            Value::Bool(flag) => i64::from(*flag) == other,
            Value::Float(value) => *value == other as f64,
            _ => false,
        }
    }

    pub fn equals_str(&self, other: &str) -> bool {
        self.as_str() == Some(other)
    }

    pub fn same(&self, other: &Value) -> bool {
        match (self, other) {
            (Value::Null, Value::Null) => true,
            (Value::Str(a), Value::Str(b)) => a == b,
            (Value::Odd(a), Value::Odd(b)) => a == b,
            (Value::Big(a), Value::Big(b)) => a == b,
            (Value::Float(a), Value::Float(b)) => a == b,
            (Value::Int(a), _) => other.equals_int(*a),
            (Value::Bool(a), _) => other.equals_int(i64::from(*a)),
            (_, Value::Int(b)) => self.equals_int(*b),
            (_, Value::Bool(b)) => self.equals_int(i64::from(*b)),
            (Value::List(a), Value::List(b)) => {
                a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.same(y))
            }
            (Value::Dict(a), Value::Dict(b)) => {
                a.len() == b.len()
                    && a.iter()
                        .all(|(key, value)| b.find(key).is_some_and(|found| found.same(value)))
            }
            _ => false,
        }
    }

    pub fn dumps(&self) -> String {
        self.write_all(true, ", ", ": ")
    }

    pub fn dumps_raw(&self) -> String {
        self.write_all(false, ", ", ": ")
    }

    pub fn dumps_compact(&self) -> String {
        self.write_all(true, ",", ":")
    }

    fn write_all(&self, ascii: bool, comma: &str, colon: &str) -> String {
        let mut out = String::new();
        self.write(ascii, comma, colon, &mut out);
        out
    }

    fn write(&self, ascii: bool, comma: &str, colon: &str, out: &mut String) {
        match self {
            Value::Null => out.push_str("null"),
            Value::Bool(flag) => out.push_str(if *flag { "true" } else { "false" }),
            Value::Int(value) => out.push_str(&value.to_string()),
            Value::Big(digits) => out.push_str(digits),
            Value::Float(value) => out.push_str(&float_repr(*value)),
            Value::Str(text) => write_text(text.chars().map(|c| c as u32), ascii, out),
            Value::Odd(points) => write_text(points.iter().copied(), ascii, out),
            Value::List(items) => {
                out.push('[');
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        out.push_str(comma);
                    }
                    item.write(ascii, comma, colon, out);
                }
                out.push(']');
            }
            Value::Dict(dict) => {
                out.push('{');
                for (index, (key, item)) in dict.iter().enumerate() {
                    if index > 0 {
                        out.push_str(comma);
                    }
                    write_text(key.chars().map(|c| c as u32), ascii, out);
                    out.push_str(colon);
                    item.write(ascii, comma, colon, out);
                }
                out.push('}');
            }
        }
    }
}

fn write_text(points: impl Iterator<Item = u32>, ascii: bool, out: &mut String) {
    out.push('"');
    for point in points {
        match (point, char::from_u32(point)) {
            (0x22, _) => out.push_str("\\\""),
            (0x5c, _) => out.push_str("\\\\"),
            (0x0a, _) => out.push_str("\\n"),
            (0x0d, _) => out.push_str("\\r"),
            (0x09, _) => out.push_str("\\t"),
            (0x08, _) => out.push_str("\\b"),
            (0x0c, _) => out.push_str("\\f"),
            (0x20..=0x7e, Some(c)) => out.push(c),
            (0x7f.., Some(c)) if !ascii => out.push(c),
            (_, Some(c)) => {
                for unit in c.encode_utf16(&mut [0; 2]) {
                    out.push_str(&format!("\\u{unit:04x}"));
                }
            }
            (_, None) => out.push_str(&format!("\\u{point:04x}")),
        }
    }
    out.push('"');
}

pub fn from_points(points: Vec<u32>) -> Value {
    match points.iter().map(|&point| char::from_u32(point)).collect() {
        Some(text) => Value::Str(text),
        None => Value::Odd(points),
    }
}

fn key_name(points: Vec<u32>) -> String {
    match from_points(points) {
        Value::Odd(points) => points.iter().fold(String::from("\0odd"), |name, point| {
            name + &format!(":{point:x}")
        }),
        Value::Str(text) => text,
        _ => String::new(),
    }
}

pub fn loads_bytes(bytes: &[u8]) -> Result<Value> {
    parse(&decode(bytes)?, HTTP_DEPTH)
}

pub fn loads(text: &str) -> Result<Value> {
    parse(
        &text.chars().map(|c| c as u32).collect::<Vec<_>>(),
        STREAM_DEPTH,
    )
}

fn decode(bytes: &[u8]) -> Result<Vec<u32>> {
    let (first, second) = (bytes.first().copied(), bytes.get(1).copied());
    if bytes.starts_with(&[0, 0, 0xfe, 0xff]) {
        return decode_wide(&bytes[4..], 4, true);
    }
    if bytes.starts_with(&[0xff, 0xfe, 0, 0]) {
        return decode_wide(&bytes[4..], 4, false);
    }
    if bytes.starts_with(&[0xfe, 0xff]) {
        return decode_wide(&bytes[2..], 2, true);
    }
    if bytes.starts_with(&[0xff, 0xfe]) {
        return decode_wide(&bytes[2..], 2, false);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]) {
        return decode_utf8(rest);
    }
    if bytes.len() >= 4 {
        if first == Some(0) {
            let size = if second != Some(0) { 2 } else { 4 };
            return decode_wide(bytes, size, true);
        }
        if second == Some(0) {
            let size = if bytes[2] != 0 || bytes[3] != 0 { 2 } else { 4 };
            return decode_wide(bytes, size, false);
        }
    } else if bytes.len() == 2 {
        if first == Some(0) {
            return decode_wide(bytes, 2, true);
        }
        if second == Some(0) {
            return decode_wide(bytes, 2, false);
        }
    }
    decode_utf8(bytes)
}

fn decode_wide(bytes: &[u8], size: usize, big: bool) -> Result<Vec<u32>> {
    if !bytes.len().is_multiple_of(size) {
        return Err(Error::Invalid);
    }
    let units: Vec<u32> = bytes
        .chunks_exact(size)
        .map(|unit| {
            let fold = |value: u32, byte: &u8| value << 8 | u32::from(*byte);
            if big {
                unit.iter().fold(0, fold)
            } else {
                unit.iter().rev().fold(0, fold)
            }
        })
        .collect();
    if size == 4 {
        return if units.iter().all(|&unit| unit <= 0x10ffff) {
            Ok(units)
        } else {
            Err(Error::Invalid)
        };
    }
    let mut points = Vec::with_capacity(units.len());
    let mut units = units.into_iter().peekable();
    while let Some(unit) = units.next() {
        let low = units.peek().copied().unwrap_or(0);
        if (0xd800..0xdc00).contains(&unit) && (0xdc00..0xe000).contains(&low) {
            units.next();
            points.push(0x10000 + ((unit - 0xd800) << 10) + (low - 0xdc00));
        } else {
            points.push(unit);
        }
    }
    Ok(points)
}

fn decode_utf8(mut bytes: &[u8]) -> Result<Vec<u32>> {
    let mut points = Vec::with_capacity(bytes.len());
    loop {
        match std::str::from_utf8(bytes) {
            Ok(text) => {
                points.extend(text.chars().map(|c| c as u32));
                return Ok(points);
            }
            Err(error) => {
                let (valid, rest) = bytes.split_at(error.valid_up_to());
                points.extend(String::from_utf8_lossy(valid).chars().map(|c| c as u32));
                match rest {
                    [0xed, second @ 0xa0..=0xbf, third @ 0x80..=0xbf, tail @ ..] => {
                        points
                            .push(0xd000 | u32::from(second & 0x3f) << 6 | u32::from(third & 0x3f));
                        bytes = tail;
                    }
                    _ => return Err(Error::Invalid),
                }
            }
        }
    }
}

struct Parser<'a> {
    text: &'a [u32],
    at: usize,
    most: usize,
}

#[derive(Default)]
struct Fields {
    entries: Vec<(String, Value)>,
    places: HashMap<String, usize>,
}

impl Fields {
    fn set(&mut self, key: String, value: Value) {
        match self.places.get(&key) {
            Some(&place) => self.entries[place].1 = value,
            None => {
                self.places.insert(key.clone(), self.entries.len());
                self.entries.push((key, value));
            }
        }
    }
}

enum Open {
    List(Vec<Value>),
    Dict(Fields, String),
}

fn parse(text: &[u32], most: usize) -> Result<Value> {
    let mut parser = Parser { text, at: 0, most };
    parser.skip();
    let value = parser.value()?;
    parser.skip();
    if parser.at == text.len() {
        Ok(value)
    } else {
        Err(Error::Invalid)
    }
}

impl Parser<'_> {
    fn peek(&self) -> u32 {
        self.text.get(self.at).copied().unwrap_or(u32::MAX)
    }

    fn next(&mut self) -> u32 {
        let point = self.peek();
        self.at += 1;
        point
    }

    fn skip(&mut self) {
        while matches!(self.peek(), 0x20 | 0x09 | 0x0a | 0x0d) {
            self.at += 1;
        }
    }

    fn word(&mut self, word: &str, value: Value) -> Option<Value> {
        let end = self.at + word.len();
        let found = self.text.get(self.at..end)?;
        if found.iter().copied().eq(word.chars().map(|c| c as u32)) {
            self.at = end;
            Some(value)
        } else {
            None
        }
    }

    fn value(&mut self) -> Result<Value> {
        let mut stack: Vec<Open> = Vec::new();
        loop {
            let opening = self.peek();
            let mut done = match opening {
                0x5b | 0x7b => {
                    if stack.len() >= self.most {
                        return Err(Error::Crash("recursion"));
                    }
                    self.at += 1;
                    self.skip();
                    if self.peek() == opening + 2 {
                        self.at += 1;
                        if opening == 0x5b {
                            Value::List(Vec::new())
                        } else {
                            Value::Dict(Dict::new())
                        }
                    } else if opening == 0x5b {
                        stack.push(Open::List(Vec::new()));
                        continue;
                    } else {
                        let key = self.key()?;
                        stack.push(Open::Dict(Fields::default(), key));
                        continue;
                    }
                }
                0x22 => {
                    self.at += 1;
                    from_points(self.string()?)
                }
                _ => self.scalar()?,
            };
            loop {
                let Some(open) = stack.pop() else {
                    return Ok(done);
                };
                self.skip();
                let mark = self.next();
                match open {
                    Open::List(mut items) => {
                        items.push(done);
                        if mark == 0x2c {
                            self.skip();
                            stack.push(Open::List(items));
                            break;
                        }
                        if mark != 0x5d {
                            return Err(Error::Invalid);
                        }
                        done = Value::List(items);
                    }
                    Open::Dict(mut fields, key) => {
                        fields.set(key, done);
                        if mark == 0x2c {
                            self.skip();
                            let key = self.key()?;
                            stack.push(Open::Dict(fields, key));
                            break;
                        }
                        if mark != 0x7d {
                            return Err(Error::Invalid);
                        }
                        done = Value::Dict(Dict(fields.entries));
                    }
                }
            }
        }
    }

    fn scalar(&mut self) -> Result<Value> {
        let special = match self.peek() {
            0x6e => self.word("null", Value::Null),
            0x74 => self.word("true", Value::Bool(true)),
            0x66 => self.word("false", Value::Bool(false)),
            0x4e => self.word("NaN", Value::Float(f64::NAN)),
            0x49 => self.word("Infinity", Value::Float(f64::INFINITY)),
            0x2d => self.word("-Infinity", Value::Float(f64::NEG_INFINITY)),
            _ => None,
        };
        match special {
            Some(value) => Ok(value),
            None => self.number(),
        }
    }

    fn key(&mut self) -> Result<String> {
        if self.next() != 0x22 {
            return Err(Error::Invalid);
        }
        let key = key_name(self.string()?);
        self.skip();
        if self.next() != 0x3a {
            return Err(Error::Invalid);
        }
        self.skip();
        Ok(key)
    }

    fn hex(&mut self) -> Result<u32> {
        let mut value = 0;
        for _ in 0..4 {
            let digit = char::from_u32(self.next())
                .and_then(|c| c.to_digit(16))
                .ok_or(Error::Invalid)?;
            value = value << 4 | digit;
        }
        Ok(value)
    }

    fn string(&mut self) -> Result<Vec<u32>> {
        let mut points = Vec::new();
        loop {
            match self.next() {
                0x22 => return Ok(points),
                0x5c => {
                    let escape = self.next();
                    points.push(match escape {
                        0x22 | 0x5c | 0x2f => escape,
                        0x62 => 0x08,
                        0x66 => 0x0c,
                        0x6e => 0x0a,
                        0x72 => 0x0d,
                        0x74 => 0x09,
                        0x75 => {
                            let high = self.hex()?;
                            let mark = self.at;
                            if (0xd800..0xdc00).contains(&high)
                                && self.next() == 0x5c
                                && self.next() == 0x75
                            {
                                match self.hex() {
                                    Ok(low) if (0xdc00..0xe000).contains(&low) => {
                                        0x10000 + ((high - 0xd800) << 10) + (low - 0xdc00)
                                    }
                                    _ => {
                                        self.at = mark;
                                        high
                                    }
                                }
                            } else {
                                self.at = mark;
                                high
                            }
                        }
                        _ => return Err(Error::Invalid),
                    });
                }
                point if point < 0x20 || point == u32::MAX => return Err(Error::Invalid),
                point => points.push(point),
            }
        }
    }

    fn digits(&mut self) -> usize {
        let start = self.at;
        while (0x30..=0x39).contains(&self.peek()) {
            self.at += 1;
        }
        self.at - start
    }

    fn number(&mut self) -> Result<Value> {
        let start = self.at;
        if self.peek() == 0x2d {
            self.at += 1;
        }
        let digits = if self.peek() == 0x30 {
            self.at += 1;
            1
        } else {
            self.digits()
        };
        if digits == 0 {
            return Err(Error::Invalid);
        }
        let mut float = false;
        let mark = self.at;
        if self.peek() == 0x2e {
            self.at += 1;
            if self.digits() > 0 {
                float = true;
            } else {
                self.at = mark;
            }
        }
        let mark = self.at;
        if matches!(self.peek(), 0x65 | 0x45) {
            self.at += 1;
            if matches!(self.peek(), 0x2b | 0x2d) {
                self.at += 1;
            }
            if self.digits() > 0 {
                float = true;
            } else {
                self.at = mark;
            }
        }
        let literal: String = self.text[start..self.at]
            .iter()
            .filter_map(|&point| char::from_u32(point))
            .collect();
        if float {
            return literal
                .parse()
                .map(Value::Float)
                .map_err(|_| Error::Invalid);
        }
        match literal.parse() {
            Ok(value) => Ok(Value::Int(value)),
            Err(_) if digits > MAX_INT_DIGITS => Err(Error::Invalid),
            Err(_) => Ok(Value::Big(literal)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn again(text: &str) -> Option<String> {
        loads(text).ok().map(|value| value.dumps())
    }

    #[test]
    fn documents_come_back_as_python_writes_them() {
        let cases = [
            ("[1,2.0,-0,-0.0,1e400]", "[1, 2.0, 0, -0.0, Infinity]"),
            (r#"{"b":1,"a":2,"b":3}"#, r#"{"b": 3, "a": 2}"#),
            (
                r#""\ud83d\ude00 \ud83d é""#,
                r#""\ud83d\ude00 \ud83d \u00e9""#,
            ),
            (
                "123456789012345678901234567890",
                "123456789012345678901234567890",
            ),
            (" [ NaN , true , null ] ", "[NaN, true, null]"),
        ];
        for (text, expected) in cases {
            assert_eq!(again(text).as_deref(), Some(expected));
        }
    }

    #[test]
    fn malformed_documents_are_invalid() {
        for text in [
            "",
            "[1,]",
            "{\"a\":1,}",
            "{1:2}",
            "01",
            "1.",
            "-",
            "\"\t\"",
            "\"\\x\"",
            "[1] x",
            "nul",
            "{\"a\"}",
            "[",
            "\"\\u12g4\"",
        ] {
            assert!(matches!(loads(text), Err(Error::Invalid)), "{text}");
        }
        for bytes in [&b"\xff"[..], b"\"\xc3\"", b"\xff\xfe1", b"\"\xf8\x88\""] {
            assert!(matches!(loads_bytes(bytes), Err(Error::Invalid)));
        }
    }

    #[test]
    fn nesting_is_bounded_without_using_the_stack() {
        let nested = |open: &str, close: &str, depth: usize| {
            format!("{}1{}", open.repeat(depth), close.repeat(depth))
        };
        for (open, close) in [("[", "]"), ("{\"a\":", "}")] {
            assert!(loads(&nested(open, close, STREAM_DEPTH)).is_ok());
            assert!(loads_bytes(nested(open, close, HTTP_DEPTH).as_bytes()).is_ok());
            for depth in [HTTP_DEPTH + 1, 100_000] {
                let text = nested(open, close, depth);
                assert!(matches!(loads_bytes(text.as_bytes()), Err(Error::Crash(_))));
            }
        }
    }

    proptest! {
        #[test]
        fn hostile_bytes_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..200)) {
            let _ = loads_bytes(&bytes);
        }

        #[test]
        fn hostile_text_is_stable(text in "[\\[\\]{}:,\"0-9eE.+\\-a-fu\\\\ ]{0,40}") {
            if let Some(once) = again(&text) {
                prop_assert_eq!(again(&once), Some(once));
            }
        }
    }
}
