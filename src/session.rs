//! The user's working document, independent of the current presentation.
use crate::{
    model::*,
    store::{Entry, LIMIT, MAX_UNITS, Store, Worker, project_bytes, restored},
    thermal::calculate as base_report,
};
use serde_json::json;
use std::{
    collections::VecDeque,
    sync::mpsc::{Receiver, TryRecvError},
    time::{Duration, Instant},
};

fn calculate(p: &V) -> Result<V> {
    let mut r = base_report(p)?;
    if let Some(flags) = p["reviewFlags"].as_object() {
        for l in arr(&p["lines"]) {
            let id = s(&l["id"]);
            if !flags.get(id).is_some_and(flag) {
                continue;
            }
            let issue = json!({"lineId":id,"id":"","cat":"","code":"WORKBENCH_REVIEW","level":"review","tag":l["tag"],"msg":"已手工标记待复核，可在智能复核中取消。"});
            if let Some(all) = r["issues"].as_array_mut() {
                all.push(issue.clone());
            }
            if let Some(local) = r["byLine"][id]["issues"].as_array_mut() {
                local.push(issue);
            }
        }
    }
    Ok(r)
}
const SNAPSHOT_BYTES: usize = 48 * 1024 * 1024;
const CELL_CHARS: usize = 512;
// Even a JSON-escaped control character takes at most six bytes. The remaining
// space covers the property names, fitChecked and a new RFC 3339 timestamp.
const CELL_GROWTH: usize = CELL_CHARS * 6 + 128;

fn cell_snapshot(p: &V) -> Result<(Vec<u8>, bool)> {
    let text = serde_json::to_string(p).map_err(|e| e.to_string())?;
    let units = if text.len() > MAX_UNITS - CELL_GROWTH {
        text.encode_utf16().count()
    } else {
        text.len()
    };
    if text.len() as u64 > LIMIT || units > MAX_UNITS {
        return Err("工程超过 2500 万字符或 60 MB，请撤销或拆分".into());
    }
    let needs_check = text.len() > LIMIT as usize - CELL_GROWTH || units > MAX_UNITS - CELL_GROWTH;
    Ok((text.into_bytes(), needs_check))
}

fn restore_timestamp(p: &mut V, updated: Option<V>) {
    if let Some(updated) = updated {
        p["updated"] = updated;
    } else if let Some(obj) = p.as_object_mut() {
        obj.remove("updated");
    }
}

#[derive(Default)]
struct Snapshots {
    items: VecDeque<Vec<u8>>,
    bytes: usize,
}
impl Snapshots {
    fn push(&mut self, v: Vec<u8>) {
        self.bytes += v.len();
        self.items.push_back(v);
        while self.items.len() > 32 || (self.bytes > SNAPSHOT_BYTES && self.items.len() > 1) {
            if let Some(old) = self.items.pop_front() {
                self.bytes -= old.len();
            }
        }
    }
    fn pop(&mut self) -> Option<Vec<u8>> {
        let v = self.items.pop_back()?;
        self.bytes -= v.len();
        Some(v)
    }
}
pub struct Session {
    pub p: V,
    pub report: V,
    pub rev: u64,
    pub report_rev: u64,
    worker: Worker,
    clock: Instant,
    persisted: bool,
    saved: u64,
    in_flight: Option<u64>,
    calc: Option<(u64, Receiver<Result<V>>)>,
    undo: Snapshots,
    redo: Snapshots,
    pub fault: Option<String>,
    pub calc_error: Option<String>,
}
impl Session {
    pub fn start(mut store: Store, default: V) -> Result<(Self, Option<String>)> {
        let mut warning = None;
        let mut persisted = false;
        let mut initial = match store
            .last()
            .and_then(|id| id.map(|id| store.read(&id, false)).transpose())
        {
            Ok(Some(q)) => {
                persisted = true;
                q
            }
            Ok(None) => default,
            Err(e) => {
                warning = Some(format!(
                    "无法打开上次工程，已保留原件。请从“打开工程”检查上一存档。{e}"
                ));
                default
            }
        };
        normalized(&mut initial);
        let report = calculate(&initial)?;
        Ok((
            Self {
                p: initial,
                report,
                rev: 1,
                report_rev: 1,
                worker: Worker::start(store),
                clock: Instant::now(),
                persisted,
                saved: 1,
                in_flight: None,
                calc: None,
                undo: Snapshots::default(),
                redo: Snapshots::default(),
                fault: None,
                calc_error: None,
            },
            warning,
        ))
    }
    pub fn busy(&self) -> bool {
        self.in_flight.is_some() || self.stale() || self.changed()
    }
    pub fn stale(&self) -> bool {
        self.report_rev != self.rev
    }
    pub fn changed(&self) -> bool {
        self.saved != self.rev
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.items.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.items.is_empty()
    }
    pub fn status(&self) -> &str {
        if self.fault.is_some() {
            "保存失败"
        } else if self.calc_error.is_some() {
            "核算异常"
        } else if self.stale() {
            "正在核算"
        } else if self.in_flight.is_some() {
            "正在保存"
        } else if self.changed() {
            "待保存"
        } else if !self.persisted {
            "内置演示"
        } else {
            "已保存"
        }
    }
    fn mark(&mut self) {
        self.rev += 1;
        self.clock = Instant::now();
        self.fault = None;
        self.calc_error = None;
    }
    fn commit(&mut self, previous: Vec<u8>, next: Option<V>) {
        self.undo.push(previous);
        self.redo = Snapshots::default();
        self.mark();
        if let Some(r) = next {
            self.report = r;
            self.report_rev = self.rev
        }
    }
    /// Structural changes are all-or-nothing. Invalid tables must never replace a working project.
    pub fn edit<F>(&mut self, apply: F) -> Result<()>
    where
        F: FnOnce(&mut V) -> Result<()>,
    {
        let mut next = self.p.clone();
        apply(&mut next)?;
        if next == self.p {
            return Ok(());
        }
        next["updated"] = json!(now());
        tc_mto::validate(&next)?;
        let report = calculate(&next)?;
        let before = project_bytes(&self.p)?;
        self.p = next;
        self.commit(before, Some(report));
        Ok(())
    }
    /// Committing a single cell defers calculation and disk I/O; rapid edits are coalesced.
    pub fn cell(&mut self, id: &str, k: &str, v: &str) -> Result<()> {
        if !matches!(
            k,
            "name"
                | "qty"
                | "dn"
                | "grade"
                | "spec"
                | "material"
                | "standard"
                | "pn"
                | "unit"
                | "note"
                | "joints"
                | "gasket"
                | "weight"
                | "thermal"
        ) {
            return Err("此列从管段派生，请修改对应管号".into());
        }
        if v.chars().count() > CELL_CHARS {
            return Err("材料字段超过 512 字符".into());
        }
        let (i, j) = locate_item(&self.p, id).ok_or("材料行已变化，请重新选择")?;
        let old = &self.p["lines"][i]["items"][j];
        if txt(&old[k]) == v.trim() {
            return Ok(());
        }
        let (previous, needs_check) = cell_snapshot(&self.p)?;
        let rollback = needs_check.then(|| (old.clone(), self.p.get("updated").cloned()));
        let item = &mut self.p["lines"][i]["items"][j];
        item[k] = json!(v.trim());
        if matches!(
            k,
            "name" | "dn" | "pn" | "grade" | "spec" | "material" | "standard"
        ) {
            item["fitChecked"] = json!(false);
        }
        self.p["updated"] = json!(now());
        if let Some((item, updated)) = rollback
            && let Err(error) = project_bytes(&self.p)
        {
            self.p["lines"][i]["items"][j] = item;
            restore_timestamp(&mut self.p, updated);
            return Err(error);
        }
        self.commit(previous, None);
        Ok(())
    }
    pub fn refresh(&mut self) -> Result<()> {
        if self.stale() {
            self.report = calculate(&self.p)?;
            self.calc_error = None;
            self.report_rev = self.rev;
        }
        Ok(())
    }
    pub fn undo(&mut self, forward: bool) -> Result<()> {
        let (a, b) = if forward {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        let raw = a.items.back().ok_or(if forward {
            "没有可以重做的操作"
        } else {
            "没有可以撤销的操作"
        })?;
        let mut restored: V = serde_json::from_slice(raw).map_err(|e| e.to_string())?;
        let timestamp = restored.get("updated").cloned();
        restored["updated"] = json!(now());
        if raw.len() > MAX_UNITS - 64 && project_bytes(&restored).is_err() {
            // A valid snapshot may only fit with its original timestamp.
            restore_timestamp(&mut restored, timestamp);
        }
        let report = calculate(&restored)?;
        // Recovery must not depend on an already oversized document being
        // serializable as a valid redo target. Never consume a failed undo.
        if let Ok(current) = project_bytes(&self.p) {
            b.push(current);
        } else {
            *b = Snapshots::default();
        }
        a.pop();
        self.p = restored;
        self.mark();
        self.report = report;
        self.report_rev = self.rev;
        Ok(())
    }
    fn queue_save(&mut self) -> Result<()> {
        if self.in_flight.is_some() || !self.changed() {
            return Ok(());
        }
        self.send_save(project_bytes(&self.p)?)
    }
    fn send_save(&mut self, data: Vec<u8>) -> Result<()> {
        self.worker.save(s(&self.p["id"]), self.rev, data)?;
        self.in_flight = Some(self.rev);
        Ok(())
    }
    fn receive(&mut self, event: crate::store::Receipt) {
        if event.id != s(&self.p["id"]) || self.in_flight != Some(event.version) {
            return;
        }
        self.in_flight = None;
        match event.result {
            Ok(()) => {
                self.saved = event.version;
                self.persisted = true;
                self.fault = None
            }
            Err(e) => self.fault = Some(e),
        }
    }
    pub fn tick(&mut self) -> bool {
        while let Ok(event) = self.worker.results.try_recv() {
            self.receive(event)
        }
        let mut new_report = false;
        if let Some((v, rx)) = &self.calc {
            let id = *v;
            let done = match rx.try_recv() {
                Ok(x) => Some(x),
                Err(TryRecvError::Disconnected) => Some(Err("计算任务中断".into())),
                Err(TryRecvError::Empty) => None,
            };
            if let Some(out) = done {
                self.calc = None;
                if id == self.rev {
                    match out {
                        Ok(r) => {
                            self.report = r;
                            self.report_rev = id;
                            self.calc_error = None;
                            new_report = true
                        }
                        Err(e) => self.calc_error = Some(e),
                    }
                }
            }
        }
        if self.stale()
            && self.calc_error.is_none()
            && self.calc.is_none()
            && self.clock.elapsed() >= Duration::from_millis(60)
        {
            let job = self.p.clone();
            let (tx, rx) = std::sync::mpsc::channel();
            self.calc = Some((self.rev, rx));
            std::thread::spawn(move || {
                let _ = tx.send(calculate(&job));
            });
        }
        if self.changed()
            && self.fault.is_none()
            && self.clock.elapsed() >= Duration::from_millis(600)
            && !self.stale()
            && let Err(e) = self.queue_save()
        {
            self.fault = Some(e)
        }
        new_report
    }
    pub fn flush(&mut self, explicit: bool) -> Result<()> {
        self.refresh()?;
        if explicit && !self.persisted && !self.changed() {
            let timestamp = self.p.get("updated").cloned();
            self.p["updated"] = json!(now());
            let data = project_bytes(&self.p).or_else(|_| {
                restore_timestamp(&mut self.p, timestamp);
                project_bytes(&self.p)
            })?;
            self.mark();
            self.report_rev = self.rev;
            self.send_save(data)?;
        }
        self.fault = None;
        while self.in_flight.is_some() || self.changed() {
            self.queue_save()?;
            let receipt = self
                .worker
                .results
                .recv_timeout(Duration::from_secs(60))
                .map_err(|_| "本机存档等待超时，请稍后重试")?;
            self.receive(receipt);
            if let Some(e) = &self.fault {
                return Err(e.clone());
            }
        }
        Ok(())
    }
    pub fn list(&mut self) -> Result<Vec<Entry>> {
        self.flush(false)?;
        self.worker.list()
    }
    /// Returns a disk snapshot after any already queued writes. This does not
    /// commit editor drafts or wait for a pending autosave debounce.
    pub fn list_async(&self) -> Result<Receiver<Result<Vec<Entry>>>> {
        self.worker.list_async()
    }
    pub fn open(&mut self, id: &str, previous: bool) -> Result<()> {
        self.flush(false)?;
        if previous {
            let p = self.worker.read(id, true)?;
            self.switch(restored(p, "上版恢复"), true)
        } else {
            let (p, fingerprint) = self.worker.candidate(id)?;
            let r = calculate(&p)?;
            self.worker.accept(id, fingerprint)?;
            self.accept_project(p, r, true);
            Ok(())
        }
    }
    fn accept_project(&mut self, p: V, r: V, persisted: bool) {
        self.p = p;
        self.report = r;
        self.persisted = persisted;
        self.rev += 1;
        self.report_rev = self.rev;
        self.saved = self.rev;
        self.in_flight = None;
        self.calc = None;
        self.fault = None;
        self.calc_error = None;
        self.undo = Snapshots::default();
        self.redo = Snapshots::default();
    }
    pub fn switch(&mut self, mut project: V, save_new: bool) -> Result<()> {
        self.flush(false)?;
        normalized(&mut project);
        self.activate(project, save_new)
    }
    fn activate(&mut self, mut project: V, save_new: bool) -> Result<()> {
        if save_new {
            project["updated"] = json!(now());
        }
        tc_mto::validate(&project)?;
        let report = calculate(&project)?;
        if save_new {
            self.worker.create_validated(&project)?;
        }
        self.accept_project(project, report, save_new);
        Ok(())
    }
    pub fn copy_as(&mut self, mut p: V) -> Result<()> {
        while self.in_flight.is_some() {
            let event = self
                .worker
                .results
                .recv_timeout(Duration::from_secs(60))
                .map_err(|_| "等待保存超时")?;
            self.receive(event)
        }
        p["id"] = json!(tc_mto::uid());
        self.activate(p, true)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn session(root: &std::path::Path) -> Session {
        Session::start(
            Store::new(root).unwrap(),
            tc_catalog::Catalog::public().demo(),
        )
        .unwrap()
        .0
    }

    #[test]
    fn failed_reopen_preserves_the_old_baseline_and_external_edits() {
        let temp = tempfile::tempdir().unwrap();
        let mut x = session(temp.path());
        x.flush(true).unwrap();
        let id = txt(&x.p["id"]);
        let mut external = Store::new(temp.path()).unwrap();
        let mut doc = external.read(&id, false).unwrap();
        doc["name"] = json!("外部修改");
        external.save(&id, &project_bytes(&doc).unwrap()).unwrap();
        let last = temp.path().join("last.txt");
        let old = temp.path().join("previous-pointer");
        fs::rename(&last, &old).unwrap();
        fs::create_dir(&last).unwrap();
        assert!(x.open(&id, false).is_err());
        assert_ne!(x.p["name"], doc["name"]);
        fs::remove_dir(&last).unwrap();
        fs::rename(&old, &last).unwrap();
        x.cell(&first_item(&x.p), "note", "本地修改").unwrap();
        assert!(x.flush(true).unwrap_err().contains("其他位置修改"));
        assert!(x.changed());
        assert_eq!(external.read(&id, false).unwrap()["name"], doc["name"]);
        x.copy_as(x.p.clone()).unwrap();
        assert_ne!(x.p["id"], id);
        assert_eq!(x.p["lines"][0]["items"][0]["note"], "本地修改");
        assert_eq!(external.read(&id, false).unwrap()["name"], doc["name"]);
    }

    #[test]
    fn unrelated_receipts_cannot_acknowledge_a_failed_switch_or_an_autosave() {
        let temp = tempfile::tempdir().unwrap();
        let mut x = session(temp.path());
        x.flush(true).unwrap();
        let id = txt(&x.p["id"]);
        let rev = x.rev;
        // Simulate a late successful receipt in the shared autosave queue.
        x.worker
            .save(&id, rev + 1, project_bytes(&x.p).unwrap())
            .unwrap();
        let next = restored(x.p.clone(), "新工程");
        let path = temp
            .path()
            .join("Projects")
            .join(format!("{}.tcproj", s(&next["id"])));
        fs::create_dir(&path).unwrap();
        assert!(x.switch(next.clone(), true).is_err());
        assert_eq!(x.p["id"], id);
        assert_eq!(x.rev, rev);
        assert!(!path.is_file());
        x.tick();
        assert_eq!(x.saved, rev);
        x.cell(&first_item(&x.p), "note", "保存新版").unwrap();
        x.queue_save().unwrap();
        x.receive(crate::store::Receipt {
            id: id.clone(),
            version: rev,
            result: Ok(()),
        });
        assert_eq!(x.in_flight, Some(x.rev));
        assert!(x.changed());
        let rows = x.list_async().unwrap().recv().unwrap().unwrap();
        assert!(rows.iter().any(|e| e.id == id && !e.damaged));
        x.flush(false).unwrap();
        assert_eq!(x.saved, x.rev);
        fs::remove_dir(&path).unwrap();
        x.switch(next.clone(), true).unwrap();
        assert_eq!(x.p["id"], next["id"]);
        assert!(path.is_file());
        assert_eq!(x.status(), "已保存");
    }

    #[test]
    fn invalid_history_entry_is_not_consumed_by_failed_undo() {
        let tmp = tempfile::tempdir().unwrap();
        let mut x = session(tmp.path());
        let rev = x.rev;
        x.undo.push(b"{".to_vec());
        assert!(x.undo(false).is_err());
        assert!(x.can_undo());
        assert!(!x.can_redo());
        assert_eq!(x.rev, rev);
    }

    #[test]
    fn cell_overflow_rolls_back_at_both_real_limits_and_undo_still_works() {
        let tmp = tempfile::tempdir().unwrap();
        for symbol in ["a", "中"] {
            let mut x = session(tmp.path());
            let id = first_item(&x.p);
            x.cell(&id, "note", "可撤销").unwrap();
            x.p["lines"][0]["items"][0]["fitChecked"] = json!(true);
            let rev = x.rev;
            let prior = x.p["lines"][0]["items"][0].clone();
            let timestamp = x.p["updated"].clone();
            // Each synthetic field stays below the per-field limit.
            const N: usize = 3200;
            x.p["padding"] = json!(vec![""; N]);
            let base = serde_json::to_string(&x.p).unwrap();
            let count = if symbol.is_ascii() {
                MAX_UNITS - base.encode_utf16().count() - 28
            } else {
                (LIMIT as usize - base.len() - 28) / symbol.len()
            };
            for (i, chunk) in x.p["padding"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .enumerate()
            {
                *chunk = V::String(symbol.repeat(count / N + usize::from(i < count % N)));
            }
            tc_mto::validate(&x.p).unwrap();
            let error = x.cell(&id, "name", &symbol.repeat(256)).unwrap_err();
            assert!(error.contains("60 MB"));
            assert_eq!(x.p["lines"][0]["items"][0], prior);
            assert_eq!(x.p["updated"], timestamp);
            assert_eq!(x.rev, rev);
            assert_eq!(x.undo.items.len(), 1);
            assert!(!x.can_redo());
            // Simulate a legacy in-memory overflow, too. Its invalid state
            // must not prevent recovery or become a redo target.
            if !symbol.is_ascii() {
                x.p["overflow"] = json!(symbol.repeat(256));
            }
            x.undo(false).unwrap();
            assert_eq!(x.can_redo(), symbol.is_ascii());
            x.flush(true).unwrap();
            assert_eq!(x.status(), "已保存");
        }
    }

    #[test]
    fn undo_redo_and_active_open_do_not_replace_last_backup() {
        let temp = tempfile::tempdir().unwrap();
        let doc = tc_catalog::Catalog::public().demo();
        let id = txt(&doc["lines"][0]["items"][1]["id"]);
        let project = txt(&doc["id"]);
        let (mut x, _) = Session::start(Store::new(temp.path()).unwrap(), doc).unwrap();
        assert!(x.list().unwrap().is_empty());
        x.flush(true).unwrap();
        x.cell(&id, "qty", "13.125").unwrap();
        x.flush(false).unwrap();
        x.undo(false).unwrap();
        assert_eq!(x.p["lines"][0]["items"][1]["qty"], "12.5");
        x.undo(true).unwrap();
        x.flush(true).unwrap();
        let file = temp.path().join(format!("Projects/{project}.tcproj.bak"));
        let copy = std::fs::read(&file).unwrap();
        x.open(&project, false).unwrap();
        x.flush(true).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), copy);
        x.open(&project, true).unwrap();
        assert_ne!(x.p["id"], project);
        assert_eq!(x.list().unwrap().len(), 2);
    }
    #[test]
    fn failed_structural_change_keeps_valid_project() {
        let temp = tempfile::tempdir().unwrap();
        let doc = tc_catalog::Catalog::public().demo();
        let (mut x, _) = Session::start(Store::new(temp.path()).unwrap(), doc.clone()).unwrap();
        assert!(
            x.edit(|p| {
                p["id"] = json!("invalid");
                Ok(())
            })
            .is_err()
        );
        assert_eq!(x.p["id"], doc["id"]);
        assert!(!x.changed());
    }
}
