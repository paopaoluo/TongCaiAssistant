use crate::{Lookup, value::*};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

pub const TABLE_NAMES: [&str; 7] = [
    "grades",
    "pipes",
    "bolts",
    "gaskets",
    "media",
    "valves",
    "conditions",
];

pub fn fields(table: &str) -> &'static [&'static str] {
    match table {
        "grades" => &[
            "管道等级",
            "弯头名称",
            "弯头材料",
            "弯头标准号",
            "管子名称",
            "管子材料",
            "管子标准号",
            "管子壁厚表",
            "法兰名称",
            "PN",
            "法兰材料",
            "法兰标准号",
            "垫片名称",
            "垫片材料",
            "垫片标准号",
            "螺栓螺母表",
            "法兰面",
            "弯头代号",
            "法兰类型",
            "法兰系列号",
        ],
        "pipes" => &["表名", "DN", "壁厚"],
        "bolts" => &[
            "表名",
            "DN",
            "螺栓名称",
            "螺栓规格",
            "螺栓数量",
            "螺栓材料",
            "螺栓等级",
            "螺栓标准",
            "螺母名称",
            "螺母规格",
            "螺母数量",
            "螺母材料",
            "螺母等级",
            "螺母标准",
        ],
        "gaskets" => &["表名", "DN", "厚度"],
        "media" => &[
            "物料代号",
            "介质名称",
            "介质状态",
            "工作温度",
            "阀门名称",
            "阀门型号",
            "密封面代号",
            "压力管道代号",
            "工作压力",
            "备注",
        ],
        "valves" => &[
            "物料代号",
            "管道等级",
            "阀门名称",
            "阀门型号",
            "材料",
            "标准号",
        ],
        "conditions" => &[
            "物料代号",
            "管道等级",
            "压力管道代号",
            "介质名称",
            "介质状态",
            "设计压力",
            "设计温度",
            "工作压力",
            "工作温度",
            "试验介质",
            "试验压力",
            "清洗介质",
            "备注",
        ],
        _ => &[],
    }
}

pub fn key_names(table: &str) -> &'static [&'static str] {
    let f = fields(table);
    let n = match table {
        "grades" | "media" => 1,
        "pipes" => 3,
        _ => 2,
    };
    &f[..n.min(f.len())]
}
pub fn key_for(table: &str, row: &Value) -> String {
    key_names(table)
        .iter()
        .map(|&k| code(&row[k]))
        .collect::<Vec<_>>()
        .join("\u{1f}")
}

fn project_table(table: &str) -> bool {
    matches!(table, "media" | "valves" | "conditions")
}
pub fn table_rows<'p>(p: &'p Value, table: &str) -> &'p Value {
    if project_table(table) {
        &p[table]
    } else {
        &p["db"][table]
    }
}
fn table_mut<'p>(p: &'p mut Value, table: &str) -> Result<&'p mut Vec<Value>, String> {
    if !TABLE_NAMES.contains(&table) {
        return Err("未知表格".into());
    }
    let source = if project_table(table) {
        p
    } else {
        &mut p["db"]
    };
    source[table]
        .as_array_mut()
        .ok_or_else(|| format!("工程缺少数据表 {table}"))
}

/// 先核对整批主键和数量，再一次性替换相应记录。
pub fn merge_table(p: &mut Value, table: &str, imports: &[Value]) -> Result<Value, String> {
    let data = table_mut(p, table)?;
    let known: HashMap<_, _> = data
        .iter()
        .enumerate()
        .map(|(i, r)| (key_for(table, r), i))
        .collect();
    let mut seen = HashSet::new();
    let mut updates = Vec::with_capacity(imports.len());
    let keys = key_names(table);
    for item in imports {
        let mut row = json!({"记录号":"项目"});
        for &field in fields(table) {
            row[field] = txt(&item[field]).into();
        }
        if keys.iter().any(|&k| row[k] == "") {
            return Err(format!("主键未填：{}", keys.join("、")));
        }
        let key = key_for(table, &row);
        let pos = known.get(&key).copied();
        if !seen.insert(key) {
            return Err(format!(
                "导入表包含重复的记录：{}",
                keys.iter()
                    .map(|&k| s(&row[k]))
                    .collect::<Vec<_>>()
                    .join(" ")
            ));
        }
        if row.get("DN").is_some_and(|v| !valid_dn(s(v))) {
            return Err("DN 应填写正整数".into());
        }
        if table == "bolts"
            && ["螺栓数量", "螺母数量"]
                .iter()
                .any(|&k| !valid_count(s(&row[k])) || numeric(&row[k]) == 0.0)
        {
            return Err("每副数量需为正整数".into());
        }
        updates.push((pos, row));
    }
    let mut updated = 0;
    for (pos, row) in updates {
        if let Some(i) = pos {
            data[i] = row;
            updated += 1;
        } else {
            data.push(row);
        }
    }
    Ok(json!({"added":imports.len()-updated,"updated":updated}))
}

pub fn init_library(p: &mut Value, table: &str) -> Result<usize, String> {
    if !matches!(table, "grades" | "media" | "valves" | "conditions") {
        return Err("该表不支持按管号初始化".into());
    }
    let mut known: HashSet<_> = rows(table_rows(p, table))
        .iter()
        .map(|r| key_for(table, r))
        .collect();
    let idx = Lookup::new(p)?;
    let mut added = Vec::new();
    for line in rows(&p["lines"]) {
        let medium = idx.medium(s(&line["media"]));
        let mut row = json!({"记录号":"项目"});
        for &field in fields(table) {
            row[field] = if matches!(table, "valves" | "conditions") && truthy(&medium[field]) {
                medium[field].clone()
            } else {
                "".into()
            };
        }
        if table != "grades" {
            row["物料代号"] = line["media"].clone();
        }
        if table != "media" {
            row["管道等级"] = line["grade"].clone();
        }
        if known.insert(key_for(table, &row)) {
            added.push(row);
        }
    }
    let count = added.len();
    table_mut(p, table)?.extend(added);
    Ok(count)
}
