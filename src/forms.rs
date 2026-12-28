//! Explicit action forms. The model is updated only when the user commits.
use crate::{
    model::*,
    tables::{self, Browser, EQUIP, EQUIP_LABELS, EXTRA, FEAT, Record, Table},
    theme::*,
    thermal,
};
use egui::{self, Align, Layout, Ui, vec2};
use serde_json::json;
use std::collections::BTreeMap;

use tc_catalog::{Batch, Catalog};

#[derive(Default, Clone)]
pub struct Field {
    pub key: String,
    pub name: String,
    pub values: Vec<(String, String)>,
    /// Optional choices for an editable text field. Unlike `values`, custom input remains valid.
    pub suggestions: Vec<String>,
    pub checkbox: bool,
    pub readonly: bool,
    pub wide: bool,
    pub hint: String,
}
pub fn choices(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}
pub fn policies() -> Vec<(String, String)> {
    choices(&[
        ("explicit", "手填连接副数"),
        ("observed", "按法兰栏试算，手填优先"),
    ])
}
pub fn groups() -> Vec<(String, String)> {
    choices(&[
        ("strict", "严格分组，保留等级和口径"),
        ("visible", "六字段试算，允许跨等级"),
    ])
}
pub fn editions(c: &Catalog) -> Vec<(String, String)> {
    let obj = c.editions();
    ["installed", "patched", "patch"]
        .map(|id| (id.into(), txt(&obj[id])))
        .into()
}
pub fn category_choices() -> Vec<(String, String)> {
    choices(&CATEGORIES[..9])
}
pub fn value_pairs(vals: &[V], key: &str) -> Vec<(String, String)> {
    let mut map = BTreeMap::<String, String>::new();
    for x in vals {
        let k = txt(&x[key]);
        if !k.is_empty() {
            map.insert(k.clone(), k);
        }
    }
    map.into_iter().collect()
}
pub fn combo(
    ui: &mut Ui,
    id: impl std::hash::Hash,
    value: &mut String,
    options: &[(String, String)],
    width: f32,
) -> bool {
    let text = options
        .iter()
        .find(|x| x.0 == *value)
        .map_or(value.as_str(), |x| x.1.as_str())
        .to_owned();
    let mut changed = false;
    egui::ComboBox::from_id_salt(id)
        .selected_text(text)
        .width(width.max(70.))
        .truncate()
        .show_ui(ui, |ui| {
            for (k, v) in options {
                if ui.selectable_value(value, k.clone(), v).changed() {
                    changed = true
                }
            }
        });
    changed
}
pub(crate) struct TagPreview {
    pub text: String,
    pub order: Vec<String>,
    pub project: String,
    pub revision: u64,
}
#[derive(Default)]
pub struct Form {
    pub id: String,
    pub title: String,
    pub note: String,
    pub error: String,
    pub confirm: String,
    pub fields: Vec<Field>,
    pub values: V,
    pub source: Option<Record>,
    pub text: String,
    pub text_label: String,
    pub grid: Option<Browser>,
    pub entries: Vec<crate::store::Entry>,
    pub focus: bool,
    pub batch: Option<Batch>,
    pub calc: Option<thermal::Batch>,
    pub records: Vec<V>,
    pub preview: Option<tc_exchange::Sheet>,
    pub(crate) tag_preview: Option<TagPreview>,
    pub(crate) tag_notice: String,
    pub click: String,
    pub hint: String,
    pub require_draft: bool,
}
impl Form {
    pub fn new(id: &str, title: &str, confirm: &str) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            confirm: confirm.into(),
            values: json!({}),
            focus: true,
            ..Default::default()
        }
    }
    pub fn note(mut self, n: impl Into<String>) -> Self {
        self.note = n.into();
        self
    }
    pub fn message(title: &str, n: impl Into<String>) -> Self {
        Self::new("info", title, "").note(n)
    }
    pub fn set(&mut self, k: &str, v: impl Into<V>) {
        self.values[k] = v.into();
    }
    pub fn get(&self, k: &str) -> String {
        txt(&self.values[k])
    }
    pub fn yes(&self, k: &str) -> bool {
        flag(&self.values[k])
    }
    pub fn field(&mut self, k: &str, name: &str, val: impl Into<String>) {
        self.set(k, val.into());
        self.fields.push(Field {
            key: k.into(),
            name: name.into(),
            ..Default::default()
        });
    }
    pub fn readonly(&mut self, k: &str, name: &str, val: impl Into<String>) {
        self.field(k, name, val);
        self.fields.last_mut().unwrap().readonly = true;
    }
    pub(crate) fn suggest(&mut self, key: &str, values: Vec<String>) {
        if let Some(field) = self.fields.iter_mut().find(|f| f.key == key) {
            field.suggestions = values;
        }
    }
    pub fn pick(&mut self, k: &str, name: &str, default: &str, list: Vec<(String, String)>) {
        self.field(k, name, default);
        self.fields.last_mut().unwrap().values = list;
    }
    pub fn check(&mut self, k: &str, name: &str, value: bool) {
        self.set(k, value);
        self.fields.push(Field {
            key: k.into(),
            name: name.into(),
            checkbox: true,
            wide: true,
            ..Default::default()
        });
    }
    pub fn long(&mut self, k: &str, name: &str, val: impl Into<String>) {
        self.field(k, name, val);
        self.fields.last_mut().unwrap().wide = true;
    }
    pub fn list(&mut self, table: Table) {
        let mut grid = Browser::default();
        grid.display(table, 0, false);
        self.grid = Some(grid)
    }
    pub(crate) fn invalidate_tags(&mut self) {
        self.grid = None;
        self.tag_preview = None;
        self.hint.clone_from(&self.tag_notice);
        self.error.clear();
        self.confirm = "核对导入内容".into();
    }
    pub(crate) fn tag_order(&self) -> Result<Vec<String>> {
        if self.fields.is_empty() {
            return Ok(order(&self.values));
        }
        let mut result = vec![String::new(); DEFAULT_ORDER.len()];
        for k in DEFAULT_ORDER {
            let idx = self.get(k).parse::<usize>().map_err(|_| "管号位置无效")?;
            if idx >= result.len() || !result[idx].is_empty() {
                return Err("每个拆号位置只可使用一次".into());
            }
            result[idx] = k.to_owned();
        }
        Ok(result)
    }
    /// The preview list contains display strings only. Use its indices against
    /// the validated snapshot so print and XLSX keep the same values and types.
    pub(crate) fn output_sheet(&mut self) -> Result<tc_exchange::Sheet> {
        let mut sheet = self.preview.as_ref().ok_or("未选中报表")?.clone();
        let mut filtered = self.yes("_filtered");
        if let Some(grid) = self.grid.as_mut() {
            grid.refilter();
            if grid.filtered() && grid.shown.is_empty() {
                return Err("当前预览筛选没有匹配行，请修改或清除筛选".into());
            }
            filtered |= grid.filtered();
            sheet = grid.filter_sheet(sheet)?;
        }
        if filtered {
            let label = format!("筛选结果 {} 行", sheet.rows.len());
            sheet.subtitle = if sheet.subtitle.is_empty() {
                label
            } else {
                format!("{label} / {}", sheet.subtitle)
            };
        }
        Ok(sheet)
    }
    pub fn warning(&mut self, t: impl Into<String>) {
        self.hint = t.into()
    }
    pub fn project(mode: &str, p: &V, c: &Catalog) -> Self {
        let mut f = Self::new(
            mode,
            menu_title(mode),
            if mode == "new" {
                "建立工程"
            } else {
                "保存"
            },
        );
        let name = match mode {
            "new" => String::new(),
            "saveas" => format!("{} 副本", s(&p["name"])),
            _ => txt(&p["name"]),
        };
        f.long("name", "工程名称", name);
        for (k, label) in [
            ("no", "工程编号"),
            ("revision", "版次"),
            ("designer", "设计人"),
        ] {
            f.field(
                k,
                label,
                if mode == "new" {
                    if k == "revision" {
                        "A".into()
                    } else {
                        String::new()
                    }
                } else {
                    txt(&p[k])
                },
            );
        }
        if mode == "new" {
            f.pick("edition", "材料库", "installed", editions(c));
            f.pick("policy", "配套方式", c.default_policy(), policies());
            f.pick("group", "汇总口径", "strict", groups());
            f.note = if c.is_public() {
                "默认自建空白库。示例库为虚构教学数据，工程选材请导入自有库。"
            } else {
                "各版本分开保存。试配库覆盖同名表，实际配套应以工程核定的连接副数为准。"
            }
            .into();
        } else if mode == "saveas" {
            f.note = "保留所有材料、项目库、手工调整与工况，另存为独立工程。".into();
        }
        f
    }
    pub fn item(p: &V, r: &V, id: &str) -> Result<Self> {
        let (i, j) = locate_item(p, id).ok_or("请选择材料行")?;
        let l = &p["lines"][i];
        let it = &l["items"][j];
        let x = &r["resolved"][id];
        let mut f = Self::new("item", &format!("材料与配套　{}", s(&l["tag"])), "应用");
        f.set("id", id);
        f.set("lineId", l["id"].clone());
        f.note="名称、规格、材料、标准和压力留空时从项目库带出。行 DN、等级留空时沿用主管。变更类别时请核对单位。".into();
        f.pick("cat", "类别", s(&it["cat"]), category_choices());
        for k in [
            "qty", "name", "unit", "dn", "grade", "spec", "pn", "material", "standard", "weight",
            "note",
        ] {
            f.field(k, tables::aux_label(k), txt(&it[k]));
            if it[k].as_str().unwrap_or("").is_empty() && k != "qty" {
                f.fields.last_mut().unwrap().hint = txt(&x[k])
            }
        }
        f.set("joints", it["joints"].clone());
        f.set("gasket", it["gasket"].clone());
        for k in [
            "thermal",
            "insThickness",
            "shellDN",
            "layers",
            "traced",
            "fitChecked",
        ] {
            f.set(k, it[k].clone())
        }
        if flag(&it["fitChecked"]) && !tc_mto::confirmation_current(p, l, it) {
            f.set("fitChecked", false);
            f.warning("原配套核实依据已失效，请按当前等级和项目库重新核实法兰配套。");
        }
        Ok(f)
    }
    pub fn record(k: &str, src: Option<&Record>, p: &V) -> Result<Self> {
        let add = src.is_none();
        let row = src.map(|r| &r.data).unwrap_or(&V::Null);
        let mut f = Self::new(
            "record",
            &format!(
                "{} · {}",
                tables::title(k),
                if add { "新增" } else { "编辑" }
            ),
            "保存",
        );
        f.set("_table", k);
        f.source = src.cloned();
        if LIBRARIES.contains(&k) {
            for field in columns(k) {
                f.field(&field, &field, txt(&row[&field]))
            }
            if k == "grades" {
                for page in ["pipes", "gaskets", "bolts"] {
                    let mut names: Vec<_> = tables::spec_options(p, page)?
                        .into_iter()
                        .map(|(name, _)| name)
                        .collect();
                    if !names.iter().any(|name| name == "无") {
                        names.push("无".into());
                    }
                    f.suggest(tables::reference_field(page)?, names);
                }
            } else if tables::pub_table(k) {
                f.suggest(
                    "表名",
                    tables::spec_options(p, k)?
                        .into_iter()
                        .map(|(name, _)| name)
                        .collect(),
                );
            }
            f.note =
                "仅修改当前工程。主键不能为空或重复，单位、规格与引用表请按项目资料核实。".into();
        } else {
            match k {
                "lines" => {
                    for (field, label) in [("tag", "管段编号"), ("start", "起点"), ("end", "终点")]
                    {
                        f.long(field, label, txt(&row[field]))
                    }
                }
                "equipment" => {
                    for (key, label) in EQUIP.iter().zip(EQUIP_LABELS) {
                        f.field(key, label, txt(&row[*key]))
                    }
                    f.note="核定面积与体积需同时填写。保护面积留空按展开面积试算，填 0 不计保护层。封头面积按单台合计。".into()
                }
                "features" => {
                    for key in ["start", "end", "ins"]
                        .into_iter()
                        .chain(FEAT[7..].iter().copied())
                    {
                        f.field(key, tables::aux_label(key), txt(&row[key]))
                    }
                    f.note = "压力单位 MPa，温度单位 ℃。工况仅按项目资料转录，不自动推算法规分类。"
                        .into()
                }
                "factors" => {
                    let src = src.ok_or("请先生成总材料表")?;
                    f.note = format!(
                        "{}　{}　现用系数 {}。完整草稿在整批应用后生效。",
                        src.cells[0], src.cells[1], src.cells[3]
                    );
                    f.field("factor", "待应用系数 1.000 至 1.100", &src.cells[2])
                }
                "parts" | "total" => {
                    if add {
                        f.pick("cat", "类别", "EQT", category_choices());
                        if k == "parts" {
                            let opts: Vec<_> = arr(&p["lines"])
                                .iter()
                                .map(|l| (txt(&l["id"]), txt(&l["tag"])))
                                .collect();
                            let first = opts.first().ok_or("请先录入管段")?.0.clone();
                            f.pick("lineId", "管段编号", &first, opts);
                        }
                    }
                    let key = if k == "total" && !add {
                        "adjusted"
                    } else {
                        "qty"
                    };
                    let derived = k == "parts"
                        && !add
                        && !arr(&p["manual"]).iter().any(|x| x["id"] == row["id"]);
                    for fld in [
                        "name", "spec", "material", "standard", key, "unit", "dn", "grade", "pn",
                        "strength", "weight", "note",
                    ] {
                        if derived && fld == "grade" {
                            f.readonly(fld, "等级（在底稿维护）", txt(&row[fld]));
                            continue;
                        }
                        f.field(
                            fld,
                            tables::aux_label(fld),
                            if add && fld == "unit" {
                                "个".to_owned()
                            } else {
                                txt(&row[fld])
                            },
                        )
                    }
                    f.note = if k == "total" {
                        "调整仅作用于此总表分组。基础量或系数变化时会暂停手填计入量。"
                    } else {
                        "正式分表与底稿分开。更改等级请返回底稿，另加的法兰不会自动带出配套。"
                    }
                    .into()
                }
                "PINS" | "EINS" | "COAT" => {
                    for key in EXTRA {
                        f.field(key, tables::aux_label(key), txt(&row[key]))
                    }
                    f.note =
                        "手工新增项在刷新时保留。直接调整自动行会在下次刷新时被重新计算。".into()
                }
                _ => return Err("请选择可编辑的记录".into()),
            }
        }
        Ok(f)
    }
    pub fn thermal(p: &V) -> Self {
        let mut f = Self::new("thermal", "保温与保冷参数", "保存参数").note(
            "厚度单位 mm。三个厚度档依次对应不大于第一档、两档之间、大于第二档。手填行厚度优先。",
        );
        for (k, t) in [
            ("hname", "管道保温材料"),
            ("cname", "管道保冷材料"),
            ("h1", "保温第一档 DN 上限"),
            ("h2", "保温第二档 DN 上限"),
            ("ht1", "保温厚度 1"),
            ("ht2", "保温厚度 2"),
            ("ht3", "保温厚度 3"),
            ("pcover", "管道保护层材料"),
            ("pcoat", "管道保护层厚度"),
            ("c1", "保冷第一档 DN 上限"),
            ("c2", "保冷第二档 DN 上限"),
            ("ct1", "保冷厚度 1"),
            ("ct2", "保冷厚度 2"),
            ("ct3", "保冷厚度 3"),
            ("ehot", "设备保温材料"),
            ("ecold", "设备保冷材料"),
            ("ecover", "设备保护层材料"),
            ("ecoat", "设备保护层厚度"),
        ] {
            f.field(k, t, txt(&p["thermal"][k]))
        }
        f
    }
    pub fn coating(p: &V) -> Self {
        let mut f = Self::new("paint", "管道防腐设定", "保存参数").note(
            "合计单耗已包括涂刷遍数。克制按每层单耗乘遍数后折算为 kg。仅计算有效直管的外壁面积。",
        );
        let a = &p["paint"];
        if num(&p["version"]) >= 2. {
            f.pick(
                "rateUnit",
                "单耗单位",
                if a["rateUnit"] == "g" { "g" } else { "kg" },
                choices(&[("kg", "kg/m²（合计）"), ("g", "g/m²/层")]),
            )
        }
        for (k, t) in [
            ("primer", "底漆名称"),
            ("primerRate", "底漆单耗"),
            ("primerLayers", "底漆遍数"),
            ("finish", "面漆名称"),
            ("finishRate", "面漆单耗"),
            ("finishLayers", "面漆遍数"),
        ] {
            f.field(k, t, txt(&a[k]))
        }
        f.check("allPaint", "应用于全部管段", flag(&a["allPaint"]));
        f.check(
            "skipInsulatedFinish",
            "保温和保冷管道仅计底漆",
            flag(&a["skipInsulatedFinish"]),
        );
        f.set(
            "lines",
            if a["lines"].is_array() {
                a["lines"].clone()
            } else {
                json!([])
            },
        );
        f
    }
}

fn text_value<'a>(v: &'a mut V, key: &str) -> &'a mut String {
    if !v[key].is_string() {
        v[key] = json!(txt(&v[key]))
    }
    match &mut v[key] {
        V::String(s) => s,
        _ => unreachable!(),
    }
}
fn field_ui(ui: &mut Ui, field: &Field, values: &mut V, focus: bool) {
    let width = ui.available_width().max(50.);
    if field.checkbox {
        let mut next = flag(&values[&field.key]);
        if ui.checkbox(&mut next, &field.name).changed() {
            values[&field.key] = json!(next)
        }
        return;
    }
    ui.label(label(&field.name, 13., MUTED));
    let v = text_value(values, &field.key);
    if field.values.is_empty() {
        let edit = |ui: &mut Ui, v: &mut String, w: f32| {
            ui.add_sized(
                [w, 29.],
                egui::TextEdit::singleline(v)
                    .id_salt(&field.key)
                    .hint_text(&field.hint)
                    .interactive(!field.readonly)
                    .char_limit(512)
                    .vertical_align(Align::Center),
            )
        };
        let response = if field.suggestions.is_empty() || field.readonly {
            edit(ui, v, width)
        } else {
            ui.horizontal(|ui| {
                let response = edit(ui, v, (width - 46.).max(30.));
                ui.push_id(("candidates", &field.key), |ui| {
                    ui.menu_button("选", |ui| {
                        ui.set_min_width((width - 30.).clamp(145., 310.));
                        egui::ScrollArea::vertical().max_height(228.).show_rows(
                            ui,
                            24.,
                            field.suggestions.len(),
                            |ui, range| {
                                for i in range {
                                    let option = &field.suggestions[i];
                                    let button =
                                        egui::Button::new(option).selected(v == option).truncate();
                                    if ui
                                        .add_sized([ui.available_width(), 24.], button)
                                        .on_hover_text(option)
                                        .clicked()
                                    {
                                        v.clone_from(option);
                                        ui.close();
                                    }
                                }
                            },
                        );
                    });
                });
                response
            })
            .inner
        };
        if focus && !field.readonly {
            response.request_focus()
        }
    } else {
        combo(ui, &field.key, v, &field.values, width - 9.);
    }
}
pub fn form_fields(ui: &mut Ui, fields: &[Field], values: &mut V, focus: bool) {
    let mut i = 0;
    while i < fields.len() {
        if fields[i].wide {
            field_ui(ui, &fields[i], values, i == 0 && focus);
            i += 1;
        } else {
            let n = if i + 1 < fields.len() && !fields[i + 1].wide {
                2
            } else {
                1
            };
            ui.columns(2, |cols| {
                for j in 0..n {
                    field_ui(&mut cols[j], &fields[i + j], values, i + j == 0 && focus)
                }
            });
            i += n;
        }
        ui.add_space(1.);
    }
}
fn detail_fields(ui: &mut Ui, f: &mut Form, p: &V) {
    let mut additional = vec![];
    let id = f.get("lineId");
    let Some(line) = arr(&p["lines"]).iter().find(|x| x["id"] == id) else {
        return;
    };
    let grade = nonempty(&f.values["grade"], &line["grade"]).to_uppercase();
    let dn = nonempty(&f.values["dn"], &line["dn"]);
    let desc = arr(&p["db"]["grades"])
        .iter()
        .find(|x| s(&x["管道等级"]).eq_ignore_ascii_case(&grade));
    if desc.is_none() {
        ui.label(label("找不到管道等级，请先维护管件定义。", 13., AMBER));
    }
    let g = desc.unwrap_or(&V::Null);
    let plain = |k: &str| Field {
        key: k.into(),
        name: tables::aux_label(k).into(),
        ..Default::default()
    };
    let check = |k: &str, name: &str| Field {
        key: k.into(),
        name: name.into(),
        checkbox: true,
        wide: true,
        ..Default::default()
    };
    match s(&f.values["cat"]) {
        "FFL" => {
            caption(ui, "密封与紧固件");
            additional.extend([
                plain("joints"),
                plain("gasket"),
                check("fitChecked", "已核实自定义法兰与本等级的配套条件一致"),
            ]);
            let from = s(&g["螺栓螺母表"]);
            let pair = arr(&p["db"]["bolts"])
                .iter()
                .find(|v| v["DN"] == dn && s(&v["表名"]).eq_ignore_ascii_case(from));
            let policy = if p["takeoff"] == "observed" {
                "未填时按法兰栏试算"
            } else {
                "仅手填连接副数"
            };
            ui.label(label(
                format!("{grade}   DN{dn}   {}   {from}　·　{policy}", txt(&g["PN"])),
                13.,
                BLUE,
            ));
            if let Some(b) = pair {
                ui.label(label(
                    format!(
                        "每副 {} × {}，{} × {}。填写 0 表示不配套。",
                        txt(&b["螺栓名称"]),
                        txt(&b["螺栓数量"]),
                        txt(&b["螺母名称"]),
                        txt(&b["螺母数量"])
                    ),
                    13.,
                    MUTED,
                ));
            }
        }
        "AGZ" => {
            caption(ui, "管规格与绝热");
            let table = s(&g["管子壁厚表"]);
            ui.horizontal_wrapped(|ui| {
                ui.label(label(format!("{table}　DN{dn}"), 13., BLUE));
                for x in arr(&p["db"]["pipes"])
                    .iter()
                    .filter(|q| q["DN"] == dn && s(&q["表名"]).eq_ignore_ascii_case(table))
                {
                    let spec = tc_mto::normalize(s(&x["壁厚"]));
                    if quiet(ui, &format!("选用 {spec}")).clicked() {
                        f.set("spec", spec)
                    }
                }
            });
            additional.push(plain("thermal"));
            if num(&p["version"]) >= 2. {
                additional.extend([
                    plain("insThickness"),
                    plain("layers"),
                    plain("shellDN"),
                    check("traced", "已设伴热，按对应口径选取管壳"),
                ])
            }
        }
        _ => {}
    }
    form_fields(ui, &additional, &mut f.values, false);
}
fn nonempty(a: &V, b: &V) -> String {
    if s(a).is_empty() { txt(b) } else { txt(a) }
}
fn painter_scope(ui: &mut Ui, f: &mut Form, p: &V) {
    if f.yes("allPaint") {
        return;
    }
    let mut selected: std::collections::BTreeSet<_> =
        arr(&f.values["lines"]).iter().map(txt).collect();
    caption(ui, &format!("指定管段　已选 {} 段", selected.len()));
    ui.horizontal(|ui| {
        ui.label("筛选");
        ui.text_edit_singleline(&mut f.text);
        if quiet(ui, "选中匹配").clicked() {
            for l in arr(&p["lines"])
                .iter()
                .filter(|x| s(&x["tag"]).contains(&f.text.to_uppercase()))
            {
                selected.insert(txt(&l["id"]));
            }
        }
        if quiet(ui, "清空选择").clicked() {
            selected.clear()
        }
    });
    let key = f.text.to_uppercase();
    let lines: Vec<_> = arr(&p["lines"])
        .iter()
        .filter(|l| s(&l["tag"]).contains(&key))
        .collect();
    egui::ScrollArea::vertical()
        .id_salt("coat-lines")
        .max_height(152.)
        .show_rows(ui, 24., lines.len(), |ui, range| {
            for i in range {
                let l = lines[i];
                let id = txt(&l["id"]);
                let mut yes = selected.contains(&id);
                if ui.checkbox(&mut yes, s(&l["tag"])).changed() {
                    if yes {
                        selected.insert(id);
                    } else {
                        selected.remove(&id);
                    }
                }
            }
        });
    f.values["lines"] = json!(selected);
}
impl Form {
    fn open_list(&mut self, ui: &mut Ui) {
        if self.entries.is_empty() {
            ui.label(label(
                "没有已保存的工程。可以新建、恢复或打开演示。",
                14.,
                MUTED,
            ));
        }
        for entry in &self.entries {
            let selected = self.values["choose"] == entry.id;
            let line = format!(
                "{}{}　{}　{} 段　{}{}",
                entry.name,
                if entry.sample { " · 演示" } else { "" },
                entry.no,
                entry.count,
                entry
                    .updated
                    .chars()
                    .take(16)
                    .collect::<String>()
                    .replace('T', " "),
                if entry.damaged {
                    "　原件读取失败"
                } else {
                    ""
                }
            );
            let resp = ui.add_sized(
                [ui.available_width(), 35.],
                egui::Button::new(label(line, 14., if entry.damaged { ERROR } else { DEEP }))
                    .selected(selected)
                    .truncate(),
            );
            if resp.clicked() || resp.double_clicked() {
                self.values["choose"] = json!(entry.id);
                self.values["previous"] = json!(entry.damaged && entry.backup);
                if resp.double_clicked() {
                    self.click = "apply".into();
                }
            }
        }
        if let Some(row) = self
            .entries
            .iter()
            .find(|x| x.id == self.values["choose"] && x.backup)
        {
            let mut recover = flag(&self.values["previous"]) || row.damaged;
            ui.add_enabled(
                !row.damaged,
                egui::Checkbox::new(&mut recover, "从上一存档恢复独立副本，保留当前原件"),
            );
            self.values["previous"] = json!(recover);
        }
        ui.horizontal(|ui| {
            for (k, t) in [
                ("new", "新建工程"),
                ("restore", "从文件恢复"),
                ("demo", "打开演示"),
            ] {
                if action(ui, t).clicked() {
                    self.click = k.into()
                }
            }
        });
    }
    fn body(&mut self, ui: &mut Ui, p: &V, catalog: &Catalog) {
        self.cad_buttons(ui);
        if !self.note.is_empty() {
            ui.label(label(&self.note, 13., MUTED));
            ui.add_space(5.)
        }
        if self.id == "open" {
            self.open_list(ui)
        }
        if matches!(self.id.as_str(), "legacy" | "editions") {
            ui.horizontal_wrapped(|ui| {
                let is_lib = self.id == "editions";
                if quiet(
                    ui,
                    if is_lib {
                        "导入自有库目录"
                    } else {
                        "选择 DBF 目录"
                    },
                )
                .clicked()
                {
                    self.click = if is_lib { "lib-folder" } else { "dbf-folder" }.into()
                }
                if quiet(
                    ui,
                    if is_lib {
                        "选择多个库表"
                    } else {
                        "选择多个 DBF"
                    },
                )
                .clicked()
                {
                    self.click = if is_lib { "lib-files" } else { "dbf-files" }.into()
                }
            });
            ui.separator();
        }
        let previous = self.get("edition");
        let order_before =
            (self.id == "import" && !self.fields.is_empty()).then(|| self.values.clone());
        form_fields(ui, &self.fields, &mut self.values, self.focus);
        if order_before.is_some_and(|old| old != self.values) {
            self.invalidate_tags();
        }
        if self.get("edition") != previous {
            let id = self.get("edition");
            if self.id == "new" {
                self.set(
                    "policy",
                    if id == "patch" {
                        "explicit"
                    } else {
                        catalog.default_policy()
                    },
                )
            }
            if self.id == "editions" {
                self.edition_table(p, catalog)
            }
        }
        if matches!(self.id.as_str(), "new" | "editions" | "legacy-import")
            && catalog.is_public()
            && self.get("edition") != "installed"
        {
            ui.label(label(
                "示例库只用于演示，不应作为采购或工程选材依据。",
                13.,
                AMBER,
            ));
        }
        if self.id == "item" {
            detail_fields(ui, self, p)
        }
        if self.id == "paint" {
            painter_scope(ui, self, p)
        }
        if self.id == "legacy-import" {
            let v = &self.records[0]["by"][self.get("stage")];
            ui.label(label(
                format!(
                    "{} 个管段，{} 条材料记录。重复管号 {}，无效 {}，未知类别 {}。",
                    txt(&v["segments"]),
                    txt(&v["count"]),
                    txt(&v["duplicates"]),
                    arr(&v["invalid"]).len(),
                    arr(&v["orphans"]).len()
                ),
                13.,
                BLUE,
            ));
        }
        if self.id == "import" {
            self.text_label = match self.tag_order() {
                Ok(order) => format!(
                    "当前拆号顺序　{}",
                    order
                        .iter()
                        .map(|k| tables::aux_label(k))
                        .collect::<Vec<_>>()
                        .join(" → ")
                ),
                Err(message) => message,
            };
            ui.horizontal_wrapped(|ui| {
                if quiet(ui, "选择管号文件").clicked() {
                    self.click = "file-tags".into()
                }
                if quiet(ui, "读取 D:\\111").clicked() {
                    self.click = "default-tags".into()
                }
                if quiet(ui, "预览并检查").clicked() {
                    self.click = "preview-tags".into()
                }
                if !self.text.trim().is_empty() {
                    let mut replace = self.yes("replace-next");
                    if ui
                        .checkbox(&mut replace, "下次读取时替换已有输入")
                        .on_hover_text("默认往下追加，可分批取号后一起核对。")
                        .changed()
                    {
                        self.set("replace-next", replace);
                    }
                }
            });
        }
        if !self.text_label.is_empty() {
            ui.label(label(&self.text_label, 13., MUTED));
            let response = ui.add(
                egui::TextEdit::multiline(&mut self.text)
                    .desired_width(ui.available_width())
                    .desired_rows(5)
                    .char_limit(4_000_000),
            );
            if self.fields.is_empty() && self.focus {
                response.request_focus()
            }
            if response.changed() && self.id == "import" {
                self.tag_notice.clear();
                self.invalidate_tags();
            }
        }
        if !self.hint.is_empty() {
            egui::Frame::new()
                .fill(WARM)
                .inner_margin(8)
                .corner_radius(5)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(label(&self.hint, 13., AMBER));
                });
        }
        if let Some(b) = &mut self.grid {
            if b.table.rows.len() > 12 || self.id == "preview" {
                ui.horizontal_wrapped(|ui| {
                    ui.add_sized(
                        [250., 26.],
                        egui::TextEdit::singleline(&mut b.query).hint_text("筛选结果"),
                    );
                    if !b.query.is_empty() && quiet(ui, "清除筛选").clicked() {
                        b.query.clear();
                    }
                    b.refilter();
                    let scope = match self.id.as_str() {
                        "preview" => "打印、保存仅含当前显示行",
                        "import" => "筛选仅用于查找，导入全部有效管号",
                        _ => "",
                    };
                    ui.label(label(
                        format!(
                            "显示 {} / {} 行　{scope}",
                            b.shown.len(),
                            b.table.rows.len()
                        ),
                        12.,
                        MUTED,
                    ));
                });
            }
            let size = vec2(
                ui.available_width(),
                (b.table.rows.len() as f32 * 26. + 44.)
                    .clamp(96., if self.id == "preview" { 407. } else { 233. }),
            );
            ui.allocate_ui_with_layout(size, Layout::top_down(Align::Min), |ui| {
                ui.set_max_size(size);
                b.show(ui, "form-table", true, false);
            });
        }
        self.focus = false;
    }
    pub fn edition_table(&mut self, p: &V, c: &Catalog) {
        let Ok(db) = c.edition(&self.get("edition")) else {
            return;
        };
        let changes = tc_catalog::compare_editions(&p["db"], &db, arr(&p["lines"]));
        let rows = arr(&changes)
            .iter()
            .filter(|r| r["state"] != "定义相同")
            .map(|x| {
                vec![
                    txt(&x["grade"]),
                    txt(&x["uses"]),
                    txt(&x["state"]),
                    txt(&x["from"]),
                    txt(&x["to"]),
                    arr(&x["changed"])
                        .iter()
                        .map(txt)
                        .collect::<Vec<_>>()
                        .join("、"),
                ]
            })
            .collect();
        self.list(Table::simple(
            "等级差异",
            &[
                "等级",
                "使用段数",
                "状态",
                "当前定义",
                "目标定义",
                "变动字段",
            ],
            rows,
        ))
    }
    pub fn ui(&mut self, ctx: &egui::Context, p: &V, c: &Catalog) -> String {
        self.click.clear();
        let modal = egui::Modal::new(egui::Id::new(("modal", self.id.as_str())))
            .backdrop_color(egui::Color32::from_black_alpha(76))
            .frame(
                egui::Frame::window(&ctx.style())
                    .inner_margin(18)
                    .corner_radius(11)
                    .fill(PAPER),
            );
        let wide = self.grid.is_some()
            || matches!(
                self.id.as_str(),
                "legacy-import" | "import" | "editions" | "preview" | "track"
            );
        let area = ctx.screen_rect();
        let width = (area.width() - 65.).min(if wide { 935. } else { 655. });
        let response = modal.show(ctx, |ui| {
            ui.set_width(width);
            ui.horizontal(|ui| {
                ui.label(label(&self.title, 18., DEEP).strong());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if action(ui, "关闭  ×").clicked() {
                        self.click = "cancel".into();
                    }
                });
            });
            ui.separator();
            egui::ScrollArea::vertical()
                .id_salt("form-section")
                .max_height((area.height() - 212.).max(210.))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.set_width(ui.available_width().max(210.));
                    self.body(ui, p, c);
                });
            if !self.error.is_empty() {
                ui.label(label(
                    self.error.chars().take(162).collect::<String>(),
                    13.,
                    ERROR,
                ));
            }
            ui.separator();
            ui.horizontal(|ui| {
                if self.yes("_pasteGrade") && action(ui, "另存为新等级").clicked() {
                    self.click = "paste-as-new".into();
                }
                if self.id == "find-fields" && action(ui, "清除条件").clicked() {
                    for field in &self.fields {
                        self.values[&field.key] = if field.checkbox {
                            json!(false)
                        } else {
                            json!("")
                        };
                    }
                    self.error.clear();
                    self.focus = true;
                }
                if self.id == "track" && action(ui, "原表与差异").clicked() {
                    self.click = "archive".into()
                }
                if self.id == "preview" {
                    if action(ui, "保存为 XLSX").clicked() {
                        self.click = "preview-xlsx".into()
                    }
                    if action(ui, "打印预览表")
                        .on_hover_text("使用系统打印机。超长文字可能省略，正式排版请先导出 XLSX。")
                        .clicked()
                    {
                        self.click = "print".into()
                    }
                }
                if self.id == "import" && action(ui, "调整管号顺序").clicked() {
                    self.click = "tag-order".into()
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if !self.confirm.is_empty() && primary(ui, &self.confirm).clicked() {
                        self.click = "apply".into()
                    }
                    if quiet(
                        ui,
                        if self.confirm.is_empty() {
                            "关闭"
                        } else {
                            "取消"
                        },
                    )
                    .clicked()
                    {
                        self.click = "cancel".into();
                    }
                });
            });
        });
        if response.should_close() && self.click.is_empty() {
            self.click = "cancel".into()
        }
        std::mem::take(&mut self.click)
    }
}
