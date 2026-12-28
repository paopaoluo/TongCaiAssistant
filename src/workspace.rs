use crate::{app::App, forms, model::*, tables, theme::*};
use egui::{Align, Key, Layout, Ui, vec2};
#[cfg(test)]
#[path = "workspace_input_tests.rs"]
mod input_tests;

fn two(ui: &mut Ui, left: &str, right: &str) -> (bool, bool) {
    let w = (ui.available_width() - 7.) / 2.;
    let h = ui.spacing().interact_size.y;
    let mut clicked = (false, false);
    ui.horizontal(|ui| {
        clicked.0 = ui
            .add_sized(
                [w, h],
                egui::Button::new(label(left, 13., DEEP))
                    .fill(PAPER)
                    .stroke(egui::Stroke::new(1_f32, LINE)),
            )
            .clicked();
        clicked.1 = ui
            .add_sized(
                [w, h],
                egui::Button::new(label(
                    right,
                    13.,
                    if right.contains("删除") {
                        ERROR
                    } else {
                        DEEP
                    },
                ))
                .fill(PAPER)
                .stroke(egui::Stroke::new(1_f32, LINE)),
            )
            .clicked();
    });
    clicked
}
fn line_field(
    ui: &mut Ui,
    id: egui::Id,
    name: &str,
    text: &mut String,
    input: &mut tc_grid::ImeDraft,
) -> egui::Response {
    ui.horizontal(|ui| {
        ui.add_sized([44., 23.], egui::Label::new(label(name, 13., MUTED)));
        ui.add_sized([ui.available_width(), 26.], |ui: &mut Ui| {
            input.show(ui, id, egui::TextEdit::singleline(text).char_limit(240))
        })
    })
    .inner
}
fn group(ui: &mut Ui, name: &str) {
    ui.add_space(1.);
    ui.horizontal(|ui| {
        ui.label(label(name, 13., BLUE).strong());
        ui.add_space(3.);
        let r = ui.available_rect_before_wrap();
        ui.painter()
            .hline(r.x_range(), r.top() + 10., egui::Stroke::new(1_f32, LINE));
    });
}
impl App {
    pub(crate) fn home_ui(&mut self, ui: &mut Ui) {
        ui.add_space((ui.available_height() * 0.19).max(20.));
        ui.vertical_centered(|ui| {
            logo(ui, 54.);
            ui.label(label(txt(&self.store.p["name"]), 24., DEEP).strong());
            ui.label(label(
                "选择管段来源，维护项目材料库，或继续已有工作。",
                14.,
                MUTED,
            ));
            ui.add_space(24.);
            ui.allocate_ui_with_layout(
                vec2(636., 95.),
                Layout::left_to_right(Align::Center),
                |ui| {
                    for (id, name, tip) in [
                        ("import", "导入管号", "CAD 图纸、文本和清单"),
                        ("entry", "管段录入", "逐管录量、查看配套"),
                        ("open", "打开工程", "本地工程与上一存档"),
                    ] {
                        let response = ui.add_sized(
                            [204., 80.],
                            egui::Button::new(label(format!("{name}\n{tip}"), 15., DEEP))
                                .corner_radius(8),
                        );
                        if response.clicked() {
                            self.enqueue(id)
                        }
                    }
                },
            );
        });
    }
    fn search_bar(&mut self, ui: &mut Ui, entry: bool) {
        let w = if entry {
            (ui.available_width() - 146.).clamp(146., 246.)
        } else {
            if ui.available_width() < 810. {
                210.
            } else {
                265.
            }
        };
        let query = if entry {
            &mut self.editor.search
        } else {
            &mut self.browser.query
        };
        let edit = ui.add_sized(
            [w, 28.],
            egui::TextEdit::singleline(query)
                .hint_text(if entry {
                    "管号或材料　Ctrl+F"
                } else {
                    "筛选当前表　Ctrl+F"
                })
                .char_limit(120)
                .id_salt(("search", &self.view)),
        );
        if self.editor.focus_search {
            edit.request_focus();
            self.editor.focus_search = false
        }
        if entry && edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            self.enqueue(if ui.input(|i| i.modifiers.shift) {
                "find-prev"
            } else {
                "find-next"
            });
            edit.request_focus();
        }
        if entry {
            if quiet(ui, "上一项").clicked() {
                self.enqueue("find-prev")
            }
            if quiet(ui, "下一项").clicked() {
                self.enqueue("find-next")
            }
        } else if quiet(ui, "清除").clicked() {
            self.browser.query.clear();
            self.browser.table_name.clear();
        }
    }
    pub(crate) fn entry_ui(&mut self, ui: &mut Ui) {
        let compact = self.prefs.compact();
        let classic = self.prefs.classic();
        let tight = ui.available_width() < 1120.;
        let small = ui.available_height() < 560.;
        ui.spacing_mut().item_spacing.y = if small { 4. } else { 7. };
        ui.horizontal(|ui| {
            ui.label(label("管段材料录入", 17., DEEP).strong());
            ui.separator();
            let tag = &self.editor.tag;
            if !tag.is_empty() {
                truncate(ui, tag, if tight { 143. } else { 212. }, 13., BLUE);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if quiet(
                    ui,
                    if self.editor.side_hidden {
                        "显示侧栏"
                    } else {
                        "隐藏侧栏"
                    },
                )
                .clicked()
                {
                    self.editor.side_hidden = !self.editor.side_hidden;
                }
                if quiet(
                    ui,
                    if self.editor.folded {
                        "展开工具"
                    } else {
                        "收起工具"
                    },
                )
                .clicked()
                {
                    self.editor.folded = !self.editor.folded;
                }
                ui.allocate_ui_with_layout(
                    vec2(if tight { 312. } else { 392. }, 28.),
                    Layout::left_to_right(Align::Center),
                    |ui| self.search_bar(ui, true),
                );
            });
        });
        let area = ui.available_size();
        let side = if self.editor.side_hidden {
            0.
        } else if tight {
            246.
        } else {
            274.
        };
        let w = (area.x - side - if side > 0. { 10. } else { 0. }).max(390.);
        let body = if self.editor.folded {
            area.y
        } else {
            (area.y - if small { 84. } else { 105. }).max(155.)
        };
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(vec2(w, area.y), Layout::top_down(Align::Min), |ui| {
                ui.set_max_width(w);
                ui.set_max_height(area.y);
                ui.allocate_ui_with_layout(vec2(w, body), Layout::top_down(Align::Min), |ui| {
                    ui.set_max_size(vec2(w, body));
                    if arr(&self.store.p["lines"]).is_empty() {
                        egui::Frame::new()
                            .fill(PAPER)
                            .stroke(egui::Stroke::new(1_f32, LINE))
                            .corner_radius(7)
                            .show(ui, |ui| {
                                ui.set_min_size(vec2(w - 3., body - 3.));
                                ui.add_space(body * 0.24);
                                ui.vertical_centered(|ui| {
                                    ui.label(label("尚未录入管段", 19., DEEP));
                                    ui.label(label("先导入管号，再维护物料和等级。", 14., MUTED));
                                    if primary(ui, "读入管号").clicked() {
                                        self.enqueue("import")
                                    }
                                    if action(ui, "手动新增一条").clicked() {
                                        self.enqueue("new-line")
                                    }
                                });
                            });
                    } else {
                        let events = self.entry.show(
                            ui,
                            &self.store.p,
                            &self.store.report,
                            compact,
                            classic,
                        );
                        for e in events {
                            if let Err(err) = self.apply_grid_event(e) {
                                self.fail(err)
                            }
                        }
                    }
                });
                if !self.editor.folded {
                    ui.add_space(1.);
                    egui::Frame::new()
                        .fill(PAPER)
                        .inner_margin(egui::Margin::symmetric(9, if small { 4 } else { 7 }))
                        .stroke(egui::Stroke::new(1_f32, LINE))
                        .corner_radius(6)
                        .show(ui, |ui| {
                            ui.set_width((w - 20.).max(300.));
                            ui.spacing_mut().item_spacing = vec2(6., if small { 3. } else { 7. });
                            ui.horizontal(|ui| {
                                ui.label(label("快捷插入", 13., DEEP).strong());
                                let opts = forms::category_choices();
                                let mut id = opts[self.editor.quick_kind].0.clone();
                                if forms::combo(ui, "quick-cat", &mut id, &opts, 99.) {
                                    self.editor.quick_kind =
                                        opts.iter().position(|x| x.0 == id).unwrap_or(1);
                                    self.editor.quick_name.clear();
                                    self.editor.quick_spec.clear();
                                    self.editor.quick_qty.clear();
                                }
                                let name = ((ui.available_width() - 157.) * 0.49).max(100.);
                                ui.add_sized(
                                    [name, 27.],
                                    egui::TextEdit::singleline(&mut self.editor.quick_name)
                                        .hint_text("名称 · 留空查库"),
                                );
                                ui.add_sized(
                                    [name, 27.],
                                    egui::TextEdit::singleline(&mut self.editor.quick_spec)
                                        .id_salt(("quick-spec", &id))
                                        .hint_text(match crate::logic::quick_field(&id) {
                                            "material" => "管道材料",
                                            "pn" => "法兰 PN",
                                            _ => "规格或型号",
                                        }),
                                );
                                ui.add_sized(
                                    [60., 27.],
                                    egui::TextEdit::singleline(&mut self.editor.quick_qty)
                                        .hint_text("数量"),
                                );
                                if primary(ui, "插入").clicked() {
                                    self.enqueue("quick")
                                }
                            });
                            ui.horizontal(|ui| {
                                for (id, name) in [
                                    ("find-fields", "组合查找"),
                                    ("bulk", "批量插入"),
                                    ("replace", "批量替换"),
                                    ("advanced", "高级替换"),
                                    ("copy-line", "复制整管"),
                                    ("find-first", "第一行"),
                                    ("find-last", "最后一行"),
                                ] {
                                    if quiet(ui, name).clicked() {
                                        self.enqueue(id)
                                    }
                                }
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if action(ui, "录入帮助").clicked() {
                                        self.enqueue("help")
                                    }
                                });
                            });
                        });
                }
            });
            if side > 0. {
                ui.add_space(1.);
                ui.allocate_ui_with_layout(
                    vec2(side - 3., area.y),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_max_size(vec2(side - 3., area.y));
                        egui::Frame::new()
                            .inner_margin(egui::Margin::symmetric(11, 10))
                            .fill(PAPER)
                            .stroke(egui::Stroke::new(1_f32, LINE))
                            .corner_radius(7)
                            .show(ui, |ui| {
                                ui.set_min_height((area.y - 23.).max(140.));
                                ui.set_width(side - 28.);
                                egui::ScrollArea::vertical()
                                    .id_salt("entry-ops")
                                    .auto_shrink([false, false])
                                    .max_height((area.y - 22.).max(120.))
                                    .show(ui, |ui| self.entry_side(ui, small));
                            });
                    },
                );
            }
        });
    }
    fn entry_side(&mut self, ui: &mut Ui, small: bool) {
        ui.spacing_mut().item_spacing = vec2(6., if small { 4. } else { 7. });
        ui.spacing_mut().interact_size.y = if small { 24. } else { 27. };
        // Scope text history to a project and line, independently of the visible
        // controls or the selected material row within this line.
        let scope = egui::Id::new((
            "tc-entry-line",
            s(&self.store.p["id"]),
            &self.editor.identity,
        ));
        let draft = self.has_endpoint_draft();
        let mut reset = false;
        let mut resetting = false;
        ui.horizontal(|ui| {
            if draft {
                ui.label(label("管段待提交", 13., AMBER).strong());
                let revert =
                    action(ui, "还原").on_hover_text("放弃当前管号、起点和终点的未提交修改");
                reset = revert.clicked();
                resetting = revert.is_pointer_button_down_on();
            } else {
                ui.label(label("当前管段", 15., DEEP).strong());
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if action(ui, "新增管号").clicked() {
                    self.enqueue("new-line")
                };
            });
        });
        let ed = &mut self.editor;
        let composing =
            ed.tag_input.composing() || ed.start_input.composing() || ed.end_input.composing();
        let tag = ui.add_sized([ui.available_width(), 28.], |ui: &mut Ui| {
            let edit = egui::TextEdit::singleline(&mut ed.tag)
                .hint_text("管段编号")
                .char_limit(356);
            ed.tag_input.show(ui, scope.with("tag"), edit)
        });
        let start = line_field(
            ui,
            scope.with("start"),
            "起点",
            &mut ed.start,
            &mut ed.start_input,
        );
        let end = line_field(
            ui,
            scope.with("end"),
            "终点",
            &mut ed.end,
            &mut ed.end_input,
        );
        let endpoint_done = start.lost_focus() || end.lost_focus();
        if reset
            || (!composing
                && (tag.lost_focus() || endpoint_done)
                && ui.input(|i| i.key_pressed(Key::Escape)))
        {
            ed.identity.clear();
            self.sync_row();
        } else if tag.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            self.enqueue("rename-line");
        } else if !resetting
            && endpoint_done
            && let Err(e) = self.endpoints()
        {
            self.fail(e)
        }
        let (a, b) = two(ui, "修改管号", "管号清单");
        if a {
            self.enqueue("rename-line")
        }
        if b {
            self.enqueue("lines")
        }
        group(ui, "材料行");
        for [(l, a), (r, b)] in [
            [("复制本行", "duplicate"), ("插入空行", "blank")],
            [("复制到…", "copy"), ("粘贴插入", "paste")],
            [("撤销", "undo"), ("删除本行", "delete")],
        ] {
            let (x, y) = two(ui, l, r);
            if x {
                self.enqueue(a)
            }
            if y {
                self.enqueue(b)
            }
        }
        ui.horizontal(|ui| {
            if ui
                .add_sized(
                    [ui.available_width() * 0.55, 29.],
                    egui::Button::new(label("材料与配套", 14., PAPER)).fill(BLUE),
                )
                .clicked()
            {
                self.enqueue("item")
            }
            if ui
                .add_sized(
                    [ui.available_width(), 29.],
                    egui::Button::new(label("分材料表", 13., BLUE))
                        .fill(SOFT)
                        .stroke(egui::Stroke::new(1_f32, LINE)),
                )
                .clicked()
            {
                self.enqueue("parts")
            }
        });
        group(ui, "核算与追溯");
        let (a, b) = two(ui, "法兰配套", "逐管追溯");
        if a {
            self.enqueue("fits")
        }
        if b {
            self.enqueue("track")
        }
        let (a, b) = two(ui, "数据检查", "总材料表");
        if a {
            self.enqueue("issues")
        }
        if b {
            self.enqueue("total")
        }
        if !self.editor.current_line.is_empty() {
            let current = &self.store.report["resolved"][self.entry.selected()];
            let qty = &self.store.report["byLine"][&self.editor.current_line];
            if current.is_object() {
                ui.separator();
                ui.label(label(
                    format!(
                        "{}　DN{}　{} 项待核",
                        s(&current["grade"]),
                        txt(&current["dn"]),
                        arr(&qty["issues"]).len()
                    ),
                    13.,
                    BLUE,
                ));
                ui.label(label(
                    format!("{}　{}", txt(&current["name"]), txt(&current["spec"])),
                    13.,
                    DEEP,
                ));
                if !s(&current["ref"]).is_empty() {
                    ui.label(label(txt(&current["ref"]), 12., MUTED));
                }
            }
        }
        group(ui, "图纸衔接");
        let (cad, find) = two(ui, "读取 CAD 选区", "图中定位");
        if cad {
            self.enqueue("cad-selection")
        }
        if find {
            self.enqueue("cad-locate")
        }
        group(ui, "批量操作");
        ui.horizontal(|ui| {
            forms::combo(
                ui,
                "sort-by",
                &mut self.editor.sort,
                &forms::choices(&[
                    ("seq", "管道序号"),
                    ("media", "物料代号"),
                    ("grade", "管道等级"),
                ]),
                122.,
            );
            if quiet(ui, "排序").clicked() {
                self.enqueue("sort")
            }
        });
        let (a, b) = two(ui, "录入进度", "范围删除");
        if a {
            self.enqueue("progress")
        }
        if b {
            self.enqueue("delete-range")
        }
    }
    pub(crate) fn records_ui(&mut self, ui: &mut Ui) {
        // A single-line filter releases focus on Enter. The same key must not
        // simultaneously open the selected record in this frame.
        let keyboard_in_use = ui.ctx().wants_keyboard_input();
        let k = self.view.clone();
        let page = k.as_str();
        let lib = LIBRARIES.contains(&page);
        let aux = AUX.contains(&page);
        let r = &self.store.report;
        let note=match page{
   "archive" if !r["archive"].is_object()=>"没有旧表记录。请从文件菜单导入一个 DBF 工程。".into(),
   "archive"=>{let a=&r["archive"];format!("取数阶段　{}　　底稿量不同 {}　·　最终缺行 {}　·　端点差异 {}　·　代号差异 {}　·　可比直接项 {}/{}",txt(&self.store.p["legacy"]["title"]),arr(&a["baseChanges"]).len(),arr(&a["missing"]).len(),txt(&a["endpointConflicts"]),txt(&a["pressureConflicts"]),txt(&a["sameTotals"]),arr(&a["totals"]).len())}
   "factors"=>format!("系数范围 1.000–1.100。按原名称与材质组合暂存，整批应用。　{} 项未应用",self.store.p["factorDraft"].as_object().map_or(0,|o|o.len())),
   "features"=>"隐藏只影响特性表显示，不改变计算工况。空白代号不代表已判为非压力管道。".into(),
   "equipment"=>"尺寸 mm，封头面积按单台填写。重复位号暂停计量。保护面积留空按展开面积算，填 0 不计。".into(),
   "parts"|"total"=>format!("{}　·　不含 {} 条待补记录。双击编辑选中行，查看来源可逐管核实。",if self.store.p["grouping"]=="visible"{"按六字段试算"}else{"严格分组合计"},arr(&r["held"]).len()),
   "fits"=>"配套基数优先采用手填副数，自动试算应核对计量口径；表定栓数和母数分别计算。".into(),
   "pending"=>"列出已录入但不符合计量条件的材料。未填数量请看数据检查。".into(),
   "issues"=>"错误或缺失项应优先核实。未填数量与明确填零分开记录。".into(),
   "lib-report"=>format!("{}　·　{} 个等级，{} 条管规格，{} 条紧固件。这里列出缺表及多规格口径。",txt(&self.store.p["db"]["name"]),arr(&self.store.p["db"]["grades"]).len(),arr(&self.store.p["db"]["pipes"]).len(),arr(&self.store.p["db"]["bolts"]).len()),
   _ if aux&&arr(&r["stale"]).iter().any(|m|m==page)=>"来源已变，原自动行已退出汇总。刷新后可查看计算依据。".into(),
   _ if aux=>"手工补项刷新后保留。直接修改的自动行会在再次计算时替换。".into(),
   _ if lib=>"只改当前项目库，可从自有 DBF、CSV、XLSX 导入。双击查看或编辑。".into(),
   _=>"".into()
  };
        ui.horizontal(|ui| {
            ui.label(label(tables::title(page), 17., DEEP).strong());
            pill(ui, &format!("{} 行", self.browser.shown.len()), false);
            self.search_bar(ui, false);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if action(ui, "返回录入").clicked() {
                    self.enqueue("entry")
                }
                if quiet(ui, "末行").clicked() {
                    self.browser.go(usize::MAX)
                }
                if quiet(ui, "首行").clicked() {
                    self.browser.go(0)
                }
            });
        });
        if tables::pub_table(page) && !self.browser.table_name.is_empty() {
            ui.label(label(
                format!("当前表　{}", self.browser.table_name),
                13.,
                BLUE,
            ));
        }
        if !note.is_empty() {
            ui.label(label(
                &note,
                13.,
                if note.starts_with("来源已") {
                    AMBER
                } else {
                    MUTED
                },
            ));
        }
        let edit = lib
            || aux
            || matches!(
                page,
                "lines" | "parts" | "total" | "equipment" | "features" | "factors"
            );
        let mut actions = vec![];
        if edit {
            actions.push(("edit-record", "编辑当前行"))
        }
        if edit && !matches!(page, "features" | "factors") {
            actions.extend([("add-record", "新增"), ("drop-record", "删除")]);
        }
        if matches!(
            page,
            "lines" | "parts" | "features" | "issues" | "pending" | "fits" | "archive" | "total"
        ) {
            actions.push(("trace", "查看来源"))
        }
        if matches!(
            page,
            "pending" | "fits" | "issues" | "archive" | "features" | "lines"
        ) {
            actions.push(("locate", "定位记录"))
        }
        if matches!(page, "parts" | "total" | "fits") {
            actions.push((
                "reset-record",
                if page == "fits" {
                    "恢复本组配套"
                } else {
                    "恢复计算值"
                },
            ))
        }
        if lib || aux || page == "equipment" {
            actions.extend([
                ("import-table", "导入表格"),
                ("copy-record", "复制"),
                ("paste-record", "粘贴"),
                ("clear-table", "清空"),
            ]);
        }
        if tables::pub_table(page) {
            actions.push(("select-table", "选择已有表"));
            actions.push(("manage-table", "表名管理"))
        }
        if page == "conditions" {
            actions.push(("init-conditions", "初始化补缺"));
        }
        if matches!(page, "features" | "parts" | "lines" | "archive" | "fits") {
            actions.push(("cad-locate", "图中定位"));
        }
        if page == "equipment" {
            actions.push(("cad-equipment", "设备清单"));
        }
        if aux {
            actions.push(("refresh-aux", "刷新计算"));
            actions.push(("basis", "计算依据"))
        }
        match page {
            "lines" => actions.extend([
                ("cut-line", "剪切"),
                ("paste-line", "粘贴"),
                ("sort-seq", "按序号排序"),
                ("sort-media", "按物料排序"),
            ]),
            "parts" => actions.extend([
                (
                    "hide-bolts",
                    if flag(&self.store.p["hideDetailedBolts"]) {
                        "显示紧固件"
                    } else {
                        "隐藏紧固件"
                    },
                ),
                ("find-fields", "组合查找"),
                ("formal-replace", "批量替换"),
                ("formal-rule", "高级替换"),
                ("copy-record", "复制"),
                ("paste-record", "粘贴"),
            ]),
            "total" => actions.extend([
                ("factors", "打系数"),
                (
                    "hide-zero",
                    if flag(&self.store.p["hideZeros"]) {
                        "显示零值"
                    } else {
                        "隐藏零值"
                    },
                ),
                ("copy-record", "复制"),
                ("paste-record", "粘贴"),
            ]),
            "factors" => actions.extend([
                ("apply-factors", "应用全部系数"),
                ("discard-factors", "放弃草稿"),
                ("reset-factors", "重置为 1"),
            ]),
            "features" => actions.extend([
                ("init-features", "初始化"),
                ("drop-empty", "隐藏空白代号"),
                ("recover-features", "恢复所有管段"),
            ]),
            "archive" => actions.extend([
                ("archive-conditions", "工况对照"),
                ("archive-totals", "历史总表"),
                ("legacy", "导入旧工程"),
            ]),
            "lib-report" => actions.extend([
                ("fix-ref", "确认建议表名"),
                ("editions", "项目选库"),
                ("grades", "管件定义"),
            ]),
            "pairs" => actions.extend([
                ("pair-lines", "查看管号"),
                ("grades", "等级定义"),
                ("media", "物料定义"),
            ]),
            "proof" => actions.push(("goto-command", "打开选中命令")),
            "archive-conditions" | "archive-totals" => actions.push(("archive", "返回对账")),
            _ => {}
        }
        actions.extend([("preview", "预览"), ("single-export", "导出本表")]);
        ui.horizontal_wrapped(|ui| {
            if matches!(page, "issues" | "fits" | "archive") {
                let modes = match page {
                    "issues" => vec![
                        ("", "全部问题"),
                        ("error", "错误与缺项"),
                        ("missing", "未填数量"),
                        ("review", "仅待核实"),
                    ],
                    "archive" => vec![("", "全部对照"), ("diff", "仅看差异")],
                    _ => vec![("", "全部配套"), ("bad", "异常配套")],
                };
                let mut mode = self.browser.subset.clone();
                if forms::combo(ui, "issue-mode", &mut mode, &forms::choices(&modes), 112.) {
                    self.browser.subset(&mode)
                }
            }
            for (i, (id, text)) in actions.iter().enumerate() {
                let clicked = if i == 0 {
                    primary(ui, text)
                } else if text.contains("删除") || text == &"清空" {
                    ui.button(label(*text, 13., ERROR))
                } else {
                    quiet(ui, text)
                };
                if clicked.clicked() {
                    self.enqueue(id)
                }
            }
        });
        if !keyboard_in_use && !ui.ctx().wants_keyboard_input() && self.modal.is_none() {
            if ui.input(|i| i.key_pressed(Key::ArrowDown)) {
                self.browser.step(1)
            }
            if ui.input(|i| i.key_pressed(Key::ArrowUp)) {
                self.browser.step(-1)
            }
            if ui.input(|i| i.key_pressed(Key::Enter)) {
                self.enqueue(if edit { "edit-record" } else { "trace" })
            }
        }
        egui::Frame::new()
            .fill(PAPER)
            .stroke(egui::Stroke::new(1_f32, LINE))
            .corner_radius(5)
            .show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                if self
                    .browser
                    .show(ui, page, self.prefs.compact(), self.prefs.classic())
                {
                    self.enqueue(if edit {
                        "edit-record"
                    } else if page == "proof" {
                        "goto-command"
                    } else {
                        "trace"
                    })
                }
            });
    }
}
