//! 材料库、只读 DBF 导入和分阶段工程对账。工程与报表沿用版本 2 的 JSON 交换格式。
#![forbid(unsafe_code)]

mod business;
mod catalog;
mod compare;
mod dbf;
mod tables;

pub use business::{Batch, open_business};
pub use catalog::{Catalog, swap_copy};
pub use compare::compare;
pub use dbf::{read_dbf, read_library, read_table};
use serde_json::Value;
pub use tables::{
    compare_editions, coverage, fields, init_library, internal, map_old_row, merge_table, original,
    reset_fit,
};

fn arr(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap_or("").trim()
}

fn text(v: &Value) -> String {
    match v {
        Value::Number(n) if n.is_f64() => n.as_f64().unwrap_or_default().to_string(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => s(v).to_owned(),
    }
}

fn code(raw: &str) -> String {
    raw.trim().to_uppercase()
}

fn positive_dn(raw: &str) -> bool {
    !raw.is_empty()
        && raw.len() <= 5
        && !raw.starts_with('0')
        && raw.bytes().all(|c| c.is_ascii_digit())
}

fn normalized(raw: &str, compact: bool) -> String {
    let mut value = tc_mto::normalize(raw).to_uppercase();
    if compact {
        value.retain(|c| !c.is_whitespace())
    }
    value
}
