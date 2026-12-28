use serde_json::Value;

pub const CATS: [&str; 12] = [
    "AGZ", "BFM", "CWT", "DGJ", "EQT", "FFL", "GSK", "BLT", "NUT", "PINS", "EINS", "COAT",
];
pub const GROUP_FIELDS: [&str; 12] = [
    "cat", "grade", "dn", "pn", "name", "spec", "material", "strength", "standard", "unit", "note",
    "weight",
];
pub const EDIT_FIELDS: [&str; 10] = [
    "name", "spec", "dn", "pn", "material", "standard", "note", "strength", "unit", "weight",
];

pub fn category(cat: &str) -> &str {
    match cat {
        "AGZ" => "管道",
        "BFM" => "阀门",
        "CWT" => "弯头",
        "DGJ" => "大小头及三通",
        "EQT" => "其他管件",
        "FFL" => "法兰",
        "GSK" => "垫片",
        "BLT" => "螺栓及螺柱",
        "NUT" => "螺母",
        "PINS" => "管道绝热",
        "EINS" => "设备绝热",
        "COAT" => "管道防腐",
        _ => cat,
    }
}

pub fn rows(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
pub fn s(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}

pub fn raw(v: &Value) -> String {
    match v {
        Value::String(st) => st.clone(),
        Value::Null => String::new(),
        Value::Number(n) if n.is_f64() => n.as_f64().unwrap_or_default().to_string(),
        _ => v.to_string(),
    }
}

pub fn trim(t: &str) -> &str {
    t.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
}
pub fn txt(v: &Value) -> String {
    if let Some(t) = v.as_str() {
        trim(t).to_owned()
    } else {
        raw(v)
    }
}
pub fn code(v: &Value) -> String {
    txt(v).to_uppercase()
}
pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(t) => !t.is_empty(),
        _ => true,
    }
}
pub fn alt<'a>(v: &'a Value, otherwise: &'a Value) -> &'a Value {
    if truthy(v) { v } else { otherwise }
}
pub fn or_text(v: &Value, otherwise: impl Into<String>) -> String {
    let t = txt(v);
    if t.is_empty() { otherwise.into() } else { t }
}
pub fn compact(a: &[&str]) -> String {
    a.iter()
        .copied()
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}
/// JSON numbers corresponding to a JavaScript integer must stay integers on disk.
pub fn number(n: f64) -> Value {
    if n.fract() == 0.0 && n.abs() <= 9_007_199_254_740_991.0 {
        (n as i64).into()
    } else {
        Value::from(n)
    }
}
pub fn numeric(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(st) if trim(st).is_empty() => 0.0,
        Value::String(st) => trim(st).parse().unwrap_or(f64::NAN),
        Value::Bool(b) => {
            if *b {
                1.0
            } else {
                0.0
            }
        }
        Value::Null => 0.0,
        _ => f64::NAN,
    }
}
fn digits(t: &str, max: usize) -> bool {
    !t.is_empty() && t.len() <= max && t.bytes().all(|x| x.is_ascii_digit())
}
pub fn valid_dn(t: &str) -> bool {
    digits(t, 5) && !t.starts_with('0')
}
pub fn valid_count(t: &str) -> bool {
    digits(trim(t), 7)
}
fn decimal(t: &str, places: usize) -> bool {
    let t = trim(t);
    match t.split_once('.') {
        Some((w, f)) => digits(w, 7) && digits(f, places),
        None => digits(t, 7),
    }
}
pub fn valid_length(t: &str) -> bool {
    decimal(t, 3)
}
pub fn precision(t: &str) -> bool {
    decimal(t, 4)
}
pub fn count_unit(u: &str) -> bool {
    matches!(
        u,
        "根" | "套" | "个" | "片" | "只" | "台" | "件" | "组" | "支" | "对" | "副" | "块"
    )
}
pub fn valid_factor(t: &str) -> bool {
    let t = trim(t);
    t == "1" || (t.starts_with("1.") && valid_length(t) && t.parse::<f64>().is_ok_and(|f| f <= 1.1))
}
pub fn valid_output_qty(t: &str, unit: &str, cat: &str) -> bool {
    if count_unit(trim(unit)) {
        valid_count(t)
    } else if matches!(cat, "PINS" | "EINS" | "COAT") {
        precision(t)
    } else {
        valid_length(t)
    }
}

pub fn normalize(st: &str) -> String {
    let mut out = String::with_capacity(st.len());
    let clean = trim(st)
        .replace("%%c", "Φ")
        .replace("%%C", "Φ")
        .replace("%%d", "°")
        .replace("%%D", "°");
    let mut chars = clean.chars().peekable();
    let mut digit = false;
    while let Some(c) = chars.next() {
        if digit && matches!(c, 'x' | 'X') && chars.peek().is_some_and(char::is_ascii_digit) {
            out.push('×');
        } else {
            out.push(c);
        }
        digit = c.is_ascii_digit();
    }
    out
}

pub fn source_key(x: &Value) -> String {
    format!("{}:{}", s(&x["id"]), s(&x["cat"]))
}
