//! Local project store. Opening never rewrites a project. A failed write keeps the last readable data.
use crate::model::*;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeSet, HashMap},
    fs::{self, File, OpenOptions, TryLockError},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::Duration,
};

pub const LIMIT: u64 = 60_000_000;
pub(crate) const MAX_UNITS: usize = 25_000_000;
pub(crate) type Fingerprint = [u8; 32];
fn digest(data: &[u8]) -> Fingerprint {
    Sha256::digest(data).into()
}
fn regular(path: &Path) -> Result<u64> {
    let meta =
        fs::symlink_metadata(path).map_err(|e| format!("读取 {} 失败：{e}", path.display()))?;
    if !meta.is_file() || meta.file_type().is_symlink() {
        return Err("请选择普通本地文件".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err("项目文件不能是重解析点".into());
        }
    }
    Ok(meta.len())
}
pub fn read_small(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let len = regular(path)?;
    if len > limit {
        return Err(format!("文件超过 {} MB，请拆分后打开", limit / 1_000_000));
    }
    let mut buf = Vec::with_capacity(len as usize);
    File::open(path)
        .map_err(|e| e.to_string())?
        .take(limit + 1)
        .read_to_end(&mut buf)
        .map_err(|e| e.to_string())?;
    if buf.len() as u64 > limit {
        return Err("文件在读取期间超出容量".into());
    }
    Ok(buf)
}
#[cfg(windows)]
fn publish(src: &Path, dest: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    };
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let a = wide(src);
    let b = wide(dest);
    // SAFETY: both wide buffers are NUL-terminated and remain alive during the call.
    let ok = unsafe {
        MoveFileExW(
            a.as_ptr(),
            b.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if ok == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}
#[cfg(not(windows))]
fn publish(src: &Path, dest: &Path) -> std::io::Result<()> {
    fs::rename(src, dest)
}
pub fn atomic_write(path: &Path, data: &[u8]) -> Result<()> {
    let parent = path.parent().ok_or("目标目录无效")?;
    if path.exists() {
        regular(path)?;
    }
    if !parent.as_os_str().is_empty() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = parent.join(format!(".tc-{}.tmp", tc_mto::uid()));
    let mut h = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .map_err(|e| format!("无法建立临时文件：{e}"))?;
    let result = h.write_all(data).and_then(|_| h.sync_all());
    drop(h);
    if let Err(e) = result.and_then(|_| publish(&tmp, path)) {
        let _ = fs::remove_file(&tmp);
        return Err(format!(
            "无法写入 {}，请确认权限与文件是否占用：{e}",
            path.display()
        ));
    }
    Ok(())
}
pub fn project_bytes(p: &V) -> Result<Vec<u8>> {
    tc_mto::project_text(p).map(String::into_bytes)
}
fn decode(b: &[u8], expected: Option<&str>) -> Result<V> {
    let mut doc: V = serde_json::from_slice(b.strip_prefix(&[239, 187, 191]).unwrap_or(b))
        .map_err(|e| format!("工程格式不完整，原件已保留。{e}"))?;
    if expected.is_some_and(|id| doc["id"] != id) {
        return Err("工程标识与文件名不符，未打开".into());
    }
    tc_mto::validate(&doc)?;
    let field_count = doc.as_object().map(|fields| fields.len());
    normalized(&mut doc);
    // Validation already measured the canonical JSON. Only newly inserted
    // defaults can increase its size, including files just below the limit.
    if field_count != doc.as_object().map(|fields| fields.len()) {
        project_bytes(&doc)?;
    }
    Ok(doc)
}
pub fn import(path: &Path) -> Result<V> {
    decode(&read_small(path, LIMIT)?, None)
}
pub fn export_copy(path: &Path, data: &[u8], root: &Path) -> Result<()> {
    let folder = path
        .parent()
        .ok_or("选择的目录无效")?
        .canonicalize()
        .map_err(|e| e.to_string())?;
    for reserved in ["Projects", "Updates"] {
        if let Ok(d) = root.join(reserved).canonicalize()
            && folder.starts_with(d)
        {
            return Err("请在自动存档和更新目录外保存用户文件".into());
        }
    }
    atomic_write(path, data)
}

#[derive(Default, Clone, Debug)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub no: String,
    pub updated: String,
    pub count: usize,
    pub backup: bool,
    pub damaged: bool,
    pub sample: bool,
}

pub struct Store {
    root: PathBuf,
    known: HashMap<String, Fingerprint>,
}
impl Store {
    pub fn new(root: &Path) -> Result<Self> {
        fs::create_dir_all(root.join("Projects")).map_err(|e| format!("工程目录不可用：{e}"))?;
        Ok(Self {
            root: root.to_owned(),
            known: HashMap::new(),
        })
    }
    fn file(&self, id: &str, previous: bool) -> Result<PathBuf> {
        if !valid_key(id) {
            return Err("工程标识无效".into());
        }
        Ok(self
            .root
            .join("Projects")
            .join(format!("{id}.tcproj{}", if previous { ".bak" } else { "" })))
    }
    // Keep the lock file stable across atomic replacement of the data file.
    // Removing it on unlock could let another writer lock a different inode.
    fn lock_project(&self, id: &str) -> Result<File> {
        let path = self.file(id, false)?.with_extension("tcproj.lock");
        if path.exists() {
            regular(&path)?;
        }
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};
            options.share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE);
        }
        let lock = options
            .open(path)
            .map_err(|e| format!("无法打开工程写入锁：{e}"))?;
        lock.try_lock().map_err(|e| match e {
            TryLockError::WouldBlock => {
                "另一窗口正在保存此工程，请稍后重试或另存为副本。".to_owned()
            }
            TryLockError::Error(e) => format!("无法锁定工程，未写入：{e}"),
        })?;
        Ok(lock)
    }
    pub fn last(&self) -> Result<Option<String>> {
        let file = self.root.join("last.txt");
        if !file.exists() {
            return Ok(None);
        }
        let value = String::from_utf8(read_small(&file, 256)?).map_err(|e| e.to_string())?;
        let id = value.trim().trim_start_matches('\u{feff}');
        if !valid_key(id) {
            return Err("上次工程指针无效，请通过文件菜单重选工程".into());
        }
        Ok(Some(id.into()))
    }
    pub fn remember(&self, id: &str) -> Result<()> {
        if !self.file(id, false)?.is_file() {
            return Err("未找到该工程".into());
        }
        if self.last().ok().flatten().as_deref() != Some(id) {
            atomic_write(&self.root.join("last.txt"), id.as_bytes())?
        }
        Ok(())
    }
    fn candidate(&self, id: &str) -> Result<(V, Fingerprint)> {
        let data = read_small(&self.file(id, false)?, LIMIT)?;
        let doc = decode(&data, Some(id))?;
        Ok((doc, digest(&data)))
    }
    pub fn read(&mut self, id: &str, previous: bool) -> Result<V> {
        if previous {
            return decode(&read_small(&self.file(id, true)?, LIMIT)?, Some(id));
        }
        let (doc, fingerprint) = self.candidate(id)?;
        self.known.insert(id.into(), fingerprint);
        Ok(doc)
    }
    // A timed-out create may leave an independent file, but never changes
    // the active project or its fingerprint without the caller's acknowledgement.
    fn create(&self, id: &str, data: &[u8]) -> Result<Fingerprint> {
        let target = self.file(id, false)?;
        let fingerprint = digest(data);
        let _guard = self.lock_project(id)?;
        if target.exists() || self.file(id, true)?.exists() || self.known.contains_key(id) {
            return Err("新工程标识已存在，未覆盖已有工程，请重新另存。".into());
        }
        atomic_write(&target, data)?;
        Ok(fingerprint)
    }
    pub fn save(&mut self, id: &str, data: &[u8]) -> Result<()> {
        let target = self.file(id, false)?;
        let prior = self.file(id, true)?;
        if data.len() as u64 > LIMIT {
            return Err("文件过大，未覆盖".into());
        }
        decode(data, Some(id))?;
        let new = digest(data);
        let _guard = self.lock_project(id)?;
        if target.exists() {
            let old = read_small(&target, LIMIT)?;
            if old == data {
                self.known.insert(id.into(), new);
                return self.remember(id);
            }
            if self.known.get(id) != Some(&digest(&old)) {
                return Err("存档已在其他位置修改，未覆盖。请将当前工程另存为副本。".into());
            }
            atomic_write(&prior, &old)?;
        } else if prior.exists() || self.known.contains_key(id) {
            return Err("原工程已移动或只剩备份，未写入该位置。请另存为副本。".into());
        }
        atomic_write(&target, data)?;
        self.known.insert(id.into(), new);
        self.remember(id)
    }
    pub fn list(&self) -> Result<Vec<Entry>> {
        let mut ids = BTreeSet::new();
        for entry in fs::read_dir(self.root.join("Projects"))
            .map_err(|e| e.to_string())?
            .flatten()
        {
            let name = entry.file_name().to_string_lossy().into_owned();
            if let Some(id) = name
                .strip_suffix(".tcproj")
                .or_else(|| name.strip_suffix(".tcproj.bak"))
                && valid_key(id)
            {
                ids.insert(id.to_owned());
            }
        }
        let mut items = Vec::new();
        for id in ids {
            let prior = self.file(&id, true)?;
            let load =
                |file: &Path| read_small(file, LIMIT).and_then(|bytes| decode(&bytes, Some(&id)));
            let current = load(&self.file(&id, false)?);
            let damaged = current.is_err();
            let backup = prior.is_file();
            let d = current.or_else(|_| load(&prior)).unwrap_or_default();
            items.push(Entry {
                id: id.clone(),
                damaged,
                backup,
                name: if d.is_null() {
                    format!("无法读取的工程 {}", &id[..8])
                } else {
                    txt(&d["name"])
                },
                no: txt(&d["no"]),
                updated: txt(&d["updated"]),
                count: arr(&d["lines"]).len(),
                sample: flag(&d["sample"]),
            });
        }
        items.sort_by(|a, b| b.updated.cmp(&a.updated));
        Ok(items)
    }
}

enum Task {
    Save(String, u64, Vec<u8>),
    Create(String, Vec<u8>, Sender<Result<Fingerprint>>),
    Read(String, bool, Sender<Result<V>>),
    Candidate(String, Sender<Result<(V, Fingerprint)>>),
    List(Sender<Result<Vec<Entry>>>),
    Remember(String, Option<Fingerprint>, Sender<Result<()>>),
    Stop,
}
pub struct Receipt {
    pub id: String,
    pub version: u64,
    pub result: Result<()>,
}
pub struct Worker {
    tx: Sender<Task>,
    pub results: Receiver<Receipt>,
    join: Option<thread::JoinHandle<()>>,
}
impl Worker {
    pub fn start(mut store: Store) -> Self {
        let (tx, rx) = mpsc::channel();
        let (out, results) = mpsc::channel();
        let join = thread::spawn(move || {
            while let Ok(job) = rx.recv() {
                match job {
                    Task::Stop => break,
                    Task::Save(id, version, data) => {
                        let result = store.save(&id, &data);
                        let _ = out.send(Receipt {
                            id,
                            version,
                            result,
                        });
                    }
                    Task::Create(id, data, response) => {
                        let _ = response.send(store.create(&id, &data));
                    }
                    Task::Read(id, prev, response) => {
                        let _ = response.send(store.read(&id, prev));
                    }
                    Task::Candidate(id, response) => {
                        let _ = response.send(store.candidate(&id));
                    }
                    Task::List(response) => {
                        let _ = response.send(store.list());
                    }
                    Task::Remember(id, fingerprint, response) => {
                        let result = store.remember(&id);
                        if result.is_ok()
                            && let Some(fp) = fingerprint
                        {
                            store.known.insert(id, fp);
                        }
                        let _ = response.send(result);
                    }
                }
            }
        });
        Self {
            tx,
            results,
            join: Some(join),
        }
    }
    pub fn save(&self, id: &str, version: u64, data: Vec<u8>) -> Result<()> {
        self.tx
            .send(Task::Save(id.into(), version, data))
            .map_err(|_| "存档服务不可用".into())
    }
    fn request_async<T>(
        &self,
        task: impl FnOnce(Sender<Result<T>>) -> Task,
    ) -> Result<Receiver<Result<T>>> {
        let (tx, rx) = mpsc::channel();
        self.tx.send(task(tx)).map_err(|_| "存档服务已关闭")?;
        Ok(rx)
    }
    fn request<T>(&self, task: impl FnOnce(Sender<Result<T>>) -> Task) -> Result<T> {
        self.request_async(task)?
            .recv()
            .map_err(|_| "存档服务中断")?
    }
    /// Each new document owns its reply channel. A late reply cannot reach
    /// the next create request or the autosave receipt queue.
    pub(crate) fn create_validated(&self, project: &V) -> Result<()> {
        let id = s(&project["id"]);
        let data = project_bytes(project)?;
        let rx = self.request_async(|tx| Task::Create(id.into(), data, tx))?;
        let fingerprint = rx
            .recv_timeout(Duration::from_secs(60))
            .map_err(|e| format!("未能确认新工程保存结果，请检查工程列表后重试：{e}"))??;
        self.accept(id, fingerprint)
    }
    pub(crate) fn candidate(&self, id: &str) -> Result<(V, Fingerprint)> {
        self.request(|tx| Task::Candidate(id.into(), tx))
    }
    pub(crate) fn accept(&self, id: &str, fingerprint: Fingerprint) -> Result<()> {
        self.request(|tx| Task::Remember(id.into(), Some(fingerprint), tx))
    }
    pub fn read(&self, id: &str, prev: bool) -> Result<V> {
        self.request(|tx| Task::Read(id.into(), prev, tx))
    }
    pub fn list(&self) -> Result<Vec<Entry>> {
        self.request(Task::List)
    }
    pub fn list_async(&self) -> Result<Receiver<Result<Vec<Entry>>>> {
        self.request_async(Task::List)
    }
    pub fn remember(&self, id: &str) -> Result<()> {
        self.request(|tx| Task::Remember(id.into(), None, tx))
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.tx.send(Task::Stop);
        if let Some(h) = self.join.take() {
            let _ = h.join();
        }
    }
}

pub fn restored(mut p: V, source: &str) -> V {
    p["id"] = json!(tc_mto::uid());
    p["name"] = json!(format!(
        "{}（{source}）",
        s(&p["name"]).chars().take(65).collect::<String>()
    ));
    p["updated"] = json!(now());
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Barrier;

    #[test]
    fn simultaneous_saves_have_one_winner_and_keep_the_original_backup() {
        let temp = tempfile::tempdir().unwrap();
        let mut first = Store::new(temp.path()).unwrap();
        let mut second = Store::new(temp.path()).unwrap();
        let mut doc = tc_catalog::Catalog::public().demo();
        let id = txt(&doc["id"]);
        let original = project_bytes(&doc).unwrap();
        first.save(&id, &original).unwrap();
        second.read(&id, false).unwrap();
        doc["name"] = json!("甲稿");
        let left = project_bytes(&doc).unwrap();
        doc["name"] = json!("乙稿");
        let right = project_bytes(&doc).unwrap();

        // Exercise contention deterministically, even on a single-core runner.
        let guard = first.lock_project(&id).unwrap();
        assert!(second.save(&id, &right).is_err());
        assert!(!second.file(&id, true).unwrap().exists());
        assert!(second.lock_project(&tc_mto::uid()).is_ok());
        drop(guard);

        let barrier = Barrier::new(2);
        let (a, b) = thread::scope(|scope| {
            let t = scope.spawn(|| {
                barrier.wait();
                first.save(&id, &left)
            });
            barrier.wait();
            let b = second.save(&id, &right);
            (t.join().unwrap(), b)
        });
        assert_ne!(a.is_ok(), b.is_ok(), "{a:?} {b:?}");
        let winner = if a.is_ok() {
            assert!(second.save(&id, &right).is_err());
            left
        } else {
            assert!(first.save(&id, &left).is_err());
            right
        };
        assert_eq!(fs::read(first.file(&id, false).unwrap()).unwrap(), winner);
        assert_eq!(fs::read(first.file(&id, true).unwrap()).unwrap(), original);
        assert_eq!(first.list().unwrap().len(), 1);
    }

    #[test]
    fn abandoned_create_never_selects_a_project_or_answers_another_request() {
        let temp = tempfile::tempdir().unwrap();
        let mut store = Store::new(temp.path()).unwrap();
        let p = tc_catalog::Catalog::public().demo();
        let active = txt(&p["id"]);
        store.save(&active, &project_bytes(&p).unwrap()).unwrap();
        let w = Worker::start(store);
        let a = restored(p.clone(), "迟到的副本");
        let id = txt(&a["id"]);
        let data = project_bytes(&a).unwrap();
        let pending = w
            .request_async(|tx| Task::Create(id.clone(), data, tx))
            .unwrap();
        drop(pending); // Same state as recv_timeout returning before the reply.
        let mut duplicate = p.clone();
        duplicate["name"] = json!("不能覆盖");
        assert!(w.create_validated(&duplicate).is_err());
        let entries = w.list_async().unwrap().recv().unwrap().unwrap();
        assert_eq!(entries.len(), 2);
        assert!(entries.iter().any(|item| item.id == id && !item.damaged));
        assert!(w.results.try_recv().is_err());
        let mut disk = Store::new(temp.path()).unwrap();
        assert_eq!(disk.last().unwrap().as_deref(), Some(active.as_str()));
        assert_eq!(disk.read(&active, false).unwrap()["name"], p["name"]);
        let b = restored(p, "已确认副本");
        w.create_validated(&b).unwrap();
        assert_eq!(disk.last().unwrap().as_deref(), Some(s(&b["id"])));
    }

    #[test]
    fn backup_survives_reopen_wrong_id_and_external_changes() {
        let tmp = tempfile::tempdir().unwrap();
        let mut st = Store::new(tmp.path()).unwrap();
        let mut p = tc_catalog::Catalog::public().demo();
        let id = txt(&p["id"]);
        let raw = |p: &V| project_bytes(p).unwrap();
        st.save(&id, &raw(&p)).unwrap();
        assert_eq!(st.last().unwrap().unwrap(), id);
        p["name"] = json!("新版本");
        st.save(&id, &raw(&p)).unwrap();
        let prior = st.file(&id, true).unwrap();
        let saved = fs::read(&prior).unwrap();
        st.read(&id, false).unwrap();
        st.save(&id, &raw(&p)).unwrap();
        assert_eq!(saved, fs::read(&prior).unwrap());
        assert!(st.save(&tc_mto::uid(), &raw(&p)).is_err());
        fs::write(st.file(&id, false).unwrap(), b"bad json").unwrap();
        assert!(st.save(&id, &raw(&p)).is_err());
        assert!(st.read(&id, false).is_err());
        let entry = &st.list().unwrap()[0];
        assert!(entry.damaged && entry.backup);
        let q = restored(st.read(&id, true).unwrap(), "恢复");
        assert_ne!(q["id"], id);
        st.save(s(&q["id"]), &raw(&q)).unwrap();
        assert_eq!(saved, fs::read(&prior).unwrap());
        assert_eq!(st.list().unwrap().len(), 2);
    }
    #[test]
    fn background_saves_keep_the_latest_version() {
        let t = tempfile::tempdir().unwrap();
        let w = Worker::start(Store::new(t.path()).unwrap());
        let mut p = tc_catalog::Catalog::public().demo();
        let id = txt(&p["id"]);
        for i in 1..=4 {
            p["revision"] = json!(i.to_string());
            w.save(&id, i, project_bytes(&p).unwrap()).unwrap()
        }
        for i in 1..=4 {
            let reply = w.results.recv().unwrap();
            assert_eq!(reply.version, i);
            reply.result.unwrap()
        }
        assert_eq!(w.read(&id, false).unwrap()["revision"], "4");
        assert_eq!(w.read(&id, true).unwrap()["revision"], "3");
        assert!(w.read("..", false).is_err())
    }
}
