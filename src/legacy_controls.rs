//! Command handlers for material entry, definition tables and report editing.
use super::*;
use std::collections::BTreeSet;

const FIND_FIELDS: [&str; 10] = [
    "tag", "name", "spec", "dn", "material", "pn", "note", "cat", "grade", "standard",
];

struct SearchRows<'a> {
    rows: Vec<&'a V>,
    selected: Option<usize>,
}

impl SearchRows<'_> {
    fn next(&self, f: &Form) -> Result<usize> {
        let mut filters = Vec::new();
        for key in FIND_FIELDS {
            let mut needle = f.get(key).to_uppercase();
            if key == "dn"
                && let Some(dn) = needle.strip_prefix("DN")
            {
                needle = dn.trim().to_owned();
            }
            if !needle.is_empty() {
                filters.push((key, needle));
            }
        }
        if filters.is_empty() {
            return Err("请至少输入一个查找条件".into());
        }
        let n = self.rows.len();
        let backwards = f.yes("backward");
        let start = self
            .selected
            .unwrap_or(if backwards { 0 } else { n.saturating_sub(1) });
        let exact = f.yes("exact");
        for offset in 1..=n {
            let index = if backwards {
                (start + n - offset) % n
            } else {
                (start + offset) % n
            };
            let x = self.rows[index];
            if filters.iter().all(|(k, needle)| {
                let matches = |text: &str| {
                    if exact {
                        text == needle
                    } else {
                        text.contains(needle)
                    }
                };
                matches(&txt(&x[*k]).to_uppercase())
                    || (*k == "cat" && matches(cat_title(s(&x["cat"]))))
            }) {
                return Ok(index);
            }
        }
        Err("当前范围内没有同时满足这些条件的材料".into())
    }
}

pub(super) fn clear_specs(p: &mut V, page: &str, name: &str) -> Result<()> {
    let field = tables::reference_field(page)?;
    let names: HashSet<_> = if name.is_empty() {
        tables::spec_options(p, page)?
            .into_iter()
            .map(|(n, _)| n.to_uppercase())
            .collect()
    } else {
        HashSet::from([name.to_uppercase()])
    };
    if let Some(grade) = arr(table(p, "grades"))
        .iter()
        .find(|g| names.contains(&s(&g[field]).to_uppercase()))
    {
        return Err(format!(
            "等级 {} 仍引用“{}”，请先修改引用。未删除任何规格。",
            s(&grade["管道等级"]),
            s(&grade[field])
        ));
    }
    table_mut(p, page)?.retain(|r| !names.contains(&s(&r["表名"]).to_uppercase()));
    Ok(())
}

impl App {
    fn search_rows(&self) -> Result<SearchRows<'_>> {
        match self.view.as_str() {
            "entry" => {
                let resolved = &self.store.report["resolved"];
                let rows: Vec<_> = arr(&self.store.p["lines"])
                    .iter()
                    .flat_map(|l| arr(&l["items"]))
                    .map(|it| &resolved[s(&it["id"])])
                    .collect();
                let selected = rows.iter().position(|x| x["id"] == self.entry.selected());
                Ok(SearchRows { rows, selected })
            }
            "parts" => {
                let rows = self.browser.visible_rows().map(|row| &row.data).collect();
                let selected = self
                    .browser
                    .selected
                    .and_then(|i| self.browser.shown.iter().position(|&k| k == i));
                Ok(SearchRows { rows, selected })
            }
            _ => Err("请在录入底稿或分材料表中查找".into()),
        }
    }

    pub(super) fn field_search_form(&self) -> Result<Form> {
        let source = self.search_rows()?;
        let stored = &self.browser.field_queries[&self.view];
        let mut f = Form::new("find-fields","组合查找","查找下一项")
            .note(format!("在当前 {} 行中循环查找。非空条件必须同时满足，默认匹配部分文字，不区分大小写。可输入排序号或类别名。",source.rows.len()));
        f.set("_page", self.view.as_str());
        f.set("_project", self.store.p["id"].clone());
        for key in FIND_FIELDS {
            let label = if key == "cat" {
                "排序号"
            } else {
                tables::aux_label(key)
            };
            f.field(key, label, txt(&stored[key]));
            let candidates: BTreeSet<_> = source
                .rows
                .iter()
                .map(|row| s(&row[key]))
                .filter(|v| !v.is_empty())
                .collect();
            f.suggest(key, candidates.into_iter().map(str::to_owned).collect());
        }
        f.check("exact", "按完整字段匹配", flag(&stored["exact"]));
        f.check("backward", "向前查找", flag(&stored["backward"]));
        Ok(f)
    }

    pub(super) fn find_fields(&mut self, f: &Form) -> Result<()> {
        if f.values["_page"] != self.view || f.values["_project"] != self.store.p["id"] {
            return Err("当前页面或工程已变，请重新查找".into());
        }
        if self.view == "parts" {
            self.browser.refilter();
        }
        let source = self.search_rows()?;
        let hit = source.next(f)?;
        if self.view == "entry" {
            let id = txt(&source.rows[hit]["id"]);
            self.position(&id, false);
        } else {
            self.browser.go(hit);
        }
        self.browser.field_queries[&self.view] = f.values.clone();
        Ok(())
    }

    pub(super) fn spec_form(&self, key: &str) -> Result<Form> {
        let options = tables::spec_options(&self.store.p, &self.view)?;
        let active = &self.browser.table_name;
        let mut f = if key == "select-table" {
            let mut f = Form::new(key, "选择已有规格表", "切换")
                .note("选定表名后可直接新增该表的规格。选择全部可跨表查看。");
            let mut choices = vec![(String::new(), "全部规格表".to_owned())];
            choices.extend(options);
            f.pick("table", "规格表", active, choices);
            f
        } else {
            let mut f = Form::new(key, "表名管理", "应用")
                .note("改名同时更新当前工程的引用。仍有等级引用时，不能删除整张表。");
            let current = if active.is_empty() {
                self.browser
                    .row()
                    .ok()
                    .map_or("", |row| s(&row.data["表名"]))
            } else {
                active.as_str()
            };
            f.pick(
                "mode",
                "操作",
                "create",
                forms::choices(&[
                    ("create", "新建表名"),
                    ("rename", "更改已有表名"),
                    ("delete", "删除本表和全部规格"),
                ]),
            );
            if options.is_empty() {
                f.readonly("old", "尚无规格表", "");
            } else {
                f.pick("old", "更名或删除的规格表", current, options);
            }
            f.long("name", "新表名（删除时留空）", "");
            f
        };
        f.set("_page", self.view.as_str());
        f.set("_project", self.store.p["id"].clone());
        f.set("_revision", self.store.rev);
        Ok(f)
    }

    pub(super) fn choose_spec(&mut self, f: &Form) -> Result<()> {
        let name = f.get("table");
        if f.values["_page"] != self.view
            || f.values["_project"] != self.store.p["id"]
            || (!name.is_empty()
                && !tables::spec_options(&self.store.p, &self.view)?
                    .iter()
                    .any(|(n, _)| n == &name))
        {
            return Err("规格表已变，请重新选择".into());
        }
        self.browser.table_name = name;
        self.browser.query.clear();
        self.browser.refilter();
        self.browser.go(0);
        Ok(())
    }

    pub(super) fn follow_pair(&mut self, trace: bool) -> Result<()> {
        if self.view != "pairs" {
            return Err("请从物料与等级核对表选择组合".into());
        }
        let pair = &self.browser.row()?.data;
        let media = s(&pair["media"]);
        let grade = s(&pair["grade"]);
        let mut matches = arr(&self.store.p["lines"])
            .iter()
            .enumerate()
            .filter(|(_, line)| s(&line["media"]) == media && s(&line["grade"]) == grade);
        let (index, line) = matches.next().ok_or("这个物料和等级组合已没有对应管段")?;
        if trace {
            let id = txt(&line["id"]);
            return self.trace_dialog(&id, "");
        }
        let count = 1 + matches.count();
        let notice = format!("{media} · {grade} 共 {count} 个管段，已定位到首个匹配管号");
        self.go("lines");
        self.browser.go(index);
        self.toast(notice);
        Ok(())
    }

    pub(super) fn grade_paste_form(&self, copied: &V) -> Result<Form> {
        let from = s(&copied["管道等级"]);
        let target = self
            .browser
            .row()
            .ok()
            .filter(|row| !s(&row.data["管道等级"]).eq_ignore_ascii_case(from));
        let mut f = Form::record("grades", target, &self.store.p)?;
        for field in &mut f.fields {
            if field.key == "管道等级" {
                field.readonly = target.is_some();
            } else {
                f.values[&field.key] = json!(txt(&copied[&field.key]));
            }
        }
        if let Some(row) = target {
            let to = s(&row.data["管道等级"]);
            f.title = format!("粘贴管件定义　{from} → {to}");
            f.note = format!(
                "将用复制的定义更新 {to}，保留目标等级代号。请核对规格表、压力及配套，确认后可撤销。"
            );
            f.confirm = "确认更新目标等级".into();
            f.set("_pasteGrade", true);
            f.set("_project", self.store.p["id"].clone());
            f.set("_revision", self.store.rev);
        } else {
            f.note =
                "填写新等级以保留原定义。如要覆盖已有等级，请取消后选中另一个等级再粘贴。".into();
        }
        Ok(f)
    }

    pub(super) fn verify_grade_target(&self, f: &Form) -> Result<()> {
        if self.view != "grades"
            || f.values["_table"] != "grades"
            || f.values["_project"] != self.store.p["id"]
            || f.values["_revision"] != self.store.rev
            || f.source.as_ref().is_none_or(|row| {
                row.data["管道等级"] != f.values["管道等级"]
                    || self.store.p["db"]["grades"][row.source] != row.data
            })
        {
            return Err("目标等级已变，请重新选择后粘贴".into());
        }
        Ok(())
    }
}
