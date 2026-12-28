//! V2 distinguishes numeric fields (arithmetic) from identifiers and raw draft text.
use serde_json::Value;
use std::borrow::Cow;

pub(crate) fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}

pub(crate) fn str_val(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}

/// Match JS String(value ?? '') including whole-valued JSON floats.
pub(crate) fn text(v: &Value) -> Cow<'_, str> {
    match v {
        Value::Null => Cow::Borrowed(""),
        Value::String(s) => Cow::Borrowed(s),
        Value::Number(n) if n.is_f64() => {
            let v = n.as_f64().unwrap_or_default();
            Cow::Owned(if v == 0. {
                "0".to_owned()
            } else {
                v.to_string()
            })
        }
        Value::Array(a) => Cow::Owned(a.iter().map(text).collect::<Vec<_>>().join(",")),
        Value::Object(_) => Cow::Borrowed("[object Object]"),
        _ => Cow::Owned(v.to_string()),
    }
}

pub(crate) fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

pub(crate) fn number(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| str_val(v).trim().parse().ok())
        .filter(|x| x.is_finite())
}

/// A number stored as an integer where possible makes read-back consistent with JSON.stringify.
pub(crate) fn numeric(n: f64) -> Value {
    if n.fract() == 0. && n.abs() <= 9_007_199_254_740_991. {
        Value::from(n as i64)
    } else {
        Value::from(n)
    }
}

/// Same decimal syntax as V2 validLength. Invalid quantities must stay in the draft verbatim.
pub(crate) fn length(v: &Value) -> Option<f64> {
    let raw = text(v);
    let raw = raw.trim();
    let (whole, frac) = raw
        .split_once('.')
        .map_or((raw, None), |(a, b)| (a, Some(b)));
    if !(1..=7).contains(&whole.len())
        || !whole.bytes().all(|c| c.is_ascii_digit())
        || frac
            .is_some_and(|s| !(1..=3).contains(&s.len()) || !s.bytes().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    raw.parse().ok()
}

/// Round the actual binary product like Number(product.toFixed(places)). Rust's
/// formatter uses ties-to-even, whereas the old tables round exact halves away from zero.
pub(crate) fn weight(quantity: &Value, unit: &Value, places: u32) -> Value {
    let (Some(q), Some(w)) = (number(quantity), number(unit)) else {
        return "".into();
    };
    let n = q * w;
    if !n.is_finite() {
        return "".into();
    }
    if n == 0. || n.abs() >= (1u64 << 52) as f64 {
        return numeric(n);
    }
    let bits = n.abs().to_bits();
    let exponent = ((bits >> 52) & 2047) as u32;
    let shift = 1075 - exponent;
    if shift >= 128 {
        return 0.into();
    }
    let fraction = (bits & ((1u64 << 52) - 1)) | (1u64 << 52);
    let scale = 10u128.pow(places);
    let rounded = ((fraction as u128) * scale + (1u128 << (shift - 1))) >> shift;
    numeric((rounded as f64 / scale as f64).copysign(n))
}

pub(crate) fn display_width(s: &str) -> usize {
    s.chars().map(|c| if c as u32 > 255 { 2 } else { 1 }).sum()
}

pub(crate) fn column_name(mut zero_based: usize) -> String {
    let mut name = Vec::new();
    loop {
        name.push((b'A' + (zero_based % 26) as u8) as char);
        if zero_based < 26 {
            break;
        }
        zero_based = zero_based / 26 - 1;
    }
    name.into_iter().rev().collect()
}
