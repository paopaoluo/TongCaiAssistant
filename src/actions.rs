use crate::{
    app::{App, LoadResult},
    files,
    forms::{self, Form},
    logic,
    model::*,
    store,
    tables::{self, Table},
    thermal,
};
use rfd::FileDialog;
use serde_json::json;
use std::{collections::HashSet, path::PathBuf};

#[path = "legacy_controls.rs"]
mod legacy_controls;

const PAGES: &[&str] = &[
    "entry",
    "lines",
    "pairs",
    "parts",
    "total",
    "features",
    "pending",
    "fits",
    "issues",
    "archive",
    "proof",
    "lib-report",
    "factors",
    "equipment",
    "PINS",
    "EINS",
    "COAT",
    "archive-conditions",
    "archive-totals",
    "PINS-basis",
    "EINS-basis",
    "COAT-basis",
];
fn remove_key(value: &mut V, key: &str) {
    if let Some(obj) = value.as_object_mut() {
        obj.remove(key);
    }
}
fn options(data: &[&str]) -> Vec<(String, String)> {
    data.iter()
        .enumerate()
        .map(|(i, &name)| (i.to_string(), name.to_string()))
        .collect()
}
fn safe_inputs(p: &V, r: &V) -> bool {
    !arr(&r["held"]).is_empty()
        || !arr(&r["stale"]).is_empty()
        || arr(&r["issues"]).iter().any(|x| x["level"] == "error")
        || p["factorDraft"].as_object().is_some_and(|x| !x.is_empty())
}
impl App {
    pub fn dispatch(&mut self, key: &str) -> Result<()> {
        if key == "settings" && self.prefs.visible {
            self.prefs.visible = false;
            return Ok(());
        }
        self.commit_inputs()?;
        if self.cad_command(key)? {
            return Ok(());
        }
        if key == "workbench" {
            if self.job.is_some() {
                return Err("文件任务正在读取，请等待读取完成后再复核".into());
            }
            self.store.refresh()?;
            let row = self.browser.row().ok().map(|x| &x.data);
            let line = if self.view == "entry" {
                self.editor.current_line.clone()
            } else {
                row.and_then(|x| {
                    arr(&self.store.p["lines"])
                        .iter()
                        .find(|l| l["id"] == x["lineId"] || l["tag"] == x["tag"])
                })
                .map(|l| txt(&l["id"]))
                .unwrap_or_else(|| self.editor.current_line.clone())
            };
            return self.studio.enter(&self.store, &line);
        }
        if key == "focus-search" {
            self.editor.focus_search = true;
            return Ok(());
        }
        if key == "settings" {
            self.prefs.enter(1);
            return Ok(());
        }
        if key == "help" {
            self.modal = Some(Form::message(
                "统材助手　使用与快捷键",
                "从“文件”新建工程，或导入自有 DBF 工程。可从数据库管理导入项目专用库。公开演示数据只能用于试用。\n\n管号通常由物料、序号、口径、等级、隔热代号组成，最后一段可省略。先维护项目定义，再录数量。留空代表未确认，填 0 表示明确不需要。配套时优先取手填连接副数。\n\nCtrl+S 保存，Ctrl+F 查找，Ctrl+逗号打开设置。回车在同列前进，Shift+回车返回。离开输入框后可用 Ctrl+Z 撤销、Ctrl+Y 重做。\n\n双击材料行查看配套。总表可反查来源。修改管长或工况后请复查并刷新受影响的附表。所有成果均按项目底稿核实。\n\nCAD 交接可从图纸读取管号，回到图中查找选中管段，并在核对后成套出图。只识别文字与块属性，管长和材料用量需另行核定。\n\n智能复核默认仅在本机计算。查看匿名统计并授权后，才可使用外部问答。确认、撤销都在当前工程内完成。",
            ));
            return Ok(());
        }
        if key == "save" {
            self.store.flush(true)?;
            self.toast("工程已保存");
            return Ok(());
        }
        if matches!(key, "undo" | "redo") {
            self.store.undo(key == "redo")?;
            if tables::pub_table(&self.view)
                && !self.browser.table_name.is_empty()
                && !tables::spec_options(&self.store.p, &self.view)?
                    .iter()
                    .any(|(name, _)| name == &self.browser.table_name)
            {
                self.browser.table_name.clear();
            }
            self.after_edit();
            return Ok(());
        }
        self.store.refresh()?;
        if PAGES.contains(&key) || LIBRARIES.contains(&key) {
            self.go(key);
            return Ok(());
        }
        if !matches!(self.view.as_str(), "entry" | "home") {
            if self.browser.revision != self.store.rev {
                self.refresh_table(true);
            }
            self.browser.refilter();
        }
        if self.job.is_some()
            && !matches!(
                key,
                "find-next" | "find-prev" | "find-first" | "find-last" | "progress"
            )
        {
            return Err("正在处理文件，请稍后继续".into());
        }
        let p = &self.store.p;
        let r = &self.store.report;
        let produce=match key{
   "new"|"saveas"|"meta"=>Form::project(key,p,&self.catalog),
   "open"=>{
    let entries=self.store.list()?;
    let mut f=Form::new("open","打开工程","打开");
    if let Some(row)=entries.first(){f.set("choose",&*row.id);f.set("previous",row.damaged&&row.backup)}
    f.entries=entries;f
   }
   "demo"=>{self.store.switch(self.catalog.demo(),false)?;self.reset_editor();self.toast("已打开独立教学示例");return Ok(())}
   "legacy"=>Form::new("legacy","导入原版 DBF 工程","").note("选择同一层工程目录或多个 DBF 文件。程序会先识别阶段，按所选阶段另建独立工程，不回写原表。"),
   "editions"=>{
    let id=if p["db"]["id"]=="installed"{"patched"}else{"installed"};
    let mut f=Form::new("editions","项目选库与差异","另存换库副本").note(format!("当前库　{}。可只导入自有 DBF 材料定义，或在下方选择目标库另存工程。",txt(&p["db"]["name"])));
    f.pick("edition","目标库",id,forms::editions(&self.catalog));
    f.pick("policy","配套方式",self.catalog.default_policy(),forms::policies());
    f.long("name","新工程名称",format!("{}（换库复核）",s(&p["name"]).chars().take(60).collect::<String>()));
    f.check("consent","已确认等级变化。副本不带入原有自动附表、手工分总表调整和系数。",false);
    f.edition_table(p,&self.catalog);f
   }
   "backup"=>{
    if self.test{return Err("验收模式不打开文件选择窗口".into())}
    let name=files::friendly_name(&txt(&p["name"]));
    if let Some(path)=FileDialog::new().set_title("备份为独立工程文件").set_file_name(format!("{name}-工程备份.tcproj")).add_filter("工程备份",&["tcproj"]).save_file(){
     let path=with_extension(path,"tcproj")?;let data=store::project_bytes(p)?;let root=self.root.clone();
     self.start_job("正在导出备份",move||{store::export_copy(&path,&data,&root)?;Ok(LoadResult::Message("备份已写入所选位置".into()))})?;
    }
    return Ok(())
   }
   "restore"|"merge"|"attach"=>{
    if self.test{return Err("验收模式不打开文件选择窗口".into())}
    if let Some(path)=FileDialog::new().set_title("选择工程备份").add_filter("统材助手工程",&["tcproj","json","bak"]).pick_file(){
     let mode=key.to_owned();
     self.start_job("读取工程备份",move||Ok(LoadResult::Old(mode,store::import(&path)?)))?;
    }
    return Ok(())
   }
   "import" => self.tag_import.take()
       .filter(|f| f.values["_project"] == p["id"])
       .unwrap_or_else(|| self.import_form()),
   "new-line"=>Form::record("lines",None,p)?,
   "init-media"|"init-grades"|"init-valves"|"init-conditions"|"init-entry"=>{
    let title=if key=="init-conditions"{"压力等级表初始化补缺"}else{menu_title(key)};
    let mut f=Form::new(key,title,"初始化");
    if key=="init-entry"{
     f.note="默认保留已有材料并补缺。空白起终点按管段序号前缀暂填，请逐管核对。勾选清空会移除录入量、分表和总表调整。".into();
     f.pick("sort","管段顺序","seq",forms::choices(&[("seq","管道序号"),("grade","管道等级"),("media","物料代号")]));
     f.field("length","设备位号长度",if p["tagLength"].is_null(){"5".into()}else{txt(&p["tagLength"])});
     f.check("reset","清空全部底稿，重新建立材料行（可撤销）",false)
    }else{
     let mut copy=p.clone();let n=tc_mto::init_library(&mut copy,&key[5..])?;
     f.note=format!("从 {} 个管号中补入 {n} 条定义，保留已有记录。初选参数须按项目确认。",arr(&p["lines"]).len());
     if key=="init-conditions"{
        f.note.push_str(" 按物料代号和管道等级配对，仅转录已有工况，不推算设计压力、试验压力或法规类别。");
     }
    }
    f
   }
   "gen-parts"|"gen-total"=>{
    let mut f=Form::new(key,menu_title(key),"打开结果").note(format!("已有 {} 段，分表有效行 {}，总表 {} 项，待补 {} 行。",arr(&p["lines"]).len(),
     arr(&r["usable"]).iter().filter(|x|!s(&x["lineId"]).is_empty()).count(),arr(&r["totals"]).len(),arr(&r["held"]).len()));
    if key=="gen-parts"{f.pick("sort","分表排序","seq",forms::choices(&[("seq","管道序号"),("media","物料代号"),("grade","管道等级")]))}
    f.check("reset","清除本表的手填调整并重新生成",false);f
   }
   "policies"=>{
    let mut f=Form::new(key,menu_title(key),"应用").note("手填连接副数优先，填 0 不计配套。法兰栏试算需核实法兰片数和连接副数是否等价。六字段模式可能合并不同管道等级，须核对来源。");
    f.pick("policy","法兰配套方式",if p["takeoff"]=="observed"{"observed"}else{"explicit"},forms::policies());
    f.pick("group","汇总口径",if p["grouping"]=="visible"{"visible"}else{"strict"},forms::groups());f
   }
   "paint"=>Form::coating(p),
   "thermal"=>Form::thermal(p),
   "gen-PINS"|"gen-COAT"|"gen-EINS"|"refresh-aux"=>{
    let k=key.strip_prefix("gen-").unwrap_or(&self.view);
    if k=="COAT"&&!flag(&p["paint"]["allPaint"])&&arr(&p["paint"]["lines"]).is_empty(){
     self.modal=Some(Form::coating(p));return Ok(())
    }
    let b=thermal::preview(p,r,k);
    let mut f=Form::new("calc",&format!("生成{}",cat_title(k)),"应用计算").note(format!("将生成 {} 条材料，保留手工补项，替换本类旧计算行。{} 项缺失或待核。",b.rows.len(),b.missing.len()));
    f.set("cat",k);f.warning("管道量按直管计算，设备按输入尺寸或核定量计算。未自动加管件、搭接和损耗。");
    if !b.missing.is_empty(){f.list(Table::simple("缺项",&["跳过或需核对的记录"],b.missing.iter().map(|x|vec![x.clone()]).collect()));}
    f.calc=Some(b);f
   }
   "basis"=>{
    let key=match self.view.as_str(){"PINS"=>"管道隔热复算","EINS"=>"设备隔热复算","COAT"=>"防腐复算",_=>return Err("请选择附表".into())};
    if arr(&r["stale"]).iter().any(|x|x==&self.view){return Err("原计算依据已变化，请先刷新计算".into())}
    let sheet=tc_exchange::schedules(p,r).into_iter().find(|x|x.name==key).ok_or("没有复算记录")?;
    let mut f=Form::new("preview",key,"").note("这里列出本类全部复算依据，不受附表筛选影响。几何量不包括手工补项，可在预览中单独筛选。");
    f.list(Table::from_sheet(&sheet));f.preview=Some(sheet);f
   }
   "edit-record"|"add-record"=>{
    let mut f=Form::record(&self.view,if key=="edit-record"{Some(self.browser.row()?)}else{None},p)?;
    if key=="add-record" && tables::pub_table(&self.view) && !self.browser.table_name.is_empty() {
        f.set("表名",self.browser.table_name.as_str());
    }
    f
   }
   "item"=>Form::item(p,r,self.entry.selected())?,
   "progress"=>{
    let n=arr(&r["draft"]);let count=|state:&str|n.iter().filter(|x|x["status"]==state).count();
    Form::message("录入进度",format!("共 {} 个管段、{} 行底稿。已计入 {} 行，明确为零 {} 行，未填 {} 行，待补 {} 行，手工移除 {} 行。",arr(&p["lines"]).len(),n.len(),count("ok"),count("zero"),count("blank"),count("held"),count("removed")))
   }
   "rename-line"=>{
    let id=self.editor.current_line.clone();let tag=self.editor.tag.trim().to_owned();
    self.store.edit(|p|tc_mto::amend(p,&id,&tag))?;self.after_edit();self.toast("已更新当前管号，请核实原手工字段");return Ok(())
   }
   "find-prev"|"find-next"|"find-first"|"find-last"=>{self.locate_text(key)?;return Ok(())}
   "find-fields"=>self.field_search_form()?,
   "copy"=>{let(i,j)=self.selected()?;self.editor.clip=Some(p["lines"][i]["items"][j].clone());self.toast("已复制材料。选择目标行后点“粘贴插入”");return Ok(())}
   "duplicate"|"blank"|"paste"=>{self.row_action(key)?;return Ok(())}
   "quick"|"bulk"=>{
    let mut f=Form::new("insert","批量插入材料","核对插入").note("批量时，管道等级和物料代号同时填写需全部匹配，每个管段只追加一条。取消批量可在当前行前单独插入。");
    let cat=CATEGORIES[self.editor.quick_kind].0;f.pick("cat","类型",cat,forms::category_choices());
    f.field("name","名称",&self.editor.quick_name);f.field("spec","规格或型号","");f.field("qty","数量",&self.editor.quick_qty);
    f.field("unit","单位（空白取默认）","");f.field("material","材料","");f.field("dn","行口径","");f.field("pn","公称压力","");f.field("standard","标准号","");f.field("note","备注","");
    f.set(logic::quick_field(cat), self.editor.quick_spec.as_str());
    f.field("grade","等级或批量等级条件","");f.field("media","批量物料代号条件","");
    f.check("all","按条件插入多个管段",key=="bulk");
    f.check("entire","全工程插入（仅限批量且不填等级和物料条件）",false);
    if key=="quick"{
     self.insert_form(&f)?;self.editor.quick_qty.clear();return Ok(())
    }
    for field in ["grade","media"] {
        f.suggest(field,forms::value_pairs(arr(&p["lines"]),field).into_iter().map(|(v,_)|v).collect());
    }
    f
   }
   "replace"|"advanced"|"formal-replace"|"formal-rule"=>{
    let formal=matches!(key,"formal-replace"|"formal-rule");
    let mut f=Form::new(key,if formal{"替换当前分材料表"}else{"替换录入材料"},"预览改动");
    if !matches!(key,"advanced"|"formal-rule"){
     f.field("from","被替换内容",&self.editor.from);f.field("to","替换为",&self.editor.to);
     f.note=if key=="formal-replace" {
      format!("仅检查当前分表显示的 {} 行。隐藏行不参与替换。可替换名称、规格、材料、标准和备注。",self.browser.shown.len())
     } else {"作用于名称、规格、材料、标准和备注，预览匹配行数后再提交。".into()};
    }else{
     f.text_label="条件表达式".into();
     f.text=r#"REPLACE ALL 备注 WITH "待核" FOR ALLTRIM(排序号)=="BFM""#.into();
     f.note="支持字段等值、引号、ALLTRIM、AND、OR 与括号，按既定条件替换，不执行程序。".into();
     if formal {
        f.note.push_str(&format!(" 仅检查当前分表可见的 {} 行，不改底稿。等级请在底稿修改。",self.browser.shown.len()));
     }
    }
    f
   }
   "copy-line"=>{
    let mut f=Form::new(key,"复制整管材料","替换目标底稿").note("将整管录入行复制到目标管段，保留目标管号及端点。原手工覆盖不跨管段沿用。");
    let (i, _) = self.selected()?;
    f.long("source", "源管段", txt(&p["lines"][i]["tag"]));
    f.long("dest", "目标管段", &self.editor.destination);
    f
   }
   "delete-range"=>{
    let mut f=Form::new(key,"按行号删除底稿","确认删除").note("按当前顺序从 1 起编号，含首末行。删除后管号仍保留。");
    f.field("from","起始行",self.editor.row.max(1).to_string());f.field("to","结束行",self.editor.row.max(1).to_string());f
   }
   "sort"|"sort-seq"|"sort-media"=>{
    let k=key.strip_prefix("sort-").unwrap_or(&self.editor.sort);
    self.store.edit(|p|logic::sort_lines(p,k))?;self.after_edit();return Ok(())
   }
   "delete"|"clear-table"|"drop-record"|"init-features"|"drop-empty"|"discard-factors"|"reset-factors"|"reset-record"=>{
    let title=match key{"delete"=>"删除当前底稿行？","clear-table"=>"清空当前表格？","init-features"=>"重新初始化管道特性？","drop-empty"=>"隐藏代号为空的管段？","discard-factors"=>"放弃所有待应用系数？","reset-factors"=>"将全部系数恢复为 1？","reset-record"=>"恢复原计算值？",_=>"移除选中的记录？"};
    let text=match key{
     "init-features"=>"手填的逐管工况将被清除，按等级与物料重新带出工况。",
     "clear-table"=>"会移除本工程当前表的全部行。原始库文件不变。",
     "drop-empty"=>"空白可能表示尚未填写，只影响特性表显示，不进行法规判定。",
     "drop-record" if self.view=="total"=>"总表该行计入量将调整为零，保留来源和底稿。",
     "drop-record" if self.view=="lines"=>"同时删除这条管段的底稿与关联调整，其他管段不变。",
     "reset-record" if self.view=="fits"=>"恢复该法兰的密封件与紧固件分表计算值，不影响总表的独立手调。",
     _=>"此操作只影响当前工程，可通过撤销恢复。"
    };
    let mut f=Form::new(key,title,"确认").note(text);
    if matches!(key,"drop-record"|"reset-record"){f.source=Some(self.browser.row()?.clone())}
    if key=="clear-table" && tables::pub_table(&self.view) {
        f.set("_spec",self.browser.table_name.as_str());
        f.note=if self.browser.table_name.is_empty() {
            "将清空当前管理器下所有规格表的记录，包括筛选外的记录。被等级引用的表不能清空。".into()
        } else {
            format!("将清空“{}”的所有规格，含文本筛选外的记录。其他表不变。",self.browser.table_name)
        };
    }
    f
   }
   "hide-bolts"|"hide-zero"|"recover-features"=>{
    self.store.edit(|p|{match key{
     "recover-features"=>p["disabledTags"]=json!([]),
     _=>{let field=if key=="hide-bolts"{"hideDetailedBolts"}else{"hideZeros"};p[field]=json!(!flag(&p[field]))}
    };Ok(())})?;
    self.after_edit();return Ok(())
   }
   "apply-factors"=>{
    let report=json!({"totals":arr(&r["totals"]).iter().map(|x|json!({"factorKey":x["factorKey"]})).collect::<Vec<_>>()});
    self.store.edit(|p|tc_mto::apply_factor_draft(p,&report).map(|_|()))?;
    self.after_edit();self.go("total");return Ok(())
   }
   "copy-record"|"paste-record"|"cut-line"|"paste-line"=>{self.clip_action(key)?;return Ok(())}
   "pair-lines" => {self.follow_pair(false)?;return Ok(())}
   "track"|"locate"|"trace" if self.view=="pairs" => {self.follow_pair(key=="track")?;return Ok(())}
   "track"|"locate"|"trace"=>{self.trace(key)?;return Ok(())}
   "goto-command" => {
       let id = txt(&self.browser.row()?.data["id"]);
       self.enqueue(&id);
       return Ok(());
   }
   "fix-ref"=>{
    let row=self.browser.row()?.clone();let suggestion=&row.data;
    if s(&suggestion["to"]).is_empty(){return Err("此行没有唯一表名建议，请在管件定义中核实".into())}
    let mut f=Form::new(key,"更新当前工程引用","确认更新").note(format!("{}　{} → {}。仅处理当前项目引用，请确认实际表名。",s(&suggestion["grade"]),s(&suggestion["from"]),s(&suggestion["to"])));
    f.source=Some(row);f
   }
   "manage-table"|"select-table"=>self.spec_form(key)?,
   "excel"|"text"|"cad"|"single-export"|"preview"=>self.output_form(key)?,
   "import-table"=>{self.import_table()?;return Ok(())}
   "exit"=>return Ok(()),
   _=>return Err(format!("未知命令 {key}"))
  };
        self.modal = Some(produce);
        Ok(())
    }

    fn locate_text(&mut self, key: &str) -> Result<()> {
        let needle = self.editor.search.trim().to_uppercase();
        if needle.is_empty() && matches!(key, "find-prev" | "find-next") {
            self.editor.focus_search = true;
            return Ok(());
        }
        let all: Vec<_> = arr(&self.store.p["lines"])
            .iter()
            .flat_map(|l| arr(&l["items"]).iter().map(move |it| (l, it)))
            .collect();
        let n = all.len();
        if n == 0 {
            return Err("请先录入管段".into());
        }
        let start = all
            .iter()
            .position(|(_, it)| it["id"] == self.entry.selected())
            .unwrap_or(0);
        let mut match_id = None;
        for offset in 1..=n {
            let position = match key {
                "find-first" => 0,
                "find-last" => n - 1,
                "find-prev" => (start + n - offset) % n,
                _ => (start + offset) % n,
            };
            let (l, it) = all[position];
            let id = s(&it["id"]);
            let x = &self.store.report["resolved"][id];
            if matches!(key, "find-first" | "find-last")
                || s(&l["tag"]).to_uppercase().contains(&needle)
                || [
                    "name", "material", "spec", "note", "dn", "grade", "pn", "standard",
                ]
                .iter()
                .any(|&col| txt(&x[col]).to_uppercase().contains(&needle))
            {
                match_id = Some(id.to_owned());
                break;
            }
        }
        self.position(&match_id.ok_or("没有匹配的管号或材料")?, false);
        Ok(())
    }
    fn row_action(&mut self, op: &str) -> Result<()> {
        let id = self.entry.selected().to_owned();
        let clip = self.editor.clip.as_ref();
        let mut selected = String::new();
        self.store.edit(|p| {
            selected = logic::row_action(p, &id, op, clip)?;
            Ok(())
        })?;
        self.after_edit();
        self.position(&selected, true);
        Ok(())
    }
    fn insert_form(&mut self, f: &Form) -> Result<()> {
        let id = self.entry.selected().to_owned();
        let mut selected = String::new();
        self.store.edit(|p| {
            selected = logic::insert_material(p, &id, f)?;
            Ok(())
        })?;
        self.after_edit();
        self.position(&selected, true);
        Ok(())
    }
    fn clip_action(&mut self, key: &str) -> Result<()> {
        let k = self.view.clone();
        match key {
            "cut-line" => {
                let row = &self.browser.row()?.data;
                if k != "lines" || find_line(&self.store.p, s(&row["id"])).is_none() {
                    return Err("请先在管号清单中选择源管段".into());
                }
                self.editor.cut_line = Some(json!({"project":self.store.p["id"],"id":row["id"]}));
                self.toast(format!(
                    "已标记 {}。选择目标管段并粘贴，移到目标之前。",
                    s(&row["tag"])
                ));
                return Ok(());
            }
            "paste-line" => {
                let marker = self.editor.cut_line.as_ref().ok_or("请先剪切管段")?;
                if k != "lines" || marker["project"] != self.store.p["id"] {
                    return Err("请在同一工程的管号清单中移动管段".into());
                }
                let source = s(&marker["id"]);
                let target = s(&self.browser.row()?.data["id"]);
                if source == target {
                    return Err("请选中另一条管段作为粘贴位置".into());
                }
                // Resolve both positions at paste time so edits and sorting between
                // the two commands cannot restore stale data or move another line.
                self.store.edit(|p| {
                    let from = find_line(p, source).ok_or("源管段已不存在，请重新剪切")?;
                    let before = find_line(p, target).ok_or("目标管段已不存在，请重新选择")?;
                    let lines = table_mut(p, "lines")?;
                    let line = lines.remove(from);
                    lines.insert(before - usize::from(from < before), line);
                    Ok(())
                })?;
                self.editor.cut_line = None;
                self.toast("管段已移到目标之前");
            }
            "copy-record" => {
                self.editor.other_clip = Some((k, self.browser.row()?.data.clone()));
                self.toast("已复制当前记录");
                return Ok(());
            }
            "paste-record" => {
                let (source, mut row) = self
                    .editor
                    .other_clip
                    .clone()
                    .ok_or("请先在当前表复制记录")?;
                if source != k {
                    return Err("请在同一张表中复制与粘贴".into());
                }
                if k == "grades" {
                    self.modal = Some(self.grade_paste_form(&row)?);
                    return Ok(());
                }
                if matches!(k.as_str(), "total" | "parts") {
                    let target = self.browser.row()?.data.clone();
                    self.store.edit(|p|{
      let mut item=json!({"id":tc_mto::uid(),"lineId":txt(&target["lineId"]),"tag":if k=="total"{"总表补项"}else{s(&target["tag"])}});
      for name in ["cat","name","material","standard","note","weight","strength","spec","unit","grade","dn","pn","qty"]{item[name]=json!(txt(&row[name]))}
      table_mut(p,"manual")?.push(item);Ok(())
     })?;
                } else {
                    if k == "equipment" {
                        row["设备位号"] = json!("")
                    }
                    let mut f = Form::record(&k, None, &self.store.p)?;
                    for field in &f.fields {
                        f.values[&field.key] = json!(txt(&row[&field.key]));
                    }
                    self.modal = Some(f);
                    return Ok(());
                }
            }
            _ => return Err("不支持的复制方式".into()),
        }
        self.after_edit();
        Ok(())
    }
    fn trace(&mut self, key: &str) -> Result<()> {
        let p = &self.store.p;
        let r = &self.store.report;
        let src = if matches!(self.view.as_str(), "entry" | "home") {
            None
        } else {
            self.browser.row().ok()
        };
        if self.view == "total" {
            let picked = src.ok_or("请先选中总材料记录")?;
            let group = &r["totals"][picked.source];
            let mut t = Table::labels(
                "汇总来源",
                &["管段或位号", "数量", "等级", "DN", "引用依据"],
            );
            for (i, x) in arr(&group["sources"]).iter().enumerate() {
                t.push(
                    x.clone(),
                    ["tag", "qty", "grade", "dn", "ref"]
                        .map(|k| txt(&x[k]))
                        .into(),
                    i,
                )
            }
            t.measure();
            let mut f = Form::new("source", "汇总来源", "追溯选中来源").note(format!(
                "{}　{}　原量 {} × 系数 {}　计入 {} {}",
                txt(&group["name"]),
                txt(&group["spec"]),
                txt(&group["qty"]),
                txt(&group["factor"]),
                txt(&group["adjusted"]),
                txt(&group["unit"])
            ));
            f.list(t);
            self.modal = Some(f);
            return Ok(());
        }
        let id = self.editor.current_line.clone();
        let row = src.map(|x| &x.data).unwrap_or(&V::Null);
        let line = arr(&p["lines"])
            .iter()
            .find(|l| l["id"] == row["lineId"] || l["tag"] == row["tag"]);
        let line = if src.is_none() {
            arr(&p["lines"]).iter().find(|l| l["id"] == id)
        } else {
            line
        };
        if let Some(l) = line {
            let line_id = txt(&l["id"]);
            let item = arr(&l["items"])
                .iter()
                .find(|x| x["id"] == row["id"])
                .or_else(|| {
                    arr(&l["items"]).iter().find(|x| {
                        let rel =
                            matches!(s(&row["cat"]), "BLT" | "NUT" | "GSK") && x["cat"] == "FFL";
                        (x["cat"] == row["cat"] || rel)
                            && (s(&row["dn"]).is_empty()
                                || row["dn"] == r["resolved"][s(&x["id"])]["dn"])
                    })
                })
                .map_or_else(String::new, |q| txt(&q["id"]));
            if key == "locate" {
                return self.jump_to_line(&line_id, &item);
            }
            return self.trace_dialog(&line_id, &item);
        }
        if row["code"] == "FACTOR_PENDING" {
            self.go("factors");
            return Ok(());
        }
        if s(&row["code"]).starts_with("LEGACY") {
            self.go("archive");
            return Ok(());
        }
        if row["code"] == "EQUIPMENT_DUPLICATE" {
            let tag = txt(&row["tag"]);
            self.go("equipment");
            self.browser.query = tag;
            return Ok(());
        }
        if AUX.contains(&s(&row["cat"])) {
            let k = txt(&row["cat"]);
            let tag = txt(&row["tag"]);
            self.go(&k);
            if tag != "工程" {
                self.browser.query = tag
            };
            return Ok(());
        }
        if let Some(l) = arr(&p["lines"]).first() {
            return self.trace_dialog(&txt(&l["id"]), "");
        }
        Err("没有可追溯的管段".into())
    }
    fn trace_dialog(&mut self, id: &str, item: &str) -> Result<()> {
        let (note, t) = logic::line_summary(&self.store.p, &self.store.report, id)?;
        let mut f = Form::new("track", "逐管追溯", "返回此管段").note(note);
        f.set("line", id);
        f.set("item", item);
        f.list(t);
        self.modal = Some(f);
        Ok(())
    }
    pub(crate) fn import_form(&self) -> Form {
        let mut f=Form::new("import","读取管号","核对导入内容").note("粘贴管号，或选择 TXT、CSV、DXF、DWG。每行一个管段，可用制表符附加起点、终点。重复行和无效行会跳过。请先核对拆号结果，再确认导入。");
        f.set("order", self.store.p["order"].clone());
        f.set("_project", self.store.p["id"].clone());
        f
    }
    pub(crate) fn preview_tags(&self, f: &mut Form) -> Result<()> {
        f.invalidate_tags();
        let keys = f.tag_order()?;
        let rows = tc_mto::preview(&self.store.p, &f.text, &keys)?;
        if rows.is_empty() {
            return Err("请先输入或读取管号".into());
        }
        let count = |state: &str| rows.iter().filter(|x| x["state"] == state).count();
        let summary = format!(
            "已识别 {} 行　·　可导入 {}　·　等级待补 {}　·　重复 {}　·　无效 {}",
            rows.len(),
            count("ok"),
            count("unknown"),
            count("duplicate"),
            count("invalid")
        );
        let t = Table::simple(
            "管号预览",
            &[
                "序号",
                "原文",
                "管段编号",
                "物料代号",
                "管段序号",
                "口径",
                "等级",
                "隔热代号",
                "检查结果",
            ],
            rows.iter()
                .map(|x| {
                    [
                        "index", "raw", "tag", "media", "seq", "dn", "grade", "ins", "reason",
                    ]
                    .map(|k| txt(&x[k]))
                    .to_vec()
                })
                .collect(),
        );
        f.list(t);
        f.tag_preview = Some(forms::TagPreview {
            text: f.text.clone(),
            order: keys,
            project: txt(&self.store.p["id"]),
            revision: self.store.rev,
        });
        f.hint = if f.tag_notice.is_empty() {
            summary
        } else {
            format!("{}\n{summary}", f.tag_notice)
        };
        f.confirm = "确认导入".into();
        Ok(())
    }
    fn legacy_form(&self, b: tc_catalog::Batch) -> Result<Form> {
        let summary = b.summary();
        let choices = summary["by"].as_object().ok_or("没有识别到有效阶段")?;
        let opts: Vec<_> = ["formal", "final", "draft", "tags", "listing"]
            .iter()
            .filter_map(|&k| {
                choices.get(k).map(|stage| {
                    (
                        k.to_string(),
                        format!("{}（{} 段）", s(&stage["title"]), txt(&stage["segments"])),
                    )
                })
            })
            .collect();
        let initial = opts.first().ok_or("目录中没有可用的工程表")?.0.clone();
        let mut f = Form::new("legacy-import", "导入旧工程 · 确认来源", "另建独立工程")
            .note("只采用所选阶段。其他阶段保留作对照，旧汇总量不再加入新分表。");
        f.long("name", "新工程名称", "旧版材料复核");
        f.pick("stage", "唯一取数阶段", &initial, opts);
        f.pick(
            "edition",
            "补表基准",
            "installed",
            forms::editions(&self.catalog),
        );
        f.pick(
            "policy",
            "配套方式",
            self.catalog.default_policy(),
            forms::policies(),
        );
        f.check(
            "useTables",
            "优先采用工程自带的等级、规格表和阀门选用",
            true,
        );
        f.check(
            "conditions",
            "同步工况、设备及保温防腐参数，不自动加量",
            true,
        );
        let notes = arr(&summary["notes"]);
        f.warning(format!(
            "共 {} 个文件，忽略 {} 个，关联表 {} 张。{}",
            txt(&summary["count"]),
            txt(&summary["ignored"]),
            txt(&summary["specCount"]),
            notes.iter().take(3).map(txt).collect::<Vec<_>>().join("　")
        ));
        f.batch = Some(b);
        f.records.push(summary);
        Ok(f)
    }
    fn choose_dbfs(&mut self, library: bool, folder: bool) -> Result<bool> {
        if self.test {
            return Err("验收模式不打开系统窗口".into());
        }
        let files = if folder {
            FileDialog::new()
                .set_title("选择直接存放 DBF 的文件夹")
                .pick_folder()
                .map(|x| vec![x])
        } else {
            FileDialog::new()
                .add_filter("DBF 数据表", &["dbf"])
                .pick_files()
        };
        let Some(files) = files else { return Ok(true) };
        self.start_job("只读识别 DBF", move || {
            if library {
                tc_catalog::read_library(&files).map(LoadResult::Library)
            } else {
                tc_catalog::open_business(&files).map(LoadResult::Legacy)
            }
        })?;
        Ok(false)
    }
    fn import_table(&mut self) -> Result<()> {
        if self.test {
            return Err("验收模式不打开系统窗口".into());
        }
        let k = self.view.clone();
        let p = self.store.p.clone();
        let ext: &[&str] = if LIBRARIES.contains(&k.as_str()) {
            &["csv", "dbf", "xlsx"]
        } else {
            &["xls", "xlsx", "csv"]
        };
        if let Some(file) = FileDialog::new().add_filter("导入表格", ext).pick_file() {
            self.start_job("校验表格", move || {
                let v = files::data_rows(&p, &k, &file)?;
                Ok(LoadResult::Imported(k, v))
            })?;
        }
        Ok(())
    }
    pub fn job_done(&mut self, out: LoadResult) -> Result<()> {
        let p = &self.store.p;
        let f = match out {
            LoadResult::Cad(form) => *form,
            LoadResult::Message(t) => {
                self.toast(t);
                return Ok(());
            }
            LoadResult::Tags(text, notice) => {
                let mut f = self.tag_import.take().unwrap_or_else(|| self.import_form());
                if f.values["_project"] != p["id"] {
                    return Err("工程已切换，请在目标工程中重新读取管号".into());
                }
                let append = !f.text.trim().is_empty() && !f.yes("replace-next");
                if append
                    && (f.text.len() + text.len() + 1 > 4_000_000
                        || f.text.lines().count() + text.lines().count() > 30_000)
                {
                    f.error = "追加会超过 30,000 行或 4 MB，已保留原输入。请分批导入。".into();
                    self.modal = Some(f);
                    return Ok(());
                }
                if append {
                    f.text.push('\n');
                    f.text.push_str(&text);
                    f.tag_notice = format!("已追加到已有输入。{notice}");
                } else {
                    f.text = text;
                    f.tag_notice = notice;
                }
                f.set("replace-next", false);
                if let Err(error) = self.preview_tags(&mut f) {
                    f.error = error;
                }
                f
            }
            LoadResult::Legacy(b) => self.legacy_form(b)?,
            LoadResult::Library(data) => {
                let db = &data["db"];
                let gaps = tc_catalog::coverage(db);
                let mut f=Form::new("library","导入自有材料库","建立工程")
     .note(format!("{} 个等级，{} 条管规格，{} 条紧固件，{} 组伴热选径。只读取库表，不带入历史工程量。",arr(&db["grades"]).len(),arr(&db["pipes"]).len(),arr(&db["bolts"]).len(),arr(&db["tracing"]).len()));
                f.long("name", "工程名称", "自有库工程");
                f.pick(
                    "mode",
                    "导入方式",
                    "empty",
                    forms::choices(&[
                        ("empty", "新建空白工程"),
                        ("copy", "为当前工程另存换库副本"),
                    ]),
                );
                f.pick("policy", "配套方式", "explicit", forms::policies());
                f.warning(format!("缺失引用 {} 条，跳过 {} 项，未以示例库补齐。换库副本不带入原有调整与自动附表。",arr(&gaps["issues"]).len(),arr(&data["notes"]).len()));
                if !arr(&gaps["issues"]).is_empty() {
                    f.list(Table::simple(
                        "引用缺项",
                        &["等级", "字段", "引用"],
                        arr(&gaps["issues"])
                            .iter()
                            .map(|v| arr(v).iter().map(txt).collect())
                            .collect(),
                    ))
                }
                f.records.push(data["db"].clone());
                f
            }
            LoadResult::Imported(k, rows) => {
                let (n, u) = files::apply_data(&mut p.clone(), &k, &rows)?;
                let mut f = Form::new(
                    "table-import",
                    &format!("导入{}", tables::title(&k)),
                    "确认导入",
                )
                .note(format!(
                    "新增 {n} 条，更新同主键 {u} 条。校验通过后整批应用到当前项目。"
                ));
                f.set("page", k);
                f.records = rows;
                f
            }
            LoadResult::Old(kind, doc) => {
                let n = arr(&doc["lines"]).len();
                let name = txt(&doc["name"]);
                let prompt = match kind.as_str() {
                    "restore" => format!("从“{name}”恢复 {n} 段到独立工程，不覆盖已有文件。"),
                    "merge" => {
                        let current: HashSet<_> =
                            arr(&p["lines"]).iter().map(tc_mto::identity).collect();
                        let n = arr(&doc["lines"])
                            .iter()
                            .filter(|l| !current.contains(&tc_mto::identity(l)))
                            .count();
                        format!("将从“{name}”追加 {n} 个不重复管段。仅合并底稿，按当前工程库查表。")
                    }
                    _ => format!(
                        "用“{name}”的规格库、阀门选用和工况覆盖当前工程对应定义。保留录入和手填数据，请先备份。"
                    ),
                };
                let mut f =
                    Form::new(&format!("file-{kind}"), menu_title(&kind), "确认").note(prompt);
                f.records.push(doc);
                f
            }
        };
        self.modal = Some(f);
        Ok(())
    }

    fn current_sheet(&self) -> Result<tc_exchange::Sheet> {
        let k = &self.view;
        let p = &self.store.p;
        let r = &self.store.report;
        let browser = &self.browser;
        if browser.filtered() && browser.shown.is_empty() {
            return Err("当前筛选没有匹配行，请修改或清除筛选".into());
        }
        if LIBRARIES.contains(&k.as_str()) || k == "equipment" {
            return browser.filter_sheet(files::source_sheet(p, k)?);
        }
        let key = match k.as_str() {
            "total" => "总材料表",
            "parts" => "管段材料表",
            "features" => "管道特性表",
            "issues" => "核对清单",
            "pending" => "待补材料",
            "archive" => "旧表对账",
            "archive-conditions" | "archive-totals" => tables::title(k),
            "fits" => "法兰配套",
            "PINS" | "EINS" | "COAT" => tables::aux_title(k),
            _ => "",
        };
        if key.is_empty() {
            return browser.filter_sheet(browser.table.as_sheet());
        }
        // The auxiliary editor includes rejected and stale rows for correction.
        // Intersect its IDs with the validated report, never export the editor
        // contents. A flange and its generated parts can share a single ID.
        let details = browser.filtered() && (k == "parts" || AUX.contains(&k.as_str()));
        let projected;
        let report = if details {
            let selected: HashSet<_> = browser
                .visible_rows()
                .map(|row| (s(&row.data["id"]), s(&row.data["cat"])))
                .collect();
            let matching = arr(&r["usable"])
                .iter()
                .filter(|row| {
                    let id = s(&row["id"]);
                    !id.is_empty() && selected.contains(&(id, s(&row["cat"])))
                })
                .cloned()
                .collect();
            let mut partial = json!({"issues":r["issues"],"stale":r["stale"]});
            partial["usable"] = V::Array(matching);
            projected = partial;
            &projected
        } else {
            r
        };
        let sheet = tc_exchange::schedules(p, report)
            .into_iter()
            .find(|x| x.name == key)
            .ok_or_else(|| format!("没有可导出的{key}"))?;
        if details {
            if sheet.rows.is_empty() {
                return Err("筛选结果中没有有效材料。待补、零量和失效计算行不会输出。".into());
            }
            Ok(sheet)
        } else {
            browser.filter_sheet(sheet)
        }
    }
    pub(crate) fn output_form(&self, k: &str) -> Result<Form> {
        let p = &self.store.p;
        let r = &self.store.report;
        let single = matches!(k, "single-export" | "preview");
        let mut f = if k == "preview" {
            Form::new("preview", "当前表预览", "")
        } else {
            Form::new(
                "output",
                if single {
                    "导出当前表"
                } else {
                    menu_title(k)
                },
                "选择保存位置",
            )
        };
        f.set("format", if single { "excel" } else { k });
        if single {
            let sheet = self.current_sheet()?;
            f.set("_filtered", self.browser.filtered());
            let scope = if self.browser.filtered() {
                "仅当前筛选结果。若要全部记录，请先清除主表筛选。"
            } else {
                "当前表全部可输出记录。"
            };
            f.note = format!(
                "{}　·　{} 行。{scope} {}",
                sheet.name,
                sheet.rows.len(),
                sheet.subtitle
            );
            if k == "preview" {
                f.list(Table::from_sheet(&sheet))
            }
            f.preview = Some(sheet);
            f.set("sheet", "0");
        } else if k == "cad" {
            f.pick("sheet", "图表", "0", options(&files::OUTPUTS));
            f.pick(
                "format",
                "输出方式",
                "cad",
                forms::choices(&[
                    ("cad", "可编辑 DXF 图纸"),
                    ("legacy-text", "旧版 TXT 接口（GBK）"),
                ]),
            );
            f.note="DXF 使用独立图框。旧接口对应 ZCL、FCL、GDTXB、GDGRCL、SBGRCL 五种文本；防腐表仅支持 DXF。".into();
        } else {
            let list = tc_exchange::schedules(p, r);
            let mut choices: Vec<(String, String)> = list
                .iter()
                .enumerate()
                .map(|(n, a)| (n.to_string(), format!("{} · {} 行", a.name, a.rows.len())))
                .collect();
            if k == "excel" {
                choices.insert(
                    0,
                    ("all".into(), format!("全套工作簿 · {} 张表", list.len())),
                )
            }
            f.pick(
                "sheet",
                "选择表格",
                if k == "excel" { "all" } else { "0" },
                choices,
            );
            f.note = if k == "excel" {
                "导出 XLSX 工作簿。表格含底稿、校核项、配套与汇总追溯，使用数值快照。"
            } else {
                "输出含表头的 UTF-8 CSV。注意保护实际工程及人员资料。"
            }
            .into();
        }
        if !single {
            f.note
                .push_str(" 按工程报表输出，不受当前页面搜索和筛选影响。");
        }
        let affected = !single
            || matches!(
                self.view.as_str(),
                "parts" | "total" | "features" | "PINS" | "EINS" | "COAT"
            );
        if affected && safe_inputs(p, r) {
            f.require_draft = true;
            f.warning(format!(
                "当前有 {} 项缺失或错误，{} 行材料隔离。过期自动行不参与汇总。请先复核项目条件。",
                arr(&r["issues"])
                    .iter()
                    .filter(|x| x["level"] == "error")
                    .count(),
                arr(&r["held"]).len()
            ));
            f.check("allow", "已知有未解决项，仅用于导出核对稿", false)
        }
        Ok(f)
    }
    fn save_output(&mut self, f: &mut Form) -> Result<bool> {
        if f.require_draft && !f.yes("allow") {
            return Err("请先勾选核对稿确认".into());
        }
        let sheet = if f.preview.is_some() {
            Some(f.output_sheet()?)
        } else {
            None
        };
        if self.test {
            return Err("验收模式不显示系统保存窗口".into());
        }
        let format = if f.id == "preview" {
            "excel".to_string()
        } else {
            f.get("format")
        };
        let index = if f.preview.is_some() {
            0
        } else {
            match f.get("sheet").as_str() {
                "all" => usize::MAX,
                n => n.parse().map_err(|_| "请选择表格")?,
            }
        };
        let ext = match format.as_str() {
            "legacy-text" => "txt",
            "cad" => "dxf",
            "text" => "csv",
            _ => "xlsx",
        };
        let p = &self.store.p;
        let r = &self.store.report;
        let name = if index == usize::MAX {
            "统材成果".to_string()
        } else if let Some(one) = &f.preview {
            one.name.clone()
        } else {
            tc_exchange::schedules(p, r)
                .get(index)
                .ok_or("无此表格")?
                .name
                .clone()
        };
        let fname = if format == "legacy-text" {
            format!(
                "{}.TXT",
                files::TEXT_KEYS
                    .get(index)
                    .ok_or("防腐表没有旧文本接口，请选 DXF")?
            )
        } else {
            format!(
                "{}-{}.{}",
                files::friendly_name(s(&p["name"])),
                files::friendly_name(&name),
                ext
            )
        };
        let Some(file) = FileDialog::new()
            .set_title("导出核对稿")
            .add_filter(ext.to_uppercase(), &[ext])
            .set_file_name(fname)
            .save_file()
        else {
            return Ok(true);
        };
        let file = with_extension(file, ext)?;
        let root = self.root.clone();
        let project = self.store.p.clone();
        let report = self.store.report.clone();
        self.start_job("正在写入核对稿", move || {
            files::output(&project, &report, &format, index, &file, &root, sheet)
                .map(LoadResult::Message)
        })?;
        Ok(false)
    }
    fn select_tags(&mut self, f: &mut Form, default: bool) -> Result<bool> {
        f.tag_order()?;
        if self.test {
            return Err("验收模式不选择用户文件".into());
        }
        let file = if default {
            Some(PathBuf::from(r"D:\111"))
        } else {
            FileDialog::new()
                .set_title("选择管号源文件")
                .add_filter("管号和图纸", &["txt", "csv", "dxf", "dwg"])
                .add_filter("所有文件", &["*"])
                .pick_file()
        };
        if let Some(path) = file {
            self.read_tag_file(f, path)?;
            Ok(false)
        } else {
            Ok(true)
        }
    }
    fn read_tag_file(&mut self, f: &mut Form, path: PathBuf) -> Result<()> {
        self.start_job("读取管号与图纸", move || {
            let (text, notes) = crate::cad_bundle::read_drawings(&[path])?;
            Ok(LoadResult::Tags(text, notes))
        })?;
        self.tag_import = Some(std::mem::take(f));
        Ok(())
    }
    pub fn submit(&mut self, f: &mut Form, choice: &str) -> Result<bool> {
        if let Some(keep) = self.cad_submit(f, choice)? {
            return Ok(keep);
        }
        match choice {
            "paste-as-new" if f.yes("_pasteGrade") => {
                self.verify_grade_target(f)?;
                f.source = None;
                f.set("_pasteGrade", false);
                f.set("管道等级", "");
                if let Some(key) = f.fields.iter_mut().find(|field| field.key == "管道等级") {
                    key.readonly = false;
                }
                f.focus = true;
                f.error.clear();
                f.title = "用复制的定义新增等级".into();
                f.note = "填写一个未使用的管道等级，已有定义不变。".into();
                f.confirm = "新增等级".into();
                return Ok(true);
            }
            "new" | "restore" | "demo" | "archive" => {
                self.dispatch(choice)?;
                return Ok(false);
            }
            "preview-xlsx" => return self.save_output(f),
            "print" => {
                if f.require_draft && !f.yes("allow") {
                    return Err("请确认只打印核对稿".into());
                }
                let sheet = f.output_sheet()?;
                if self.test {
                    return Err("隔离验收不启动打印机".into());
                }
                if crate::print::print(&sheet)? {
                    self.toast("已向系统提交打印任务")
                }
                return Ok(true);
            }
            "preview-tags" => {
                self.preview_tags(f)?;
                return Ok(true);
            }
            "file-tags" | "default-tags" => return self.select_tags(f, choice == "default-tags"),
            "dbf-folder" | "dbf-files" | "lib-folder" | "lib-files" => {
                return self.choose_dbfs(choice.starts_with("lib"), choice.ends_with("folder"));
            }
            "tag-order" => {
                if !f.fields.is_empty() {
                    return Ok(true);
                }
                for (i, name) in ["物料代号", "管段序号", "公称直径", "管道等级", "隔热代号"]
                    .iter()
                    .enumerate()
                {
                    let key = DEFAULT_ORDER[i];
                    let index = arr(&f.values["order"])
                        .iter()
                        .position(|x| x == key)
                        .unwrap_or(i);
                    f.pick(
                        key,
                        name,
                        &index.to_string(),
                        (0..5)
                            .map(|n| (n.to_string(), format!("第 {} 段", n + 1)))
                            .collect(),
                    );
                }
                return Ok(true);
            }
            "apply" => {}
            _ => return Err("未识别操作".into()),
        }
        let k = f.id.clone();
        if matches!(
            k.as_str(),
            "open"
                | "new"
                | "saveas"
                | "file-restore"
                | "file-merge"
                | "file-attach"
                | "legacy-import"
                | "library"
                | "editions"
                | "table-import"
                | "import"
        ) {
            // A file task may have finished while the user was still editing the
            // previous project. Its pending values belong to that project only.
            self.commit_inputs()?;
            self.store.refresh()?;
        }
        match k.as_str() {
            "find-fields" => self.find_fields(f)?,
            "select-table" => {
                self.choose_spec(f)?;
            }
            "output" => return self.save_output(f),
            "new" | "saveas" | "meta" => {
                let name = logic::get_name(f)?;
                if k == "meta" {
                    self.store.edit(|p| logic::metadata(p, f))?;
                    self.after_edit()
                } else {
                    let mut p = if k == "new" {
                        self.catalog
                            .new_project(&name, &f.get("edition"), &f.get("policy"))?
                    } else {
                        self.store.p.clone()
                    };
                    if k == "new" {
                        p["grouping"] = json!(f.get("group"));
                    }
                    logic::metadata(&mut p, f)?;
                    if k == "new" {
                        self.store.switch(p, true)?
                    } else {
                        self.store.copy_as(p)?
                    }
                    self.reset_editor();
                    if k == "new" {
                        self.go("home")
                    }
                }
            }
            "open" => {
                self.store.open(&f.get("choose"), f.yes("previous"))?;
                self.reset_editor()
            }
            "file-restore" => {
                self.store
                    .switch(store::restored(f.records[0].clone(), "恢复"), true)?;
                self.reset_editor()
            }
            "file-merge" => {
                let mut n = 0;
                self.store.edit(|p| {
                    n = logic::merge(p, &f.records[0])?;
                    Ok(())
                })?;
                self.after_edit();
                self.go("entry");
                self.toast(format!("已追加 {n} 个管段，重复管号未导入"));
            }
            "file-attach" => {
                self.store.edit(|p| {
                    for name in ["db", "media", "valves", "conditions", "catalog"] {
                        p[name] = f.records[0][name].clone()
                    }
                    for line in table_mut(p, "lines")? {
                        for it in line["items"].as_array_mut().ok_or("底稿结构有误")? {
                            it["fitChecked"] = json!(false)
                        }
                    }
                    Ok(())
                })?;
                self.after_edit();
                self.go("grades")
            }
            "legacy-import" => {
                let c = self.catalog.edition(&f.get("edition"))?;
                let p = f.batch.as_ref().ok_or("请重新读取 DBF 表")?.import(
                    &f.get("stage"),
                    &c,
                    &logic::get_name(f)?,
                    f.yes("useTables"),
                    &f.get("policy"),
                    f.yes("conditions"),
                )?;
                self.store.switch(p, true)?;
                self.reset_editor();
                self.go("archive")
            }
            "library" | "editions" => {
                let library = k == "library";
                let name = logic::get_name(f)?;
                if !library && !f.yes("consent") {
                    return Err("请核对换库差异并勾选确认".into());
                }
                let db = if library {
                    f.records[0].clone()
                } else {
                    self.catalog.edition(&f.get("edition"))?
                };
                let mut project = if library && f.get("mode") == "empty" {
                    self.catalog
                        .new_project(&name, "installed", &f.get("policy"))?
                } else {
                    tc_catalog::swap_copy(&self.store.p, &db, &f.get("policy"), &name)
                };
                project["db"] = db;
                remove_key(&mut project, "factorDraft");
                self.store.switch(project, true)?;
                self.reset_editor();
                self.go("grades")
            }
            "table-import" => {
                let group = f.get("page");
                let mut counts = (0, 0);
                self.store.edit(|p| {
                    counts = files::apply_data(p, &group, &f.records)?;
                    Ok(())
                })?;
                self.after_edit();
                self.go(&group);
                self.toast(format!("新增 {} 条，更新 {} 条", counts.0, counts.1));
            }
            "import" => {
                if f.values["_project"] != self.store.p["id"] {
                    return Err("工程已切换，请重新读取管号".into());
                }
                let keys = f.tag_order().inspect_err(|_| f.invalidate_tags())?;
                if !f.tag_preview.as_ref().is_some_and(|v| {
                    v.text == f.text
                        && v.order == keys
                        && v.revision == self.store.rev
                        && self.store.p["id"] == v.project
                }) {
                    self.preview_tags(f)?;
                    return Ok(true);
                }
                let mut id = String::new();
                let old = arr(&self.store.p["lines"]).len();
                self.store.edit(|p| {
                    id = logic::apply_tag_list(p, &f.text, &keys)?;
                    Ok(())
                })?;
                let n = arr(&self.store.p["lines"]).len() - old;
                self.after_edit();
                self.go("entry");
                self.position(&id, true);
                self.toast(format!("已导入 {n} 个管段，请核对项目库与端点"))
            }
            "init-entry" => {
                let len = f.get("length");
                self.store.edit(|p| {
                    p["tagLength"] = json!(len);
                    logic::sort_lines(p, &f.get("sort"))?;
                    logic::init_entries(p, f.yes("reset"))
                })?;
                self.after_edit();
                self.go("entry");
                self.toast("已初始化。按管段序号暂填的空白起终点须核对。")
            }
            "init-grades" | "init-media" | "init-valves" | "init-conditions" => {
                let table = &k[5..];
                self.store
                    .edit(|p| tc_mto::init_library(p, table).map(|_| ()))?;
                self.after_edit();
                self.go(table)
            }
            "gen-parts" | "gen-total" => {
                let parts = k == "gen-parts";
                self.store.edit(|p| {
                    if parts {
                        logic::sort_lines(p, &f.get("sort"))?;
                    }
                    if f.yes("reset") {
                        p[if parts { "formal" } else { "adjust" }] = json!({});
                        p[if parts {
                            "hideDetailedBolts"
                        } else {
                            "hideZeros"
                        }] = json!(false)
                    }
                    Ok(())
                })?;
                self.after_edit();
                self.go(&k[4..])
            }
            "policies" => {
                self.store.edit(|p| {
                    p["takeoff"] = json!(f.get("policy"));
                    p["grouping"] = json!(f.get("group"));
                    Ok(())
                })?;
                self.after_edit()
            }
            "thermal" | "paint" => {
                self.store.edit(|p| logic::apply_parameters(p, f))?;
                self.after_edit();
                self.toast("参数已保存，请通过相应初始化命令生成复算表")
            }
            "calc" => {
                let cat = f.get("cat");
                let b = f.calc.take().ok_or("计算预览已失效，请重新初始化")?;
                self.store.edit(move |p| thermal::apply(p, &cat, b))?;
                self.after_edit();
                self.go(&f.get("cat"))
            }
            "record" => {
                if f.yes("_pasteGrade") {
                    self.verify_grade_target(f)?;
                }
                let name = f.get("_table");
                let old = arr(&self.store.p["lines"]).len();
                self.store.edit(|p| logic::put_record(p, f))?;
                self.after_edit();
                if name == "lines" && old < arr(&self.store.p["lines"]).len() {
                    let id = txt(&self.store.p["lines"][old]["items"][0]["id"]);
                    self.position(&id, true);
                    if self.view == "lines" {
                        self.browser.query.clear();
                        self.browser.refilter();
                        self.browser.go(usize::MAX)
                    } else {
                        self.go("entry")
                    }
                }
            }
            "item" => {
                self.store.edit(|p| logic::save_item(p, f))?;
                self.after_edit()
            }
            "insert" if f.yes("all") => {
                let p = &self.store.p;
                let targets = logic::bulk_targets(p, f)?;
                let sample = targets
                    .iter()
                    .take(4)
                    .map(|&i| s(&p["lines"][i]["tag"]))
                    .collect::<Vec<_>>()
                    .join("、");
                let more = if targets.len() > 4 { "等" } else { "" };
                let scope = if f.yes("entire") {
                    "全工程"
                } else {
                    "符合条件的"
                };
                f.note = format!(
                    "将在{scope} {} 个管段（{sample}{more}）各追加一行 {} · {}。确认后可整批撤销。",
                    targets.len(),
                    cat_title(&f.get("cat")),
                    f.get("name")
                );
                f.id = "commit-insert".into();
                f.confirm = "确认批量插入".into();
                f.error.clear();
                f.fields.clear();
                f.set("_project", p["id"].clone());
                f.set("_revision", self.store.rev);
                f.records = vec![f.values.clone()];
                return Ok(true);
            }
            "commit-insert" => {
                if f.values["_project"] != self.store.p["id"]
                    || f.values["_revision"] != self.store.rev
                    || f.records.first() != Some(&f.values)
                {
                    return Err("工程或插入条件已变，请重新核对批量插入范围".into());
                }
                self.insert_form(f)?;
            }
            "insert" => self.insert_form(f)?,
            "copy-line" => {
                let source = f.get("source").to_uppercase();
                let dest = f.get("dest").to_uppercase();
                if source == dest {
                    return Err("源管与目标管不能相同".into());
                }
                let mut next = String::new();
                self.store.edit(|p| {
                    let items = arr(&p["lines"])
                        .iter()
                        .find(|l| l["tag"] == source)
                        .map(|l| arr(&l["items"]).iter().map(clone_item).collect::<Vec<_>>())
                        .ok_or("请核实源管号")?;
                    let line = table_mut(p, "lines")?
                        .iter_mut()
                        .find(|l| l["tag"] == dest)
                        .ok_or("请核实目标管号")?;
                    line["items"] = V::Array(items);
                    next = txt(&line["items"][0]["id"]);
                    Ok(())
                })?;
                self.after_edit();
                self.position(&next, true);
                self.toast("已复制整管录入。请复核口径、规格与连接副数。")
            }
            "delete" => self.row_action("delete")?,
            "delete-range" => {
                let a: usize = f.get("from").parse().map_err(|_| "起始行无效")?;
                let b: usize = f.get("to").parse().map_err(|_| "结束行无效")?;
                if a == 0 || a > b || b > self.editor.count {
                    return Err("请按底稿实际行号填写有效范围".into());
                }
                self.store.edit(|p| {
                    let mut n = 0;
                    for l in table_mut(p, "lines")? {
                        let items = l["items"].as_array_mut().ok_or("底稿格式无效")?;
                        items.retain(|_| {
                            n += 1;
                            !(a..=b).contains(&n)
                        });
                        if items.is_empty() {
                            items.push(tc_mto::item("EQT"))
                        }
                    }
                    Ok(())
                })?;
                self.after_edit()
            }
            "replace" | "advanced" | "formal-replace" | "formal-rule" | "commit-replacement" => {
                return self.replacement(f);
            }
            "track" => self.jump_to_line(&f.get("line"), &f.get("item"))?,
            "source" => {
                let rec = &f.grid.as_ref().ok_or("没有来源")?.row()?.data;
                if !s(&rec["lineId"]).is_empty() {
                    self.trace_dialog(s(&rec["lineId"]), s(&rec["id"]))?
                } else if AUX.contains(&s(&rec["cat"])) {
                    self.go(s(&rec["cat"]))
                } else {
                    return Err("此行是手工补项，没有管段关联".into());
                }
            }
            "clear-table" | "drop-record" | "init-features" | "drop-empty" | "discard-factors"
            | "reset-factors" | "reset-record" | "fix-ref" | "manage-table" => {
                self.apply_table_action(f)?
            }
            _ => return Err(format!("表单 {k} 没有处理方法")),
        };
        Ok(false)
    }

    fn replacement(&mut self, f: &mut Form) -> Result<bool> {
        if f.id != "commit-replacement" {
            let formal = matches!(f.id.as_str(), "formal-replace" | "formal-rule");
            let expr = if matches!(f.id.as_str(), "advanced" | "formal-rule") {
                json!({"rule":f.text.trim()})
            } else {
                let from = f.get("from");
                if from.is_empty() {
                    return Err("先填写被替换内容".into());
                }
                json!({"from":from,"to":f.get("to")})
            };
            let n = if formal {
                if self.view != "parts" || self.browser.revision != self.store.rev {
                    return Err("分材料表已变化，请重新打开后再替换".into());
                }
                self.browser.refilter();
                f.records = tc_mto::preview_formal(
                    &self.store.p,
                    &expr,
                    self.browser.visible_rows().map(|row| &row.data),
                )?
                .into_iter()
                .map(|(src, values)| V::Array(vec![src.clone(), values]))
                .collect();
                f.set("revision", self.store.rev);
                f.set("_project", self.store.p["id"].clone());
                f.set("_query", self.browser.query.as_str());
                f.records.len()
            } else {
                tc_mto::replace_items(&mut self.store.p, &expr, false)?
            };
            if n == 0 {
                return Err("没有符合条件的行".into());
            }
            f.set("op", expr);
            f.set("formal", formal);
            f.id = "commit-replacement".into();
            f.title = "确认替换".into();
            f.fields.clear();
            f.text_label.clear();
            f.error.clear();
            f.note = if formal {
                let tags = f
                    .records
                    .iter()
                    .map(|e| s(&e[0]["tag"]))
                    .collect::<std::collections::BTreeSet<_>>();
                let names = tags.iter().take(4).copied().collect::<Vec<_>>().join("、");
                let more = if tags.len() > 4 { "等" } else { "" };
                format!(
                    "当前显示 {} 行，将替换其中 {n} 行，涉及 {} 个管段（{names}{more}）。隐藏行不变，完成后可撤销。",
                    self.browser.shown.len(),
                    tags.len()
                )
            } else {
                format!("将修改录入底稿的 {n} 行。完成后可撤销，请复核法兰配套与规格。")
            };
            if formal {
                let changes = f.records.iter().flat_map(|pair| {
                    let source = &pair[0];
                    pair[1]
                        .as_object()
                        .into_iter()
                        .flatten()
                        .map(move |(k, v)| {
                            vec![
                                txt(&source["tag"]),
                                txt(&source["cat"]),
                                tables::aux_label(k).to_owned(),
                                txt(&source[k]),
                                txt(v),
                            ]
                        })
                });
                let sample: Vec<_> = changes.take(11).collect();
                if sample.len() > 10 {
                    f.note.push_str(" 下方仅列出前 10 处改动。");
                }
                f.list(Table::simple(
                    "分表替换预览",
                    &["管段编号", "排序号", "字段", "原内容", "替换后"],
                    sample.into_iter().take(10).collect(),
                ));
            }
            f.confirm = "应用替换".into();
            return Ok(true);
        }
        if f.yes("formal")
            && (self.view != "parts"
                || f.values["revision"] != self.store.rev
                || f.values["_project"] != self.store.p["id"]
                || f.values["_query"] != self.browser.query)
        {
            return Err("分材料表已变化，请重新预览替换内容".into());
        }
        self.store.edit(|p| {
            if f.yes("formal") {
                let manual: std::collections::HashMap<_, _> = arr(&p["manual"])
                    .iter()
                    .enumerate()
                    .map(|(i, row)| (txt(&row["id"]), i))
                    .collect();
                for pair in &f.records {
                    let src = &pair[0];
                    let values = &pair[1];
                    if let Some(&index) = manual.get(s(&src["id"])) {
                        p["manual"][index]
                            .as_object_mut()
                            .ok_or("记录结构异常")?
                            .extend(values.as_object().ok_or("替换内容已失效")?.clone())
                    } else {
                        tc_mto::edit_formal(p, src, values)?
                    }
                }
            } else {
                tc_mto::replace_items(p, &f.values["op"], true)?;
            }
            Ok(())
        })?;
        self.after_edit();
        self.toast("替换已完成，可撤销本次修改");
        Ok(false)
    }
    fn apply_table_action(&mut self, f: &Form) -> Result<()> {
        let k = self.view.clone();
        let page = &*k;
        if f.id == "manage-table"
            && (f.values["_page"] != page
                || f.values["_project"] != self.store.p["id"]
                || f.values["_revision"] != self.store.rev)
        {
            return Err("项目库已变，请重新选择规格表".into());
        }
        let hidden: Vec<_> = arr(&self.store.report["features"])
            .iter()
            .filter(|x| s(&x["压力管道代号"]).is_empty())
            .map(|x| x["id"].clone())
            .collect();
        self.store.edit(|p| {
            match f.id.as_str() {
                "drop-record" => {
                    // A project without a coating selection must not acquire
                    // a null list when a referenced line is removed.
                    let no_scope = page == "lines" && p["paint"].get("lines").is_none();
                    logic::remove_record(p, page, f.source.as_ref().ok_or("记录已失效")?)?;
                    if no_scope {
                        remove_key(&mut p["paint"], "lines");
                    }
                }
                "reset-record" => {
                    logic::reset_record(p, page, f.source.as_ref().ok_or("记录已失效")?)?
                }
                "init-features" => {
                    p["features"] = json!({});
                    p["disabledTags"] = json!([])
                }
                "drop-empty" => {
                    let tags = p["disabledTags"].as_array_mut().ok_or("隐藏列表无效")?;
                    tags.extend(hidden)
                }
                "discard-factors" => remove_key(p, "factorDraft"),
                "reset-factors" => {
                    p["factors"] = json!({});
                    remove_key(p, "factorDraft")
                }
                "clear-table" => {
                    if AUX.contains(&page) {
                        table_mut(p, "extra")?.retain(|v| v["cat"] != page);
                        for key in ["specTrace", "auxAudit", "auxSources"] {
                            remove_key(&mut p[key], page);
                        }
                    } else if tables::pub_table(page) {
                        let name = f.get("_spec");
                        let names = tables::spec_options(p, page)?;
                        legacy_controls::clear_specs(p, page, &name)?;
                        logic::retain_spec_names(
                            p,
                            page,
                            names
                                .iter()
                                .map(|(n, _)| n.as_str())
                                .filter(|n| name.is_empty() || n.eq_ignore_ascii_case(&name)),
                        )?;
                    } else if page == "equipment" || LIBRARIES.contains(&page) {
                        table_mut(p, page)?.clear()
                    } else {
                        return Err("当前表不能清空".into());
                    }
                }
                "fix-ref" => {
                    let x = &f.source.as_ref().ok_or("无表名建议")?.data;
                    let g = table_mut(p, "grades")?
                        .iter_mut()
                        .find(|g| g["管道等级"] == x["grade"])
                        .ok_or("该等级不存在")?;
                    let key = s(&x["field"]);
                    if !["螺栓螺母表", "管子壁厚表"].contains(&key) || g[key] != x["from"]
                    {
                        return Err("表名已变化".into());
                    }
                    g[key] = x["to"].clone();
                    g["记录号"] = json!("项目");
                }
                "manage-table" => manage_names(p, page, f)?,
                _ => return Err("选项无效".into()),
            }
            Ok(())
        })?;
        if f.id == "manage-table" {
            self.browser.query.clear();
            self.browser.table_name = if f.get("mode") == "delete" {
                String::new()
            } else {
                f.get("name")
            };
        }
        self.after_edit();
        if f.id == "manage-table" {
            self.browser.go(0);
        }
        Ok(())
    }
}
fn manage_names(p: &mut V, k: &str, f: &Form) -> Result<()> {
    let old = f.get("old");
    let name = f.get("name");
    let mode = f.get("mode");
    let key = tables::reference_field(k)?;
    if !matches!(mode.as_str(), "create" | "rename" | "delete") {
        return Err("请指定表名操作".into());
    }
    let options = tables::spec_options(p, k)?;
    if mode != "create" && (old.is_empty() || !options.iter().any(|(n, _)| n == &old)) {
        return Err("请选择已有规格表".into());
    }
    if mode == "delete" {
        legacy_controls::clear_specs(p, k, &old)?;
    }
    if mode != "delete" {
        if name.is_empty() || name.len() > 240 || name.starts_with(|c: char| c.is_ascii_digit()) {
            return Err("表名不可为空、过长或以数字开头".into());
        }
        if options
            .iter()
            .any(|(n, _)| n.to_uppercase() == name.to_uppercase())
        {
            return Err("该表已存在".into());
        }
    }
    if p["catalog"][k].is_null() {
        p["catalog"][k] = json!([])
    }
    let names = p["catalog"][k].as_array_mut().ok_or("表名列表不正确")?;
    if mode != "create" {
        names.retain(|x| !s(x).eq_ignore_ascii_case(&old))
    }
    if mode != "delete" {
        names.push(json!(name))
    }
    if mode == "rename" {
        for x in table_mut(p, k)? {
            if s(&x["表名"]).eq_ignore_ascii_case(&old) {
                x["表名"] = json!(name)
            }
        }
        for x in table_mut(p, "grades")? {
            if s(&x[key]).eq_ignore_ascii_case(&old) {
                x[key] = json!(name)
            }
        }
    }
    Ok(())
}
fn with_extension(file: PathBuf, ext: &str) -> Result<PathBuf> {
    if file.extension().is_none() {
        let path = file.with_extension(ext);
        if path.exists() {
            return Err("添加扩展名后已有同名文件，请明确选择目标文件".into());
        }
        return Ok(path);
    }
    if files::extension(&file) != ext {
        return Err(format!("请使用 .{ext} 扩展名"));
    }
    Ok(file)
}
#[cfg(test)]
#[path = "actions_workflow_tests.rs"]
mod workflow_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    fn app(root: &std::path::Path) -> App {
        App::new(root, None, true, Arc::new(Mutex::new(None))).unwrap()
    }
    #[test]
    fn all_56_menu_actions_resolve_to_a_form_view_or_local_file_intent() {
        let temp = tempfile::tempdir().unwrap();
        let mut a = app(temp.path());
        let mut seen = HashSet::new();
        for (_, commands) in MENUS.iter() {
            for (id, _) in commands {
                a.modal = None;
                let result = a.dispatch(id);
                assert!(seen.insert(id), "重复菜单命令 {id}");
                if let Err(e) = result {
                    assert!(
                        matches!(
                            id.as_str(),
                            "undo" | "redo" | "backup" | "restore" | "attach" | "merge"
                        ),
                        "{id}: {e}"
                    );
                }
            }
        }
        assert_eq!(seen.len(), 56);
        assert_eq!(MENUS.len(), 13)
    }
    #[test]
    fn actions_write_and_reopen_by_stable_id() {
        let temp = tempfile::tempdir().unwrap();
        let mut a = app(temp.path());
        let id = txt(&a.store.p["lines"][0]["items"][1]["id"]);
        a.apply_grid_event(json!({"kind":"edit","id":id,"field":"qty","value":"13.125"}))
            .unwrap();
        a.dispatch("total").unwrap();
        assert!(a.browser.table.rows.iter().any(|q| q.data["qty"] == 21.325));
        a.dispatch("save").unwrap();
        let before = txt(&a.store.p["id"]);
        drop(a);
        let mut a = app(temp.path());
        assert_eq!(a.store.p["id"], before);
        assert_eq!(a.store.p["lines"][0]["items"][1]["qty"], "13.125");
        a.dispatch("new").unwrap();
        let mut f = a.modal.take().unwrap();
        f.set("name", "新工程");
        a.submit(&mut f, "apply").unwrap();
        assert_eq!(arr(&a.store.p["lines"]).len(), 0);
        a.dispatch("import").unwrap();
        let mut f = a.modal.take().unwrap();
        f.text = "CW-X1-25-UNDEFINED-H\nCW-X1-25-UNDEFINED-H".into();
        a.submit(&mut f, "preview-tags").unwrap();
        a.submit(&mut f, "apply").unwrap();
        assert_eq!(arr(&a.store.p["lines"]).len(), 1);
        a.dispatch("open").unwrap();
        let mut f = a.modal.take().unwrap();
        f.set("choose", before.clone());
        a.submit(&mut f, "apply").unwrap();
        assert_eq!(a.store.p["id"], before);
    }
    #[test]
    fn editing_factors_preserves_draft_until_explicit_apply() {
        let t = tempfile::tempdir().unwrap();
        let mut a = app(t.path());
        a.dispatch("factors").unwrap();
        a.dispatch("edit-record").unwrap();
        let mut f = a.modal.take().unwrap();
        f.set("factor", "1.05");
        a.submit(&mut f, "apply").unwrap();
        assert_eq!(a.store.p["factorDraft"].as_object().unwrap().len(), 1);
        a.dispatch("apply-factors").unwrap();
        assert_eq!(a.store.p["factors"].as_object().unwrap().len(), 1);
        a.dispatch("undo").unwrap();
        assert_eq!(a.store.p["factorDraft"].as_object().unwrap().len(), 1);
    }
    #[test]
    fn tag_order_and_non_overwriting_export_path() {
        let tmp = tempfile::tempdir().unwrap();
        let mut a = app(tmp.path());
        a.dispatch("import").unwrap();
        let mut f = a.modal.take().unwrap();
        a.submit(&mut f, "tag-order").unwrap();
        f.set("grade", "0");
        assert!(f.tag_order().is_err());
        f.set("media", "3");
        assert_eq!(f.tag_order().unwrap()[0], "grade");
        std::fs::write(tmp.path().join("data.csv"), b"keep").unwrap();
        assert!(with_extension(tmp.path().join("data"), "csv").is_err());
    }
}
