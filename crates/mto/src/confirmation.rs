//! 自定义法兰的复核范围。只取当前等级和实际口径引用的记录，不受表格排序、记录号影响。
use crate::{Lookup, fields, value::*};
use serde_json::Value;

fn values<'a>(items: impl IntoIterator<Item = &'a Value>) -> Value {
    Value::Array(
        items
            .into_iter()
            .map(|v| v.as_f64().map_or_else(|| v.clone(), number))
            .collect(),
    )
}

fn definition(line: &Value, item: &Value, grade: &Value) -> Value {
    // 兼容原 13 项的次序、数字和空值。原复核未涵盖密封面及配套库，不能直接沿用。
    let original = [
        &line["grade"],
        &line["dn"],
        &item["dn"],
        &item["grade"],
        &item["name"],
        &item["spec"],
        &item["pn"],
        &item["material"],
        &item["standard"],
        &grade["PN"],
        &grade["法兰名称"],
        &grade["螺栓螺母表"],
        &grade["垫片名称"],
    ];
    let detail = [
        &grade["法兰面"],
        &grade["法兰类型"],
        &grade["法兰系列号"],
        &grade["法兰材料"],
        &grade["法兰标准号"],
        &grade["垫片材料"],
        &grade["垫片规格"],
        &grade["垫片标准号"],
        &grade["螺栓名称"],
        &grade["螺母名称"],
        &item["gasket"],
        &item["unit"],
    ];
    if detail.iter().all(|x| x.is_null()) {
        values(original)
    } else {
        values(original.into_iter().chain(detail))
    }
}

/// 只比较法兰及等级定义。保存复核结果请用包含关联记录的 [`confirmation_key`]。
pub fn fit_key(line: &Value, item: &Value, grade: &Value) -> String {
    definition(line, item, grade).to_string()
}

impl Lookup<'_> {
    fn confirmation_key(&self, line: &Value, it: &Value) -> String {
        let grade = self.grade(&or_text(&it["grade"], txt(&line["grade"])));
        let dn = or_text(&it["dn"], txt(&line["dn"]));
        if it["cat"] != "FFL" || grade.is_null() || !valid_dn(&dn) {
            return String::new();
        }
        let gasket = self.gasket(&txt(&grade["垫片名称"]), &dn);
        let bolt = self.bolt(&txt(&grade["螺栓螺母表"]), &dn);
        // 仅按业务字段顺序记录，避免对象顺序和其他口径的变化导致误报。
        let record = |row: &Value, table: &str| {
            if row.is_null() {
                Value::Null
            } else {
                values(fields(table).iter().map(|&k| &row[k]))
            }
        };
        Value::Array(vec![
            definition(line, it, grade),
            record(gasket, "gaskets"),
            record(bolt, "bolts"),
        ])
        .to_string()
    }

    pub(crate) fn confirmation_current(&self, line: &Value, it: &Value) -> bool {
        let key = s(&it["checkedKey"]);
        it["fitChecked"] == true && !key.is_empty() && key == self.confirmation_key(line, it)
    }
}

/// 用户明确复核自定义法兰后保存到 `checkedKey`。等级或口径无效时返回空串。
pub fn confirmation_key(p: &Value, line: &Value, it: &Value) -> String {
    Lookup::new(p).map_or_else(|_| String::new(), |index| index.confirmation_key(line, it))
}

/// 既检查已勾选复核，也核对当前等级、密封件和紧固件。旧版不完整的依据需重新确认。
pub fn confirmation_current(p: &Value, line: &Value, it: &Value) -> bool {
    it["fitChecked"] == true
        && Lookup::new(p).is_ok_and(|index| index.confirmation_current(line, it))
}
