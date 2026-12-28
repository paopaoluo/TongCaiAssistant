//! ActiveX adapter for an already running AutoCAD instance on Windows.
//! The running object table determines which instance is returned when there
//! are multiple sessions. No instance is opened, activated or configured.
//! Both APIs block the calling worker for up to 120 s (4 s without progress).
//! After a timeout, a pending system call may still finish. Another operation
//! can start only once the previous apartment's objects have been released.

/// Preview input, in scan order. Only the drawing name is exposed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capture {
    /// Document name without its directory.
    pub name: String,
    /// True only for the user's existing pickfirst set.
    pub selection: bool,
    /// Top-level objects visited, including non-text geometry.
    pub inspected: usize,
    /// At most 30,000 distinct lines, before project-specific field validation.
    pub candidates: Vec<String>,
    /// Aggregated explanations for any skipped delimiters or oversized labels.
    pub warnings: Vec<String>,
}

/// Read the preselection (true) or current model space (false). No interactive
/// prompts. The caller should invoke this blocking API on a background thread.
#[cfg(windows)]
pub fn read_active(selection_only: bool) -> Result<Capture, String> {
    worker::run(move |watch| {
        automation::with_drawing(watch, selection_only, |doc| read_drawing(doc))
    })
}

/// Zoom the model viewport to all matching labels. Returns the number of
/// matched text/attribute objects. Zero means the view was left untouched.
/// Comparison ignores case, separator variants and surrounding field spaces.
/// This convenience entry point uses the standard project order.
pub fn locate_in_active(tag: &str) -> Result<usize, String> {
    locate_with_order(tag, &tc_mto::ORDER.map(String::from))
}

/// Use the same field order, optional insulation field and DN rules as import.
#[cfg(windows)]
pub fn locate_with_order(tag: &str, order: &[String]) -> Result<usize, String> {
    let key = tag_key(tag, order).ok_or("请选择符合工程字段顺序的完整管号再定位。")?;
    let order = order.to_vec();
    worker::run(move |watch| {
        automation::with_drawing(watch, false, |doc| locate(doc, &key, &order))
    })
}

#[cfg(not(windows))]
pub fn read_active(_selection_only: bool) -> Result<Capture, String> {
    Err("连接已运行的 AutoCAD 需要 Windows。".into())
}

#[cfg(not(windows))]
pub fn locate_with_order(_tag: &str, _order: &[String]) -> Result<usize, String> {
    Err("连接已运行的 AutoCAD 需要 Windows。".into())
}

#[cfg(windows)]
mod automation;
#[cfg(any(windows, test))]
mod scan;
#[cfg(windows)]
mod values;
#[cfg(any(windows, test))]
mod worker;

#[cfg(any(windows, test))]
type CadResult<T> = Result<T, String>;
#[cfg(windows)]
use scan::{locate, read_drawing, tag_key};
