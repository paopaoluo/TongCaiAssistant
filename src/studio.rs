//! Native review and the private WorkbenchKit runtime shipped with this app.
use crate::{forms::combo, model::*, session::Session, theme::*};
use egui::{Align, Layout, Ui, vec2};
use serde_json::json;
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    time::{Duration, Instant},
};
use tc_kitlink::Client;

#[derive(Clone, Debug, Default)]
struct Route {
    key: String,
    label: String,
    loaded: bool,
}
#[derive(Debug)]
struct ReviewPlan {
    target: bool,
    shared_revision: Option<(String, Instant)>,
}
const REVIEW_LIFETIME: Duration = Duration::from_secs(300);

impl ReviewPlan {
    fn expired(&self) -> bool {
        self.shared_revision
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed() >= REVIEW_LIFETIME)
    }
}

// The host owns consent, edits and undo. Retire WorkbenchKit's transient
// ticket before showing a local, selection-bound proposal. Otherwise twelve
// dismissed or superseded proposals can exhaust the panel's pending queue.
fn local_proposal(mut reply: V, mut dismiss: impl FnMut(&str) -> Result<V>) -> Result<V> {
    let preview = &reply["preview"];
    if preview["status"] != "awaiting_user" {
        return Ok(reply);
    }
    let id = preview["id"]
        .as_str()
        .ok_or("复核建议缺少编号，已停止处理。")?;
    if dismiss(id)?["ok"] != true {
        return Err("这条建议已过期，请重新发起复核。".into());
    }
    if preview["revision"].as_str().is_none_or(str::is_empty)
        || preview["revision"] != reply["revision"]
        || preview["name"] != "preview_review"
        || preview["changes"] != json!([{"scope":"selected_line","action":"mark_for_review"}])
    {
        return Err("复核建议的范围或版本不匹配，已丢弃。".into());
    }
    reply["preview"] = json!({"name":"preview_review","status":"local_review"});
    Ok(reply)
}

struct Running {
    route: String,
    local: bool,
    key: String,
    cancel: Arc<AtomicBool>,
    result: Receiver<Result<V>>,
    revision: String,
}
type Host = Arc<Mutex<Option<Client>>>;
pub struct Studio {
    pub visible: bool,
    page: usize,
    root: PathBuf,
    test: bool,
    line: String,
    doc_id: String,
    epoch: u64,
    heading: String,
    search: String,
    summary: V,
    details: Vec<String>,
    share: Option<tc_workbench::Share>,
    preview: Option<ReviewPlan>,
    marked: bool,
    undo_mark: Option<u64>,
    show_payload: bool,
    client: Host,
    // Jobs may outlive their panel, but never the application's install lock.
    workers: Vec<std::thread::JoinHandle<()>>,
    work: Option<Running>,
    routes: Vec<Route>,
    chosen: String,
    reason: String,
    local: bool,
    question: String,
    answer: String,
    error: bool,
    notice: String,
    config: String,
    status: String,
    verified: bool,
}
fn manifest() -> Result<PathBuf> {
    let bin = std::env::current_exe().map_err(|e| e.to_string())?;
    let file = bin
        .parent()
        .ok_or("无法取得软件目录")?
        .join("mcp/workbench.json");
    if file.is_file() && file.with_file_name("tc-workbench.exe").is_file() {
        Ok(file)
    } else {
        Err("未安装 WorkbenchKit 业务适配器，请重新运行统材助手安装包。".into())
    }
}
fn fallback_config(path: &Path) -> V {
    json!({"mcpServers":{"tongcai_assistant":{"command":path.with_file_name("tc-workbench.exe"),"args":["--mcp"]}}})
}
fn parse_routes(response: &V, local: bool) -> (Vec<Route>, String, String) {
    let mut list = Vec::new();
    if local {
        for model in arr(&response["models"]) {
            if s(&model["id"]).is_empty() {
                continue;
            }
            let loaded = flag(&model["loaded"]);
            list.push(Route {
                key: txt(&model["id"]),
                label: format!(
                    "{}　{}{}",
                    txt(&model["provider"]),
                    txt(&model["name"]),
                    if loaded { "" } else { " · 未加载" }
                ),
                loaded,
            });
        }
    } else {
        for app in arr(&response["apps"]) {
            for route in arr(&app["routes"]) {
                if s(&route["id"]).is_empty() {
                    continue;
                }
                list.push(Route {
                    key: txt(&route["id"]),
                    label: format!("{}　{}", txt(&app["label"]), txt(&route["name"])),
                    loaded: true,
                });
            }
        }
    }
    let known = |id: &str| list.iter().any(|v| v.key == id);
    let preferred = s(&response["preferred"]);
    let recommended = s(&response["recommendation"]["route"]);
    let (id, why) = if flag(&response["previousUnavailable"]) {
        (
            String::new(),
            "上一次使用的入口不可用，请重新选择。不会自动改投其他线路。".to_string(),
        )
    } else if !preferred.is_empty() && known(preferred) {
        (
            preferred.into(),
            "沿用上次选中的入口。检测入口不代表已完成问答或授权。".into(),
        )
    } else if !recommended.is_empty() && known(recommended) {
        (
            recommended.into(),
            txt(&response["recommendation"]["reason"]),
        )
    } else if local && list.iter().filter(|r| r.loaded).count() == 1 {
        (
            list.iter().find(|r| r.loaded).unwrap().key.clone(),
            "检测到一个已连接的本机模型。".into(),
        )
    } else if list.is_empty() {
        (
            String::new(),
            if local {
                "未发现本机模型。请先启动本地模型服务，再点“检测可用入口”。"
            } else {
                "暂未发现可用的 AI 账号或服务。请在这台电脑登录支持的 AI 软件，或切换到“本地推理”，再重新检测。"
            }.into(),
        )
    } else {
        (String::new(), "请选择一个已授权入口。".into())
    };
    (list, id, why)
}

impl Studio {
    pub(crate) fn test_page(&mut self, id: usize) {
        if self.test {
            self.page = id.min(2)
        }
    }
    pub fn new(root: &Path, test: bool) -> Self {
        Self {
            visible: false,
            page: 0,
            root: root.into(),
            test,
            line: String::new(),
            doc_id: String::new(),
            epoch: 0,
            heading: String::new(),
            search: String::new(),
            summary: V::Null,
            details: vec![],
            share: None,
            preview: None,
            marked: false,
            undo_mark: None,
            show_payload: false,
            client: Arc::new(Mutex::new(None)),
            workers: Vec::new(),
            work: None,
            routes: vec![],
            chosen: String::new(),
            reason: String::new(),
            local: false,
            question: String::new(),
            answer: String::new(),
            error: false,
            notice: String::new(),
            config: String::new(),
            status: String::new(),
            verified: false,
        }
    }
    pub fn enter(&mut self, session: &Session, line: &str) -> Result<()> {
        self.visible = true;
        self.page = 0;
        self.notice.clear();
        self.error = false;
        let id = if find_line(&session.p, line).is_some() {
            line.to_owned()
        } else {
            txt(&session.p["lines"][0]["id"])
        };
        self.select(session, &id)
    }
    pub fn select(&mut self, session: &Session, id: &str) -> Result<()> {
        self.revoke();
        self.preview = None;
        self.undo_mark = None;
        self.show_payload = false;
        self.answer.clear();
        self.heading.clear();
        self.summary = V::Null;
        self.details.clear();
        self.search.clear();
        self.line = id.into();
        self.doc_id = txt(&session.p["id"]);
        self.epoch = session.rev;
        if id.is_empty() {
            return Ok(());
        }
        let p = &session.p;
        let r = &session.report;
        let l = &p["lines"][find_line(p, id).ok_or("当前管段不存在")?];
        self.heading = txt(&l["tag"]);
        self.marked = flag(&p["reviewFlags"][id]);
        self.details = arr(&r["issues"])
            .iter()
            .filter(|x| x["lineId"] == id)
            .map(|x| txt(&x["msg"]))
            .take(60)
            .collect();
        self.summary = tc_workbench::from_report(p, r, id)?;
        Ok(())
    }
    fn current(&self, session: &Session) -> bool {
        self.doc_id == session.p["id"]
            && self.epoch == session.rev
            && find_line(&session.p, &self.line).is_some()
    }
    fn revoke(&mut self) {
        self.preview = None;
        self.share.take();
        self.stop_work();
        self.answer.clear();
        self.question.clear();
    }
    pub fn leave(&mut self) {
        self.revoke();
        self.visible = false;
        self.question.clear();
        self.summary = V::Null;
        self.preview = None;
        self.routes.clear();
        self.chosen.clear();
        self.reason.clear();
        self.config.clear();
        self.status.clear();
        self.details.clear();
        let old = std::mem::replace(&mut self.client, Arc::new(Mutex::new(None)));
        if Arc::strong_count(&old) > 1 || old.try_lock().is_ok_and(|slot| slot.is_some()) {
            self.workers.retain(|worker| !worker.is_finished());
            self.workers.push(std::thread::spawn(move || drop(old)));
        }
    }
    pub(crate) fn shutdown(&mut self) {
        self.revoke();
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
        // Release the private panel and its Node/adapter handles before Inno runs.
        let client = self
            .client
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .take();
        drop(client);
    }
    fn stop_work(&mut self) {
        if let Some(running) = self.work.take() {
            running.cancel.store(true, Ordering::Release);
        }
    }
    fn notify(&mut self, what: impl Into<String>, bad: bool) {
        self.notice = what.into();
        self.error = bad
    }
    fn share_summary(&mut self, session: &Session) -> Result<()> {
        if self.test {
            return Err("隔离检查不共享任何工程信息。".into());
        }
        if !self.current(session) || self.summary.is_null() {
            return Err("未选中有效管段，数据未共享。".into());
        }
        if self.share.is_some() {
            self.revoke();
            self.notify("已停止共享，当前问答与预览已失效。", false);
            return Ok(());
        }
        let rev = format!("{}:{}:{}", self.doc_id, self.epoch, self.line);
        self.share = Some(tc_workbench::Share::start(&self.root, &rev, &self.summary)?);
        self.notify(
            "已共享当前管段的匿名统计。切换管段或返回工程时会自动停止。",
            false,
        );
        Ok(())
    }
    fn apply_mark(&mut self, session: &mut Session) -> Result<()> {
        if self.preview.is_none() || !self.current(session) {
            return Err("选区已变化，请重新预览".into());
        }
        let id = self.line.clone();
        let plan = self.preview.take().ok_or("请先预览标记")?;
        if plan.expired() {
            return Err("复核建议已过期，请重新发起复核。".into());
        }
        if let Some((v, _)) = &plan.shared_revision
            && self.share.as_ref().map(|x| x.revision()) != Some(v.as_str())
        {
            return Err("先前的授权已结束，请重新发起复核。".into());
        }
        let enabled = plan.target;
        if enabled == self.marked {
            self.notify("当前标记已与建议一致，未写入。", false);
            return Ok(());
        }
        self.revoke();
        session.edit(|p| {
            if p["reviewFlags"].is_null() {
                p["reviewFlags"] = json!({});
            }
            if !p["reviewFlags"].is_object() {
                return Err("工程复核标记格式无效".into());
            }
            if enabled {
                p["reviewFlags"][&id] = json!(true)
            } else if let Some(map) = p["reviewFlags"].as_object_mut() {
                map.remove(&id);
            }
            Ok(())
        })?;
        self.select(session, &id)?;
        self.undo_mark = Some(session.rev);
        self.notify(
            if enabled {
                "已在本机标为待复核，未改用量。"
            } else {
                "已移除待复核标记。"
            },
            false,
        );
        Ok(())
    }
    fn undo(&mut self, session: &mut Session) -> Result<()> {
        if self.undo_mark != Some(session.rev) || !self.current(session) {
            return Err("工程已变化，请使用主工作台的撤销。".into());
        }
        self.revoke();
        session.undo(false)?;
        let id = self.line.clone();
        self.select(session, &id)?;
        self.notify("已撤销本次标记更改。", false);
        Ok(())
    }
    fn run(&mut self, op: &str, args: V) -> Result<()> {
        if self.work.is_some() {
            return Err("仍有任务进行中，请稍候或取消。".into());
        }
        if self.test {
            return Err("隔离验收不会调用外部服务。".into());
        }
        let manifest = manifest()?;
        if op == "config" && !tc_kitlink::installed() {
            self.config = serde_json::to_string_pretty(&fallback_config(&manifest)).unwrap();
            self.notify("已生成内置 Rust MCP 适配器配置。", false);
            return Ok(());
        }
        if !tc_kitlink::installed() && op == "check" {
            let context = tc_workbench::dispatch(&self.root, &json!({"op":"context"}))?;
            let result = tc_workbench::dispatch(
                &self.root,
                &json!({"op":"read","name":"verify_engine","args":{},"revision":context["revision"]}),
            )?;
            if result["quantity"] != 6.25 || result["adjusted"] != 6.875 {
                return Err("本地算量校验未通过".into());
            }
            self.verified = false;
            self.status =
                "基本算量校验已通过。内置工作台文件不完整，未通过完整 MCP 自检，请重新运行统材助手安装包。".into();
            self.notify("未启用外部服务。可复制独立 Rust MCP 配置。", false);
            return Ok(());
        }
        if !tc_kitlink::installed() {
            return Err(tc_kitlink::runtime::REPAIR.into());
        }
        let key = op.to_owned();
        let revision = self
            .share
            .as_ref()
            .map(|scope| scope.revision().to_owned())
            .unwrap_or_default();
        if op == "ask" && (revision.is_empty() || self.chosen.is_empty()) {
            return Err("请先选定问答入口并确认共享范围。".into());
        }
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let token = stop.clone();
        let client = self.client.clone();
        self.work = Some(Running {
            route: self.chosen.clone(),
            local: self.local,
            key: key.clone(),
            cancel: stop,
            result: rx,
            revision: revision.clone(),
        });
        self.error = false;
        self.notice.clear();
        self.workers.retain(|worker| !worker.is_finished());
        let worker = std::thread::spawn(move || {
            let execute = || -> Result<V> {
                if key == "check" || key == "config" {
                    return tc_kitlink::cli_cancelable(&manifest, &key, &token);
                }
                let mut locked = client
                    .lock()
                    .map_err(|_| "工作台连接异常，请退出复核后重新打开")?;
                if token.load(Ordering::Acquire) {
                    return Err("已取消".into());
                }
                if locked.is_none() {
                    *locked = Some(Client::start_cancelable(&manifest, &token)?)
                }
                let host = locked.as_mut().ok_or("WorkbenchKit 连接不可用")?;
                if token.load(Ordering::Acquire) {
                    return Err("已取消".into());
                }
                if key == "ask" {
                    let state = host.request(&json!({"op":"state"}), &token)?;
                    if state["context"]["revision"] != revision
                        || state["context"]["data"]["shared"] != true
                    {
                        return Err("授权摘要已变化或已停止共享，未发送。".into());
                    }
                }
                let mut body = args;
                body["op"] = json!(key);
                if key == "ask" {
                    body["revision"] = json!(revision);
                }
                let reply = host.request(&body, &token);
                if key == "ask" {
                    if let Ok(data) = reply {
                        let local = local_proposal(data, |id| {
                            host.request(&json!({"op":"dismiss","id":id}), &token)
                        });
                        if local.is_err() {
                            *locked = None;
                        }
                        return local;
                    }
                    if token.load(Ordering::Acquire) {
                        *locked = None;
                    }
                } else if reply.is_err() {
                    *locked = None
                }
                reply
            };
            let _ = tx.send(execute());
        });
        self.workers.push(worker);
        Ok(())
    }
    fn consume(&mut self, key: &str, data: V) -> Result<()> {
        match key {
            "apps" | "local_list" => {
                let (routes, chosen, reason) = parse_routes(&data, key == "local_list");
                self.routes = routes;
                self.chosen = chosen;
                self.reason = reason;
                self.notify(
                    format!("识别到 {} 个入口。没有发送问题。", self.routes.len()),
                    false,
                );
            }
            "app_choice" => self.notify("已记录所选入口。", false),
            "local_connect" => {
                if let Some(r) = self.routes.iter_mut().find(|r| r.key == self.chosen) {
                    r.loaded = true;
                    if !s(&data["id"]).is_empty() {
                        r.key = txt(&data["id"]);
                        self.chosen = r.key.clone();
                    }
                    r.label = r.label.replace(" · 未加载", "");
                }
                self.notify("已连接所选本机模型。", false)
            }
            "local_stop" => {
                self.chosen.clear();
                self.routes.clear();
                self.notify("已请求释放由 WorkbenchKit 启动的模型，可重新检测。", false)
            }
            "check" => {
                self.verified = data["ok"] == true
                    && data["verifiedResult"] == true
                    && data["rejectedUnknown"] == true
                    && data["app"] == "tongcai_assistant"
                    && data["sample"] == false;
                if !self.verified {
                    return Err("MCP 自检未通过，请检查适配器版本".into());
                }
                self.status = format!(
                    "正式自检已通过　·　{} 项工具　·　已校验实际算量与拒绝未知命令",
                    arr(&data["tools"]).len()
                );
            }
            "config" => {
                self.config = serde_json::to_string_pretty(&data).map_err(|e| e.to_string())?;
                self.notify("可复制到已授权的 MCP 客户端。", false)
            }
            "ask" => {
                let current = self.share.as_ref().ok_or("本次回答已过期，结果未显示")?;
                if data["revision"] != current.revision() {
                    return Err("此回答来自其他选区版本，已丢弃。".into());
                }
                self.answer = txt(&data["text"]);
                if self.answer.is_empty() {
                    self.answer = "本次未返回有效文字，请重试。".into()
                }
                if data["preview"]["name"] == "preview_review"
                    && data["preview"]["status"] == "local_review"
                {
                    self.preview = None;
                    if self.marked {
                        self.notify("当前管段已经标为待复核，未改变原标记。", false);
                        return Ok(());
                    }
                    self.preview = Some(ReviewPlan {
                        target: true,
                        shared_revision: Some((current.revision().to_owned(), Instant::now())),
                    });
                    self.page = 0;
                    self.notify(
                        "建议 5 分钟内有效。只有你确认后才会在当前工程改变标记。",
                        false,
                    )
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn poll(&mut self, ctx: &egui::Context) {
        let Some(task) = &self.work else { return };
        let result = match task.result.try_recv() {
            Ok(v) => v,
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(150));
                return;
            }
            Err(TryRecvError::Disconnected) => Err("工作台任务中断。".into()),
        };
        let task = self.work.take().unwrap();
        if matches!(task.key.as_str(), "ask" | "local_connect" | "app_choice")
            && (task.local != self.local || task.route != self.chosen)
        {
            self.notify("已更换模型，旧任务结果已丢弃。", true);
            return;
        }
        if task.key == "ask"
            && !self
                .share
                .as_ref()
                .is_some_and(|x| x.revision() == task.revision)
        {
            self.notify("选区已改变，旧答案已丢弃。", true);
            return;
        }
        if let Err(e) = result.and_then(|v| self.consume(&task.key, v)) {
            self.notify(e, true)
        }
    }

    fn issue(&mut self, op: &str, body: V) {
        if op == "check" {
            self.verified = false;
            self.status.clear();
        }
        if matches!(op, "apps" | "local_list" | "ask") {
            self.answer.clear();
            self.preview = None;
        }
        if let Err(e) = self.run(op, body) {
            self.notify(e, true)
        }
    }
    fn share_row(&mut self, ui: &mut Ui, session: &Session) {
        let enabled = self.share.is_some();
        ui.horizontal(|ui| {
            if toggle(ui, enabled, "授权 WorkbenchKit 当前选区").clicked()
                && let Err(e) = self.share_summary(session)
            {
                self.notify(e, true)
            }
            ui.label(
                label(
                    if enabled {
                        "已共享当前管段的匿名统计"
                    } else {
                        "不共享工程内容"
                    },
                    14.,
                    if enabled { OK } else { DEEP },
                )
                .strong(),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if action(
                    ui,
                    if self.show_payload {
                        "收起明细"
                    } else {
                        "查看共享内容"
                    },
                )
                .clicked()
                {
                    self.show_payload = !self.show_payload
                }
            });
        });
        ui.label(label(
            "开启后，已接入的 MCP 客户端可读取下方统计。切换选区或返回工程会立刻停止共享。",
            12.5,
            MUTED,
        ));
        if self.show_payload {
            let preview = serde_json::to_string_pretty(&self.summary).unwrap_or_default();
            egui::ScrollArea::vertical()
                .id_salt("shared-view")
                .max_height(175.)
                .show(ui, |ui| {
                    ui.label(label(preview, 13., DEEP));
                });
        }
    }
    fn scope(&mut self, ui: &mut Ui, session: &Session) {
        caption(ui, "当前管段");
        ui.label(label(&self.heading, 15., BLUE).strong());
        ui.label(label("管号仅在本机显示。", 12., MUTED));
        ui.add_sized(
            [ui.available_width(), 29.],
            egui::TextEdit::singleline(&mut self.search)
                .hint_text("输入管号片段")
                .char_limit(128),
        );
        let key = self.search.trim().to_uppercase();
        let selection = arr(&session.p["lines"])
            .iter()
            .filter(|x| s(&x["tag"]).to_uppercase().contains(&key))
            .collect::<Vec<_>>();
        let mut chosen = None;
        let view = egui::ScrollArea::vertical()
            .id_salt("wk-scope")
            .auto_shrink([false, false])
            .max_height((ui.available_height() - 36.).max(90.));
        view.show_rows(ui, 27., selection.len(), |ui, range| {
            for index in range {
                let l = selection[index];
                let id = s(&l["id"]);
                let marked = flag(&session.p["reviewFlags"][id]);
                let name = format!("{}{}", if marked { "● " } else { "" }, s(&l["tag"]));
                let resp = ui.add_sized(
                    [ui.available_width(), 27.],
                    egui::Button::new(label(&name, 13., if marked { AMBER } else { DEEP }))
                        .selected(id == self.line)
                        .truncate(),
                );
                if resp.on_hover_text(&name).clicked() && self.line != id {
                    chosen = Some(id.into())
                }
            }
        });
        ui.label(label(
            format!("匹配 {} 段　·　单管授权", selection.len()),
            12.,
            MUTED,
        ));
        if let Some(id) = chosen {
            let id: String = id;
            if let Err(e) = self.select(session, &id) {
                self.notify(e, true)
            } else {
                self.notify("已更换管段。之前的共享与回答已清除。", false)
            }
        }
    }
    fn review(&mut self, ui: &mut Ui, session: &mut Session) {
        let summary = &self.summary;
        let selected = &summary["selection"];
        let comparison = &summary["comparison"];
        let fit = &summary["fittings"];
        caption(ui, "选区复核");
        let width = ui.available_width();
        card().show(ui, |ui| {
            ui.set_width((width - 38.).max(200.));
            ui.columns(4, |cols| {
                for (c, (name, field)) in cols.iter_mut().zip([
                    ("有效材料行", "usableRows"),
                    ("未填数量", "blankRows"),
                    ("待补材料", "heldRows"),
                    ("待核提示", "reviews"),
                ]) {
                    c.label(label(name, 12.5, MUTED));
                    c.label(
                        label(
                            txt(&selected[field]),
                            23.,
                            if field == "heldRows" && num(&selected[field]) > 0. {
                                AMBER
                            } else {
                                DEEP
                            },
                        )
                        .strong(),
                    );
                }
            });
            ui.add_space(5.);
            ui.separator();
            ui.label(label("本管段有效用量", 14., DEEP).strong());
            if arr(&selected["materials"]).is_empty() {
                ui.label(label("本段暂无参与汇总的材料。", 13., MUTED));
            } else {
                egui::Grid::new("wk-qty")
                    .min_col_width((ui.available_width() / 4. - 16.).max(56.))
                    .striped(true)
                    .spacing(vec2(9., 7.))
                    .show(ui, |ui| {
                        for head in ["类别", "数量", "单位", "来源行数"] {
                            ui.label(label(head, 12., MUTED));
                        }
                        ui.end_row();
                        for row in arr(&selected["materials"]) {
                            ui.label(label(cat_title(s(&row["category"])), 13.5, INK));
                            ui.label(label(txt(&row["quantity"]), 14., BLUE).strong());
                            ui.label(label(txt(&row["unit"]), 13.5, INK));
                            ui.label(label(txt(&row["rows"]), 13.5, INK));
                            ui.end_row();
                        }
                    });
            }
            if num(&selected["excludedRows"]) > 0. {
                ui.label(label(
                    format!(
                        "有 {} 行因单位或类别未列入匿名汇总，请回原表核对。",
                        txt(&selected["excludedRows"])
                    ),
                    13.,
                    AMBER,
                ));
            }
            ui.add_space(4.);
            ui.label(label(
                "同类别、同单位合计，仅供一段复核，不能代替按规格汇总的材料表。",
                12.,
                MUTED,
            ));
        });
        caption(ui, "配套与历史对照");
        card().show(ui, |ui| {
            ui.set_width((width - 38.).max(200.));
            ui.label(label(
                format!(
                    "法兰配套 {} 组　·　试算 {} 组　·　待核 {} 组　·　异常 {} 组",
                    txt(&fit["groups"]),
                    txt(&fit["automatic"]),
                    txt(&fit["pending"]),
                    txt(&fit["errors"])
                ),
                14.,
                DEEP,
            ));
            let cmp = if flag(&comparison["available"]) {
                format!(
                    "旧表 {} 组，数量差异 {}，缺行 {}，需分组核实 {}。",
                    txt(&comparison["groups"]),
                    txt(&comparison["quantityDifferences"]),
                    txt(&comparison["missingGroups"]),
                    txt(&comparison["ambiguousGroups"])
                )
            } else {
                "没有导入历史表，未计算历史数量差异。".into()
            };
            ui.label(label(cmp, 13., MUTED));
            if !self.details.is_empty() {
                ui.separator();
                for msg in self.details.iter().take(6) {
                    ui.label(label(format!("•  {msg}"), 13., MUTED));
                }
                if self.details.len() > 6 {
                    ui.label(label("其他提示请从主界面的数据检查查看。", 12., MUTED));
                }
            }
        });
        ui.add_space(9.);
        if let Some((_, at)) = self
            .preview
            .as_ref()
            .and_then(|p| p.shared_revision.as_ref())
        {
            let remaining = REVIEW_LIFETIME.saturating_sub(at.elapsed());
            if remaining.is_zero() {
                self.preview = None;
                self.notify("复核建议已过期，请重新发起复核。", true);
            } else {
                ui.ctx().request_repaint_after(remaining);
            }
        }
        if let Some(target) = self.preview.as_ref().map(|p| p.target) {
            card().fill(WARM).show(ui, |ui| {
                ui.set_width((width - 38.).max(200.));
                ui.label(label(
                    format!(
                        "{}　{} → {}",
                        self.heading,
                        if self.marked {
                            "待复核"
                        } else {
                            "未标记"
                        },
                        if target { "待复核" } else { "未标记" }
                    ),
                    15.,
                    AMBER,
                ));
                ui.label(label(
                    "本次只修改这一管段的复核标记，不更改材料或用量。",
                    13.,
                    MUTED,
                ));
                ui.horizontal(|ui| {
                    if primary(ui, "确认变更").clicked()
                        && let Err(e) = self.apply_mark(session)
                    {
                        self.notify(e, true)
                    }
                    if quiet(ui, "放弃预览").clicked() {
                        self.preview = None
                    }
                });
            });
        } else {
            ui.horizontal_wrapped(|ui| {
                if primary(
                    ui,
                    if self.marked {
                        "预览移除标记"
                    } else {
                        "生成复核预览"
                    },
                )
                .clicked()
                {
                    self.preview = Some(ReviewPlan {
                        target: !self.marked,
                        shared_revision: None,
                    });
                }
                if self.undo_mark == Some(session.rev)
                    && quiet(ui, "撤销本次标记").clicked()
                    && let Err(e) = self.undo(session)
                {
                    self.notify(e, true)
                }
                if action(ui, "查看发送范围").clicked() {
                    self.page = 2;
                    self.show_payload = true;
                }
            });
        }
    }
    fn assistant(&mut self, ui: &mut Ui, session: &Session) {
        caption(ui, "AI 软件与本地模型");
        if !tc_kitlink::installed() {
            ui.label(label(tc_kitlink::runtime::REPAIR, 14., AMBER));
            return;
        }
        let width = ui.available_width();
        card().show(ui, |ui| {
            ui.set_width((width - 38.).max(240.));
            ui.horizontal_wrapped(|ui| {
                let software = ui.selectable_label(!self.local, "AI 软件与网关").clicked();
                let local = ui.selectable_label(self.local, "本地推理").clicked();
                if (software && self.local) || (local && !self.local) {
                    self.stop_work();
                    self.local = local;
                    self.preview = None;
                    self.routes.clear();
                    self.chosen.clear();
                    self.reason.clear();
                    self.answer.clear();
                    if !self.test && tc_kitlink::installed() {
                        self.issue(if self.local { "local_list" } else { "apps" }, json!({}));
                    }
                }
                if self.work.is_none() && quiet(ui, "检测可用入口").clicked() {
                    self.issue(if self.local { "local_list" } else { "apps" }, json!({}));
                }
            });
            if !self.routes.is_empty() {
                let mut routes = vec![(String::new(), "选择已授权的模型入口".to_string())];
                routes.extend(self.routes.iter().map(|r| (r.key.clone(), r.label.clone())));
                if ui
                    .add_enabled_ui(self.work.is_none(), |ui| {
                        combo(
                            ui,
                            "wk-route",
                            &mut self.chosen,
                            &routes,
                            ui.available_width() - 8.,
                        )
                    })
                    .inner
                {
                    self.preview = None;
                    self.answer.clear();
                    self.reason.clear();
                    if !self.local && !self.chosen.is_empty() {
                        self.issue("app_choice", json!({"id":self.chosen}));
                    }
                }
            }
            if !self.reason.is_empty() {
                ui.label(label(&self.reason, 13., MUTED));
            }
            if self.local {
                ui.horizontal(|ui| {
                    if self
                        .routes
                        .iter()
                        .any(|r| r.key == self.chosen && !r.loaded)
                        && quiet(ui, "加载并连接").clicked()
                    {
                        self.issue("local_connect", json!({"id":self.chosen}));
                    }
                    if action(ui, "释放工作台启动的模型").clicked() {
                        self.issue("local_stop", json!({}));
                    }
                });
            }
            ui.label(label(
                "工作台已随统材助手安装。请选择自己的 AI 账号或本机模型。检测不会发送问题，问答可能使用所选服务的额度。",
                12.5,
                MUTED,
            ));
        });
        caption(ui, "发送范围");
        card().show(ui, |ui| {
            ui.set_width((width - 38.).max(240.));
            self.share_row(ui, session);
        });
        caption(ui, "提问");
        ui.horizontal_wrapped(|ui| {
            for (title, prompt) in [
                (
                    "问数量变化",
                    "请依据选区的历史对照统计说明数量发生了哪些变化。不确定的地方请列为待核。",
                ),
                (
                    "核对配套",
                    "请检查当前选区的法兰配套状态，按重要性给出需要人工核对的项目。",
                ),
                (
                    "复核建议",
                    "请只按匿名统计列出优先需要核实的三项问题，不推断未提供的具体工程数据。",
                ),
            ] {
                if quiet(ui, title).clicked() {
                    self.question = prompt.into()
                }
            }
        });
        ui.add(
            egui::TextEdit::multiline(&mut self.question)
                .hint_text("只发送所填问题和已授权的匿名统计。请勿输入客户、项目或账号信息。")
                .desired_width(f32::INFINITY)
                .desired_rows(3)
                .char_limit(4000),
        );
        ui.horizontal(|ui| {
            let enabled = self.work.is_none()
                && !self.question.trim().is_empty()
                && self.share.is_some()
                && self.routes.iter().any(|r| r.loaded && r.key == self.chosen);
            if ui
                .add_enabled(
                    enabled,
                    egui::Button::new(label("发送问题", 14., PAPER))
                        .fill(BLUE)
                        .min_size(vec2(108., 32.)),
                )
                .clicked()
            {
                let backend = if self.local { "local" } else { "software" };
                self.answer.clear();
                self.issue(
                    "ask",
                    json!({"backend":backend,"model":self.chosen,"question":self.question.trim()}),
                );
            }
            if action(ui, "清空问题与回答").clicked() {
                self.question.clear();
                self.answer.clear();
            }
        });
        if !self.answer.is_empty() {
            caption(ui, "本次回答");
            card().show(ui, |ui| {
                ui.set_width((width - 38.).max(240.));
                ui.label(label(&self.answer, 14., INK));
            });
        }
    }
    fn tools(&mut self, ui: &mut Ui, session: &Session) {
        caption(ui, "工具与接入");
        let width = ui.available_width();
        card().show(ui,|ui|{
   ui.set_width((width-38.).max(240.));
   ui.label(label("WorkbenchKit  ·  MCP",16.,DEEP).strong());
   ui.label(label("可读选区摘要、数量差异和法兰配套，也可提出复核预览。工具不能扩大选区、写入工程、确认或撤销修改。",13.,MUTED));
   ui.separator();self.share_row(ui,session);
   ui.horizontal_wrapped(|ui|{
    if primary(ui,"运行 MCP 自检").clicked(){self.issue("check",json!({}));}
    if quiet(ui,"生成客户端配置").clicked(){self.issue("config",json!({}));}
    if !self.config.is_empty()&&action(ui,"复制配置").clicked(){ui.ctx().copy_text(self.config.clone());self.notify("已复制本机配置。请勿公开包含路径的配置。",false);}
   });
   if !self.status.is_empty(){ui.label(label(&self.status,13.,if self.verified{OK}else{AMBER}));}
   if !self.config.is_empty(){
    ui.add(egui::TextEdit::multiline(&mut self.config.as_str()).desired_width(f32::INFINITY).desired_rows(6).font(egui::TextStyle::Monospace));
   }
  });
        caption(ui, "连接说明");
        card().show(ui,|ui|{
   ui.set_width((width-38.).max(240.));
   ui.label(label("内置 Rust 进程适配器　·　只读与预览",14.,DEEP));
   ui.label(label("工作台由统材助手自带，无需另装。外部客户端要使用当前安装目录生成的配置。主动共享后才能读取选区摘要，退出复核或切换管段后授权失效。",13.,MUTED));
  });
    }
    pub fn ui(&mut self, ui: &mut Ui, session: &mut Session) -> Option<String> {
        self.poll(ui.ctx());
        let mut next = None;
        if session.rev != self.epoch || session.p["id"] != self.doc_id {
            self.revoke();
            self.visible = false;
            return None;
        }
        egui::Frame::new()
            .fill(PAPER)
            .inner_margin(egui::Margin::symmetric(16, 9))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    if quiet(ui, "‹  返回工程").clicked() {
                        self.leave()
                    }
                    ui.separator();
                    logo(ui, 25.);
                    ui.label(label("智能复核", 17., DEEP).strong());
                    if tc_kitlink::installed() {
                        ui.label(label(
                            format!("内置 WorkbenchKit {}", tc_kitlink::runtime::VERSION),
                            14.,
                            BLUE,
                        ))
                        .on_hover_text("已随统材助手安装。AI 问答使用本机已配置的账号或模型。");
                    } else {
                        ui.label(label("工作台组件不完整", 14., AMBER))
                            .on_hover_text(tc_kitlink::runtime::REPAIR);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if self.share.is_some() {
                            pill(ui, "匿名统计已共享", true)
                        } else {
                            pill(ui, "仅本机", false)
                        }
                        if self.test {
                            ui.label(label("验收模式", 12., MUTED));
                        }
                    });
                });
            });
        if !self.visible {
            return None;
        }
        let height = ui.available_height();
        ui.add_space(8.);
        ui.horizontal_top(|ui| {
            ui.add_space(10.);
            ui.allocate_ui_with_layout(
                vec2(268., height - 24.),
                Layout::top_down(Align::Min),
                |ui| {
                    card().show(ui, |ui| {
                        ui.set_width(230.);
                        ui.set_min_height(height - 55.);
                        ui.set_max_height(height - 55.);
                        self.scope(ui, session);
                    });
                },
            );
            ui.add_space(8.);
            let size = vec2((ui.available_width() - 16.).max(410.), height - 24.);
            ui.allocate_ui_with_layout(size, Layout::top_down(Align::Min), |ui| {
                ui.set_max_size(size);
                ui.horizontal(|ui| {
                    for (i, name) in ["选区复核", "AI 问答", "MCP 接入"].iter().enumerate()
                    {
                        if ui
                            .add_sized(
                                [117., 32.],
                                egui::Button::new(label(
                                    *name,
                                    14.,
                                    if i == self.page { PAPER } else { BLUE },
                                ))
                                .fill(if i == self.page {
                                    BLUE
                                } else {
                                    PAPER
                                }),
                            )
                            .clicked()
                        {
                            self.page = i;
                            if i == 1
                                && !self.test
                                && self.routes.is_empty()
                                && self.work.is_none()
                                && tc_kitlink::installed()
                            {
                                self.issue(
                                    if self.local { "local_list" } else { "apps" },
                                    json!({}),
                                );
                            }
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if !self.line.is_empty() && action(ui, "定位到此管段").clicked() {
                            next = Some(self.line.clone());
                            self.leave();
                        }
                    });
                });
                if let Some(work) = &self.work {
                    let msg = match work.key.as_str() {
                        "ask" => "正在请求所选模型…",
                        "check" => "正在运行本机 MCP 自检…",
                        _ => "正在连接 WorkbenchKit…",
                    };
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(label(msg, 13., BLUE));
                        if action(ui, "取消").clicked() {
                            self.stop_work();
                            self.notify("已停止等待。网络请求可能已送达所选服务。", false);
                        }
                    });
                }
                if !self.notice.is_empty() {
                    ui.label(label(
                        &self.notice,
                        13.,
                        if self.error { ERROR } else { OK },
                    ));
                }
                egui::ScrollArea::vertical()
                    .id_salt(("studio", self.page))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if self.line.is_empty() && self.page != 2 {
                            ui.label(label(
                                "当前工程没有管段。请先录入管号，或从 MCP 接入页运行自检。",
                                15.,
                                MUTED,
                            ));
                        } else {
                            match self.page {
                                0 => self.review(ui, session),
                                1 => self.assistant(ui, session),
                                _ => self.tools(ui, session),
                            }
                        }
                        ui.add_space(12.);
                    });
            });
        });
        next
    }
}
impl Drop for Studio {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;
    fn session(root: &Path) -> Session {
        let mut p = tc_catalog::Catalog::public().demo();
        p["name"] = json!("不要共享名称");
        p["lines"][0]["items"][1]["note"] = json!("私有备注不可出现在摘要中");
        Session::start(Store::new(root).unwrap(), p).unwrap().0
    }
    #[test]
    fn review_is_private_until_context_consent_and_clears_on_new_selection() {
        let base = tempfile::tempdir().unwrap();
        let root = base.path();
        let s = session(root);
        let mut panel = Studio::new(root, false);
        let id = txt(&s.p["lines"][0]["id"]);
        panel.enter(&s, &id).unwrap();
        let context = || tc_workbench::dispatch(root, &json!({"op":"context"})).unwrap();
        assert_eq!(context()["data"]["shared"], false);
        assert!(panel.work.is_none());
        panel.share_summary(&s).unwrap();
        let a = context();
        assert_eq!(a["data"]["shared"], true);
        let visible = a.to_string();
        for x in [
            "不要共享名称",
            "私有备注不可出现在摘要中",
            s.p["lines"][0]["tag"].as_str().unwrap(),
            &id,
        ] {
            assert!(!visible.contains(x));
        }
        let old = panel.share.as_ref().unwrap().revision().to_string();
        panel.select(&s, &txt(&s.p["lines"][1]["id"])).unwrap();
        assert_eq!(context()["data"]["shared"], false);
        panel.share_summary(&s).unwrap();
        assert_ne!(panel.share.as_ref().unwrap().revision(), old);
        let q = json!({"op":"read","args":{},"name":"selection_summary","revision":old});
        assert!(tc_workbench::dispatch(root, &q).is_err());
        panel.leave();
        assert_eq!(context()["data"]["shared"], false);
    }
    #[test]
    fn marking_is_local_version_bound_reversible_and_does_not_change_totals() {
        let base = tempfile::tempdir().unwrap();
        let root = base.path();
        let mut session = session(root);
        let mut panel = Studio::new(root, true);
        let id = txt(&session.p["lines"][0]["id"]);
        panel.enter(&session, &id).unwrap();
        assert!(panel.apply_mark(&mut session).is_err());
        let before = session.report["totals"].clone();
        panel.preview = Some(ReviewPlan {
            target: !panel.marked,
            shared_revision: None,
        });
        panel.apply_mark(&mut session).unwrap();
        assert_eq!(session.report["totals"], before);
        assert!(
            arr(&session.report["issues"])
                .iter()
                .any(|x| x["code"] == "WORKBENCH_REVIEW" && x["lineId"] == id)
        );
        session.flush(true).unwrap();
        panel.undo(&mut session).unwrap();
        assert!(!flag(&session.p["reviewFlags"][&id]));
        panel.preview = Some(ReviewPlan {
            target: !panel.marked,
            shared_revision: None,
        });
        let item = txt(&session.p["lines"][0]["items"][1]["id"]);
        session.cell(&item, "qty", "1").unwrap();
        assert!(panel.apply_mark(&mut session).is_err())
    }
    #[test]
    fn vanished_model_is_not_automatically_substituted() {
        let items = json!({"apps":[{"label":"入口","routes":[{"id":"x","name":"某模型"}]}],"previousUnavailable":true,"recommendation":{"route":"x"}});
        let (options, current, reason) = parse_routes(&items, false);
        assert_eq!(options.len(), 1);
        assert!(current.is_empty());
        assert!(reason.contains("不可用"));
    }
}

#[cfg(test)]
mod lifecycle {
    use super::*;
    use crate::store::Store;
    #[test]
    fn shutdown_cancels_and_joins_retired_panel_threads_before_returning() {
        let tmp = tempfile::tempdir().unwrap();
        let mut panel = Studio::new(tmp.path(), false);
        let cancel = Arc::new(AtomicBool::new(false));
        let finished = Arc::new(AtomicBool::new(false));
        let done = finished.clone();
        let flag = cancel.clone();
        let old = panel.client.clone();
        panel.work = Some(Running {
            key: "ask".into(),
            route: String::new(),
            local: true,
            cancel,
            result: mpsc::channel().1,
            revision: String::new(),
        });
        panel.workers.push(std::thread::spawn(move || {
            let start = Instant::now();
            while !flag.load(Ordering::Acquire) && start.elapsed() < Duration::from_secs(2) {
                std::thread::sleep(Duration::from_millis(5));
            }
            std::thread::sleep(Duration::from_millis(20));
            drop(old);
            done.store(flag.load(Ordering::Acquire), Ordering::Release);
        }));
        panel.leave();
        panel.shutdown();
        assert!(finished.load(Ordering::Acquire));
        assert!(panel.workers.is_empty());
        panel.shutdown();
    }
    #[test]
    fn model_proposals_release_every_ticket_and_never_accept_other_changes() {
        let mut data = json!({"revision":"rev1","preview":{"id":"84901360-c69d-4611-af59-2767ca2fe010",
            "revision":"rev1","name":"preview_review","status":"awaiting_user",
            "changes":[{"scope":"selected_line","action":"mark_for_review"}]}});
        let mut calls = 0;
        for _ in 0..15 {
            let proposed = local_proposal(data.clone(), |id| {
                assert_eq!(id, data["preview"]["id"]);
                calls += 1;
                Ok(json!({"ok":true}))
            })
            .unwrap();
            assert_eq!(proposed["preview"]["status"], "local_review");
            assert!(proposed["preview"]["id"].is_null());
        }
        assert_eq!(calls, 15);
        assert!(local_proposal(data.clone(), |_| Ok(json!({"ok":false}))).is_err());
        data["preview"]["revision"] = json!("rev2");
        assert!(local_proposal(data.clone(), |_| Ok(json!({"ok":true}))).is_err());
        data["revision"] = json!("rev2");
        data["preview"]["changes"][0]["scope"] = json!("project");
        assert!(local_proposal(data, |_| Ok(json!({"ok":true}))).is_err());
        assert_eq!(
            local_proposal(json!({"text":"query"}), |_| panic!()).unwrap()["text"],
            "query"
        );
    }
    #[test]
    fn model_preview_is_idempotent_and_expires_on_revoke() {
        let t = tempfile::tempdir().unwrap();
        let (mut d, _) = Session::start(
            Store::new(t.path()).unwrap(),
            tc_catalog::Catalog::public().demo(),
        )
        .unwrap();
        let mut ui = Studio::new(t.path(), false);
        let line = txt(&d.p["lines"][0]["id"]);
        ui.enter(&d, &line).unwrap();
        let suggest = |ui: &mut Studio| {
            let revision = ui.share.as_ref().unwrap().revision().to_owned();
            ui.consume("ask",json!({"text":"复核","revision":revision,"preview":{"status":"local_review","name":"preview_review"}})).unwrap();
        };
        ui.share_summary(&d).unwrap();
        suggest(&mut ui);
        ui.revoke();
        assert!(ui.apply_mark(&mut d).is_err());
        ui.share_summary(&d).unwrap();
        suggest(&mut ui);
        ui.preview
            .as_mut()
            .unwrap()
            .shared_revision
            .as_mut()
            .unwrap()
            .1 -= REVIEW_LIFETIME;
        assert!(ui.apply_mark(&mut d).unwrap_err().contains("过期"));
        assert!(!ui.marked);
        suggest(&mut ui);
        ui.apply_mark(&mut d).unwrap();
        assert!(ui.marked);
        let saved = d.rev;
        ui.share_summary(&d).unwrap();
        suggest(&mut ui);
        assert!(ui.preview.is_none());
        assert!(ui.marked);
        assert_eq!(d.rev, saved);
        ui.revoke();
        assert!(ui.apply_mark(&mut d).is_err());
    }
    #[test]
    fn model_switch_discards_an_old_connection_and_new_failure_invalidates_mcp_success() {
        let t = tempfile::tempdir().unwrap();
        let mut panel = Studio::new(t.path(), true);
        panel.chosen = "b".into();
        panel.local = true;
        panel.routes.push(Route {
            key: "b".into(),
            label: "B".into(),
            loaded: false,
        });
        let (tx, rx) = mpsc::channel();
        tx.send(Ok(json!({"id":"a-new"}))).unwrap();
        panel.work = Some(Running {
            key: "local_connect".into(),
            local: true,
            route: "a".into(),
            cancel: Arc::new(AtomicBool::new(false)),
            result: rx,
            revision: String::new(),
        });
        panel.poll(&egui::Context::default());
        assert!(!panel.routes[0].loaded);
        assert_eq!(panel.chosen, "b");
        panel.verified = true;
        panel.status = "之前通过".into();
        panel.issue("check", json!({}));
        assert!(!panel.verified && panel.status.is_empty());
    }
}
