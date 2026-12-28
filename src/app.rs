//! Application shell and serialized command routing. Subviews emit actions; only the session writes data.
use crate::{
    forms::Form,
    model::*,
    preferences::{ExitTask, Panel},
    session::Session,
    store::Store,
    tables::{self, Browser},
    theme::*,
};
use egui::{self, Align, Context, Key, Layout, Modifiers, Ui, vec2};
use serde_json::json;
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, TryRecvError},
    },
    time::{Duration, Instant},
};
use tc_catalog::Catalog;
use tc_grid::{EntryGrid, ImeDraft};

pub type ExitPlan = Arc<Mutex<Option<ExitTask>>>;
pub enum LoadResult {
    Message(String),
    Tags(String, String),
    Cad(Box<Form>),
    Legacy(tc_catalog::Batch),
    Library(V),
    Imported(String, Vec<V>),
    Old(String, V),
}
pub struct Running {
    pub label: String,
    pub receiver: Receiver<Result<LoadResult>>,
}
#[derive(Default)]
pub struct Editor {
    pub search: String,
    pub focus_search: bool,
    pub folded: bool,
    pub side_hidden: bool,
    pub clip: Option<V>,
    pub other_clip: Option<(String, V)>,
    pub cut_line: Option<V>,
    pub sort: String,
    pub quick_kind: usize,
    pub quick_name: String,
    pub quick_spec: String,
    pub quick_qty: String,
    pub from: String,
    pub to: String,
    pub destination: String,
    pub tag: String,
    pub start: String,
    pub end: String,
    pub(crate) tag_input: ImeDraft,
    pub(crate) start_input: ImeDraft,
    pub(crate) end_input: ImeDraft,
    pub identity: String,
    pub row_key: String,
    pub data_table: String,
    pub count: usize,
    pub row: usize,
    pub current_line: String,
}
pub struct App {
    pub(crate) root: PathBuf,
    pub(crate) test: bool,
    pub(crate) started: bool,
    pub(crate) store: Session,
    pub(crate) catalog: Catalog,
    pub(crate) prefs: Panel,
    pub(crate) studio: crate::studio::Studio,
    pub(crate) editor: Editor,
    pub(crate) entry: EntryGrid,
    pub(crate) browser: Browser,
    pub(crate) view: String,
    pub(crate) modal: Option<Form>,
    pub(crate) tag_import: Option<Form>,
    pub(crate) job: Option<Running>,
    pub(crate) status: Option<(String, bool, Instant)>,
    pub(crate) commands: Vec<String>,
    pub(crate) exit_plan: ExitPlan,
    pub(crate) safe_close: bool,
    pub(crate) demo_notice: Option<String>,
    pub verify: Option<crate::verify::Capture>,
    pub(crate) last_title: String,
    pub(crate) recent_error: Option<String>,
}
impl App {
    pub fn new(root: &Path, library: Option<&Path>, test: bool, plan: ExitPlan) -> Result<Self> {
        let mut note = None;
        let catalog = if let Some(path) = library.filter(|x| x.exists()) {
            match Catalog::load(path) {
                Ok(x) => x,
                Err(e) => {
                    note = Some(format!(
                        "本地材料库无法读取，已保留原文件。请核对安装目录。{e}"
                    ));
                    Catalog::public()
                }
            }
        } else {
            Catalog::public()
        };
        let (store, msg) = Session::start(Store::new(root)?, catalog.demo())?;
        let mut app = Self {
            root: root.into(),
            test,
            started: false,
            store,
            catalog,
            prefs: Panel::new(root, test),
            studio: crate::studio::Studio::new(root, test),
            editor: Editor::default(),
            entry: EntryGrid::default(),
            browser: Browser::default(),
            view: "entry".into(),
            modal: None,
            tag_import: None,
            job: None,
            status: None,
            commands: vec![],
            exit_plan: plan,
            safe_close: false,
            demo_notice: msg.or(note),
            verify: None,
            last_title: String::new(),
            recent_error: None,
        };
        app.reset_editor();
        Ok(app)
    }
    pub fn document(&self) -> &V {
        &self.store.p
    }
    pub fn report(&self) -> &V {
        &self.store.report
    }
    pub fn current_view(&self) -> &str {
        &self.view
    }
    pub fn save(&mut self) -> Result<()> {
        self.commit_inputs()?;
        self.store.flush(true)
    }
    pub(crate) fn reset_editor(&mut self) {
        self.entry.reset();
        self.entry.select(&first_item(&self.store.p), false);
        self.browser = Browser::default();
        self.editor = Editor {
            sort: "seq".into(),
            quick_kind: 1,
            ..Editor::default()
        };
        self.view = "entry".into();
        self.sync_row();
    }
    pub(crate) fn sync_row(&mut self) {
        let id = self.entry.selected();
        let ed = &mut self.editor;
        let mut count = 0;
        let mut pos = None;
        for (i, line) in arr(&self.store.p["lines"]).iter().enumerate() {
            let items = arr(&line["items"]);
            if pos.is_none()
                && let Some(j) = items.iter().position(|x| x["id"] == id)
            {
                pos = Some((i, j, count + j + 1));
            }
            count += items.len();
        }
        ed.count = count;
        ed.row_key = id.to_owned();
        if let Some((i, _, row)) = pos {
            let l = &self.store.p["lines"][i];
            ed.row = row;
            ed.current_line = txt(&l["id"]);
            if ed.identity != ed.current_line {
                ed.identity = ed.current_line.clone();
                ed.tag = txt(&l["tag"]);
                ed.start = txt(&l["start"]);
                ed.end = txt(&l["end"]);
            }
        } else {
            ed.row = 0;
            ed.current_line.clear();
            ed.identity.clear();
            ed.start.clear();
            ed.end.clear();
            ed.tag.clear();
        }
    }
    pub(crate) fn selected(&self) -> Result<(usize, usize)> {
        locate_item(&self.store.p, self.entry.selected()).ok_or_else(|| "请先选择一个材料行".into())
    }
    pub(crate) fn position(&mut self, id: &str, qty: bool) {
        self.entry.select(id, qty);
        self.sync_row();
    }
    pub(crate) fn has_endpoint_draft(&self) -> bool {
        let ed = &self.editor;
        self.view == "entry"
            && !ed.identity.is_empty()
            && find_line(&self.store.p, &ed.identity).is_some_and(|idx| {
                let line = &self.store.p["lines"][idx];
                s(&line["tag"]) != ed.tag.trim()
                    || s(&line["start"]) != ed.start.trim()
                    || s(&line["end"]) != ed.end.trim()
            })
    }
    pub(crate) fn endpoints(&mut self) -> Result<()> {
        let ed = &self.editor;
        if ed.identity.is_empty() {
            return Ok(());
        }
        let Some(i) = find_line(&self.store.p, &ed.identity) else {
            return Ok(());
        };
        let line = &self.store.p["lines"][i];
        let rename = txt(&line["tag"]) != ed.tag.trim();
        if rename || txt(&line["start"]) != ed.start.trim() || txt(&line["end"]) != ed.end.trim() {
            if let Err(error) = self.store.edit(|p| {
                if rename {
                    tc_mto::amend(p, &ed.identity, &ed.tag)?;
                    for item in p["lines"][i]["items"]
                        .as_array_mut()
                        .ok_or("管段材料无效")?
                    {
                        item["fitChecked"] = json!(false);
                    }
                }
                p["lines"][i]["start"] = json!(ed.start.trim());
                p["lines"][i]["end"] = json!(ed.end.trim());
                Ok(())
            }) {
                self.editor.side_hidden = false;
                return Err(format!(
                    "管段信息未提交。{error}。请修正输入或点侧栏的“还原”。"
                ));
            }
            self.editor.tag = txt(&self.store.p["lines"][i]["tag"]);
            self.entry.invalidate();
        }
        Ok(())
    }
    pub(crate) fn commit_inputs(&mut self) -> Result<()> {
        if let Some(e) = self.entry.flush() {
            self.apply_grid_event(e)?
        }
        if self.view == "entry" {
            self.endpoints()?
        }
        Ok(())
    }
    pub(crate) fn apply_grid_event(&mut self, e: V) -> Result<()> {
        match s(&e["kind"]) {
            "edit" => {
                self.store
                    .cell(s(&e["id"]), s(&e["field"]), s(&e["value"]))?;
                self.entry.invalidate();
            }
            "select" | "detail" => {
                if let Err(error) = self.endpoints() {
                    self.entry.select(&self.editor.row_key, false);
                    self.editor.focus_search = false;
                    return Err(error);
                }
                self.sync_row();
                if e["kind"] == "detail" {
                    self.commands.push("item".into())
                }
            }
            _ => {}
        }
        Ok(())
    }
    pub(crate) fn refresh_table(&mut self, keep: bool) {
        if matches!(self.view.as_str(), "entry" | "home") {
            return;
        }
        let table = tables::make(&self.view, &self.store.p, &self.store.report);
        self.browser.display(table, self.store.rev, keep);
    }
    pub(crate) fn after_edit(&mut self) {
        self.entry.invalidate();
        if locate_item(&self.store.p, self.entry.selected()).is_none() {
            self.entry.select(&first_item(&self.store.p), false)
        }
        self.editor.identity.clear();
        self.sync_row();
        self.refresh_table(true);
    }
    pub(crate) fn go(&mut self, page: &str) {
        let prev = std::mem::replace(&mut self.view, page.into());
        self.editor.data_table.clear();
        if page == "entry" {
            self.entry.invalidate();
            self.editor.identity.clear();
            self.sync_row();
            if self.editor.current_line.is_empty() {
                self.position(&first_item(&self.store.p), false)
            }
            if prev != "entry" {
                let selected = self.entry.selected().to_owned();
                self.entry.select(&selected, false)
            }
        } else {
            self.refresh_table(false)
        }
    }
    pub(crate) fn jump_to_line(&mut self, line_id: &str, item: &str) -> Result<()> {
        let i = find_line(&self.store.p, line_id).ok_or("本工程没有对应管段")?;
        let row = &self.store.p["lines"][i];
        let id = if arr(&row["items"]).iter().any(|x| x["id"] == item) {
            item.into()
        } else {
            txt(&row["items"][0]["id"])
        };
        self.go("entry");
        self.position(&id, false);
        Ok(())
    }
    pub(crate) fn toast(&mut self, text: impl Into<String>) {
        self.status = Some((text.into(), false, Instant::now()))
    }
    pub(crate) fn fail(&mut self, text: impl Into<String>) {
        let msg = text.into();
        self.recent_error = Some(msg.clone());
        if let Some(form) = &mut self.modal {
            form.error = msg.clone()
        }
        self.status = Some((msg, true, Instant::now()))
    }
    pub(crate) fn enqueue(&mut self, id: &str) {
        self.commands.push(id.into())
    }
    pub(crate) fn start_job(
        &mut self,
        name: &str,
        work: impl FnOnce() -> Result<LoadResult> + Send + 'static,
    ) -> Result<()> {
        if self.job.is_some() {
            return Err("已有文件任务正在进行，请稍后重试".into());
        }
        let (tx, rx) = mpsc::channel();
        self.job = Some(Running {
            label: name.into(),
            receiver: rx,
        });
        std::thread::spawn(move || {
            let _ = tx.send(work());
        });
        Ok(())
    }
    fn poll(&mut self, ctx: &Context) {
        if self.store.tick() {
            self.entry.invalidate();
            self.refresh_table(true)
        }
        if self.store.busy() && self.store.fault.is_none() && self.store.calc_error.is_none() {
            ctx.request_repaint_after(Duration::from_millis(54))
        }
        self.prefs.tick(ctx);
        if self.job.is_some() {
            ctx.request_repaint_after(Duration::from_millis(85))
        }
        if let Some(job) = &self.job {
            match job.receiver.try_recv() {
                Ok(out) => {
                    self.job = None;
                    if let Err(e) = out.and_then(|v| {
                        if !matches!(&v, LoadResult::Message(_)) {
                            self.commit_inputs()?;
                            self.store.refresh()?;
                        }
                        self.job_done(v)
                    }) {
                        self.fail(e)
                    }
                }
                Err(TryRecvError::Disconnected) => {
                    self.job = None;
                    self.fail("文件处理意外中断，未写入工程")
                }
                _ => {}
            }
        }
        if let Some((_, error, time)) = &self.status {
            let limit = Duration::from_secs(if *error { 10 } else { 5 });
            if time.elapsed() >= limit {
                self.status = None
            } else {
                ctx.request_repaint_after(limit.saturating_sub(time.elapsed()))
            }
        }
        let title = format!(
            "{}{}  ·  统材助手 {}{}",
            if flag(&self.store.p["sample"]) {
                "[演示] "
            } else {
                ""
            },
            s(&self.store.p["name"]),
            VERSION,
            if self.store.changed() { "  *" } else { "" }
        );
        if self.last_title != title {
            self.last_title = title.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title))
        }
    }
    fn close(&mut self, ctx: &Context, action: Option<ExitTask>) -> Result<()> {
        if self.job.is_some() {
            return Err("文件任务尚未完成，请在完成后再退出。".into());
        }
        self.commit_inputs()?;
        self.store.flush(false)?;
        if !self.test {
            *self.exit_plan.lock().map_err(|_| "更新状态不可用")? =
                action.or_else(|| self.prefs.next_exit())
        }
        self.studio.leave();
        self.safe_close = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        Ok(())
    }
    fn keys(&mut self, ctx: &Context) {
        if self.modal.is_some() {
            return;
        }
        if self.studio.visible {
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                self.studio.leave();
                self.after_edit();
            }
            return;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::Comma)) {
            self.enqueue("settings");
            return;
        }
        if self.prefs.visible {
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                self.prefs.back()
            }
            return;
        }
        for (key, op) in [
            (Key::S, "save"),
            (Key::F, "focus-search"),
            (Key::O, "open"),
            (Key::N, "new"),
            (Key::Z, "undo"),
            (Key::Y, "redo"),
        ] {
            if matches!(key, Key::Z | Key::Y) && ctx.wants_keyboard_input() {
                continue;
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, key)) {
                self.enqueue(op);
                return;
            }
        }
        if !ctx.wants_keyboard_input() && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F1))
        {
            self.enqueue("help")
        }
    }
    fn bar(&mut self, ui: &mut Ui) {
        ui.horizontal_centered(|ui| {
            logo(ui, 32.);
            ui.label(label("统材助手", 19., DEEP).strong());
            ui.add_space(9.);
            ui.separator();
            ui.add_space(8.);
            if flag(&self.store.p["sample"]) {
                pill(ui, "演示", true)
            }
            let name = txt(&self.store.p["name"]);
            if ui
                .add_sized(
                    [
                        ui.available_width()
                            .min(273.)
                            .min((name.chars().count() * 15 + 40) as f32),
                        30.,
                    ],
                    egui::Button::new(label(format!("{name}  ▼"), 14., DEEP))
                        .frame(false)
                        .truncate(),
                )
                .on_hover_text("切换工程　Ctrl+O")
                .clicked()
            {
                self.enqueue("open")
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if quiet(
                    ui,
                    if self.prefs.badge() {
                        "设置  ●"
                    } else {
                        "设置"
                    },
                )
                .on_hover_text("常规、关于和更新内容　Ctrl+,")
                .clicked()
                {
                    self.enqueue("settings")
                }
                if ui
                    .add(
                        egui::Button::new(label("智能复核", 13.5, DEEP))
                            .min_size(vec2(81., 29.))
                            .fill(WARM)
                            .stroke(egui::Stroke::new(
                                1_f32,
                                egui::Color32::from_rgb(236, 190, 113),
                            ))
                            .corner_radius(5),
                    )
                    .on_hover_text("WorkbenchKit · 选区核对、AI 问答和 MCP 接入")
                    .clicked()
                {
                    self.enqueue("workbench")
                }
                if quiet(ui, "CAD 交接")
                    .on_hover_text("活动图纸取号、图中定位、单表和整套出图")
                    .clicked()
                {
                    self.enqueue("cad-center")
                }
                if primary(ui, "导出表格").clicked() {
                    self.enqueue("excel")
                }
                if quiet(ui, "保存")
                    .on_hover_text("保存工程　Ctrl+S")
                    .clicked()
                {
                    self.enqueue("save")
                }
                ui.separator();
                if ui
                    .add_enabled(
                        self.store.can_redo(),
                        egui::Button::new("重做").frame(false),
                    )
                    .clicked()
                {
                    self.enqueue("redo")
                }
                if ui
                    .add_enabled(
                        self.store.can_undo(),
                        egui::Button::new("撤销").frame(false),
                    )
                    .clicked()
                {
                    self.enqueue("undo")
                }
                if ui.available_width() > 95. && action(ui, "新建工程").clicked() {
                    self.enqueue("new")
                }
            });
        });
    }
    fn menus(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.x = 1.;
        let narrow = ui.available_width() < 1150.;
        ui.spacing_mut().button_padding = vec2(if narrow { 4. } else { 7. }, 5.);
        egui::MenuBar::new()
            .style(move |s: &mut egui::Style| {
                s.spacing.button_padding = vec2(if narrow { 4. } else { 9. }, 4.);
                s.visuals.widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
                s.visuals.widgets.inactive.bg_stroke = egui::Stroke::NONE;
            })
            .ui(ui, |ui| {
                for (heading, items) in MENUS.iter() {
                    ui.menu_button(
                        label(heading, if narrow { 12.5 } else { 13.5 }, DEEP),
                        |ui| {
                            ui.spacing_mut().item_spacing = vec2(5., 3.);
                            for (id, text) in items {
                                let active = self.view == *id;
                                let shortcut = match id.as_str() {
                                    "new" => "Ctrl+N",
                                    "open" => "Ctrl+O",
                                    "save" => "Ctrl+S",
                                    "help" => "F1",
                                    "undo" => "Ctrl+Z",
                                    "redo" => "Ctrl+Y",
                                    _ => "",
                                };
                                let evidence = s(&PROOF[id][0]);
                                let marker = if shortcut.is_empty() {
                                    match evidence {
                                        "新增" => "扩展",
                                        "推定" => "推定",
                                        _ => "",
                                    }
                                } else {
                                    shortcut
                                };
                                let b = egui::Button::new(label(
                                    text,
                                    14.,
                                    if active { BLUE } else { INK },
                                ))
                                .shortcut_text(marker)
                                .selected(active)
                                .min_size(vec2(212., 27.));
                                if ui.add(b).on_hover_text(s(&PROOF[id][3])).clicked() {
                                    ui.close();
                                    self.enqueue(id)
                                }
                            }
                        },
                    );
                }
            });
    }
    fn footer(&mut self, ui: &mut Ui) {
        ui.horizontal_centered(|ui| {
            let r = &self.store.report;
            let draft = arr(&r["held"]).len();
            let issues = arr(&r["issues"]).len();
            let line = if self.view == "entry" {
                format!("第 {} / {} 行", self.editor.row, self.editor.count)
            } else {
                format!("{} 条记录", self.browser.shown.len())
            };
            ui.label(label(line, 12.5, DEEP));
            ui.separator();
            ui.label(label(
                format!(
                    "管段 {}　总表 {}",
                    arr(&self.store.p["lines"]).len(),
                    arr(&r["totals"]).len()
                ),
                12.5,
                MUTED,
            ));
            let name = txt(&self.store.p["db"]["name"]);
            if ui
                .add(
                    egui::Button::new(label(name, 12., BLUE))
                        .frame(false)
                        .truncate(),
                )
                .on_hover_text("查看库表引用与多规格")
                .clicked()
            {
                self.enqueue("lib-report")
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let bad = self.store.fault.is_some() || self.store.calc_error.is_some();
                let hint = self
                    .store
                    .fault
                    .clone()
                    .or_else(|| self.store.calc_error.clone())
                    .unwrap_or_else(|| "保存工程　Ctrl+S".into());
                if ui
                    .add(
                        egui::Button::new(label(
                            if self.has_endpoint_draft() {
                                "管段信息待提交"
                            } else {
                                self.store.status()
                            },
                            12.,
                            if bad { ERROR } else { OK },
                        ))
                        .frame(false),
                    )
                    .on_hover_text(hint)
                    .clicked()
                {
                    self.enqueue("save")
                }
                for (id, caption) in [
                    ("issues", format!("数据检查  {issues}")),
                    ("pending", format!("待补  {draft}")),
                    ("track", "逐管追溯".into()),
                    ("proof", "菜单依据".into()),
                ] {
                    let c = if (id == "pending" && draft > 0) || (id == "issues" && issues > 0) {
                        AMBER
                    } else {
                        BLUE
                    };
                    if ui
                        .add(egui::Button::new(label(caption, 12.5, c)).frame(false))
                        .clicked()
                    {
                        self.enqueue(id)
                    }
                }
                if let Some(work) = &self.job {
                    ui.spinner();
                    ui.label(label(&work.label, 12., BLUE));
                }
            });
        });
    }
    pub fn show(&mut self, ctx: &Context) {
        if self.safe_close {
            return;
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            if let Err(e) = self.close(ctx, None) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.fail(e)
            } else {
                return;
            }
        }
        self.poll(ctx);
        if let Err(e) = self.handle_drop(ctx) {
            self.fail(e)
        }
        if !self.started {
            self.started = true;
            if let Some(e) = self.demo_notice.take() {
                self.fail(e)
            }
        }
        self.keys(ctx);
        if self.studio.visible {
            let next = egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(BG))
                .show(ctx, |ui| self.studio.ui(ui, &mut self.store))
                .inner;
            if !self.studio.visible {
                self.after_edit();
                if let Some(id) = next
                    && let Err(e) = self.jump_to_line(&id, "")
                {
                    self.fail(e)
                }
            }
        } else if self.prefs.visible {
            let task = egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(BG))
                .show(ctx, |ui| self.prefs.ui(ui))
                .inner;
            if let Some(task) = task
                && let Err(e) = self.close(ctx, Some(task))
            {
                self.fail(e)
            }
        } else {
            let classic = self.prefs.classic();
            let short = ctx.screen_rect().height() < 715.;
            let bg = if classic {
                egui::Color32::from_rgb(223, 230, 242)
            } else {
                PAPER
            };
            egui::TopBottomPanel::top("project-header")
                .exact_height(if short { 41. } else { 49. })
                .frame(
                    egui::Frame::new()
                        .inner_margin(egui::Margin::symmetric(14, 1))
                        .fill(bg),
                )
                .show(ctx, |ui| self.bar(ui));
            egui::TopBottomPanel::top("business-menus")
                .exact_height(33.)
                .frame(
                    egui::Frame::new()
                        .inner_margin(egui::Margin::symmetric(9, 2))
                        .fill(if classic {
                            PAPER
                        } else {
                            egui::Color32::from_rgb(233, 238, 248)
                        }),
                )
                .show(ctx, |ui| self.menus(ui));
            egui::TopBottomPanel::bottom("status")
                .exact_height(31.)
                .frame(
                    egui::Frame::new()
                        .inner_margin(egui::Margin::symmetric(12, 0))
                        .fill(bg),
                )
                .show(ctx, |ui| self.footer(ui));
            egui::CentralPanel::default()
                .frame(
                    egui::Frame::new()
                        .inner_margin(egui::Margin::symmetric(11, 7))
                        .fill(if classic {
                            egui::Color32::from_rgb(215, 225, 241)
                        } else {
                            BG
                        }),
                )
                .show(ctx, |ui| {
                    if self.view == "entry" {
                        self.entry_ui(ui)
                    } else if self.view == "home" {
                        self.home_ui(ui)
                    } else {
                        self.records_ui(ui)
                    }
                });
        }
        if self.modal.is_none() {
            for cmd in std::mem::take(&mut self.commands) {
                let result = if cmd == "exit" {
                    self.close(ctx, None)
                } else {
                    self.dispatch(&cmd)
                };
                if let Err(e) = result {
                    self.fail(e);
                    break;
                }
                if self.modal.is_some() {
                    break;
                }
            }
        } else {
            self.commands.clear()
        }
        if let Some(mut dialog) = self.modal.take() {
            let choice = dialog.ui(ctx, &self.store.p, &self.catalog);
            if choice.is_empty() {
                self.modal = Some(dialog)
            } else if choice != "cancel" {
                match self.submit(&mut dialog, &choice) {
                    Ok(keep) => {
                        if keep && self.modal.is_none() {
                            self.modal = Some(dialog)
                        }
                    }
                    Err(e) => {
                        dialog.error = e;
                        self.modal = Some(dialog)
                    }
                }
            }
        }
        if !self.commands.is_empty() {
            ctx.request_repaint();
        }
        if let Some((t, error, _)) = &self.status {
            egui::Area::new("feedback".into())
                .order(egui::Order::Foreground)
                .anchor(egui::Align2::RIGHT_BOTTOM, vec2(-17., -38.))
                .show(ctx, |ui| {
                    card()
                        .fill(if *error { WARM } else { PAPER })
                        .show(ui, |ui| {
                            ui.set_max_width(470.);
                            ui.label(label(
                                t.chars().take(190).collect::<String>(),
                                13.,
                                if *error { ERROR } else { DEEP },
                            ));
                        });
                });
        }
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        crate::verify::fit_viewport(ctx, self.test);
        self.show(ctx);
        if let Some(mut qa) = self.verify.take() {
            qa.drive(self, ctx);
            self.verify = Some(qa)
        }
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.studio.shutdown();
        if !self.safe_close {
            let _ = self.commit_inputs();
            let _ = self.store.flush(false);
        }
    }
}
