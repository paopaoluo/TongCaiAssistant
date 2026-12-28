//! Field mapping and the small, id-keyed index shared by both project formats.
//! Cells borrow the project/report at paint time. No cloned project or cached
//! cell strings to leak from a previously visible row when scrolling.
use serde_json::Value;
use std::{borrow::Cow, collections::HashMap, sync::Arc};

#[derive(Clone, Copy)]
pub(super) struct Column {
    pub key: &'static str,
    pub title: &'static str,
    pub width: f32,
}

impl Column {
    pub fn editable(self, flange: bool) -> bool {
        match self.key {
            "tag" | "pos" | "media" | "ins" | "seq" | "cat" | "sum" => false,
            "joints" | "gasket" => flange,
            _ => true,
        }
    }

    pub fn right(self) -> bool {
        matches!(
            self.key,
            "qty" | "dn" | "pos" | "weight" | "sum" | "joints" | "gasket"
        )
    }
}

const fn column(key: &'static str, title: &'static str, width: f32) -> Column {
    Column { key, title, width }
}

pub(super) const QTY: usize = 2;
pub(super) const COLUMNS: [Column; 21] = [
    column("tag", "管段编号", 183.0),
    column("name", "名称", 204.0),
    column("qty", "数量", 94.0),
    column("spec", "技术规格", 164.0),
    column("dn", "公称直径", 77.0),
    column("pn", "Pn", 66.0),
    column("material", "材料", 112.0),
    column("note", "备注", 153.0),
    column("grade", "管道等级", 88.0),
    column("pos", "序号", 68.0),
    column("media", "物料代号", 92.0),
    column("ins", "保温代号", 84.0),
    column("unit", "单位", 58.0),
    column("weight", "单重", 90.0),
    column("sum", "总重", 106.0),
    column("seq", "管段序号", 110.0),
    column("cat", "排序号", 72.0),
    column("thermal", "保温材料", 125.0),
    column("joints", "连接副数", 86.0),
    column("gasket", "垫片厚度", 86.0),
    column("standard", "标准号", 166.0),
];

pub(super) fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn text(v: &Value) -> Cow<'_, str> {
    match v {
        Value::String(s) => Cow::Borrowed(s),
        Value::Number(n) if n.is_f64() => Cow::Owned(n.as_f64().unwrap_or_default().to_string()),
        Value::Number(n) => Cow::Owned(n.to_string()),
        Value::Bool(b) => Cow::Borrowed(if *b { "true" } else { "false" }),
        _ => Cow::Borrowed(""),
    }
}

pub(super) struct Row {
    pub id: Arc<str>,
    pub line: usize,
    item: usize,
    draft: Option<usize>,
    anomaly: bool,
    pub flange: bool,
    pub top: f32,
}

#[derive(Default)]
pub(super) struct Index {
    pub rows: Vec<Row>,
    pub by_id: HashMap<Arc<str>, usize>,
    pub flanges: Vec<usize>,
    pub height: f32,
    pub line_count: usize,
    pub draft_count: usize,
    pub row_height: f32,
    pub gap: f32,
    pub project: String,
    valve: HashMap<(String, String), usize>,
    medium: HashMap<String, usize>,
}

impl Index {
    pub fn build(p: &Value, r: &Value, row_height: f32, gap: f32) -> Self {
        let lines = list(&p["lines"]);
        let draft = list(&r["draft"]);
        let mut result = Self {
            rows: Vec::with_capacity(draft.len()),
            by_id: HashMap::with_capacity(draft.len()),
            line_count: lines.len(),
            draft_count: draft.len(),
            project: text(&p["id"]).into_owned(),
            row_height,
            gap,
            ..Self::default()
        };
        // Only keep source indices: a valve model may already contain its
        // own DN suffix, which must never be stripped like an appended DN.
        for (i, valve) in list(&p["valves"]).iter().enumerate() {
            result.valve.insert(
                (
                    text(&valve["物料代号"]).trim().to_uppercase(),
                    text(&valve["管道等级"]).trim().to_uppercase(),
                ),
                i,
            );
        }
        for (i, medium) in list(&p["media"]).iter().enumerate() {
            result
                .medium
                .insert(text(&medium["物料代号"]).trim().to_uppercase(), i);
        }
        for (line, l) in lines.iter().enumerate() {
            for (item, it) in list(&l["items"]).iter().enumerate() {
                let Some(id) = it["id"].as_str().filter(|s| !s.is_empty()) else {
                    continue;
                };
                if result.by_id.contains_key(id) {
                    continue; // An ambiguous id cannot be used as a second edit target.
                }
                let id: Arc<str> = id.into();
                let n = result.rows.len();
                if result.rows.last().is_some_and(|prev| prev.line != line) {
                    result.height += gap;
                }
                let flange = it["cat"] == "FFL";
                if flange {
                    result.flanges.push(n);
                }
                result.by_id.insert(Arc::clone(&id), n);
                result.rows.push(Row {
                    id,
                    line,
                    item,
                    draft: None,
                    anomaly: false,
                    flange,
                    top: result.height,
                });
                result.height += row_height;
            }
        }
        for (n, state) in draft.iter().enumerate() {
            if let Some(i) = state["id"].as_str().and_then(|id| result.by_id.get(id)) {
                result.rows[*i].draft = Some(n);
            }
        }
        for fit in list(&r["fits"]) {
            if fit["state"] == "异常"
                && let Some(i) = fit["id"].as_str().and_then(|id| result.by_id.get(id))
            {
                result.rows[*i].anomaly = true;
            }
        }
        result
    }

    pub fn visible(&self, top: f32, bottom: f32) -> std::ops::Range<usize> {
        self.rows
            .partition_point(|row| row.top + self.row_height <= top)
            ..self.rows.partition_point(|row| row.top < bottom)
    }

    pub fn hit(&self, y: f32) -> Option<usize> {
        let i = self
            .rows
            .partition_point(|row| row.top <= y)
            .checked_sub(1)?;
        (y < self.rows[i].top + self.row_height).then_some(i)
    }

    /// Vertical movement stays in the same field, including sparse flange fields.
    pub fn vertical(&self, row: usize, column: usize, backwards: bool) -> Option<usize> {
        if COLUMNS[column].editable(false) {
            return if backwards {
                row.checked_sub(1)
            } else {
                (row + 1 < self.rows.len()).then_some(row + 1)
            };
        }
        let i = if backwards {
            self.flanges.partition_point(|&n| n < row).checked_sub(1)?
        } else {
            self.flanges.partition_point(|&n| n <= row)
        };
        self.flanges.get(i).copied()
    }

    pub fn tab(&self, row: usize, column: usize, backwards: bool) -> Option<(usize, usize)> {
        let mut index = row * COLUMNS.len() + column;
        loop {
            index = if backwards {
                index.checked_sub(1)?
            } else {
                index + 1
            };
            let (row, col) = (index / COLUMNS.len(), index % COLUMNS.len());
            if COLUMNS[col].editable(self.rows.get(row)?.flange) {
                return Some((row, col));
            }
        }
    }

    pub fn data<'a>(&'a self, n: usize, p: &'a Value, r: &'a Value) -> Record<'a> {
        let row = &self.rows[n];
        let line = &p["lines"][row.line];
        let item = &line["items"][row.item];
        let resolved = &r["resolved"][row.id.as_ref()];
        let draft = row.draft.map_or(&Value::Null, |i| &r["draft"][i]);
        Record {
            index: self,
            project: p,
            line,
            item,
            resolved,
            draft,
            anomaly: row.anomaly,
            n,
        }
    }
}

pub(super) struct Record<'a> {
    index: &'a Index,
    project: &'a Value,
    line: &'a Value,
    item: &'a Value,
    resolved: &'a Value,
    draft: &'a Value,
    anomaly: bool,
    n: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Quantity {
    Ok,
    Blank,
    Zero,
    Held,
    Removed,
}

impl Quantity {
    pub fn message(self) -> &'static str {
        match self {
            Self::Ok => "计入汇总",
            Self::Blank => "尚未填写数量，确认没有时填 0",
            Self::Zero => "明确为零，不进入汇总",
            Self::Held => "待补或配套异常，请核对材料与配套",
            Self::Removed => "已在正式表中删除或调零",
        }
    }
}

impl<'a> Record<'a> {
    fn raw(&self, field: &str) -> Cow<'a, str> {
        text(&self.item[field])
    }

    fn effective(&self, field: &str) -> Cow<'a, str> {
        if self.resolved[field].is_null() {
            let raw = self.raw(field);
            if matches!(field, "dn" | "grade") && raw.is_empty() {
                return text(&self.line[field]);
            }
            raw
        } else {
            text(&self.resolved[field])
        }
    }

    // The report's specification may include the DN added by the resolver.
    // Only the editable part belongs in the entry sheet.
    fn spec(&self) -> Cow<'a, str> {
        let raw = self.raw("spec");
        if !raw.is_empty() {
            return raw;
        }
        let category = self.item["cat"].as_str().unwrap_or_default();
        if !matches!(category, "CWT" | "BFM") {
            return raw;
        }
        if category == "BFM" && (!self.index.valve.is_empty() || !self.index.medium.is_empty()) {
            let media = text(&self.line["media"]).trim().to_uppercase();
            let model = if self.resolved["useMedium"] == true {
                self.index
                    .medium
                    .get(&media)
                    .map(|&i| &self.project["media"][i])
            } else {
                let grade = self.effective("grade").trim().to_uppercase();
                self.index
                    .valve
                    .get(&(media, grade))
                    .map(|&i| &self.project["valves"][i])
            };
            if let Some(source) = model {
                return text(&source["阀门型号"]);
            }
        }
        let spec = self.resolved["spec"].as_str().unwrap_or_default();
        let dn = format!("DN{}", self.effective("dn"));
        let part = if category == "CWT" {
            spec.strip_prefix(&dn)
                .and_then(|s| s.strip_prefix([',', ' ']))
                .unwrap_or(if spec == dn { "" } else { spec })
        } else {
            spec.strip_suffix(&dn)
                .and_then(|s| s.strip_suffix([',', ' ']))
                .unwrap_or(spec)
        };
        Cow::Borrowed(part.trim())
    }

    pub fn value(&self, column: usize) -> Cow<'a, str> {
        let key = COLUMNS[column].key;
        match key {
            "tag" | "media" | "ins" | "seq" => text(&self.line[key]),
            "qty" if self.item[key].is_null() => text(&self.draft["raw"]),
            "qty" | "weight" | "thermal" | "gasket" | "joints" | "material" | "standard" => {
                self.raw(key)
            }
            "sum" => self.total(None),
            "pos" => Cow::Owned((self.n + 1).to_string()),
            "cat" => Cow::Borrowed(match self.item["cat"].as_str().unwrap_or_default() {
                "GSK" => "GDP",
                "BLT" => "HLS",
                "NUT" => "ILM",
                category => category,
            }),
            "spec" => self.spec(),
            _ => self.effective(key),
        }
    }

    pub fn total(&self, editing: Option<(&str, &str)>) -> Cow<'static, str> {
        let number = |key: &str| {
            let raw = match editing {
                Some((k, val)) if k == key => Cow::Borrowed(val),
                _ => self.raw(key),
            };
            raw.trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite() && *v >= 0.0)
        };
        if let (Some(qty), Some(weight)) = (number("qty"), number("weight")) {
            let sum = qty * weight;
            if sum.is_finite() {
                // Match Number(product.toFixed(3)): positive halfway cases
                // round up rather than to even. A fused comparison avoids
                // inventing a tie by first rounding product * 1000.
                let frac = sum.fract();
                let lower = (frac * 1000.).floor();
                let up = frac.mul_add(1000., -(lower + 0.5)) >= 0.;
                let thousandths = if up { lower + 1. } else { lower };
                // Form the decimal numerator before division. Adding a
                // separately rounded fraction can change the last bit.
                let scaled = sum.trunc() * 1000. + thousandths;
                let rounded = if scaled < (1_u64 << f64::MANTISSA_DIGITS) as f64 {
                    scaled / 1000.
                } else {
                    // Adjacent binary64 values are already > 0.001 apart.
                    sum
                };
                return Cow::Owned(rounded.to_string());
            }
        }
        Cow::Borrowed("")
    }

    pub fn quantity(&self, editing: Option<&str>) -> Quantity {
        // Focusing a valid-looking number should not clear a warning about
        // another missing field, the material selection or a flange fit.
        if editing.is_none_or(|s| s == self.value(QTY)) {
            if self.anomaly {
                return Quantity::Held;
            }
            match self.draft["status"].as_str() {
                Some("ok") => return Quantity::Ok,
                Some("blank") => return Quantity::Blank,
                Some("held") => return Quantity::Held,
                Some("zero") => return Quantity::Zero,
                Some("removed") => return Quantity::Removed,
                _ => {}
            }
        }
        let raw = self.value(QTY);
        let raw = editing.unwrap_or(&raw).trim();
        if raw.is_empty() {
            return Quantity::Blank;
        }
        let continuous = self.item["cat"] == "AGZ"
            || (matches!(self.item["cat"].as_str(), Some("DGJ" | "EQT"))
                && matches!(
                    self.item["unit"].as_str(),
                    Some("m" | "m²" | "m³" | "kg" | "t")
                ));
        let (integer, fraction) = raw
            .split_once('.')
            .map_or((raw, None), |(i, f)| (i, Some(f)));
        let digits = |s: &str, limit| {
            !s.is_empty() && s.len() <= limit && s.bytes().all(|b| b.is_ascii_digit())
        };
        if !digits(integer, 7) || fraction.is_some_and(|f| !continuous || !digits(f, 3)) {
            Quantity::Held
        } else if raw.bytes().all(|b| matches!(b, b'0' | b'.')) {
            Quantity::Zero
        } else {
            Quantity::Ok
        }
    }

    pub fn title(&self, col: usize, shown: &str) -> String {
        if col == QTY {
            let status = self.quantity(None);
            let reason = self.draft["reason"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or(status.message());
            return if shown.is_empty() {
                reason.to_owned()
            } else {
                format!("{shown}  ·  {reason}")
            };
        }
        let key = COLUMNS[col].key;
        if shown.is_empty() && matches!(key, "spec" | "material" | "standard") {
            let resolved = text(&self.resolved[key]);
            if !resolved.is_empty() {
                return format!("正式表将带出 {resolved}");
            }
        }
        shown.to_owned()
    }

    pub fn missing_name(&self) -> &'static str {
        match self.item["cat"].as_str().unwrap_or_default() {
            "AGZ" => "管道 · 待补名称",
            "BFM" => "阀门 · 待补名称",
            "FFL" => "法兰 · 待补名称",
            "CWT" => "弯头 · 待补名称",
            "DGJ" => "大小头及三通 · 待补名称",
            "EQT" => "其他管件 · 待补名称",
            "GSK" => "垫片 · 待补名称",
            "BLT" => "螺栓及螺柱 · 待补名称",
            "NUT" => "螺母 · 待补名称",
            _ => "待补名称",
        }
    }
}
