//! CAD hand-off stays inside the material workbench. Imported candidates always go to preview.
use crate::{
    app::{App, LoadResult},
    autocad,
    cad_bundle::{self, Plan},
    files,
    forms::Form,
    model::*,
    store,
    tables::Table,
    theme::*,
};
use rfd::FileDialog;
use serde_json::json;
use std::{
    path::{Path, PathBuf},
    process::Command,
};

const HUB: &str = "cad-center";
const BUNDLE: &str = "cad-pack";
const EQUIPMENT: &str = "cad-equipment";
const LIST: &str = "cad-list";
const DIRECTORY: &str = "cad-directory";
fn push_button(ui: &mut egui::Ui, f: &mut Form, key: &str, text: &str) {
    if quiet(ui, text).clicked() {
        f.click = key.to_owned();
    }
}
impl Form {
    pub(crate) fn cad_buttons(&mut self, ui: &mut egui::Ui) {
        let rows = |ui: &mut egui::Ui, f: &mut Form, options: &[(&str, &str)]| {
            ui.horizontal_wrapped(|ui| {
                for &(id, name) in options {
                    push_button(ui, f, id, name)
                }
            })
        };
        let key = self.id.clone();
        match key.as_str() {
            HUB => {
                ui.label(label(
                    "从图纸提取管号，核对用量后成套出图。管长和材料数量需在录入页核定。",
                    14.,
                    DEEP,
                ));
                ui.add_space(5.);
                caption(ui, "从图纸读入");
                rows(
                    ui,
                    self,
                    &[
                        ("cad-selection", "当前选区取号"),
                        ("cad-active", "读取活动图纸"),
                        ("cad-many", "多图提取"),
                        ("cad-import", "粘贴与文件预览"),
                    ],
                );
                ui.label(label("先在 AutoCAD 选中文字或含属性的块，再回到这里读取。也可以关闭此页，直接把 DWG 或 DXF 拖入工程。",13.,MUTED));
                caption(ui, "回查与核对");
                rows(
                    ui,
                    self,
                    &[
                        ("cad-locate", "在当前图中定位"),
                        ("cad-lines", "管号与端点"),
                        ("cad-disagree", "待补材料"),
                        ("cad-archive", "历史对账"),
                    ],
                );
                caption(ui, "图纸与交接包");
                rows(
                    ui,
                    self,
                    &[
                        ("cad-output", "单表出图"),
                        (DIRECTORY, "图纸目录与首页"),
                        (EQUIPMENT, "设备明细表"),
                        (BUNDLE, "整套导出"),
                    ],
                );
                ui.label(label("可生成独立 DXF、目录、旧 CAD 文本和 Excel。DWG 转换使用本机 AutoCAD 核心控制台，不会回写原图。",13.,MUTED));
                if autocad::installed() {
                    pill(ui, "已检测到 DWG 转换组件", false)
                } else {
                    pill(ui, "本机暂未检测到 DWG 转换组件，DXF 仍可使用", true)
                }
                ui.add_space(4.);
            }
            "import" => {
                rows(
                    ui,
                    self,
                    &[
                        ("cad-selection", "读取当前 CAD 选区"),
                        ("cad-active", "活动图纸"),
                        ("cad-many", "选择多份图纸"),
                        (HUB, "CAD 交接"),
                    ],
                );
            }
            "output" if matches!(s(&self.values["format"]), "cad" | "legacy-text") => {
                rows(
                    ui,
                    self,
                    &[
                        (HUB, "CAD 交接"),
                        (DIRECTORY, "目录首页"),
                        (EQUIPMENT, "设备明细"),
                        (BUNDLE, "整套导出"),
                    ],
                );
                if s(&self.values["format"]) == "cad" {
                    rows(ui, self, &[("cad-save-dwg", "选中表另存为 DWG")]);
                }
            }
            LIST => {
                rows(
                    ui,
                    self,
                    &[
                        ("list-dwg", "另存为 DWG"),
                        ("list-text", "兼容文本"),
                        ("list-xlsx", "保存明细 XLSX"),
                        ("list-remove", "移除已存清单"),
                    ],
                );
            }
            DIRECTORY => {
                rows(ui, self, &[("directory-dwg", "另存为 DWG")]);
            }
            EQUIPMENT => {
                for (n, mode) in ["原料药", "制剂"].iter().enumerate() {
                    caption(ui, &format!("{mode}设备明细　·　18 个字段位置"));
                    let suffix = if n == 0 { "api" } else { "formulation" };
                    ui.horizontal_wrapped(|ui| {
                        push_button(ui, self, &format!("list-import-{suffix}"), "导入表格并预览");
                        push_button(ui, self, &format!("list-show-{suffix}"), "查看及出图");
                        push_button(ui, self, &format!("list-template-{suffix}"), "保存空白模板");
                    });
                }
            }
            "cad-done" => {
                ui.horizontal_wrapped(|ui| {
                    push_button(ui, self, "cad-folder", "打开所在目录");
                    if self.yes("drawing") {
                        push_button(ui, self, "cad-open", "在 AutoCAD 打开");
                    }
                    if action(ui, "复制路径").clicked() {
                        ui.ctx().copy_text(self.get("output_path"))
                    }
                });
            }
            _ => {}
        }
    }
}
fn complete(file: &Path, message: String, drawing: bool) -> LoadResult {
    let mut f =
        Form::new("cad-done", "交付完成", "").note(format!("{message}\n{}", file.display()));
    f.set("output_path", file.to_string_lossy().to_string());
    f.set("drawing", drawing);
    LoadResult::Cad(Box::new(f))
}
fn ensure_draft(f: &Form) -> Result<()> {
    if f.require_draft && !f.yes("allow") {
        return Err("请确认已有检查项，仅导出核对稿".into());
    }
    Ok(())
}
fn save_to(name: &str, ext: &str) -> Result<Option<PathBuf>> {
    let selected = FileDialog::new()
        .set_title("保存 CAD 核对稿")
        .add_filter(ext.to_ascii_uppercase(), &[ext])
        .set_file_name(format!("{}.{ext}", files::friendly_name(name)))
        .save_file();
    let Some(file) = selected else {
        return Ok(None);
    };
    if file.extension().is_none() {
        let target = file.with_extension(ext);
        if target.exists() {
            return Err("已有同名文件。请明确选择目标并确认替换。".into());
        }
        return Ok(Some(target));
    }
    if files::extension(&file) != ext {
        return Err(format!("请使用 .{ext} 格式"));
    }
    Ok(Some(file))
}
fn current_list(p: &V, formulation: bool) -> Result<Form> {
    let key = if formulation { "formulation" } else { "api" };
    let sheet = cad_bundle::from_project(p, formulation)?;
    let mut f = Form::new(LIST, &sheet.name, "保存 DXF").note(format!(
        "共 {} 行。此表独立于设备保温条件，不参与材料量计算。按全部记录输出。",
        sheet.rows.len()
    ));
    f.set("list-key", key);
    f.list(Table::from_sheet(&sheet));
    f.preview = Some(sheet);
    Ok(f)
}
fn require_check(app: &App, f: &mut Form) {
    let r = &app.store.report;
    if !arr(&r["held"]).is_empty()
        || arr(&r["issues"]).iter().any(|x| x["level"] == "error")
        || !arr(&r["stale"]).is_empty()
    {
        f.require_draft = true;
        f.check("allow", "已知存在未解决事项，仍输出核对稿", false);
        f.warning(format!(
            "有 {} 个检查项，{} 行材料未进入分表与总表。过期自动附表不输出。",
            arr(&r["issues"]).len(),
            arr(&r["held"]).len()
        ));
    }
}
fn make_plan(f: &Form) -> Plan {
    Plan {
        include: std::array::from_fn(|i| f.yes(&format!("s{i}"))),
        index: f.yes("index"),
        texts: f.yes("texts"),
        dwg: f.yes("dwg"),
        workbook: f.yes("workbook"),
        equipment: f.yes("equipment"),
    }
}
impl App {
    pub(crate) fn cad_command(&mut self, key: &str) -> Result<bool> {
        if !key.starts_with("cad-") {
            return Ok(false);
        }
        if self.job.is_some() {
            return Err("请等待本次文件处理完成。".into());
        }
        self.store.refresh()?;
        let p = &self.store.p;
        let r = &self.store.report;
        match key {
            HUB => {
                let f = Form::new(HUB, "CAD 交接中心", "").note(format!(
                    "{}　·　{} 个管段，{} 项材料。当前工作区的筛选不会改变交付范围。",
                    txt(&p["name"]),
                    arr(&p["lines"]).len(),
                    arr(&r["totals"]).len()
                ));
                self.modal = Some(f);
            }
            "cad-import" => self.modal = Some(self.import_form()),
            "cad-lines" => self.go("lines"),
            "cad-disagree" => self.go("pending"),
            "cad-archive" => self.go("archive"),
            "cad-output" => self.modal = Some(self.output_form("cad")?),
            "cad-locate" => {
                let tag = if self.view == "entry" {
                    self.editor.tag.clone()
                } else {
                    self.browser
                        .row()
                        .ok()
                        .map(|x| txt(&x.data["tag"]))
                        .filter(|x| !x.is_empty())
                        .unwrap_or_else(|| self.editor.tag.clone())
                };
                let mut f=Form::new("cad-zoom","在当前 AutoCAD 图纸定位","定位到匹配范围").note("使用已运行的 AutoCAD。仅调整当前模型空间的观察范围，不选择、移动或修改实体。");
                f.long("tag", "完整管号（请确认当前图纸正确）", tag);
                self.modal = Some(f);
            }
            "cad-selection" | "cad-active" | "cad-many" => {
                let mut f = self.import_form();
                let keep = self.fetch_cad(key, &mut f)?;
                if keep {
                    self.modal = Some(f)
                }
            }
            DIRECTORY => {
                let plan = Plan {
                    include: [true; 6],
                    equipment: true,
                    ..Default::default()
                };
                let contents = cad_bundle::contents(p, r, &plan);
                if contents.is_empty() {
                    return Err("还没有可列入目录的图表。".into());
                }
                let mut f = Form::new(DIRECTORY, "图纸目录与首页", "保存 DXF")
                    .note("根据当前有效图表整理目录。最终图号、版次、专业与签署栏需按工程填写。");
                f.list(Table::simple(
                    "目录",
                    &["图表", "有效条目"],
                    contents
                        .iter()
                        .map(|(k, n)| vec![k.clone(), n.to_string()])
                        .collect(),
                ));
                require_check(self, &mut f);
                self.modal = Some(f)
            }
            EQUIPMENT => {
                let mut f=Form::new(EQUIPMENT,"设备明细表与图纸","").note("设备清单与设备绝热分开维护。按原料药或制剂分别选表，不用十列保温条件替代。文件导入后首先预览，确认后存入当前工程。");
                f.warning(format!(
                    "当前原料药 {} 行，制剂 {} 行。18 列旧位置未确认的字段按原位保留。",
                    arr(&p["equipmentLists"]["api"]).len(),
                    arr(&p["equipmentLists"]["formulation"]).len()
                ));
                self.modal = Some(f);
            }
            BUNDLE => {
                let mut f=Form::new(BUNDLE,"整套 CAD 交接包","选择存放目录").note("在所选位置另建独立目录，先核对全部文件，再发布这批成果。默认包含有数据的 DXF 和交接清单。");
                for (i, k) in files::OUTPUTS.iter().enumerate() {
                    let n = cad_bundle::quantity(p, r, i);
                    f.check(&format!("s{i}"), &format!("{k}　·　{n} 条有效明细"), n > 0)
                }
                f.check("index", "图纸目录与首页", true);
                f.check("equipment", "同时输出已核定的两类设备清单（如有）", true);
                f.check(
                    "texts",
                    "附加旧 CAD 文本，无法表达的手工补量会列入交接提示",
                    true,
                );
                f.check(
                    "workbook",
                    "附全套 XLSX 核对底稿（包括底稿与历史对账）",
                    true,
                );
                f.check(
                    "dwg",
                    "同步生成 DWG，需本机已安装并授权的 AutoCAD 2018 或以上",
                    false,
                );
                require_check(self, &mut f);
                self.modal = Some(f);
            }
            _ => return Err(format!("未知 CAD 操作 {key}")),
        }
        Ok(true)
    }
    fn fetch_cad(&mut self, key: &str, f: &mut Form) -> Result<bool> {
        if self.test {
            return Err("验收模式不操作活动图纸。".into());
        }
        f.tag_order()?;
        if key == "cad-many" {
            let Some(paths) = FileDialog::new()
                .set_title("选择图纸或清单")
                .add_filter("管号文件", &["dwg", "dxf", "txt", "csv"])
                .pick_files()
            else {
                return Ok(true);
            };
            self.begin_drawings(paths, f)?;
        } else {
            let selection = key == "cad-selection";
            self.start_job(
                if selection {
                    "读取 CAD 预选集"
                } else {
                    "读取当前模型空间"
                },
                move || {
                    let capture = tc_cadlink::read_active(selection)?;
                    if capture.candidates.is_empty() {
                        return Err(format!(
                            "扫描 {} 个对象，未取得管号候选。请预选文字或改用图纸文件。",
                            capture.inspected
                        ));
                    }
                    let note = format!(
                        "{}　·　{} 个对象，{} 个候选。{}",
                        capture.name,
                        capture.inspected,
                        capture.candidates.len(),
                        capture.warnings.join("　")
                    );
                    Ok(LoadResult::Tags(capture.candidates.join("\n"), note))
                },
            )?;
            self.tag_import = Some(std::mem::take(f));
        }
        Ok(false)
    }
    pub(crate) fn begin_drawings(&mut self, paths: Vec<PathBuf>, f: &mut Form) -> Result<()> {
        self.start_job("读取图纸与清单", move || {
            let (text, notice) = cad_bundle::read_drawings(&paths)?;
            Ok(LoadResult::Tags(text, notice))
        })?;
        self.tag_import = Some(std::mem::take(f));
        Ok(())
    }
    pub(crate) fn handle_drop(&mut self, ctx: &egui::Context) -> Result<()> {
        if self.test || self.prefs.visible || self.studio.visible {
            return Ok(());
        }
        let drops = ctx.input(|i| i.raw.dropped_files.clone());
        if drops.is_empty() {
            return Ok(());
        }
        if self.job.is_some() || self.modal.is_some() {
            return Err("请完成当前操作后再拖入文件。".into());
        }
        self.commit_inputs()?;
        let paths: Vec<_> = drops.into_iter().filter_map(|x| x.path).collect();
        if paths.len() == 1 && matches!(files::extension(&paths[0]).as_str(), "tcproj" | "bak") {
            let file = paths[0].clone();
            self.start_job("读取工程备份", move || {
                Ok(LoadResult::Old("restore".into(), store::import(&file)?))
            })?;
            return Ok(());
        }
        if paths.is_empty()
            || paths
                .iter()
                .any(|p| !matches!(files::extension(p).as_str(), "dwg" | "dxf" | "txt" | "csv"))
        {
            return Err(
                "拖放支持 DWG、文本 DXF、TXT、CSV 或单个工程备份。库表请从对应菜单导入。".into(),
            );
        }
        let mut f = self.import_form();
        self.begin_drawings(paths, &mut f)
    }

    pub(crate) fn cad_submit(&mut self, f: &mut Form, choice: &str) -> Result<Option<bool>> {
        if matches!(choice, "cad-selection" | "cad-active" | "cad-many") {
            let mut current = if f.id == "import" {
                std::mem::take(f)
            } else {
                self.import_form()
            };
            let result = self.fetch_cad(choice, &mut current);
            if current.id == "import" && f.id.is_empty() {
                *f = current
            }
            return result.map(Some);
        }
        if matches!(
            choice,
            HUB | DIRECTORY
                | EQUIPMENT
                | BUNDLE
                | "cad-import"
                | "cad-locate"
                | "cad-lines"
                | "cad-disagree"
                | "cad-archive"
                | "cad-output"
        ) {
            self.cad_command(choice)?;
            return Ok(Some(false));
        }
        if choice == "apply" && f.id == "cad-zoom" {
            if self.test {
                return Err("验收模式不更改用户视图".into());
            }
            let tag = f.get("tag");
            if tag.is_empty() {
                return Err("请先确认完整管号。".into());
            }
            let field_order = order(&self.store.p);
            tc_mto::parse_tag(&tag, &field_order)?;
            self.start_job("查找 CAD 管号", move || {
                let count = tc_cadlink::locate_with_order(&tag, &field_order)?;
                if count == 0 {
                    return Err("当前模型空间未找到该管号，请核对活动图纸或图层。".into());
                }
                Ok(LoadResult::Message(format!(
                    "已定位 {count} 个匹配对象。仅调整视图。"
                )))
            })?;
            return Ok(Some(false));
        }
        if choice == "apply" && f.id == BUNDLE {
            ensure_draft(f)?;
            let plan = make_plan(f);
            if self.test {
                return Err("验收模式不打开目录窗口".into());
            }
            if plan.dwg && !autocad::installed() {
                return Err("未发现兼容的 AutoCAD，取消 DWG 选项即可继续生成 DXF。".into());
            }
            let Some(parent) = FileDialog::new()
                .set_title("选择交接包的上级目录")
                .pick_folder()
            else {
                return Ok(Some(true));
            };
            let p = self.store.p.clone();
            let r = self.store.report.clone();
            let root = self.root.clone();
            self.start_job("生成整套 CAD 文件", move || {
                let (path, count, warnings) =
                    cad_bundle::export_pack(&p, &r, &plan, &parent, &root)?;
                let message = if warnings.is_empty() {
                    format!("共生成 {count} 个文件。目录内包含交接清单与校验值。")
                } else {
                    format!(
                        "生成 {count} 个文件。有 {} 个兼容文件未输出：\n{}",
                        warnings.len(),
                        warnings.join("\n")
                    )
                };
                Ok(complete(&path, message, false))
            })?;
            return Ok(Some(false));
        }
        if choice == "cad-open" || choice == "cad-folder" {
            if self.test {
                return Err("验收模式不会打开外部程序。".into());
            }
            let path = PathBuf::from(f.get("output_path"));
            if choice == "cad-open" {
                autocad::open_drawing(&path)?
            } else {
                let folder = if path.is_dir() {
                    path.as_path()
                } else {
                    path.parent().ok_or("目录不可用")?
                };
                let explorer = std::env::var_os("WINDIR")
                    .map(PathBuf::from)
                    .ok_or("无法定位 Windows")?
                    .join("explorer.exe");
                if !folder.is_absolute() || !folder.is_dir() {
                    return Err("路径已移动".into());
                }
                Command::new(explorer)
                    .arg(folder)
                    .spawn()
                    .map_err(|e| e.to_string())?;
            }
            return Ok(Some(true));
        }
        if choice.starts_with("list-import-")
            || choice.starts_with("list-show-")
            || choice.starts_with("list-template-")
        {
            let form = choice.ends_with("-formulation");
            let title = if form {
                "制剂设备明细表"
            } else {
                "原料药设备明细表"
            };
            if choice.starts_with("list-show-") {
                self.modal = Some(current_list(&self.store.p, form)?);
                return Ok(Some(false));
            }
            if self.test {
                return Err("验收模式不选择用户文件。".into());
            }
            if choice.starts_with("list-template-") {
                let Some(path) = save_to(&format!("{title}模板"), "xlsx")? else {
                    return Ok(Some(true));
                };
                let sheet =
                    tc_exchange::Sheet::new(title, tc_exchange::equipment_headers(form), vec![]);
                store::export_copy(&path, &tc_exchange::xlsx(&[sheet])?, &self.root)?;
                f.note = format!("已保存空白模板：{}", path.display());
                return Ok(Some(true));
            }
            let Some(path) = FileDialog::new()
                .add_filter("设备明细", &["xlsx", "xls", "csv", "txt"])
                .pick_file()
            else {
                return Ok(Some(true));
            };
            let id = txt(&self.store.p["id"]);
            self.start_job("预览设备清单", move || {
                let sheet = tc_exchange::read_equipment_list(&path, form)?;
                let mut dlg = Form::new(
                    "list-apply",
                    &format!("{title} · 导入预览"),
                    "替换此类明细",
                )
                .note(format!(
                    "识别 {} 条设备。保存将替换这一类型的设备明细，不影响设备保温条件或其他材料。",
                    sheet.rows.len()
                ));
                dlg.set("_project", id);
                dlg.set("is-formulation", form);
                dlg.list(Table::from_sheet(&sheet));
                dlg.preview = Some(sheet);
                Ok(LoadResult::Cad(Box::new(dlg)))
            })?;
            return Ok(Some(false));
        }
        if f.id == "list-apply" && choice == "apply" {
            if f.values["_project"] != self.store.p["id"] {
                return Err("工程已变化，请重新选择明细文件".into());
            }
            let sheet = f.preview.as_ref().ok_or("缺少预览")?;
            let form = f.yes("is-formulation");
            let key = if form { "formulation" } else { "api" };
            self.store.edit(|p| {
                if p["equipmentLists"].is_null() {
                    p["equipmentLists"] = json!({})
                }
                if !p["equipmentLists"].is_object() {
                    return Err("设备明细结构无效".into());
                }
                p["equipmentLists"][key] = json!(sheet.rows);
                Ok(())
            })?;
            self.after_edit();
            self.modal = Some(current_list(&self.store.p, form)?);
            return Ok(Some(false));
        }
        if choice == "list-remove" {
            let mut yes = Form::new("list-remove", "移除这一类材料清单？", "移除")
                .note("本次只移除设备明细，不修改设备保温条件，可使用撤销恢复。");
            yes.set("list-key", f.get("list-key"));
            self.modal = Some(yes);
            return Ok(Some(false));
        }
        if f.id == "list-remove" && choice == "apply" {
            self.store.edit(|p| {
                if let Some(m) = p["equipmentLists"].as_object_mut() {
                    m.remove(&f.get("list-key"));
                }
                Ok(())
            })?;
            self.after_edit();
            return Ok(Some(false));
        }
        let index = f.id == DIRECTORY && matches!(choice, "apply" | "directory-dwg");
        let single = f.id == "output"
            && matches!(choice, "apply" | "cad-save-dwg")
            && matches!(s(&f.values["format"]), "cad" | "legacy-text");
        let list =
            f.id == LIST && matches!(choice, "apply" | "list-dwg" | "list-text" | "list-xlsx");
        if !(index || single || list) {
            return Ok(None);
        }
        ensure_draft(f)?;
        let dwg = choice.ends_with("-dwg");
        let old_text = choice == "list-text" || f.get("format") == "legacy-text";
        if self.test {
            return Err("验收模式不打开系统保存窗口".into());
        }
        if dwg && !autocad::installed() {
            return Err("此操作需安装兼容 AutoCAD，请选择 DXF。".into());
        }
        let ext = if dwg {
            "dwg"
        } else if old_text {
            "txt"
        } else if choice == "list-xlsx" {
            "xlsx"
        } else {
            "dxf"
        };
        let p = self.store.p.clone();
        let r = self.store.report.clone();
        let number = f.get("sheet").parse::<usize>().unwrap_or_default();
        let tab = if index {
            "图纸目录与首页".to_owned()
        } else if list {
            f.title.clone()
        } else {
            if cad_bundle::quantity(&p, &r, number) == 0 {
                return Err("当前没有有效记录，请核对底稿或先刷新附表。".into());
            }
            files::OUTPUTS
                .get(number)
                .ok_or("未找到对应图纸")?
                .to_string()
        };
        let name = if !list && old_text {
            files::TEXT_KEYS
                .get(number)
                .ok_or("防腐表没有旧文本接口，请选择 DXF")?
                .to_string()
        } else {
            format!("{}-{tab}", txt(&p["name"]))
        };
        let Some(path) = save_to(&name, ext)? else {
            return Ok(Some(true));
        };
        let form = f.get("list-key") == "formulation";
        let root = self.root.clone();
        self.start_job(
            if dwg {
                "AutoCAD 转换 DWG"
            } else {
                "生成 CAD 文件"
            },
            move || {
                let data = if index {
                    let contents = cad_bundle::contents(
                        &p,
                        &r,
                        &Plan {
                            include: [true; 6],
                            equipment: true,
                            ..Default::default()
                        },
                    );
                    tc_exchange::directory_dxf(&p, &contents)?
                } else if list {
                    let sheet = cad_bundle::from_project(&p, form)?;
                    if old_text {
                        tc_exchange::equipment_list_text(&sheet, form)?
                    } else if ext == "xlsx" {
                        tc_exchange::xlsx(&[sheet])?
                    } else {
                        tc_exchange::equipment_list_dxf(&p, &sheet, form)?
                    }
                } else if old_text {
                    tc_exchange::legacy_text(&p, &r, files::TEXT_KEYS[number])?
                } else {
                    tc_exchange::dxf(&p, &r, &tab)?
                };
                if data.is_empty() {
                    return Err("此固定格式无可用几何数据，未输出空文件。".into());
                }
                let bytes = if dwg {
                    autocad::dwg_from_dxf(&data)?
                } else {
                    data
                };
                store::export_copy(&path, &bytes, &root)?;
                Ok(complete(
                    &path,
                    format!("已生成 {tab}　·　{} 字节", bytes.len()),
                    matches!(ext, "dxf" | "dwg"),
                ))
            },
        )?;
        Ok(Some(false))
    }
}
