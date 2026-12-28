//! 管段和材料计算。项目、行标识、底稿覆盖键和结果沿用工程交换格式。
//!
//! 文件输入可用 [`restore`] 校验并还原，也可对已解析的工程调用 [`validate`]。
//! 管段录入使用 [`preview`] 和 [`insert`]，批量解析材料可复用 [`Lookup`]。
//!
//! ```
//! let order = tc_mto::ORDER.map(String::from);
//! let line = tc_mto::parse_tag("qz-01-DN040-gx", &order)?;
//! assert_eq!(line["tag"], "QZ-01-40-GX");
//! assert_eq!(line["ins"], "");
//! # Ok::<(), String>(())
//! ```
//!
//! [`build`] 计算当前工程。附表来源由上游核对后，将过期类别交给
//! [`build_with_stale`]。几何量初始化与历史对账由相应调用方处理。
//! `resolved` 按底稿行标识保留调整前的材料，含空量和零量。
//! `details` 含待补行，导出与后续计算使用 `usable` 和 `totals`。
//! `allFeatures` 保留隐藏管段的工况，`features` 只含可见管段。
//!
//! `sourceTotals["行标识:类别"]` 保存组合键、类别、原量、系数、计入量、
//! 来源数 `sourceCount` 和从零开始的 `totalIndex`。可用 [`source_total`]
//! 取回完整总表行及其 `sources`，避免对每条来源都重复存储整组名单。
#![forbid(unsafe_code)]

use serde_json::{Value, json};
use std::fmt::Write;
mod confirmation;
mod entry;
mod lookup;
mod replace;
mod report;
mod tables;
mod validate;
mod value;
pub use confirmation::{confirmation_current, confirmation_key, fit_key};
pub use entry::{
    amend, apply_factor_draft, edit_formal, identity, insert, paste_item, preview, reset_fit,
    template,
};
pub use lookup::{Lookup, resolve};
pub use replace::{preview_formal, replace_items};
pub use report::{build, build_with_stale, source_total};
pub use tables::{TABLE_NAMES, fields, init_library, key_for, key_names, merge_table, table_rows};
pub use validate::{project_text, restore, validate};
pub use value::{
    category, count_unit, normalize, valid_count, valid_dn, valid_factor, valid_length,
    valid_output_qty,
};

pub const ORDER: [&str; 5] = ["media", "seq", "dn", "grade", "ins"];

pub fn uid() -> String {
    let mut bytes = [0; 12];
    getrandom::fill(&mut bytes).expect("系统随机数源不可用");
    let mut id = String::with_capacity(24);
    for b in bytes {
        write!(&mut id, "{b:02x}").expect("字符串写入失败");
    }
    id
}

pub fn item(cat: &str) -> Value {
    let unit = match cat {
        "AGZ" => "m",
        "FFL" => "片",
        _ => "个",
    };
    json!({"id":uid(),"cat":cat,"qty":"","dn":"","grade":"","name":"","spec":"",
        "material":"","standard":"","pn":"","note":"","unit":unit,"joints":"",
        "gasket":"","boltConfirmed":false})
}

pub fn parse_tag(text: &str, order: &[String]) -> Result<Value, String> {
    if order.len() != ORDER.len() || ORDER.iter().any(|k| !order.iter().any(|v| v == k)) {
        return Err("各字段位置只能选择一次".into());
    }
    let raw = value::trim(text)
        .to_uppercase()
        .replace(['－', '–', '—', '−', '‑'], "-");
    let mut parts: Vec<_> = raw.split('-').map(value::trim).collect();
    if parts.len() == 4
        && let Some(i) = order.iter().position(|f| f == "ins")
    {
        parts.insert(i, "");
    }
    if parts.len() != 5 {
        return Err("需含 4 或 5 段，检查分隔符".into());
    }
    let mut line = json!({});
    let mut normalized = Vec::with_capacity(5);
    for (field, value) in order.iter().zip(parts) {
        if value.encode_utf16().count() > 70 {
            return Err("字段超过 70 字符".into());
        }
        let result = if field == "dn" {
            let n = value.strip_prefix("DN").unwrap_or(value).trim_start();
            if n.len() > 5
                || !n.bytes().all(|c| c.is_ascii_digit())
                || n.trim_start_matches('0').is_empty()
            {
                return Err("公称直径需为正整数".into());
            }
            n.trim_start_matches('0')
        } else {
            if (field != "ins" && value.is_empty())
                || !value.chars().all(|c| {
                    c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '$' | '/' | '一'..='龥')
                })
            {
                return Err("代号为空或包含特殊字符".into());
            }
            value
        };
        line[field] = result.into();
        if !result.is_empty() {
            normalized.push(result);
        }
    }
    line["tag"] = normalized.join("-").into();
    Ok(line)
}
