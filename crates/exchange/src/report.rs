//! Material, audit and reconciliation sheets in the same order as V2.
use crate::Sheet;
use crate::value::{length, list, number, numeric, str_val, text, truthy, weight};
use serde_json::Value;
use std::collections::HashMap;

pub(crate) fn category(code: &str) -> &str {
    match code {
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
        _ => code,
    }
}

fn old_code(code: &str) -> &str {
    match code {
        "GSK" => "GDP",
        "BLT" => "HLS",
        "NUT" => "ILM",
        _ => code,
    }
}

fn page(name: &str, header: &[&str], rows: impl IntoIterator<Item = Vec<Value>>) -> Sheet {
    Sheet::new(
        name,
        header.iter().map(|s| (*s).into()).collect(),
        rows.into_iter().collect(),
    )
}

pub(crate) fn fields(v: &Value, keys: &[&str]) -> Vec<Value> {
    keys.iter().map(|key| v[*key].clone()).collect()
}

pub(crate) fn visible_totals<'a>(p: &Value, r: &'a Value) -> impl Iterator<Item = &'a Value> {
    let hide = truthy(&p["hideZeros"]);
    list(&r["totals"])
        .iter()
        .filter(move |x| !hide || x["adjusted"].as_f64() != Some(0.0))
}

/// Return validated material rows together with their owning line. Sorting is
/// stable so repeated entries of the same category and DN keep their input order.
pub(crate) fn ordered_details<'a>(p: &'a Value, r: &'a Value) -> Vec<(&'a Value, &'a Value)> {
    let lines = list(&p["lines"]);
    let by_id: HashMap<_, _> = lines
        .iter()
        .enumerate()
        .map(|(i, l)| (&l["id"], i))
        .collect();
    let hide = truthy(&p["hideDetailedBolts"]);
    let categories = [
        "AGZ", "BFM", "CWT", "DGJ", "EQT", "FFL", "GSK", "BLT", "NUT",
    ];
    let mut rows: Vec<_> = list(&r["usable"])
        .iter()
        .filter_map(|x| {
            let cat = str_val(&x["cat"]);
            if hide && matches!(cat, "BLT" | "NUT") {
                return None;
            }
            let id = &x["lineId"];
            if !truthy(id) {
                return None;
            }
            let i = *by_id.get(id)?;
            let order = categories
                .iter()
                .position(|&v| v == cat)
                .map_or(0, |pos| pos + 1);
            Some((i, order, number(&x["dn"]).unwrap_or_default(), x))
        })
        .collect();
    rows.sort_by(|a, b| {
        (a.0, a.1)
            .cmp(&(b.0, b.1))
            .then_with(|| a.2.total_cmp(&b.2))
    });
    rows.into_iter()
        .map(|(i, _, _, x)| (&lines[i], x))
        .collect()
}

pub(crate) fn stale(r: &Value, key: &str) -> bool {
    list(&r["stale"]).iter().any(|s| s == key)
}

fn subtitle(p: &Value, r: &Value) -> String {
    let issues = list(&r["issues"]);
    let errors = issues.iter().filter(|x| x["level"] == "error").count();
    [
        text(&p["name"]).into_owned(),
        text(&p["no"]).into_owned(),
        format!("版次 {}", text(&p["revision"])),
        if truthy(&p["sample"]) {
            "演示数据"
        } else {
            "工程草稿"
        }
        .into(),
        format!("{errors} 项缺失或错误，{} 项待核", issues.len() - errors),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" / ")
}

fn materials(p: &Value, r: &Value, total: bool) -> Sheet {
    let mut header = vec![
        "类别",
        "名称",
        "技术规格",
        "DN",
        "管道等级",
        "PN",
        "材料",
        "等级或表面处理",
        "标准号",
        "单位",
    ];
    let values = |x: &Value| {
        let mut row = vec![Value::from(category(str_val(&x["cat"])))];
        row.extend(fields(
            x,
            &[
                "name", "spec", "dn", "grade", "pn", "material", "strength", "standard", "unit",
            ],
        ));
        row
    };
    let weights = |x: &Value, key: &str| {
        if truthy(&x["weight"]) {
            [x["weight"].clone(), weight(&x[key], &x["weight"], 3)]
        } else {
            ["".into(), "".into()]
        }
    };
    if total {
        header.extend([
            "原数量",
            "系数",
            "计入量",
            "备注",
            "来源数",
            "单重",
            "总重",
            "调整说明",
        ]);
        page(
            "总材料表",
            &header,
            visible_totals(p, r).map(|x| {
                let mut row = values(x);
                row.extend(fields(x, &["qty", "factor", "adjusted", "note"]));
                row.push(list(&x["sources"]).len().into());
                row.extend(weights(x, "adjusted"));
                row.push(
                    if truthy(&x["changed"]) {
                        "总表手工调整"
                    } else {
                        ""
                    }
                    .into(),
                );
                row
            }),
        )
    } else {
        header.insert(0, "管段编号");
        header.extend(["数量", "备注", "查表依据", "起点", "终点", "单重", "总重"]);
        page(
            "管段材料表",
            &header,
            ordered_details(p, r).into_iter().map(|(line, x)| {
                let mut row = vec![x["tag"].clone()];
                row.extend(values(x));
                row.extend(fields(x, &["qty", "note", "ref"]));
                row.extend(fields(line, &["start", "end"]));
                row.extend(weights(x, "qty"));
                row
            }),
        )
    }
}

fn features(r: &Value) -> Sheet {
    let columns = [
        "管道规格",
        "介质名称",
        "介质状态",
        "工作压力",
        "工作温度",
        "设计压力",
        "设计温度",
        "压力管道代号",
        "试验介质",
        "试验压力",
        "焊缝检测",
        "泄漏试验",
        "清洗介质",
        "隔热材料",
        "隔热厚度",
        "内外防护",
        "流程尾号",
        "备注",
    ];
    let mut header = vec![
        "管段编号",
        "起点",
        "终点",
        "物料代号",
        "管道等级",
        "DN",
        "保温代号",
    ];
    header.extend(columns);
    page(
        "管道特性表",
        &header,
        list(&r["features"]).iter().map(|x| {
            let mut row = fields(x, &["tag", "start", "end", "media", "grade", "dn", "ins"]);
            row.extend(fields(x, &columns));
            row
        }),
    )
}

pub(crate) fn auxiliary(r: &Value, key: &str) -> Sheet {
    page(
        &format!("{}表", category(key)),
        &[
            "管号或位号",
            "名称",
            "技术规格",
            "材料",
            "标准号",
            "数量",
            "单位",
            "备注",
        ],
        list(&r["usable"])
            .iter()
            .filter(|x| x["cat"] == key)
            .map(|x| {
                fields(
                    x,
                    &[
                        "tag", "name", "spec", "material", "standard", "qty", "unit", "note",
                    ],
                )
            }),
    )
}

fn notes(p: &Value, r: &Value) -> Sheet {
    let db = &p["db"];
    let rows:[(&str,Value);16]=[
        ("工程名称",p["name"].clone()), ("工程编号",p["no"].clone()), ("设计人",p["designer"].clone()), ("版次",p["revision"].clone()),
        ("数据来源",format!("{}，含本项目调整",text(&db["name"])).into()),
        ("用途",if truthy(&p["sample"]){"演示工程，无实际设计含义"}else{"统计草稿，需按项目批准文件复核"}.into()),
        ("汇总键",if p["grouping"]=="visible"{"试算按类别、名称、规格、材料或等级、单位和备注分组。不同等级可能合并。"}
                   else{"按类别、管道等级、DN、PN、名称、规格、材质、等级、标准号、单位、备注及单重分组。"}.into()),
        ("空值","空白或无效数量列在核对清单中，不进入汇总。零表示确认不需要。".into()),
        ("配套件",if p["takeoff"]=="observed"{"按法兰数量栏和表定用量试算。手填副数优先，单片或成副请按项目核实。"}
                   else{"连接副数由人工指定，留空不配套。"}.into()),
        ("紧固件显示",if truthy(&p["hideDetailedBolts"]){"仅在分表中隐藏螺栓和螺母。总表与配套表仍保留。"}else{"分表和总表均列出有效配套件。"}.into()),
        ("库选择",if truthy(&db["publicDemo"]){"虚构教学库，仅供验证功能，不用于实际选材和采购。".into()}
                 else if db["id"]=="patched"{"使用试配库，按文件名替换或新增修订表，使用前须核对。".into()}else{db["name"].clone()}),
        ("导入来源",if truthy(&p["legacy"]){format!("{} 。单一阶段重算，其余为历史对照。",text(&p["legacy"]["title"])).into()}else{"本版工程".into()}),
        ("待补材料",format!("{} 行未进入总表及分表。检查清单另含空数量等事项。",list(&r["held"]).len()).into()),
        ("系数","原数量乘名称与材料对应的系数。件数向上取整，连续量一般保留三位，2.x 绝热和涂料数据保留四位。数值按导出时的项目快照保存。".into()),
        ("条件","压力和温度仅转录项目填写的数据，单位分别为 MPa 和 ℃。没有根据历史参数自动计算试验压力。".into()),
        ("追溯","汇总追溯中的序号对应总材料表初始行序，从 1 开始。表内单位和标准需核对。".into()),
    ];
    page(
        "工程说明",
        &["项目", "内容"],
        rows.into_iter().map(|(label, v)| vec![label.into(), v]),
    )
}

fn draft(p: &Value) -> Sheet {
    let rows = list(&p["lines"]).iter().flat_map(|line| {
        list(&line["items"]).iter().map(move |x| {
            let mut row = fields(line, &["tag", "start", "end"]);
            row.push(category(str_val(&x["cat"])).into());
            row.push(
                length(&x["qty"])
                    .map(numeric)
                    .unwrap_or_else(|| x["qty"].clone()),
            );
            row.extend(fields(
                x,
                &[
                    "unit", "dn", "grade", "name", "spec", "material", "standard", "pn", "joints",
                    "gasket", "note", "id",
                ],
            ));
            row
        })
    });
    page(
        "录入底稿",
        &[
            "管段编号",
            "起点",
            "终点",
            "类别",
            "数量",
            "单位",
            "DN 覆盖",
            "等级覆盖",
            "手填名称",
            "手填规格",
            "手填材料",
            "手填标准",
            "手填 PN",
            "连接副数",
            "垫片厚度",
            "备注",
            "行标识",
        ],
        rows,
    )
}

fn trace(p: &Value, r: &Value) -> Sheet {
    let rows = visible_totals(p, r).enumerate().flat_map(|(i, x)| {
        list(&x["sources"]).iter().map(move |src| {
            vec![
                (i + 1).into(),
                category(str_val(&x["cat"])).into(),
                x["name"].clone(),
                x["spec"].clone(),
                src["tag"].clone(),
                src["qty"].clone(),
                x["unit"].clone(),
                src["ref"].clone(),
            ]
        })
    });
    page(
        "汇总追溯",
        &[
            "总表序号",
            "类别",
            "名称",
            "技术规格",
            "管段或设备编号",
            "来源数量",
            "单位",
            "查表依据",
        ],
        rows,
    )
}

fn audit(p: &Value, r: &Value, key: &str, name: &str) -> Sheet {
    let items = if stale(r, key) {
        &[][..]
    } else {
        list(&p["auxAudit"][key])
    };
    let value = |v: &Value| number(v).map(numeric).unwrap_or_else(|| v.clone());
    if key == "COAT" {
        page(
            name,
            &[
                "管号",
                "管规格",
                "外径mm",
                "管长m",
                "介质温度",
                "外表面积m²",
                "底漆",
                "底漆层数",
                "底漆kg",
                "面漆",
                "面漆层数",
                "面漆kg",
                "原始量状态",
            ],
            items.iter().map(|x| {
                vec![
                    x["tag"].clone(),
                    x["spec"].clone(),
                    value(&x["od"]),
                    value(&x["length"]),
                    x["temp"].clone(),
                    value(&x["area"]),
                    x["primer"].clone(),
                    x["primerLayers"].clone(),
                    value(&x["primed"]),
                    x["finish"].clone(),
                    x["finishLayers"].clone(),
                    value(&x["finished"]),
                    x["input"].clone(),
                ]
            }),
        )
    } else {
        page(
            name,
            &[
                "管号或设备",
                "规格",
                "管长或台数",
                "温度",
                "隔热码",
                "材料",
                "层数",
                "厚度mm",
                "面积m²",
                "体积m³",
                "管壳DN",
                "依据",
                "原始量状态",
            ],
            items.iter().map(|x| {
                let amount = if x["length"].is_null() {
                    &x["count"]
                } else {
                    &x["length"]
                };
                vec![
                    x["tag"].clone(),
                    x["spec"].clone(),
                    value(amount),
                    x["temp"].clone(),
                    x["ins"].clone(),
                    x["name"].clone(),
                    x["layers"].clone(),
                    value(&x["thickness"]),
                    value(&x["area"]),
                    value(&x["volume"]),
                    x["shellDN"].clone(),
                    x["note"].clone(),
                    x["input"].clone(),
                ]
            }),
        )
    }
}

fn reconciliation(r: &Value) -> [Sheet; 3] {
    let archive = &r["archive"];
    let trace = archive["trace"]
        .as_object()
        .into_iter()
        .flat_map(|m| m.values())
        .flat_map(list);
    let comparison = page(
        "旧表对账",
        &[
            "管号",
            "排序号",
            "DN",
            "等级",
            "名称",
            "旧底稿",
            "旧正式",
            "旧最终",
            "本次分表量",
            "旧表原行（底/正/终）",
            "差别",
        ],
        trace.map(|x| {
            let mut row = vec![x["tag"].clone(), old_code(str_val(&x["cat"])).into()];
            row.extend(fields(
                x,
                &[
                    "dn", "grade", "name", "draft", "formal", "final", "now", "rows", "flag",
                ],
            ));
            row
        }),
    );
    let conditions = page(
        "原表工况对照",
        &[
            "管号",
            "旧特性行",
            "本段起点",
            "本段终点",
            "原特性起点",
            "原特性终点",
            "端点核对",
            "压力表候选",
            "原特性代号",
            "当前代号",
            "原表代号核对",
        ],
        list(&r["legacyConditions"])
            .iter()
            .filter_map(|row| row.as_array().cloned()),
    );
    let totals = page(
        "历史总表比对",
        &[
            "旧总表行",
            "类别",
            "名称",
            "规格",
            "材料",
            "单位",
            "原数",
            "本次原量",
            "结果",
        ],
        list(&archive["totals"]).iter().map(|x| {
            let mut row = vec![x["row"].clone(), old_code(str_val(&x["cat"])).into()];
            row.extend(fields(
                x,
                &["name", "spec", "material", "unit", "qty", "now"],
            ));
            row.push(if truthy(&x["reason"]) {
                x["reason"].clone()
            } else if truthy(&x["same"]) {
                "相符".into()
            } else {
                "待查".into()
            });
            row
        }),
    );
    [comparison, conditions, totals]
}

/// Build the sixteen regular sheets and, when a reconciliation exists, three historical ones.
pub fn schedules(p: &Value, r: &Value) -> Vec<Sheet> {
    let mut sheets = vec![
        materials(p, r, true),
        materials(p, r, false),
        features(r),
        auxiliary(r, "PINS"),
        auxiliary(r, "EINS"),
        auxiliary(r, "COAT"),
        page(
            "核对清单",
            &["管段编号", "类别", "状态", "问题"],
            list(&r["issues"]).iter().map(|x| {
                vec![
                    x["tag"].clone(),
                    category(str_val(&x["cat"])).into(),
                    if x["level"] == "error" {
                        "缺失或错误"
                    } else {
                        "待核"
                    }
                    .into(),
                    x["msg"].clone(),
                ]
            }),
        ),
        draft(p),
        trace(p, r),
        notes(p, r),
        page(
            "待补材料",
            &[
                "管号或位号",
                "类别",
                "名称",
                "DN",
                "管道等级",
                "原始量",
                "单位",
                "原因",
                "行标识",
            ],
            list(&r["held"]).iter().map(|x| {
                let mut row = vec![x["tag"].clone(), category(str_val(&x["cat"])).into()];
                row.extend(fields(
                    x,
                    &["name", "dn", "grade", "qty", "unit", "hold", "id"],
                ));
                row
            }),
        ),
        page(
            "法兰配套",
            &[
                "管号",
                "管道等级",
                "DN",
                "PN",
                "法兰量",
                "计量依据",
                "配套基数",
                "垫片",
                "螺栓表定",
                "螺母表定",
                "应配栓数",
                "应配母数",
                "表名",
                "记录号",
                "核对",
                "说明",
            ],
            list(&r["fits"]).iter().map(|x| {
                let mut row = fields(x, &["tag", "grade", "dn", "pn", "qty"]);
                row.push(
                    if truthy(&x["auto"]) {
                        "法兰栏试算"
                    } else {
                        "手填副数"
                    }
                    .into(),
                );
                row.extend(fields(
                    x,
                    &[
                        "basis", "gasket", "rateB", "rateN", "bolt", "nut", "table", "record",
                        "state", "note",
                    ],
                ));
                row
            }),
        ),
        page(
            "数量状态",
            &[
                "管段编号",
                "排序号",
                "底稿数量原文",
                "处理状态",
                "说明",
                "旧表原行",
                "行标识",
            ],
            list(&r["draft"]).iter().map(|x| {
                let status = match str_val(&x["status"]) {
                    "ok" => "已计入",
                    "zero" => "明确零量",
                    "blank" => "空白待确认",
                    "held" => "未计入",
                    "removed" => "正式表已移除",
                    other => other,
                };
                vec![
                    x["tag"].clone(),
                    old_code(str_val(&x["cat"])).into(),
                    x["raw"].clone(),
                    status.into(),
                    x["reason"].clone(),
                    x["source"].clone(),
                    x["id"].clone(),
                ]
            }),
        ),
        audit(p, r, "PINS", "管道隔热复算"),
        audit(p, r, "EINS", "设备隔热复算"),
        audit(p, r, "COAT", "防腐复算"),
    ];
    if truthy(&r["archive"]) {
        sheets.extend(reconciliation(r));
    }
    let subtitle = subtitle(p, r);
    for sheet in &mut sheets {
        sheet.subtitle.clone_from(&subtitle);
    }
    sheets
}
