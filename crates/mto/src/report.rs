use crate::{Lookup, lookup::NAMED_DN, value::*};
use regex::Regex;
use serde_json::{Map, Value, json};
use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

mod fit;
mod totals;

const NONE: &Value = &Value::Null;
const FIT_FIELDS: &[&str] = &[
    "grade", "dn", "pn", "name", "spec", "material", "strength", "standard", "unit",
];
static ANGLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[0-9]+(?:°|度)").unwrap());
static ONLY_DN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^DN\s*[0-9]+[,，]?\s*$").unwrap());
static FLANGE_DN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s*(?:PL|SO|WN|SW|TH|BL)\s*([0-9]{1,5})(?:[^0-9]|$)").unwrap()
});
static FLANGE_PN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:^|[,，;；/\s－–—-])PN\s*([0-9]+(?:\.[0-9]+)?)(?:[,，;；/\s－–—-]|$)")
        .unwrap()
});
static GRADE_PN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^PN\s*([0-9]+(?:\.[0-9]+)?)$").unwrap());

fn capture(re: &Regex, t: &str) -> Option<f64> {
    re.captures(t)?.get(1)?.as_str().parse().ok()
}
fn different(a: &Value, b: &Value, keys: &[&str]) -> bool {
    keys.iter().any(|&k| a[k] != b[k])
}

#[derive(Default)]
struct Issues(Vec<Value>);
impl Issues {
    fn push(&mut self, l: &Value, it: &Value, code: &str, msg: impl AsRef<str>, level: &str) {
        self.0.push(
            json!({"lineId":s(&l["id"]),"tag":or_text(&l["tag"],"工程"),"id":s(&it["id"]),
            "cat":s(&it["cat"]),"code":code,"msg":msg.as_ref(),"level":level}),
        );
    }
    fn error(&mut self, l: &Value, it: &Value, code: &str, msg: impl AsRef<str>) {
        self.push(l, it, code, msg, "error");
    }
    fn review(&mut self, l: &Value, it: &Value, code: &str, msg: impl AsRef<str>) {
        self.push(l, it, code, msg, "review");
    }
}

/// 同一材料行只在内部 details 中存储一次，其余名单记下标。
struct Report<'p> {
    p: &'p Value,
    idx: Lookup<'p>,
    lines: HashMap<&'p str, &'p Value>,
    issues: Issues,
    by_line: Map<String, Value>,
    seen: HashSet<String>,
    resolved: Map<String, Value>,
    draft: Vec<Value>,
    details: Vec<Value>,
    usable: Vec<usize>,
    held: Vec<Value>,
    fits: Vec<Value>,
}

impl<'p> Report<'p> {
    fn new(p: &'p Value) -> Result<Self, String> {
        if !p["db"].is_object() || !p["lines"].is_array() {
            return Err("工程缺少管段表或材料库".into());
        }
        let mut lines = HashMap::new();
        let mut ids = HashSet::new();
        for l in rows(&p["lines"]) {
            if !l["items"].is_array() || !l["id"].is_string() {
                return Err("管段行结构不正确".into());
            }
            let id = s(&l["id"]);
            if !ids.insert(id) {
                return Err("记录标识重复".into());
            }
            lines.insert(id, l);
            for it in rows(&l["items"]) {
                if !it["id"].is_string() {
                    return Err("材料行缺少标识".into());
                }
                if !ids.insert(s(&it["id"])) {
                    return Err("记录标识重复".into());
                }
            }
        }
        for it in rows(&p["extra"]).iter().chain(rows(&p["manual"])) {
            if !it["id"].is_string() {
                return Err("手工或附表材料行缺少标识".into());
            }
            if !ids.insert(s(&it["id"])) {
                return Err("记录标识重复".into());
            }
        }
        Ok(Self {
            p,
            idx: Lookup::new(p)?,
            lines,
            issues: Issues::default(),
            by_line: Map::new(),
            seen: HashSet::new(),
            resolved: Map::new(),
            draft: vec![],
            details: vec![],
            usable: vec![],
            held: vec![],
            fits: vec![],
        })
    }

    fn apply(&mut self, x: &mut Value) -> Result<bool, String> {
        x["baseQty"] = x["qty"].clone();
        x["baseUnit"] = x["unit"].clone();
        let id = source_key(x);
        let c = &self.p["formal"][&id];
        if !truthy(c) {
            return Ok(false);
        }
        self.seen.insert(id);
        if truthy(&c["hide"]) {
            return Ok(true);
        }
        let unit_changed = c
            .get("baseUnit")
            .is_some_and(|u| txt(u) != txt(&x["baseUnit"]));
        for k in EDIT_FIELDS {
            if k == "unit" && unit_changed {
                continue;
            }
            if c[k].is_string() {
                x[k] = txt(&c[k]).into();
            }
        }
        if let Some(qty) = c.get("qty") {
            let q = txt(qty);
            let discrete = count_unit(s(&x["unit"]));
            // 旧工程未保存原单位。历史连续量不可在改为计件后阻止整份工程保存。
            let old_fraction = c.get("baseUnit").is_none()
                && c.get("baseQty").is_some()
                && discrete
                && !valid_count(&q)
                && precision(&q);
            if unit_changed
                || old_fraction
                || c.get("baseQty")
                    .is_some_and(|v| numeric(v) != numeric(&x["qty"]))
            {
                let l = self.lines.get(s(&x["lineId"])).copied().unwrap_or(NONE);
                self.issues.error(
                    l,
                    x,
                    "FORMAL_STALE",
                    format!(
                        "{} 底稿用量或单位已变，分表原调整量 {q} 暂停使用，请复核",
                        s(&x["name"])
                    ),
                );
            } else if !precision(&q) || (discrete && !valid_count(&q)) {
                return Err(format!("分表调整数量不合法：{}", s(&x["tag"])));
            } else {
                x["qty"] = number(numeric(qty));
            }
        }
        x["ref"] = format!("{}（正式表调整）", s(&x["ref"])).into();
        x["modified"] = true.into();
        Ok(false)
    }

    fn hold(&mut self, mut x: Value, why: &str) {
        x["hold"] = why.into();
        self.held.push(x);
    }

    fn accept(&mut self, x: &mut Value, l: &Value, it: &Value, mut reasons: Vec<String>) {
        if txt(&x["name"]).is_empty() {
            reasons.push("名称未填".into());
        }
        if txt(&x["unit"]).is_empty() {
            reasons.push("单位未填".into());
        }
        let qty = x["qty"].as_f64().unwrap_or(f64::NAN);
        if !qty.is_finite() || qty < 0.0 || (count_unit(s(&x["unit"])) && qty.fract() != 0.0) {
            reasons.push("数量无效".into());
        }
        if truthy(&x["lineId"]) && txt(&x["spec"]).is_empty() {
            reasons.push("规格未填".into());
        }
        if truthy(&x["weight"]) && !valid_length(&txt(&x["weight"])) {
            self.issues.error(l, it, "WEIGHT", "单重无效，未计算总重");
            x["weight"] = "".into();
        }
        if !reasons.is_empty() {
            let mut seen = HashSet::new();
            reasons.retain(|r| seen.insert(r.clone()));
            x["hold"] = reasons.join("。").into();
            self.held.push(x.clone());
        } else if qty > 0.0 {
            self.usable.push(self.details.len());
        }
        self.details.push(x.clone());
    }

    fn check_item(
        &mut self,
        l: &Value,
        it: &Value,
        x: &Value,
        prior: &Value,
        g: &Value,
    ) -> Vec<String> {
        let mut pending = vec![];
        let cat = s(&x["cat"]);
        let dn = s(&x["dn"]);
        let spec = s(&x["spec"]);
        let table = txt(&g["管子壁厚表"]);
        macro_rules! reject {
            ($c:expr,$m:expr) => {{
                let msg: String = $m.into();
                self.issues.error(l, it, $c, &msg);
                pending.push(msg);
            }};
        }
        if !valid_dn(dn) {
            reject!("DN", "公称直径需为正整数");
        }
        if g.is_null() {
            reject!(
                "ITEM_GRADE",
                format!("材料行等级 {} 未定义", s(&x["grade"]))
            );
        }
        if !truthy(&x["name"]) {
            reject!(
                "NAME",
                if cat == "BFM" {
                    "未选阀门，请填写名称或维护物料和等级对应的阀门"
                } else {
                    "材料名称未填"
                }
            );
        }
        if cat == "AGZ" && spec.is_empty() && self.idx.pipe_options(&table, dn).len() > 1 {
            reject!(
                "PIPE_CHOICE",
                format!("DN{dn} 有多条壁厚记录，打开材料与配套选择规格")
            );
        }
        if spec.is_empty() {
            if cat == "AGZ" {
                reject!("SPEC", format!("DN{dn} 未匹配壁厚，请选择规格或维护壁厚表"));
            } else {
                reject!("SPEC", "缺少技术规格或型号");
            }
        }
        if !truthy(&x["unit"]) {
            reject!("UNIT", "缺少单位");
        }
        if matches!(cat, "AGZ" | "BFM" | "CWT" | "FFL")
            && capture(&NAMED_DN, spec).is_some_and(|n| n != numeric(&x["dn"]))
        {
            reject!("SPEC_DN", "手填规格中的 DN 与该行公称直径不同");
        }
        if cat == "AGZ"
            && !spec.is_empty()
            && !g.is_null()
            && (!txt(&it["spec"]).is_empty() || truthy(&x["modified"]))
        {
            let known = self.idx.pipe_dns(&table, spec);
            if !known.is_empty() && !known.iter().any(|n| n == dn) {
                reject!(
                    "PIPE_SPEC_DN",
                    format!(
                        "{spec} 在本管表对应 DN{}，与本行 DN{dn} 不符",
                        known.join("、DN")
                    )
                );
            } else if known.is_empty() && table != "无" {
                self.issues.review(
                    l,
                    it,
                    "PIPE_MANUAL",
                    format!("本管表未见手填规格 {spec}，请核实项目数据"),
                );
            }
        }
        if cat == "BFM" && truthy(&x["useMedium"]) && !truthy(&it["name"]) {
            self.issues.review(
                l,
                it,
                "VALVE_FALLBACK",
                "未见此组合的专用阀门，按物料初选带入，待核实",
            );
        }
        if !truthy(&x["material"]) {
            self.issues.review(l, it, "MAT", "缺少材料，请查项目选用表");
        }
        if !truthy(&x["standard"]) {
            self.issues.review(l, it, "STANDARD", "未填写标准号");
        }
        if cat == "CWT" && !truthy(&g["弯头代号"]) && txt(&it["spec"]).is_empty() {
            if !ANGLE.is_match(s(&x["name"])) && ONLY_DN.is_match(spec) {
                reject!("ELBOW", "弯头只有口径，请补充角度或技术规格");
            } else {
                self.issues.review(l, it, "ELBOW", "请核对弯头角度及系列");
            }
        }
        if cat == "AGZ"
            && truthy(&x["modified"])
            && prior["dn"] != x["dn"]
            && prior["spec"] == x["spec"]
        {
            reject!("PIPE_DN", "分表已改公称直径但未改管规格，请确认");
        }
        if cat == "FFL" {
            if capture(&FLANGE_DN, spec).is_some_and(|n| n != numeric(&x["dn"])) {
                reject!("SPEC_DN", "法兰规格口径与本行 DN 不符，暂停配套");
            }
            if let (Some(a), Some(b)) = (capture(&FLANGE_PN, spec), capture(&GRADE_PN, s(&x["pn"])))
                && a != b
            {
                reject!("SPEC_PN", "法兰规格中的 PN 与本行压力等级不同，暂停配套");
            }
            if !g.is_null() && code(&x["pn"]) != code(&g["PN"]) {
                reject!(
                    "FLANGE_OVERRIDE",
                    "法兰 PN 与当前行等级不符，暂停计入及带出配套件"
                );
            }
        }
        pending
    }

    fn material(&mut self, l: &Value, it: &Value, draft: &fit::DraftParts) -> Result<(), String> {
        let prior = self.idx.resolve(l, it);
        let cat = s(&it["cat"]);
        self.resolved.insert(s(&it["id"]).to_owned(), prior.clone());
        let raw = txt(&it["qty"]);
        let mut state = json!({"id":it["id"],"lineId":l["id"],"tag":l["tag"],"cat":cat,"raw":raw,
            "status":"ok","source":alt(&it["sourceRow"],&json!("")),"reason":""});
        let continuous = cat == "AGZ"
            || (matches!(cat, "DGJ" | "EQT")
                && matches!(s(&it["unit"]), "m" | "m²" | "m³" | "kg" | "t"));
        if raw.is_empty() {
            let why = format!("{}尚未填数量，确认没有时填 0", category(cat));
            self.issues.error(l, it, "MISSING_QTY", &why);
            state["status"] = "blank".into();
            state["reason"] = why.into();
        } else if !(if continuous {
            valid_length(&raw)
        } else {
            valid_count(&raw)
        }) {
            let why = if continuous {
                "数量需非负，最多 7 位整数和 3 位小数"
            } else {
                "件数需为非负整数，最多 7 位"
            };
            self.issues.error(l, it, "QUANTITY", why);
            state["status"] = "held".into();
            state["reason"] = why.into();
            let mut invalid = prior;
            invalid["qty"] = it["qty"].clone();
            self.hold(invalid, why);
        } else if numeric(&prior["qty"]) == 0.0 {
            state["status"] = "zero".into();
            if cat == "FFL" && !txt(&it["joints"]).is_empty() && numeric(&it["joints"]) != 0.0 {
                self.issues.error(
                    l,
                    it,
                    "JOINT_ZERO",
                    "法兰数量为 0，但仍填有连接副数，请核对",
                );
            }
        } else {
            let mut x = prior.clone();
            let removed = self.apply(&mut x)?;
            if cat == "FFL"
                && (removed || x["qty"] != prior["qty"] || different(&x, &prior, FIT_FIELDS))
            {
                self.issues.review(
                    l,
                    it,
                    "FORMAL_FIT",
                    "法兰正式表有调整，请核对数量、等级、连接副数及由此生成的配套件",
                );
            }
            if removed || !truthy(&x["qty"]) {
                state["status"] = "removed".into();
                state["reason"] = "正式表删除或调零，未计入".into();
                self.issues.review(
                    l,
                    it,
                    "FORMAL_REMOVED",
                    "正式表删除或调零，未计入。可撤销或清除正式表调整。",
                );
            } else {
                let g = self.idx.grade(s(&x["grade"]));
                let pending = self.check_item(l, it, &x, &prior, g);
                self.accept(&mut x, l, it, pending);
                if truthy(&x["hold"]) {
                    state["status"] = "held".into();
                    state["reason"] = x["hold"].clone();
                } else if cat == "FFL" {
                    let fit = self.fit(l, it, &x, &prior, g, draft)?;
                    self.fits.push(fit);
                }
            }
        }
        self.draft.push(state);
        Ok(())
    }

    fn line(&mut self, l: &Value) -> Result<(), String> {
        let grade = s(&l["grade"]);
        let g = self.idx.grade(grade);
        if g.is_null() {
            self.issues.error(
                l,
                NONE,
                "GRADE",
                format!("未定义管道等级 {grade}，请按项目等级表补录，不能用相近代号代替"),
            );
        }
        if grade == "L1E" && g["PN"] == "PN10" {
            self.issues.review(
                l,
                NONE,
                "LIB_VERSION",
                "L1E 在历史截图为 PN16，本库为 PN10，请核对项目等级。",
            );
        }
        if txt(&l["start"]).is_empty() || txt(&l["end"]).is_empty() {
            self.issues.review(l, NONE, "ENDS", "起点或终点尚未填写");
        }
        if rows(&l["items"]).is_empty() {
            self.issues.error(l, NONE, "EMPTY", "没有材料行");
        }
        let before = self.usable.len();
        let draft = fit::DraftParts::for_line(l);
        for it in rows(&l["items"]) {
            self.material(l, it, &draft)?;
        }
        self.by_line.insert(
            s(&l["id"]).to_owned(),
            json!({"issues":[],"count":self.usable.len()-before}),
        );
        Ok(())
    }

    fn extra(&mut self, it: &Value, duplicates: &HashSet<String>) -> Result<(), String> {
        let tag = or_text(&it["tag"], "附表");
        let l = &json!({"tag":tag,"id":""});
        let source = truthy(&it["source"]);
        if it["cat"] == "EINS" && source && duplicates.contains(&code(&it["tag"])) {
            self.hold(it.clone(), "设备位号重复，请更正并刷新");
            return Ok(());
        }
        let q = txt(&it["qty"]);
        if !precision(&q) {
            let reason = "附表数量未填或不合法";
            self.issues.error(l, it, "EXTRA_QTY", reason);
            self.hold(it.clone(), reason);
            return Ok(());
        }
        if numeric(&it["qty"]) == 0.0 {
            return Ok(());
        }
        if txt(&it["name"]).is_empty() || txt(&it["unit"]).is_empty() {
            self.issues.error(l, it, "EXTRA", "附表名称或单位未填");
        }
        if count_unit(s(&it["unit"])) && !valid_count(&q) {
            self.issues
                .error(l, it, "EXTRA_COUNT", "附表计件数量必须为整数");
        }
        let reference = if source {
            format!("附表计算 {}", raw(&it["tag"]))
        } else {
            "项目附表".into()
        };
        let mut x = json!({"id":it["id"],"lineId":"","tag":tag,"cat":it["cat"],"qty":number(numeric(&it["qty"])),
            "ref":reference,"auto":false,"source":alt(&it["source"],&json!("")),
            "cold":it["cat"]=="PINS"&&code(&it["ins"]).starts_with('C')});
        for k in GROUP_FIELDS.iter().skip(1) {
            x[*k] = txt(&it[*k]).into();
        }
        if !self.apply(&mut x)? {
            self.accept(&mut x, l, it, vec![]);
        }
        Ok(())
    }

    fn manual(&mut self, m: &Value) {
        let l = self.lines.get(s(&m["lineId"])).copied().unwrap_or(NONE);
        if truthy(&m["lineId"]) && l.is_null() {
            self.issues
                .error(NONE, m, "ORPHAN", "手工材料的来源管段已不存在，未计入");
            return;
        }
        let mut rec = m.clone();
        rec["qty"] = number(m.get("qty").map_or(f64::NAN, numeric));
        rec["ref"] = "手动插入".into();
        rec["tag"] = or_text(&l["tag"], or_text(&m["tag"], "总表补项")).into();
        let mut reasons = vec![];
        let qty = txt(&m["qty"]);
        if !precision(&qty)
            || !truthy(&m["name"])
            || !truthy(&m["unit"])
            || (!l.is_null() && !truthy(&m["spec"]))
            || (count_unit(s(&m["unit"])) && !valid_count(&qty))
        {
            let why = "手工材料缺字段或数量无效";
            self.issues.error(l, m, "MANUAL", why);
            reasons.push(why.into());
        }
        if m["cat"] == "FFL" {
            self.issues.review(
                l,
                m,
                "MANUAL_FLANGE",
                "手工插入的正式表法兰不自动生成配套，请核实",
            );
        }
        if !l.is_null()
            && reasons.is_empty()
            && truthy(&rec["qty"])
            && let Some(b) = self.by_line.get_mut(s(&l["id"]))
        {
            b["count"] = (b["count"].as_u64().unwrap_or_default() + 1).into();
        }
        self.accept(&mut rec, l, m, reasons);
    }

    fn features(&mut self) -> Vec<Value> {
        let mut pipes: HashMap<&str, HashSet<&str>> = HashMap::new();
        for &i in &self.usable {
            let x = &self.details[i];
            let id = s(&x["lineId"]);
            if x["cat"] == "AGZ"
                && let Some(l) = self.lines.get(id)
                && x["dn"] == l["dn"]
                && x["grade"] == l["grade"]
            {
                pipes.entry(id).or_default().insert(s(&x["spec"]));
            }
        }
        let mut features = Vec::with_capacity(self.lines.len());
        for l in rows(&self.p["lines"]) {
            let id = s(&l["id"]);
            let media = s(&l["media"]);
            let grade = s(&l["grade"]);
            let medium = self.idx.medium(media);
            let condition = self.idx.condition(media, grade);
            let candidates = pipes.get(id);
            let count = candidates.map_or(0, HashSet::len);
            let spec = match count {
                0 => {
                    let table = txt(&self.idx.grade(grade)["管子壁厚表"]);
                    let fallback = self.idx.pipe(&table, s(&l["dn"]), "");
                    normalize(&txt(&fallback["壁厚"]))
                }
                1 => candidates
                    .and_then(|v| v.iter().next().copied())
                    .unwrap_or_default()
                    .to_owned(),
                _ => String::new(),
            };
            let mut row = json!({"管道规格":spec});
            for k in [
                "id", "tag", "media", "dn", "grade", "ins", "start", "end", "note",
            ] {
                row[k] = l[k].clone();
            }
            for k in [
                "介质名称",
                "介质状态",
                "工作压力",
                "工作温度",
                "设计压力",
                "设计温度",
                "压力管道代号",
                "试验介质",
                "试验压力",
                "清洗介质",
                "隔热材料",
                "隔热厚度",
                "内外防护",
                "焊缝检测",
                "泄漏试验",
                "流程尾号",
                "备注",
            ] {
                row[k] = or_text(&condition[k], txt(&medium[k])).into();
            }
            if !truthy(&row["备注"]) {
                row["备注"] = l["note"].clone();
            }
            if let Some(edits) = self.p["features"][id].as_object() {
                for (k, v) in edits {
                    if v.is_string()
                        && row.get(k).is_some()
                        && !matches!(k.as_str(), "id" | "tag" | "media" | "grade" | "dn")
                    {
                        row[k] = v.clone();
                    }
                }
            }
            if count > 1 && !truthy(&row["管道规格"]) {
                self.issues.review(
                    l,
                    NONE,
                    "FEATURE_PIPE",
                    "同管号有多种主管规格，请在特性表确认",
                );
            }
            features.push(row);
        }
        features
    }

    fn suspend(&mut self, stale: &[&str]) {
        for &cat in stale {
            self.issues.error(
                NONE,
                &json!({"cat":cat}),
                "AUX_STALE",
                format!(
                    "{}来源已改变，旧计算行已暂停汇总，请刷新并复核。",
                    category(cat)
                ),
            );
        }
        if stale.is_empty() {
            return;
        }
        let mut rejected = Vec::new();
        self.usable.retain(|&index| {
            let x = &mut self.details[index];
            if truthy(&x["source"]) && stale.contains(&s(&x["cat"])) {
                x["hold"] = "附表来源改变，需刷新计算".into();
                rejected.push(x.clone());
                false
            } else {
                true
            }
        });
        self.held.extend(rejected.into_iter().rev());
    }

    fn run(mut self, stale: &[&str]) -> Result<Value, String> {
        let mut equipment = HashSet::new();
        let mut conflicts = HashSet::new();
        for eq in rows(&self.p["equipment"]) {
            let tag = code(&eq["设备位号"]);
            if !tag.is_empty() && !equipment.insert(tag.clone()) && conflicts.insert(tag.clone()) {
                self.issues.error(
                    &json!({"tag":tag}),
                    &json!({"cat":"EINS"}),
                    "EQUIPMENT_DUPLICATE",
                    format!("{tag} 设备位号重复，冲突设备未计入，请核对位号与台数"),
                );
            }
        }
        for l in rows(&self.p["lines"]) {
            self.line(l)?;
        }
        for it in rows(&self.p["extra"]) {
            self.extra(it, &conflicts)?;
        }
        for m in rows(&self.p["manual"]) {
            self.manual(m);
        }
        if let Some(model) = self.p["formal"].as_object() {
            for (key, c) in model {
                if !self.seen.contains(key) && !truthy(&c["hide"]) {
                    self.issues.review(
                        NONE,
                        NONE,
                        "ORPHAN_ADJUST",
                        "原分表调整没有对应的有效底稿行，已停用",
                    );
                }
            }
        }
        if let Some(missing) = self.p["specTrace"].as_object() {
            for (cat, messages) in missing {
                for msg in rows(messages) {
                    self.issues
                        .error(NONE, &json!({"cat":cat}), "AUX_MISSING", raw(msg));
                }
            }
        }
        let all_features = self.features();
        let mut kinds = Vec::new();
        for &cat in stale {
            if !kinds.contains(&cat) {
                kinds.push(cat);
            }
        }
        self.suspend(&kinds);
        let (totals, source_totals) = self.totals()?;
        let disabled: HashSet<_> = rows(&self.p["disabledTags"]).iter().map(s).collect();
        let features = all_features
            .iter()
            .filter(|f| !disabled.contains(s(&f["id"])))
            .cloned()
            .collect();
        for issue in &self.issues.0 {
            if let Some(b) = self.by_line.get_mut(s(&issue["lineId"]))
                && let Some(issues) = b["issues"].as_array_mut()
            {
                issues.push(issue.clone());
            }
        }
        let usable = self
            .usable
            .into_iter()
            .map(|i| self.details[i].clone())
            .collect();
        // 移动结果数组，避免 json! 把整张明细或来源重复深拷贝。
        let mut result = json!({"stale":kinds});
        result["details"] = Value::Array(self.details);
        result["issues"] = Value::Array(self.issues.0);
        result["byLine"] = Value::Object(self.by_line);
        result["totals"] = Value::Array(totals);
        result["features"] = Value::Array(features);
        result["allFeatures"] = Value::Array(all_features);
        result["usable"] = Value::Array(usable);
        result["held"] = Value::Array(self.held);
        result["draft"] = Value::Array(self.draft);
        result["fits"] = Value::Array(self.fits);
        result["sourceTotals"] = Value::Object(source_totals);
        result["resolved"] = Value::Object(self.resolved);
        Ok(result)
    }
}

/// 由负责附表计算的调用方传入过期类别，手填补项不随自动行暂停。
pub fn build_with_stale(p: &Value, stale: &[&str]) -> Result<Value, String> {
    Report::new(p)?.run(stale)
}
pub fn build(p: &Value) -> Result<Value, String> {
    build_with_stale(p, &[])
}

/// 按底稿行及类别获取含完整来源的总表行，同一法兰的各配套件可单独追溯。
pub fn source_total<'r>(report: &'r Value, id: &str, cat: &str) -> Option<&'r Value> {
    let source = &report["sourceTotals"][format!("{id}:{cat}")];
    let index = source["totalIndex"].as_u64()? as usize;
    report["totals"]
        .get(index)
        .filter(|row| row["key"] == source["key"])
}
