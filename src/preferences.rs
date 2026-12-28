use crate::{
    model::{Result, VERSION, now},
    theme::*,
};
use egui::{Align, Layout, Stroke, Ui, vec2};
use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    time::{Duration, Instant},
};
use tc_desktop::{Preferences, Release, UpdateSource};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

const DAY: u64 = 86400;
const CHANGES: &[&str] = &[
    "安装包内置 WorkbenchKit 1.3.0 和配套运行环境。只需安装统材助手，原来单独安装的工作台保留不动。",
    "进入“智能复核 → AI 问答”可检测本机已授权的 AI 软件、网关或本地模型。检测不发送工程内容。",
    "客户端配置指向当前安装目录。已接入外部 MCP 客户端时，可重新生成配置。",
];
const PREVIOUS: &[&str] = &[
    "桌面界面与材料统计改用 Rust 原生程序，基础功能不再依赖 WebView2。",
    "工作台采用蓝灰导航和橙色定位标记，保留经典模式、紧凑行距和快捷键。",
    "CAD 交接支持选区取号、多图导入和图中定位。可成套输出 DXF、图纸目录、设备明细、Excel 及旧 CAD 文本。已安装 AutoCAD 时可选 DWG。",
    "读入多批管号默认追加。出图保留完整管号，定位按当前项目的口径、序号和隔热代号顺序匹配。",
    "支持旧工程与材料库、绝热防腐复算、历史差异追溯。补齐表格引用保护、批量插入预览和分表高级替换。",
    "保存任务按顺序执行。工程量重新计算、导出和下载更新都保留明确的状态反馈。",
    "设置中可以选择 GitHub、共享文件夹或自有 HTTPS 更新目录。自动更新和开机自启默认关闭。",
    "智能复核集成 WorkbenchKit，支持本地复核、匿名选区、独立 MCP 和主动发起的 AI 问答。",
];
#[derive(Clone)]
pub enum ExitTask {
    Uninstall,
    Update { info: Release, path: PathBuf },
}
pub fn launch_after_exit(root: &Path, task: ExitTask) -> Result<()> {
    let here = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = here.parent().ok_or("未找到安装路径")?;
    let uninstall = tc_desktop::uninstaller().ok_or("此安装没有可用的卸载程序")?;
    let mut command = match task {
        ExitTask::Uninstall => Command::new(uninstall),
        ExitTask::Update { info, path } => {
            if !tc_desktop::verify_ready(root, &info, &path) {
                return Err("启动前复核签名失败，本次更新已取消。".into());
            }
            let pending = update_marker(&info.version);
            crate::store::atomic_write(
                &root.join("pending-update.json"),
                &serde_json::to_vec(&pending).map_err(|e| e.to_string())?,
            )?;
            let mut command = Command::new(path);
            command.args([
                "/VERYSILENT",
                "/SUPPRESSMSGBOXES",
                "/NORESTART",
                "/SP-",
                "/NOCLOSEAPPLICATIONS",
                "/NORESTARTAPPLICATIONS",
            ]);
            command.arg(format!("/DIR={}", dir.display())).arg(format!(
                "/LOG={}",
                root.join("update-install.log").display()
            ));
            command
        }
    };
    command
        .current_dir(dir)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("操作未启动：{e}"))
}
enum Outcome {
    Checked(Result<Release>),
    Downloaded(Result<PathBuf>),
}
struct Pending {
    deadline: Instant,
    cancel: Arc<AtomicBool>,
    receiver: Receiver<Outcome>,
    downloading: bool,
    automatic: bool,
}
pub struct Panel {
    pub prefs: Preferences,
    source: UpdateSource,
    source_ok: bool,
    draining: Option<Receiver<Outcome>>,
    site: String,
    editing_source: bool,
    pub page: usize,
    pub visible: bool,
    root: PathBuf,
    test: bool,
    installed: bool,
    last_memory: Option<Instant>,
    memory: f64,
    notice: String,
    error: bool,
    pending: Option<Pending>,
    available: Option<Release>,
    staged: Option<PathBuf>,
    auto_staged: bool,
    next: Instant,
    confirm: bool,
}
fn read_source(root: &Path) -> Result<UpdateSource> {
    let file = root.join("update-source.json");
    if matches!(file.symlink_metadata(),Err(ref e) if e.kind()==std::io::ErrorKind::NotFound) {
        return Ok(UpdateSource::Github);
    }
    let bytes = crate::store::read_small(&file, 8192)?;
    let source: UpdateSource =
        serde_json::from_slice(bytes.strip_prefix(&[239, 187, 191]).unwrap_or(&bytes))
            .map_err(|_| "更新来源配置不可读，自动检查已暂停。请重新选择来源。")?;
    source.validate()?;
    Ok(source)
}
fn update_marker(version: &str) -> serde_json::Value {
    serde_json::json!({"target":version,"requested":now()})
}
fn check_previous_install(root: &Path, current: &str) -> Option<(String, bool)> {
    let marker = root.join("pending-update.json");
    let bytes = crate::store::read_small(&marker, 4096).ok()?;
    let state: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let target = state["target"].as_str()?;
    let version = |text: &str| -> Option<[u32; 3]> {
        text.split('.')
            .map(|s| s.parse().ok())
            .collect::<Option<Vec<_>>>()?
            .try_into()
            .ok()
    };
    let done = version(current)? >= version(target)?;
    if done {
        let _ = std::fs::remove_file(&marker);
        Some((format!("已安装版本 {current}。"), false))
    } else {
        Some((
            format!("上次更新到 {target} 尚未完成。请稍后重试，或查看本机更新日志。"),
            true,
        ))
    }
}
fn next_check(last: &str) -> Instant {
    let left = OffsetDateTime::parse(last, &Rfc3339).ok().map_or(0, |t| {
        let age = (OffsetDateTime::now_utc() - t).whole_seconds().max(0) as u64;
        DAY.saturating_sub(age)
    });
    Instant::now() + Duration::from_secs(left)
}
impl Panel {
    pub fn new(root: &Path, test: bool) -> Self {
        let prefs = tc_desktop::load_preferences(root, test);
        let loaded_source = read_source(root);
        let source_ok = loaded_source.is_ok();
        let source = loaded_source.unwrap_or_default();
        let site = if let UpdateSource::Https(url) = &source {
            url.clone()
        } else {
            String::new()
        };
        let prior = check_previous_install(root, VERSION);
        let (notice, error) = if source_ok {
            prior.unwrap_or_default()
        } else {
            (
                "更新来源配置不可用，未联网。请在“常规”里重新指定更新来源。".into(),
                true,
            )
        };
        Self {
            page: 1,
            source,
            source_ok,
            draining: None,
            site,
            editing_source: false,
            visible: false,
            test,
            root: root.to_owned(),
            installed: tc_desktop::uninstaller_for(test).is_some(),
            last_memory: None,
            memory: 0.,
            notice,
            error,
            pending: None,
            available: None,
            staged: None,
            auto_staged: false,
            confirm: false,
            next: next_check(&prefs.last_check),
            prefs,
        }
    }
    pub fn compact(&self) -> bool {
        self.prefs.density == "compact"
    }
    pub fn classic(&self) -> bool {
        self.prefs.appearance == "classic"
    }
    pub fn badge(&self) -> bool {
        self.error || self.available.as_ref().is_some_and(|x| x.available)
    }
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }
    pub fn enter(&mut self, page: usize) {
        if !self.test {
            self.prefs.startup = tc_desktop::load_preferences(&self.root, false).startup;
            self.installed = tc_desktop::uninstaller().is_some();
        }
        self.page = page;
        self.visible = true;
        self.confirm = false;
        self.last_memory = None
    }
    pub fn back(&mut self) {
        if self.confirm {
            self.confirm = false
        } else {
            self.visible = false
        }
    }
    fn tell(&mut self, msg: impl Into<String>, error: bool) {
        self.notice = msg.into();
        self.error = error
    }
    fn cancel(&mut self) {
        if let Some(p) = self.pending.take() {
            p.cancel.store(true, Ordering::Release);
            self.draining = Some(p.receiver);
        }
        self.staged = None;
        self.auto_staged = false;
        self.next = Instant::now() + Duration::from_secs(DAY);
        self.tell("本次更新已取消。", false);
    }
    pub fn next_exit(&self) -> Option<ExitTask> {
        if self.test || !self.installed || self.auto_staged && !self.prefs.auto_update {
            return None;
        }
        Some(ExitTask::Update {
            info: self.available.clone()?,
            path: self.staged.clone()?,
        })
    }
    fn start(&mut self, download: bool, auto: bool) {
        if !self.source_ok {
            self.tell("更新来源不可用，请重新选择来源。未连接任何服务器。", true);
            return;
        }
        if self.draining.is_some() {
            if !auto {
                self.tell("上次请求正在退出，请稍后再试。", true);
            }
            return;
        }
        if self.test {
            self.tell("隔离检查不联网，未下载更新。", false);
            return;
        }
        if self.busy() || self.staged.is_some() || auto && !self.prefs.auto_update {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let token = cancel.clone();
        let root = self.root.clone();
        let source = self.source.clone();
        let release = self.available.clone();
        self.pending = Some(Pending {
            deadline: Instant::now() + Duration::from_secs(if download { 180 } else { 25 }),
            cancel,
            receiver: rx,
            downloading: download,
            automatic: auto,
        });
        self.next = Instant::now() + Duration::from_secs(DAY);
        self.tell(
            if download {
                "正在下载并校验更新签名…"
            } else {
                "正在读取所选更新来源…"
            },
            false,
        );
        std::thread::spawn(move || {
            let result = if download {
                Outcome::Downloaded(
                    release
                        .ok_or_else(|| "没有可用的更新".to_string())
                        .and_then(|r| source.download(&root, &r, &token)),
                )
            } else {
                Outcome::Checked(source.check(VERSION, &token))
            };
            if !token.load(Ordering::Relaxed) {
                let _ = tx.send(result);
            }
        });
    }
    pub fn tick(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.draining {
            if let Err(TryRecvError::Empty) = rx.try_recv() {
                ctx.request_repaint_after(Duration::from_secs(1));
            } else {
                self.draining = None;
            }
        }
        if self.installed
            && self.source_ok
            && self.draining.is_none()
            && !self.test
            && self.prefs.auto_update
            && self.staged.is_none()
            && !self.busy()
        {
            let due = self.next.saturating_duration_since(Instant::now());
            if due.is_zero() {
                self.start(false, true)
            } else {
                ctx.request_repaint_after(due)
            }
        }
        let Some(job) = &self.pending else { return };
        if Instant::now() >= job.deadline {
            self.cancel();
            self.tell(
                "访问更新来源超时，已取消本次操作。请检查网络连接或共享目录。",
                true,
            );
            return;
        }
        let auto = job.automatic;
        let result = match job.receiver.try_recv() {
            Ok(res) => res,
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(160));
                return;
            }
            Err(TryRecvError::Disconnected) => {
                self.pending = None;
                self.tell("更新任务已结束，未安装。", true);
                return;
            }
        };
        self.pending = None;
        if auto && !self.prefs.auto_update {
            return;
        }
        match result {
            Outcome::Checked(Ok(info)) => {
                self.prefs.last_check = now();
                let saved = tc_desktop::save_preferences(&self.root, &self.prefs, self.test);
                let load = auto && info.available && info.can_install;
                let text = if info.available {
                    format!(
                        "发现新版本 {}。{}",
                        info.version,
                        if info.can_install && self.installed {
                            ""
                        } else {
                            "请到发布页查看。"
                        }
                    )
                } else {
                    format!("当前版本不低于所选来源的正式版 {}。", info.version)
                };
                self.available = Some(info);
                self.tell(text, false);
                if let Err(e) = saved {
                    self.tell(format!("无法保存检查时间：{e}"), true)
                }
                if load {
                    self.start(true, true)
                }
            }
            Outcome::Downloaded(Ok(path)) => {
                self.staged = Some(path);
                self.auto_staged = auto;
                self.tell("已通过签名校验，将在保存工程并退出后更新。", false)
            }
            Outcome::Checked(Err(e)) | Outcome::Downloaded(Err(e)) => self.tell(e, true),
        }
    }
    fn change(&mut self, new: Preferences) {
        if new == self.prefs {
            return;
        }
        let result = if new.startup != self.prefs.startup {
            tc_desktop::set_startup(&self.root, &new, self.test)
        } else {
            tc_desktop::save_preferences(&self.root, &new, self.test)
        };
        if let Err(e) = result {
            self.tell(e, true);
            return;
        }
        let switched = self.prefs.auto_update != new.auto_update;
        self.prefs = new;
        if switched {
            if !self.prefs.auto_update {
                if self.auto_staged || self.pending.as_ref().is_some_and(|j| j.automatic) {
                    self.cancel()
                }
                self.tell("已关闭自动更新。仍可手动检查版本。", false);
            } else {
                self.next = Instant::now();
                if !self.installed {
                    self.tell("免安装目录仅支持手动检查，请使用安装版开启自动安装。", true)
                }
            }
        }
    }
    fn update_log(&mut self) {
        if self.test {
            return;
        }
        let log = self.root.join("update-install.log");
        if !log.is_file() {
            self.tell("当前没有更新安装日志。", true);
            return;
        }
        if let Err(e) = Command::new("explorer.exe")
            .arg("/select,")
            .arg(log)
            .spawn()
        {
            self.tell(format!("未打开日志目录：{e}"), true)
        }
    }
    fn link(&mut self, key: &str) {
        if self.test {
            self.tell("已识别链接。验收模式不打开浏览器。", false);
            return;
        }
        if let Err(e) = tc_desktop::open_link(key) {
            self.tell(e, true)
        }
    }
    pub fn ui(&mut self, ui: &mut Ui) -> Option<ExitTask> {
        let mut task = None;
        egui::Frame::new()
            .fill(PAPER)
            .inner_margin(egui::Margin::symmetric(20, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    if quiet(ui, "‹　返回工程").clicked() {
                        self.visible = false
                    }
                    ui.separator();
                    ui.label(label("设置", 16., DEEP).strong());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(label("Esc　返回", 12., MUTED));
                    });
                });
            });
        ui.add_space(15.);
        let pad = ((ui.available_width() - 1110.) * 0.5).max(18.);
        let avail = ui.available_size();
        ui.horizontal_top(|ui| {
            ui.add_space(pad);
            ui.allocate_ui_with_layout(
                vec2(176., avail.y - 15.),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.add_space(15.);
                    for (i, tab) in ["常规", "关于", "更新内容"].iter().enumerate() {
                        let selected = i == self.page;
                        let response = ui.add_sized(
                            [169., 40.],
                            egui::Button::new(label(*tab, 15., if selected { PAPER } else { INK }))
                                .fill(if selected { BLUE } else { BG })
                                .stroke(Stroke::NONE)
                                .corner_radius(6),
                        );
                        if response.clicked() {
                            self.page = i;
                            self.confirm = false;
                        }
                    }
                    ui.add_space(25.);
                    ui.horizontal(|ui| {
                        logo(ui, 25.);
                        ui.label(label(format!("统材助手 {VERSION}"), 13., MUTED));
                    });
                },
            );
            ui.add_space(22.);
            ui.allocate_ui_with_layout(
                vec2((avail.x - pad * 2. - 235.).max(430.), avail.y - 16.),
                Layout::top_down(Align::Min),
                |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt(("prefs", self.page))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.add_space(10.);
                            ui.heading(["常规", "关于", "更新内容"][self.page]);
                            ui.add_space(12.);
                            if self.page == 0 {
                                self.general(ui);
                            } else {
                                card().show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        logo(ui, 47.);
                                        ui.vertical(|ui|{
         ui.label(label("统材助手",21.,DEEP).strong());
         ui.label(label(format!("版本 {VERSION}   ·   Windows x64   ·   Rust 原生版"),13.,MUTED));
        });
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                if ui
                                                    .add_enabled(
                                                        !self.busy() && self.staged.is_none(),
                                                        egui::Button::new(label(
                                                            "检查更新",
                                                            14.,
                                                            PAPER,
                                                        ))
                                                        .fill(BLUE)
                                                        .min_size(vec2(100., 32.)),
                                                    )
                                                    .clicked()
                                                {
                                                    self.start(false, false)
                                                }
                                                if self.page == 1
                                                    && action(ui, "更新内容").clicked()
                                                {
                                                    self.page = 2
                                                }
                                            },
                                        );
                                    });
                                    ui.add_space(6.);
                                    if self.notice.is_empty() {
                                        let last = if self.prefs.last_check.is_empty() {
                                            "尚未检查更新".to_string()
                                        } else {
                                            format!(
                                                "上次检查　{}",
                                                self.prefs
                                                    .last_check
                                                    .replace('T', " ")
                                                    .chars()
                                                    .take(19)
                                                    .collect::<String>()
                                                    + " UTC"
                                            )
                                        };
                                        ui.label(label(last, 13., MUTED));
                                    } else {
                                        ui.label(label(
                                            &self.notice,
                                            13.,
                                            if self.error { ERROR } else { BLUE },
                                        ));
                                    }
                                    if let Some(info) =
                                        self.available.clone().filter(|a| a.available)
                                    {
                                        ui.label(
                                            label(format!("可用版本　{}", info.version), 14., DEEP)
                                                .strong(),
                                        );
                                        ui.label(label(info.notes, 13., MUTED));
                                    }
                                    ui.horizontal_wrapped(|ui| {
                                        if let Some(job) = &self.pending {
                                            ui.spinner();
                                            if quiet(
                                                ui,
                                                if job.downloading {
                                                    "取消下载"
                                                } else {
                                                    "停止检查"
                                                },
                                            )
                                            .clicked()
                                            {
                                                self.cancel()
                                            }
                                        } else if self.staged.is_some() {
                                            if primary(ui, "保存并退出安装").clicked() {
                                                task = self.next_exit()
                                            }
                                            if quiet(ui, "暂不安装").clicked() {
                                                self.cancel()
                                            }
                                        } else if self
                                            .available
                                            .as_ref()
                                            .is_some_and(|r| r.can_install && r.available)
                                            && self.installed
                                            && primary(ui, "下载并校验").clicked()
                                        {
                                            self.start(true, false)
                                        }
                                        if action(ui, self.source.label())
                                            .on_hover_text("切换更新来源")
                                            .clicked()
                                        {
                                            self.page = 0;
                                        }
                                        if self.error
                                            && self.root.join("update-install.log").is_file()
                                            && action(ui, "定位安装日志").clicked()
                                        {
                                            self.update_log()
                                        }
                                        if (self.error || self.badge() || self.page == 2)
                                            && action(ui, "打开发布页 ↗").clicked()
                                        {
                                            self.link("releases")
                                        }
                                    });
                                    if self.page == 1 {
                                        ui.separator();
                                        self.switch(ui, false)
                                    }
                                });
                                if self.page == 2 {
                                    self.log(ui)
                                } else if self.page == 1
                                    && let Some(next) = self.about(ui)
                                {
                                    task = Some(next)
                                }
                            }
                            ui.add_space(22.);
                        });
                },
            );
        });
        task
    }
    fn switch(&mut self, ui: &mut Ui, startup: bool) {
        let (label_text, help, on) = if startup {
            (
                "开机自启",
                "登录 Windows 后最小化启动，仅当前用户生效。",
                self.prefs.startup,
            )
        } else {
            (
                "自动更新",
                "开启后每天检查一次。通过校验后，在保存并正常退出时安装。",
                self.prefs.auto_update,
            )
        };
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.set_max_width((ui.available_width() - 70.).max(200.));
                ui.label(label(label_text, 15., INK).strong());
                ui.label(label(help, 13., MUTED));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if toggle(ui, on, label_text).clicked() {
                    let mut prefs = self.prefs.clone();
                    if startup {
                        prefs.startup = !on
                    } else {
                        prefs.auto_update = !on
                    }
                    self.change(prefs);
                }
            });
        });
    }
    fn choose_source(&mut self, new: UpdateSource) -> Result<()> {
        new.validate()?;
        let data = serde_json::to_vec(&new).map_err(|e| e.to_string())?;
        crate::store::atomic_write(&self.root.join("update-source.json"), &data)?;
        self.cancel();
        self.source = new;
        self.source_ok = true;
        self.available = None;
        self.editing_source = false;
        self.prefs.last_check.clear();
        tc_desktop::save_preferences(&self.root, &self.prefs, self.test)?;
        self.next = Instant::now();
        self.tell(
            format!("已选择{}。可在“关于”中检查版本。", self.source.label()),
            false,
        );
        Ok(())
    }
    fn source_ui(&mut self, ui: &mut Ui) {
        caption(ui, "更新来源");
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut next = None;
            ui.horizontal_wrapped(|ui| {
                if ui
                    .selectable_label(
                        self.source_ok
                            && self.source == UpdateSource::Github
                            && !self.editing_source,
                        "GitHub 正式版",
                    )
                    .clicked()
                {
                    next = Some(UpdateSource::Github);
                }
                if ui
                    .selectable_label(
                        matches!(self.source, UpdateSource::Folder(_)) && !self.editing_source,
                        "本地或共享目录…",
                    )
                    .clicked()
                    && !self.test
                {
                    next = rfd::FileDialog::new()
                        .set_title("选择含 update.json、签名及公开安装包的文件夹")
                        .pick_folder()
                        .map(UpdateSource::Folder);
                }
                if ui
                    .selectable_label(
                        matches!(self.source, UpdateSource::Https(_)) || self.editing_source,
                        "自有 HTTPS 站点…",
                    )
                    .clicked()
                {
                    self.editing_source = true
                }
            });
            if self.editing_source {
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [(ui.available_width() - 180.).max(180.), 28.],
                        egui::TextEdit::singleline(&mut self.site)
                            .char_limit(1152)
                            .hint_text("https://updates.example.org/tongcai"),
                    );
                    if quiet(ui, "保存来源").clicked() {
                        next = Some(UpdateSource::Https(self.site.trim().to_string()))
                    }
                    if action(ui, "取消").clicked() {
                        self.editing_source = false
                    }
                });
            }
            if let Some(choice) = next
                && let Err(e) = self.choose_source(choice)
            {
                self.tell(e, true)
            }
            let desc = match &self.source {
                UpdateSource::Github => {
                    "使用官方 GitHub 发布页。访问受限时，选择含签名文件的内网共享目录或独立站点。"
                        .to_owned()
                }
                UpdateSource::Folder(dir) => {
                    format!("当前目录　{}。仅从此处读取，不访问 GitHub。", dir.display())
                }
                UpdateSource::Https(url) => {
                    format!("当前站点　{url}。只读取该目录的固定文件，拒绝重定向。")
                }
            };
            if self.source_ok {
                ui.label(label(desc, 13., MUTED));
            } else {
                ui.label(label("当前没有有效更新来源，自动检查已暂停。", 13., ERROR));
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !self.busy() && self.staged.is_none(),
                        egui::Button::new("检查此来源"),
                    )
                    .clicked()
                {
                    self.start(false, false);
                }
                if !self.notice.is_empty() {
                    ui.label(label(
                        &self.notice,
                        12.5,
                        if self.error { ERROR } else { BLUE },
                    ));
                }
                if self.badge() && action(ui, "查看结果").clicked() {
                    self.page = 1;
                }
            });
        });
    }
    fn general(&mut self, ui: &mut Ui) {
        caption(ui, "启动与更新");
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            self.switch(ui, true);
            ui.separator();
            self.switch(ui, false);
        });
        self.source_ui(ui);
        caption(ui, "工作区");
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut next = self.prefs.clone();
            ui.horizontal(|ui| {
                ui.label(label("界面风格", 14., INK));
                ui.add_space(18.);
                ui.selectable_value(&mut next.appearance, "modern".into(), "清晰工作台");
                ui.selectable_value(&mut next.appearance, "classic".into(), "经典布局");
            });
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(label("表格行距", 14., INK));
                ui.add_space(18.);
                ui.selectable_value(&mut next.density, "comfortable".into(), "舒适");
                ui.selectable_value(&mut next.density, "compact".into(), "紧凑");
            });
            self.change(next);
        });
        caption(ui, "键盘操作");
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::Grid::new("pref-keys")
                .spacing(vec2(23., 9.))
                .show(ui, |ui| {
                    for (k, v) in [
                        ("保存工程", "Ctrl + S"),
                        ("查找管号或材料", "Ctrl + F"),
                        ("打开或关闭设置", "Ctrl + ,"),
                        ("同列上一格或下一格", "Shift + Enter / Enter"),
                        ("撤销或重做", "Ctrl + Z / Ctrl + Y"),
                    ] {
                        ui.label(k);
                        ui.label(label(v, 13., BLUE));
                        ui.end_row()
                    }
                });
        });
    }
    fn about(&mut self, ui: &mut Ui) -> Option<ExitTask> {
        let mut task = None;
        caption(ui, "运行状态");
        if self
            .last_memory
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(5))
        {
            self.memory = tc_desktop::memory_mib();
            self.last_memory = Some(Instant::now());
        }
        ui.ctx().request_repaint_after(Duration::from_secs(5));
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(label("内存占用", 15., INK).strong());
                    ui.label(label("当前程序工作集，每 5 秒刷新", 13., MUTED));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if action(ui, "刷新").clicked() {
                        self.last_memory = None
                    }
                    let amount = if self.memory > 0. {
                        format!("{:.1} MiB", self.memory)
                    } else {
                        "暂不可用".into()
                    };
                    ui.label(label(amount, 21., DEEP).strong());
                });
            });
        });
        caption(ui, "社区与支持");
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.columns(3, |cols| {
                for (col, (k, title)) in cols.iter_mut().zip([
                    ("community", "社区讨论 ↗"),
                    ("feedback", "反馈问题 ↗"),
                    ("source", "开源仓库 ↗"),
                ]) {
                    if col
                        .add_sized(
                            [col.available_width(), 31.],
                            egui::Button::new(label(title, 14., BLUE)).frame(false),
                        )
                        .clicked()
                    {
                        self.link(k)
                    }
                }
            });
        });
        ui.add_space(8.);
        ui.horizontal_wrapped(|ui| {
            ui.label(label(
                "工程保存在本机。反馈前请移除图号、项目和客户资料。",
                13.,
                MUTED,
            ));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(egui::Button::new(label("卸载统材助手", 13., ERROR)).frame(false))
                    .clicked()
                {
                    self.confirm = true
                }
            });
        });
        if self.confirm {
            card().fill(WARM).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let allowed = self.installed && !self.test;
                ui.label(if allowed {
                    "保存工程并关闭程序后，将打开系统卸载向导。工程与个人材料库将保留。"
                } else {
                    "独立运行或验收模式下无法卸载。可从 Windows 的已安装应用中查看安装记录。"
                });
                ui.horizontal(|ui| {
                    if quiet(ui, "取消").clicked() {
                        self.confirm = false
                    }
                    if allowed && primary(ui, "保存并打开卸载程序").clicked() {
                        task = Some(ExitTask::Uninstall)
                    }
                });
            });
        }
        task
    }
    fn log(&mut self, ui: &mut Ui) {
        caption(ui, "本次更新");
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(label(format!("统材助手 {VERSION}"), 16., DEEP).strong());
                pill(ui, "当前版本", false);
            });
            for t in CHANGES {
                ui.add_space(4.);
                ui.label(format!("•  {t}"));
            }
            ui.add_space(8.);
            ui.separator();
            ui.label(label("3.0.0", 16., DEEP).strong());
            for t in PREVIOUS {
                ui.add_space(4.);
                ui.label(format!("•  {t}"));
            }
            ui.add_space(8.);
            ui.label(label("2.2.0", 16., DEEP).strong());
            ui.label("加入设置、签名更新、开机自启、上一存档恢复和自有 DBF 库导入。");
            ui.label(label("2.0", 16., DEEP).strong());
            ui.label("增加旧表对账、逐管追溯、材料配套核对及附表复算。");
        });
    }
}
impl Drop for Panel {
    fn drop(&mut self) {
        if let Some(job) = &self.pending {
            job.cancel.store(true, Ordering::Relaxed)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn verify_next_launch_compares_versions_and_preserves_the_failure() {
        let t = tempfile::tempdir().unwrap();
        let f = t.path().join("pending-update.json");
        std::fs::write(&f, update_marker("3.10.0").to_string()).unwrap();
        assert!(check_previous_install(t.path(), "3.2.0").unwrap().1);
        assert!(f.exists());
        assert!(!check_previous_install(t.path(), "3.10.0").unwrap().1);
        assert!(!f.exists());
    }
    #[test]
    fn changing_channel_discards_staged_files_without_enabling_updates() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let mut app = Panel::new(root, true);
        assert_eq!(app.source, UpdateSource::Github);
        app.staged = Some(root.join("untrusted.exe"));
        app.choose_source(UpdateSource::Folder(root.to_path_buf()))
            .unwrap();
        assert!(app.staged.is_none());
        let mut back = Panel::new(root, true);
        assert_eq!(back.source, UpdateSource::Folder(root.to_path_buf()));
        assert!(!back.prefs.auto_update);
        assert!(
            back.choose_source(UpdateSource::Https("http://invalid".into()))
                .is_err()
        );
        assert_eq!(
            read_source(root).unwrap(),
            UpdateSource::Folder(root.to_path_buf())
        );
    }
    #[test]
    fn corrupt_internal_source_never_reverts_to_the_internet() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let f = root.join("update-source.json");
        let mut p = Panel::new(root, true);
        let mut options = p.prefs.clone();
        options.auto_update = true;
        p.change(options);
        std::fs::write(&f, b"not a source").unwrap();
        let mut panel = Panel::new(root, true);
        panel.installed = true;
        assert!(!panel.source_ok);
        panel.tick(&egui::Context::default());
        assert!(!panel.busy());
        assert!(panel.error);
        let folder = UpdateSource::Folder(root.into());
        let mut encoded = vec![239, 187, 191];
        encoded.extend(serde_json::to_vec(&folder).unwrap());
        std::fs::write(f, encoded).unwrap();
        assert_eq!(read_source(root).unwrap(), folder);
    }
    #[test]
    fn timed_out_job_is_bounded_and_not_reused() {
        let dir = tempfile::tempdir().unwrap();
        let mut p = Panel::new(dir.path(), true);
        let token = Arc::new(AtomicBool::new(false));
        let (send, recv) = mpsc::channel();
        p.pending = Some(Pending {
            cancel: token.clone(),
            receiver: recv,
            deadline: Instant::now(),
            downloading: false,
            automatic: false,
        });
        p.tick(&egui::Context::default());
        assert!(!p.busy() && token.load(Ordering::Acquire));
        assert!(p.draining.is_some());
        p.start(false, false);
        assert!(!p.busy());
        drop(send);
        p.tick(&egui::Context::default());
        assert!(p.draining.is_none());
    }
    #[test]
    fn disabled_does_not_check_and_settings_restore() {
        let temp = tempfile::tempdir().unwrap();
        let mut x = Panel::new(temp.path(), true);
        x.tick(&egui::Context::default());
        assert!(!x.busy() && !x.prefs.auto_update && !x.prefs.startup);
        let mut p = x.prefs.clone();
        p.density = "compact".into();
        p.startup = true;
        x.change(p);
        let s = Panel::new(temp.path(), true);
        assert!(s.compact() && s.prefs.startup);
        assert!(!s.prefs.auto_update)
    }
}
