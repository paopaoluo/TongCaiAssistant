//! 仅解析材料表字段、字面量和带括号的布尔条件，不执行输入代码。
use crate::{Lookup, value::*};
use regex::Regex;
use serde_json::Value;
use std::{collections::HashMap, sync::LazyLock};

const TARGETS: [&str; 9] = [
    "name", "spec", "dn", "grade", "material", "note", "pn", "standard", "unit",
];
const SYNTAX: &str = "仅支持示例中的 REPLACE ALL 字段 WITH \"值\" FOR 条件";
static HEAD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)^REPLACE\s+ALL\s+(\S+)\s+WITH\s+(?:"([^"]*)"|'([^']*)')\s+FOR\s+(.+)$"#)
        .unwrap()
});
static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r#"(?i)^(?:(AND|OR)\b|([()])|(?:ALLTRIM\s*\(\s*([A-Z一-龥]+)\s*\)|([A-Z一-龥]+))\s*==?\s*(?:"([^"]*)"|'([^']*)'))"#).unwrap()
});
static DOTTED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\.(AND|OR)\.").unwrap());

fn field(name: &str) -> Result<&'static str, String> {
    match name {
        "名称" => Ok("name"),
        "技术规格" => Ok("spec"),
        "公称直径" => Ok("dn"),
        "管道等级" => Ok("grade"),
        "材料" => Ok("material"),
        "备注" => Ok("note"),
        "PN" => Ok("pn"),
        "标准号" => Ok("standard"),
        "物料名称" | "物料代号" => Ok("media"),
        "排序号" => Ok("cat"),
        "单位" => Ok("unit"),
        "管段编号" => Ok("tag"),
        _ => Err(format!("不支持此条件字段{name}")),
    }
}

enum Token {
    And,
    Or,
    Left,
    Right,
    Eq(&'static str, String),
}
enum Condition {
    Eq(&'static str, String),
    And(Box<Self>, Box<Self>),
    Or(Box<Self>, Box<Self>),
}
impl Condition {
    fn matches(&self, x: &Value, line: &Value) -> bool {
        match self {
            Self::Eq(k, v) => {
                let source = if *k == "media" { line } else { x };
                txt(&source[*k]) == *v
            }
            Self::And(a, b) => a.matches(x, line) && b.matches(x, line),
            Self::Or(a, b) => a.matches(x, line) || b.matches(x, line),
        }
    }
    fn parse(mut text: &str) -> Result<Self, String> {
        let mut tokens = vec![];
        text = trim(text);
        while !text.is_empty() {
            if tokens.len() >= 80 {
                return Err("条件过长，请拆分处理".into());
            }
            let m = TOKEN.captures(text).ok_or_else(|| {
                format!(
                    "无法识别条件：{}",
                    text.chars().take(24).collect::<String>()
                )
            })?;
            let t = if let Some(op) = m.get(1) {
                if op.as_str().eq_ignore_ascii_case("AND") {
                    Token::And
                } else {
                    Token::Or
                }
            } else if let Some(p) = m.get(2) {
                if p.as_str() == "(" {
                    Token::Left
                } else {
                    Token::Right
                }
            } else {
                let name = m.get(3).or_else(|| m.get(4)).ok_or(SYNTAX)?.as_str();
                let value = m.get(5).or_else(|| m.get(6)).ok_or(SYNTAX)?.as_str();
                Token::Eq(field(name)?, value.into())
            };
            tokens.push(t);
            text = trim(&text[m[0].len()..]);
        }
        let mut parser = Parser(tokens.into_iter().peekable());
        let result = parser.or()?;
        if parser.0.next().is_some() {
            return Err("请核对条件分组".into());
        }
        Ok(result)
    }
}

struct Parser(std::iter::Peekable<std::vec::IntoIter<Token>>);
impl Parser {
    fn term(&mut self) -> Result<Condition, String> {
        match self.0.next() {
            Some(Token::Left) => {
                let cond = self.or()?;
                if !matches!(self.0.next(), Some(Token::Right)) {
                    return Err("条件括号不配对".into());
                }
                Ok(cond)
            }
            Some(Token::Eq(k, v)) => Ok(Condition::Eq(k, v)),
            _ => Err("条件不完整".into()),
        }
    }
    fn and(&mut self) -> Result<Condition, String> {
        let mut cond = self.term()?;
        while matches!(self.0.peek(), Some(Token::And)) {
            self.0.next();
            cond = Condition::And(Box::new(cond), Box::new(self.term()?));
        }
        Ok(cond)
    }
    fn or(&mut self) -> Result<Condition, String> {
        let mut cond = self.and()?;
        while matches!(self.0.peek(), Some(Token::Or)) {
            self.0.next();
            cond = Condition::Or(Box::new(cond), Box::new(self.and()?));
        }
        Ok(cond)
    }
}

enum Action {
    Literal(String, String),
    Assign(&'static str, String, Option<Condition>),
}
impl Action {
    fn parse(op: &Value) -> Result<Self, String> {
        let expr = op.as_str().or_else(|| {
            ["rule", "expr", "expression"]
                .iter()
                .find_map(|&k| op[k].as_str().filter(|t| !trim(t).is_empty()))
        });
        if let Some(expr) = expr {
            let expr = trim(expr).replace(['“', '”'], "\"");
            let expr = DOTTED.replace_all(&expr, " $1 ");
            let head = HEAD.captures(&expr).ok_or(SYNTAX)?;
            let key = field(&head[1]).map_err(|_| SYNTAX)?;
            if !TARGETS.contains(&key) {
                return Err(SYNTAX.into());
            }
            let value = head.get(2).or_else(|| head.get(3)).ok_or(SYNTAX)?.as_str();
            return Ok(Self::Assign(
                key,
                value.into(),
                Some(Condition::parse(&head[4])?),
            ));
        }
        if let Some(k) = op["key"].as_str() {
            let key = TARGETS
                .iter()
                .copied()
                .find(|v| *v == k)
                .or_else(|| field(k).ok().filter(|v| TARGETS.contains(v)))
                .ok_or(SYNTAX)?;
            let condition = op
                .get("match")
                .or_else(|| op.get("condition"))
                .map(|v| Condition::parse(s(v)))
                .transpose()?;
            if op.get("value").is_none() {
                return Err(SYNTAX.into());
            }
            return Ok(Self::Assign(key, raw(&op["value"]), condition));
        }
        let from = op["from"]
            .as_str()
            .filter(|t| !t.is_empty())
            .ok_or("请先填写被替换字符")?;
        Ok(Self::Literal(from.into(), raw(&op["to"])))
    }
    fn changes(&self, l: &Value, x: &Value) -> Result<Vec<(&'static str, String)>, String> {
        let mut changes = Vec::new();
        match self {
            Self::Literal(from, to) => {
                for k in ["name", "spec", "material", "standard", "note"] {
                    let text = s(&x[k]);
                    if text.contains(from) {
                        let changed = text.replace(from, to);
                        if changed != text {
                            changes.push((k, changed));
                        }
                    }
                }
            }
            Self::Assign(k, v, cond) => {
                if cond.as_ref().is_none_or(|c| c.matches(x, l)) && x[*k] != *v {
                    if *k == "dn" && !valid_dn(v) {
                        return Err("新公称直径无效".into());
                    }
                    changes.push((*k, v.clone()));
                }
            }
        }
        Ok(changes)
    }
}

/// 只在调用方传入的可见分表行上试算。保留行和类别，物料代号取主管段，
/// 避免将同一个法兰产生的垫片、螺栓、螺母误当成同一个可修改的对象。
pub fn preview_formal<'a>(
    p: &Value,
    op: &Value,
    visible: impl IntoIterator<Item = &'a Value>,
) -> Result<Vec<(&'a Value, Value)>, String> {
    let action = Action::parse(op)?;
    if matches!(action, Action::Assign("grade", _, _)) {
        return Err("请在管段底稿中修改等级后重新查表".into());
    }
    let lines: HashMap<_, _> = rows(&p["lines"])
        .iter()
        .map(|line| (s(&line["id"]), line))
        .collect();
    let mut edits = Vec::new();
    for row in visible {
        let line = lines
            .get(s(&row["lineId"]))
            .ok_or("管段内容已变，请重新打开分材料表")?;
        let changes = action.changes(line, row)?;
        if changes.is_empty() {
            continue;
        }
        let mut values = serde_json::Map::new();
        for (key, value) in changes {
            if !EDIT_FIELDS.contains(&key) {
                return Err("该字段只能在底稿中修改".into());
            }
            if key == "unit"
                && (value.trim().is_empty()
                    || !valid_output_qty(&txt(&row["qty"]), &value, s(&row["cat"])))
            {
                return Err("新单位为空或与当前计量精度不符，请逐行核实".into());
            }
            values.insert(key.to_owned(), value.into());
        }
        edits.push((row, Value::Object(values)));
    }
    Ok(edits)
}

/// 接受 {"from":...,"to":...}、{"rule":"REPLACE ALL ..."} 或规则字符串。
/// 全部匹配和校验完成后才提交，预览永不修改工程。
pub fn replace_items(p: &mut Value, op: &Value, commit: bool) -> Result<usize, String> {
    let action = Action::parse(op)?;
    let idx = Lookup::new(p)?;
    let mut updates = Vec::new();
    let mut n = 0;
    for (i, line) in rows(&p["lines"]).iter().enumerate() {
        for (j, it) in rows(&line["items"]).iter().enumerate() {
            let changes = action.changes(line, &idx.resolve(line, it))?;
            if !changes.is_empty() {
                n += 1;
                if commit {
                    updates.push((i, j, changes));
                }
            }
        }
    }
    for (i, j, changes) in updates {
        let it = &mut p["lines"][i]["items"][j];
        for (key, value) in changes {
            it[key] = value.into();
        }
        it["fitChecked"] = false.into();
    }
    Ok(n)
}
