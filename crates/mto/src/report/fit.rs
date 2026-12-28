use super::{FIT_FIELDS, Issues, Report, different};
use crate::{lookup::pair, value::*};
use serde_json::{Value, json};
use std::collections::HashMap;

/// 每条管段单独索引，先读完整底稿，避免法兰排在手填件之前时重复计量。
#[derive(Default)]
pub(super) struct DraftParts(HashMap<String, Explicit>);

#[derive(Clone, Copy, Default)]
struct Explicit {
    gasket: bool,
    bolt: bool,
    nut: bool,
}

impl DraftParts {
    pub(super) fn for_line(line: &Value) -> Self {
        let mut index = Self::default();
        for it in rows(&line["items"]) {
            let cat = s(&it["cat"]);
            if it["sourceStage"] != "draft"
                || !matches!(cat, "GSK" | "BLT" | "NUT")
                || (txt(&it["originalQty"]).is_empty() && txt(&it["qty"]).is_empty())
            {
                continue;
            }
            // 原量与现量都空白才可自动配套。补填、清除历史数量、明确的零量均需保留来源。
            let grade = or_text(&it["grade"], s(&line["grade"]));
            let dn = or_text(&it["dn"], s(&line["dn"]));
            let entry = index.0.entry(pair(&grade, &dn)).or_default();
            match cat {
                "GSK" => entry.gasket = true,
                "BLT" => entry.bolt = true,
                _ => entry.nut = true,
            }
        }
        index
    }

    fn matching(&self, flange: &Value) -> Explicit {
        if self.0.is_empty() {
            return Explicit::default();
        }
        self.0
            .get(&pair(s(&flange["grade"]), s(&flange["dn"])))
            .copied()
            .unwrap_or_default()
    }
}

/// 状态和应配量独立于分表最终用量，人工调减仍可从配套表复核。
struct Fit<'a> {
    line: &'a Value,
    item: &'a Value,
    flange: &'a Value,
    explicit: Explicit,
    data: Value,
}

impl Fit<'_> {
    fn note(&mut self, msg: &str) {
        let old = s(&self.data["note"]);
        self.data["note"] = if old.is_empty() {
            msg.into()
        } else {
            format!("{old}。{msg}").into()
        };
    }
    fn problem(&mut self, issues: &mut Issues, code: &str, msg: impl AsRef<str>) {
        let msg = msg.as_ref();
        self.data["state"] = "异常".into();
        self.note(msg);
        issues.error(self.line, self.item, code, msg);
    }

    fn mark_draft(&mut self, issues: &mut Issues) {
        if self.explicit.bolt {
            self.data["rateB"] = Value::Null;
        }
        if self.explicit.nut {
            self.data["rateN"] = Value::Null;
        }
        let mut labels = Vec::new();
        for (covered, key, label) in [
            (self.explicit.gasket, "gasket", "垫片"),
            (self.explicit.bolt, "bolt", "螺栓及螺柱"),
            (self.explicit.nut, "nut", "螺母"),
        ] {
            if covered {
                // 同键可能有多条法兰，不把整组手填量分摊到单条，也不虚构零量。
                self.data[key] = Value::Null;
                labels.push(label);
            }
        }
        if !labels.is_empty() {
            let message = format!(
                "导入底稿中同等级同口径的{}有原填或补填数量，该类暂停自动配套，请核对底稿",
                labels.join("、")
            );
            self.note(&message);
            issues.review(self.line, self.item, "DRAFT_FIT", message);
        }
    }
    fn generate(&mut self, r: &mut Report<'_>, fields: Value) -> Result<(), String> {
        let mut x = self.flange.clone();
        for k in [
            "cat", "name", "spec", "material", "standard", "unit", "qty", "strength", "ref",
        ] {
            x[k] = fields[k].clone();
        }
        x["weight"] = "".into();
        x["auto"] = true.into();
        x["modified"] = false.into();
        let removed = r.apply(&mut x)?;
        if removed || numeric(&x["qty"]) != numeric(&fields["qty"]) {
            let value = if removed {
                "已删除".into()
            } else {
                raw(&x["qty"])
            };
            self.problem(
                &mut r.issues,
                "FASTENER_LOSS",
                format!(
                    "{} 应为 {}，分表调整后为 {value}",
                    category(s(&x["cat"])),
                    raw(&fields["qty"])
                ),
            );
        }
        if removed {
            return Ok(());
        }
        if FIT_FIELDS
            .iter()
            .any(|&k| &x[k] != fields.get(k).unwrap_or(&self.flange[k]))
        {
            self.problem(
                &mut r.issues,
                "FIT_OVERRIDE",
                format!(
                    "{}分表定义已手改，与自动配套不同，请核实口径、规格、材质及单位",
                    category(s(&x["cat"]))
                ),
            );
        }
        if !truthy(&x["name"]) || !truthy(&x["spec"]) {
            self.problem(
                &mut r.issues,
                "FIT_SPEC",
                "配套件名称或规格缺失，未进入汇总",
            );
        }
        r.accept(&mut x, self.line, self.item, vec![]);
        Ok(())
    }

    fn gasket(&mut self, r: &mut Report<'_>, g: &Value, n: u64, info: &str) -> Result<(), String> {
        let name = txt(&g["垫片名称"]);
        if name.is_empty() {
            self.problem(
                &mut r.issues,
                "GASKET_NAME",
                "未定义垫片，请核对是否需要。无需时将名称设为“无”",
            );
            return Ok(());
        }
        if name == "无" {
            return Ok(());
        }
        let dn = s(&self.flange["dn"]);
        let pn = s(&self.flange["pn"]);
        let face = txt(&g["法兰面"]);
        let gs = r.idx.gasket(&name, dn);
        let thick = or_text(&self.item["gasket"], txt(&gs["厚度"]));
        let good = valid_length(&thick) && thick.parse::<f64>().is_ok_and(|v| v > 0.0);
        if !thick.is_empty() && !good {
            self.problem(&mut r.issues, "GASKET_VALUE", "垫片厚度无效，未采用错误值");
        }
        let spec = if r.idx.original {
            if good {
                format!("{pn},DN{dn},厚度={thick},{face}")
            } else {
                format!("{pn},DN{dn},{face}")
            }
        } else {
            let t = if good {
                format!("δ{thick}")
            } else {
                String::new()
            };
            compact(&[&format!("DN{dn}"), pn, &face, &t])
        };
        self.data["gasket"] = n.into();
        let rec = or_text(&g["记录号"], "项目");
        let unit = if r.idx.original { "个" } else { "片" };
        self.generate(r,json!({"cat":"GSK","name":name,"spec":spec,"material":txt(&g["垫片材料"]),
            "standard":txt(&g["垫片标准号"]),"unit":unit,"qty":n,"strength":"","ref":format!("管件定义 #{rec} · {info}")}))?;
        if thick.is_empty() && self.data["table"] != "无" {
            r.issues.review(
                self.line,
                self.item,
                "GASKET",
                "垫片厚度未提供，已列数量，规格需要复核",
            );
        }
        if !truthy(&g["垫片材料"]) || !truthy(&g["垫片标准号"]) {
            r.issues
                .review(self.line, self.item, "GASKET_INFO", "密封件材质或标准缺失");
        }
        Ok(())
    }

    fn fasteners(&mut self, r: &mut Report<'_>, n: u64, info: &str) -> Result<(), String> {
        let table = txt(&self.data["table"]);
        if table == "无" || self.explicit.bolt && self.explicit.nut {
            return Ok(());
        }
        let dn = s(&self.flange["dn"]);
        let b = r.idx.bolt(&table, dn);
        if b.is_null() {
            let name = if table.is_empty() {
                "未填表名"
            } else {
                &table
            };
            let hint = if self.flange["grade"] == "L1G" {
                "，修订库原引用可能缺右括号"
            } else {
                ""
            };
            self.problem(
                &mut r.issues,
                "FASTENER",
                format!("紧固件未匹配：{name} / DN{dn}{hint}"),
            );
            return Ok(());
        }
        let rate = |key: &str| -> Option<u64> {
            let value = txt(&b[key]);
            if !valid_count(&value) {
                return None;
            }
            value.parse().ok().filter(|&n| n > 0)
        };
        let bolts = rate("螺栓数量");
        let nuts = rate("螺母数量");
        if (!self.explicit.bolt && bolts.is_none()) || (!self.explicit.nut && nuts.is_none()) {
            self.problem(&mut r.issues, "BOLT_AMOUNT", "紧固件表定数量无效，未生成");
            return Ok(());
        }
        if (!self.explicit.bolt && !truthy(&b["螺栓材料"]))
            || (!self.explicit.nut && !truthy(&b["螺母材料"]))
        {
            r.issues.review(
                self.line,
                self.item,
                "FASTENER_MATERIAL",
                "库中材质空白，等级另列，不能用等级代替材质",
            );
        }
        let rec = or_text(&b["记录号"], "项目");
        self.data["record"] = rec.clone().into();
        self.data["rateB"] = bolts.into();
        self.data["rateN"] = nuts.into();
        let reference = format!("{table} #{rec} · {info}");
        let bolt_unit = if r.idx.original { "个" } else { "根" };
        for (cat, prefix, unit, key, rate) in [
            (
                "BLT",
                "螺栓",
                bolt_unit,
                "bolt",
                bolts.filter(|_| !self.explicit.bolt),
            ),
            (
                "NUT",
                "螺母",
                "个",
                "nut",
                nuts.filter(|_| !self.explicit.nut),
            ),
        ] {
            let Some(rate) = rate else { continue };
            let qty = rate * n;
            self.data[key] = qty.into();
            let col = |key: &str| txt(&b[format!("{prefix}{key}")]);
            self.generate(r,json!({"cat":cat,"name":col("名称"),"spec":col("规格"),"material":col("材料"),
                "standard":col("标准"),"unit":unit,"qty":qty,"strength":col("等级"),"ref":reference}))?;
        }
        Ok(())
    }
}

impl Report<'_> {
    pub(super) fn fit(
        &mut self,
        l: &Value,
        it: &Value,
        x: &Value,
        prior: &Value,
        g: &Value,
        draft: &DraftParts,
    ) -> Result<Value, String> {
        let joints = txt(&it["joints"]);
        let auto = self.p["takeoff"] == "observed" && joints.is_empty();
        let basis = if auto { raw(&x["qty"]) } else { joints };
        let n = if valid_count(&basis) {
            basis.parse::<u64>().ok()
        } else {
            None
        };
        let data = json!({"lineId":l["id"],"tag":l["tag"],"id":it["id"],"grade":x["grade"],"dn":x["dn"],
            "pn":x["pn"],"qty":x["qty"],"basis":n,"auto":auto,"gasket":0,"bolt":0,"nut":0,
            "table":txt(&g["螺栓螺母表"]),"record":"","state":"待核","note":"","rateB":0,"rateN":0});
        let mut fit = Fit {
            line: l,
            item: it,
            flange: x,
            explicit: draft.matching(x),
            data,
        };
        fit.mark_draft(&mut self.issues);
        let Some(n) = n else {
            let msg = if basis.is_empty() {
                "法兰连接副数未填，未计配套件。无配套时填 0"
            } else {
                "连接副数需为非负整数"
            };
            fit.problem(&mut self.issues, "JOINTS", msg);
            return Ok(fit.data);
        };
        if n == 0 {
            fit.data["state"] = "明确不配".into();
            fit.note("副数手填 0");
            self.issues
                .review(l, it, "NO_FIT", "已手填 0，未带出法兰配套件");
            return Ok(fit.data);
        }
        let checked = self.idx.confirmation_current(l, it);
        let fields = ["name", "spec", "material", "standard"];
        let changed = if !checked && fields.iter().any(|&k| !txt(&it[k]).is_empty()) {
            let mut reset = it.clone();
            for k in fields {
                reset[k] = "".into();
            }
            let base = self.idx.resolve(l, &reset);
            fields
                .iter()
                .any(|&k| !txt(&it[k]).is_empty() && code(&it[k]) != code(&base[k]))
        } else {
            false
        };
        if changed || different(prior, x, FIT_FIELDS) {
            fit.problem(
                &mut self.issues,
                "FLANGE_OVERRIDE",
                "法兰有手工调整，请在底稿核实等级及配套条件",
            );
            return Ok(fit.data);
        }
        if n as f64 > numeric(&x["qty"]) {
            self.issues
                .review(l, it, "MANY_JOINTS", "连接副数大于法兰数量，请复核");
        }
        fit.data["state"] = if fit.explicit.gasket || fit.explicit.bolt || fit.explicit.nut {
            "待核"
        } else {
            "吻合"
        }
        .into();
        if auto {
            let note = "暂按法兰栏数量配套；单片与成副口径须由项目确认";
            fit.note(note);
            self.issues.review(l, it, "FIT_ASSUMPTION", note);
        }
        let info = format!("{} {n}", if auto { "法兰栏" } else { "手填副数" });
        if !fit.explicit.gasket {
            fit.gasket(self, g, n, &info)?;
        }
        fit.fasteners(self, n, &info)?;
        Ok(fit.data)
    }
}
