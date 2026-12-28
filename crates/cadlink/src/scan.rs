//! CAD-independent collection and location logic. A document supplies the
//! preselected objects or model space, and only the location path requests geometry.
use super::{CadResult, Capture};

#[cfg(test)]
mod tests;

const HYPHENS: [char; 6] = ['-', '－', '–', '—', '−', '‑'];
const MAX_CANDIDATES: usize = 30_000;

#[derive(Default)]
struct Candidates {
    lines: Vec<String>,
    seen: std::collections::HashSet<String>,
    skipped: usize,
}

impl Candidates {
    fn add(&mut self, text: &str) -> CadResult<()> {
        // Project preview owns field trimming and normalized duplicate checks.
        // Here the original selection rule compares complete source strings.
        for line in text.split(['\r', '\n']) {
            if line.matches(HYPHENS).take(3).count() < 3 {
                continue;
            }
            // A preview accepts CSV/TSV too. Never let annotation text supply endpoints.
            if line.len() > 1536 || line.contains(',') || line.contains(char::is_control) {
                self.skipped += 1;
                continue;
            }
            if self.seen.insert(line.to_owned()) {
                if self.lines.len() == MAX_CANDIDATES {
                    return Err("候选管号超过 30,000 条，请分批框选后读取。".into());
                }
                self.lines.push(line.to_owned());
            }
        }
        Ok(())
    }
}

// Preserve original case and separators for review. Decode UTF-16 escapes together
// so a supplementary character encoded as a surrogate pair also survives.
fn plain_text(mut raw: &str) -> std::borrow::Cow<'_, str> {
    if !raw.contains(['\\', '{', '}']) {
        return raw.into();
    }
    let mut out = Vec::with_capacity(raw.len());
    while let Some(ch) = raw.chars().next() {
        raw = &raw[ch.len_utf8()..];
        if matches!(ch, '{' | '}') {
            continue;
        }
        if ch != '\\' {
            out.extend_from_slice(ch.encode_utf16(&mut [0; 2]));
            continue;
        }
        if let Some(tail) = raw.strip_prefix("U+").or_else(|| raw.strip_prefix("u+"))
            && let Some(hex) = tail.get(..4)
            && hex.bytes().all(|b| b.is_ascii_hexdigit())
            && let Ok(unit) = u16::from_str_radix(hex, 16)
        {
            out.push(unit);
            raw = &tail[4..];
            continue;
        }
        match raw.as_bytes().first().copied() {
            Some(b'P' | b'N') => out.push(b'\n' as u16),
            Some(b'~') => out.push(b' ' as u16),
            Some(c @ (b'\\' | b'{' | b'}')) => out.push(c as u16),
            Some(b'L' | b'l' | b'O' | b'o' | b'K' | b'k') => (),
            Some(b'f' | b'F' | b'C' | b'c' | b'H' | b'W' | b'Q' | b'A' | b'T' | b'p')
                if let Some(end) = raw.find([';', '\\', '{', '}', '\n', '\r'])
                    && raw.as_bytes()[end] == b';' =>
            {
                raw = &raw[end + 1..];
                continue;
            }
            _ => {
                out.push(b'\\' as u16);
                continue;
            }
        }
        raw = &raw[1..];
    }
    String::from_utf16_lossy(&out).into()
}

// Keep the bounds on requests and memory independent of what a COM server returns.
const MAX_ENTITIES: usize = 100_000;
const MAX_ATTRIBUTES: usize = 100_000;
const MAX_BLOCK_ATTRIBUTES: usize = 4096;
pub(super) const MAX_TEXT_BYTES: usize = 100_000;
const MAX_SCAN_BYTES: usize = 32_000_000;
pub(super) const ATTRIBUTE_LIMIT: &str = "块属性过多，请缩小读取范围。";

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Bounds(pub(super) [f64; 3], pub(super) [f64; 3]);

pub(super) enum Annotation {
    Plain(String),
    MText(String),
}

pub(super) trait Entity: Sized {
    fn kind(&self) -> CadResult<String>;
    fn text(&self) -> CadResult<String>;
    fn attribute_text(&self) -> CadResult<Annotation>;
    fn has_attributes(&self) -> CadResult<bool>;
    fn attributes(&self, constant: bool, limit: usize) -> CadResult<Vec<Self>>;
    fn bounds(&self) -> CadResult<Bounds>;
}

pub(super) trait Document {
    type Object: Entity;
    fn name(&self) -> CadResult<String>;
    fn selected(&self) -> bool;
    fn count(&self) -> CadResult<usize>;
    fn item(&self, index: usize) -> CadResult<Self::Object>;
    fn check_current(&self) -> CadResult<()>;
    fn zoom(&self, area: Bounds) -> CadResult<()>;
}

// Read only the object selected by the user or directly in ModelSpace. Never
// recurse into definition tables, where coordinates are local and often reused.
fn visit_document<D: Document>(
    doc: &D,
    mut visit: impl FnMut(&str, &D::Object) -> CadResult<()>,
) -> CadResult<usize> {
    let count = doc.count()?;
    if count == 0 && doc.selected() {
        return Err("当前没有预选对象，请先在 AutoCAD 里选中文字或带属性的块。".into());
    }
    if count > MAX_ENTITIES {
        return Err("对象超过 100,000 个，请在 AutoCAD 中分批框选后读取。".into());
    }
    let mut attributes_left = MAX_ATTRIBUTES;
    let mut bytes_left = MAX_SCAN_BYTES;
    let mut emit = |label: Annotation, object: &D::Object| {
        let text = match &label {
            Annotation::Plain(s) | Annotation::MText(s) => s,
        };
        if text.len() > MAX_TEXT_BYTES || text.len() > bytes_left {
            return Err("图纸文字过长，请缩小读取范围或分批框选。".into());
        }
        bytes_left -= text.len();
        match label {
            Annotation::Plain(s) => visit(&s, object),
            Annotation::MText(s) => visit(&plain_text(&s), object),
        }
    };
    for n in 0..count {
        if n % 128 == 0 {
            doc.check_current()?;
        }
        let index = if doc.selected() { count - 1 - n } else { n };
        let item = doc.item(index)?;
        match item.kind()?.as_str() {
            "AcDbText" => emit(Annotation::Plain(item.text()?), &item)?,
            "AcDbMText" => emit(Annotation::MText(item.text()?), &item)?,
            "AcDbAttribute" | "AcDbAttributeReference" | "AcDbAttributeDefinition" => {
                emit(item.attribute_text()?, &item)?
            }
            "AcDbBlockReference" | "AcDbMInsertBlock" | "AcDbExternalReference"
                if item.has_attributes()? =>
            {
                let mut per_block = MAX_BLOCK_ATTRIBUTES;
                for constant in [false, true] {
                    let limit = attributes_left.min(per_block);
                    let attributes = item.attributes(constant, limit)?;
                    if attributes.len() > limit {
                        return Err(ATTRIBUTE_LIMIT.into());
                    }
                    per_block -= attributes.len();
                    attributes_left -= attributes.len();
                    for attr in attributes {
                        // A constant comes from the definition. Locate its insertion,
                        // not the definition's local geometry near the origin.
                        emit(attr.attribute_text()?, if constant { &item } else { &attr })?;
                    }
                }
            }
            _ => {}
        }
    }
    if doc.count()? != count {
        return Err("读取期间图纸对象或选区数量已变，请重新读取。".into());
    }
    doc.check_current()?;
    Ok(count)
}

pub(super) fn read_drawing(doc: &impl Document) -> CadResult<Capture> {
    let name = doc.name()?;
    let mut candidates = Candidates::default();
    let inspected = visit_document(doc, |text, _| candidates.add(text))?;
    let mut warnings = Vec::new();
    if candidates.skipped > 0 {
        warnings.push(format!(
            "{} 行候选含分隔符、控制符或过长，已跳过，请核对原图。",
            candidates.skipped
        ));
    }
    Ok(Capture {
        name,
        selection: doc.selected(),
        inspected,
        candidates: candidates.lines,
        warnings,
    })
}

// Resolve ambiguous four-field tags exactly as the material entry preview does.
pub(super) fn tag_key(raw: &str, order: &[String]) -> Option<String> {
    if raw.len() > 1536 || raw.contains(char::is_control) || raw.matches(HYPHENS).count() < 3 {
        return None;
    }
    let parsed = tc_mto::parse_tag(raw, order).ok()?;
    Some(tc_mto::identity(&parsed))
}

impl Bounds {
    fn checked(self) -> CadResult<Self> {
        if (0..3).any(|i| !self.0[i].is_finite() || !self.1[i].is_finite() || self.0[i] > self.1[i])
        {
            return Err("CAD 返回的文字范围无效，未缩放视图。".into());
        }
        Ok(self)
    }
    fn include(mut self, other: Self) -> Self {
        for i in 0..3 {
            self.0[i] = self.0[i].min(other.0[i]);
            self.1[i] = self.1[i].max(other.1[i]);
        }
        self
    }
    fn padded(mut self) -> CadResult<Self> {
        let span = (self.1[0] - self.0[0]).max(self.1[1] - self.0[1]);
        let pad = if span > 0. { span * 0.6 } else { 1. };
        for i in 0..2 {
            self.0[i] -= pad;
            self.1[i] += pad;
            if self.0[i] >= self.1[i] {
                return Err("管号范围过小，无法定位。".into());
            }
        }
        self.checked()
    }
}

pub(super) fn locate(doc: &impl Document, key: &str, order: &[String]) -> CadResult<usize> {
    let mut bounds: Option<Bounds> = None;
    let mut found = 0;
    visit_document(doc, |text, entity| {
        let matches = text
            .split(['\r', '\n'])
            .any(|line| tag_key(line, order).as_deref() == Some(key));
        if matches {
            if found == MAX_CANDIDATES {
                return Err("匹配对象超过 30,000 个，已停止定位。".into());
            }
            let rect = entity.bounds()?.checked()?;
            bounds = Some(bounds.map_or(rect, |b| b.include(rect)));
            found += 1;
        }
        Ok(())
    })?;
    if let Some(bounds) = bounds {
        doc.zoom(bounds.padded()?)?;
    }
    Ok(found)
}
