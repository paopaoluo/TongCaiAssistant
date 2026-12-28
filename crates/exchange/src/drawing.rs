//! Independent AutoCAD 2007 text drawings. No original drawings or CAD runtime are needed.
use crate::Sheet;
use crate::value::{display_width, text, truthy};
use serde_json::Value;
use std::fmt::Write;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Layout {
    Double,
    Features,
    Insulation,
    General,
    Directory,
    Equipment {
        title: &'static str,
        note: &'static str,
    },
}

impl Layout {
    fn capacity(self) -> (usize, usize) {
        match self {
            Self::Double => (56, 64),
            Self::Features => (31, 35),
            Self::Insulation => (47, 52),
            Self::General => (28, 28),
            Self::Directory | Self::Equipment { .. } => (28, 32),
        }
    }

    fn framed(self) -> bool {
        matches!(self, Self::Directory | Self::Equipment { .. })
    }

    fn widths(self, sheet: &Sheet) -> Vec<usize> {
        if self == Self::Double {
            return vec![10, 42, 38, 20, 12, 10, 12, 12, 30];
        }
        if self == Self::Directory {
            return vec![32, 216, 40];
        }
        sheet
            .header
            .iter()
            .enumerate()
            .map(|(col, name)| {
                if self.framed() {
                    // Reserve one full glyph even for Latin letters (e.g. a long
                    // string of W's in a model number). Grow rows for long text.
                    let min = match name.as_str() {
                        "技术规格" => 52,
                        "设备位号" | "设备名称" | "型号或图号" | "备注" => 36,
                        _ => 16,
                    };
                    let longest = sheet
                        .rows
                        .iter()
                        .filter_map(|r| r.get(col))
                        .map(|v| text(v).chars().count())
                        .fold(name.chars().count(), usize::max);
                    return (longest * 4 + 6).clamp(min, 86);
                }
                let max = sheet
                    .rows
                    .iter()
                    .filter_map(|row| row.get(col))
                    .map(|v| display_width(&text(v)))
                    .fold(display_width(name), usize::max);
                ((max as f64 * 1.9).ceil() as usize + 6).clamp(24, 126)
            })
            .collect()
    }
}

struct Drawing<'a> {
    model: &'a str,
    handle: u64,
    lower: f64,
    entities: String,
}

impl Drawing<'_> {
    fn entity(&mut self, kind: &str, subclass: &str) {
        write!(self.entities,"0\r\n{kind}\r\n5\r\n{:X}\r\n330\r\n{}\r\n100\r\nAcDbEntity\r\n8\r\n0\r\n100\r\n{sub}\r\n",
            self.handle,self.model,sub=subclass).unwrap();
        self.handle += 1;
    }
    fn line(&mut self, x: f64, y: f64, x2: f64, y2: f64) {
        self.entity("LINE", "AcDbLine");
        write!(
            self.entities,
            "10\r\n{x}\r\n20\r\n{y}\r\n30\r\n0\r\n11\r\n{x2}\r\n21\r\n{y2}\r\n31\r\n0\r\n"
        )
        .unwrap();
        self.lower = self.lower.min(y).min(y2);
    }
    fn label(&mut self, x: f64, y: f64, height: f64, value: &str) {
        if value.is_empty() {
            return;
        }
        self.entity("TEXT", "AcDbText");
        write!(self.entities,"10\r\n{x}\r\n20\r\n{y}\r\n30\r\n0\r\n40\r\n{height}\r\n1\r\n{}\r\n7\r\nTC\r\n100\r\nAcDbText\r\n",safe_text(value)).unwrap();
    }

    // A wrapped TEXT pair can turn a valid five-field pipe number into a
    // different, equally valid four-field number when the DWG is read back.
    // Keep a single selectable entity, even for exceptionally long labels.
    fn identifier(&mut self, x: f64, y: f64, height: f64, width: f64, value: &str) {
        let text = safe_text(value);
        if text.is_empty() {
            return;
        }
        let scale = (width / (height * 0.78 * display_width(&text) as f64)).min(1.);
        if text.len() <= 240 {
            self.entity("TEXT", "AcDbText");
            write!(self.entities,"10\r\n{x}\r\n20\r\n{y}\r\n30\r\n0\r\n40\r\n{height}\r\n1\r\n{text}\r\n41\r\n{scale}\r\n7\r\nTC\r\n100\r\nAcDbText\r\n").unwrap();
        } else {
            self.entity("MTEXT", "AcDbMText");
            write!(
                self.entities,
                "10\r\n{x}\r\n20\r\n{y}\r\n30\r\n0\r\n40\r\n{}\r\n41\r\n0\r\n71\r\n7\r\n",
                height * scale
            )
            .unwrap();
            let mut tail = text.as_str();
            while tail.len() > 240 {
                let split = tail.floor_char_boundary(240);
                write!(self.entities, "3\r\n{}\r\n", &tail[..split]).unwrap();
                tail = &tail[split..];
            }
            write!(self.entities, "1\r\n{tail}\r\n7\r\nTC\r\n").unwrap();
        }
    }

    // The drawing index and both equipment variants have a standalone frame.
    // Project data is wrapped within the frame, even on narrow index pages.
    fn band(&mut self, left: f64, top: f64, width: f64, label: &str) -> f64 {
        let lines = frame_lines(label, width);
        let bottom = top - (lines.len().max(1) as f64 * 4. + 4.);
        self.line(left, top, left, bottom);
        self.line(left + width, top, left + width, bottom);
        for (i, line) in lines.iter().enumerate() {
            self.label(left + 2., top - 5.2 - i as f64 * 4., 2.65, line);
        }
        bottom
    }

    fn frame_header(&mut self, p: &Value, left: f64, width: f64, title: &str, page: &str) -> f64 {
        let right = left + width;
        self.line(left, 14., right, 14.);
        for x in [left, right - 105., right] {
            self.line(x, 14., x, 1.);
        }
        self.label(left + 3., 5.2, 4.6, title);
        self.label(right - 102., 5.9, 3.3, page);
        self.line(left, 1., right, 1.);
        let value = |key: &str| {
            let v = text(&p[key]);
            if v.trim().is_empty() {
                "待核".into()
            } else {
                v
            }
        };
        let meta = format!(
            "工程名称 {}    工程编号 {}    版次 {}    设计人 {}",
            value("name"),
            value("no"),
            value("revision"),
            value("designer")
        );
        self.band(left, 1., width, &meta)
    }

    fn table(
        &mut self,
        block: &Block<'_>,
        left: f64,
        mut top: f64,
        rows: &[Vec<Value>],
        slots: usize,
    ) -> f64 {
        let double = block.layout == Layout::Double;
        let count = if block.layout == Layout::General {
            rows.len()
        } else {
            slots
        };
        self.line(left, top, left + block.width, top);
        for row_num in 0..=count {
            let mut max_lines = 1;
            let mut cells = Vec::with_capacity(block.widths.len());
            for (i, &width) in block.widths.iter().enumerate() {
                let cell = if row_num == 0 {
                    &block.header[i]
                } else {
                    rows.get(row_num - 1)
                        .and_then(|r| r.get(i))
                        .unwrap_or(&Value::Null)
                };
                let max = if double {
                    (width as f64 - 2.) / 1.45
                } else {
                    (width as f64 - 5.) / 1.85
                };
                let identifier = row_num > 0
                    && (matches!(
                        block.header[i].as_str(),
                        Some(
                            "管段号"
                                | "管段编号"
                                | "管道代号"
                                | "管号"
                                | "管号或位号"
                                | "管号或设备"
                                | "设备位号"
                        )
                    ) || (block.part_rows
                        && i == 1
                        && rows
                            .get(row_num - 1)
                            .is_some_and(|row| row.first().is_some_and(truthy))));
                let chunks = if identifier {
                    vec![text(cell).into_owned()]
                } else if block.layout.framed() {
                    frame_lines(&text(cell), width as f64)
                } else {
                    wrap(&text(cell), max as usize)
                };
                max_lines = max_lines.max(chunks.len());
                cells.push((chunks, identifier));
            }
            let height = if double {
                8_f64.max(2. + 3. * max_lines as f64)
            } else {
                let min: f64 = if block.layout == Layout::General {
                    9.
                } else {
                    7.
                };
                min.max(3.5 + 3.8 * max_lines as f64)
            };
            let mut x = left;
            let (pad, dy, gap, size) = if double {
                (0.9, 4.3, 3., 2.15)
            } else {
                (2., 5.2, 3.8, 2.65)
            };
            for ((parts, identifier), width) in cells.into_iter().zip(block.widths) {
                self.line(x, top, x, top - height);
                for (i, s) in parts.iter().enumerate() {
                    if identifier {
                        self.identifier(x + pad, top - dy, size, *width as f64 - 2. * pad, s);
                    } else {
                        self.label(x + pad, top - dy - i as f64 * gap, size, s);
                    }
                }
                x += *width as f64;
            }
            self.line(x, top, x, top - height);
            top -= height;
            self.line(left, top, left + block.width, top);
        }
        top
    }
}

fn frame_lines(s: &str, width: f64) -> Vec<String> {
    let text = safe_text(s);
    let limit = ((width - 4.) / 4.).floor().max(1.) as usize;
    let mut lines = Vec::new();
    for (i, c) in text.chars().enumerate() {
        if i % limit == 0 {
            lines.push(String::new());
        }
        lines.last_mut().unwrap().push(c);
    }
    lines
}

fn safe_text(s: &str) -> String {
    s.replace(['\\', '\r', '\n', '\t'], " ")
        .replace(|c: char| c < ' ', " ")
        .replace("%%C", "Φ")
        .replace("%%c", "Φ")
        .replace("%%D", "°")
        .replace("%%d", "°")
}

fn wrap(s: &str, limit: usize) -> Vec<String> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut width = 0;
    for (i, c) in s.char_indices() {
        let add = if c as u32 > 255 { 2 } else { 1 };
        if width + add > limit && i > start {
            parts.push(s[start..i].to_string());
            start = i;
            width = 0;
        }
        width += add;
    }
    if start < s.len() {
        parts.push(s[start..].to_string());
    }
    parts
}

struct Block<'a> {
    part_rows: bool,
    header: Vec<Value>,
    widths: &'a [usize],
    width: f64,
    layout: Layout,
}

pub(crate) fn render(p: &Value, sheet: &Sheet, layout: Layout) -> Result<Vec<u8>, String> {
    let template: Value = serde_json::from_str(include_str!("../../../data/dxf.json"))
        .map_err(|_| "DXF 空图纸无法读取")?;
    let model = template["model"].as_str().ok_or("DXF 缺少模型空间")?;
    let base = template["base"].as_str().ok_or("DXF 缺少图纸模板")?;
    let mut drawing = Drawing {
        model,
        handle: 0x100,
        entities: String::new(),
        lower: 0.,
    };
    let (first, next) = layout.capacity();
    let pages = 1 + sheet.rows.len().saturating_sub(first).div_ceil(next);
    let widths = layout.widths(sheet);
    let block = Block {
        part_rows: sheet.name == "管段材料明细表",
        header: sheet.header.iter().cloned().map(Value::from).collect(),
        widths: &widths,
        width: widths.iter().sum::<usize>() as f64,
        layout,
    };
    let (sides, page_width) = if layout == Layout::Double {
        (2, block.width * 2. + 18.)
    } else {
        (1, block.width)
    };
    let watermark = if truthy(&p["sample"]) {
        "示例"
    } else {
        "核对稿"
    };
    let mut offset = 0;
    for page in 0..pages {
        let origin = page as f64 * (page_width + 36.);
        let caption = format!("第 {} / {pages} 页   {watermark}", page + 1);
        let frame = match layout {
            Layout::Directory => Some((
                if page == 0 {
                    "图纸目录（首页）"
                } else {
                    "图纸目录（续页）"
                },
                sheet.subtitle.as_str(),
            )),
            Layout::Equipment { title, note } => Some((title, note)),
            _ => None,
        };
        let top = if let Some((title, _)) = frame {
            drawing.frame_header(p, origin, page_width, title, &caption)
        } else {
            drawing.label(
                origin,
                8.,
                4.,
                &format!("{}   {}   {caption}", text(&p["name"]), sheet.name),
            );
            0.
        };
        let capacity = if page == 0 { first } else { next };
        let half = capacity.div_ceil(sides);
        for side in 0..sides {
            let left = origin + side as f64 * (block.width + 18.);
            let start = (offset + side * half).min(sheet.rows.len());
            let end = (start + half).min(sheet.rows.len());
            let bottom = drawing.table(&block, left, top, &sheet.rows[start..end], half);
            if let Some((_, note)) = frame {
                let edge = drawing.band(left, bottom, block.width, note);
                drawing.line(left, edge, left + block.width, edge);
            }
        }
        offset += capacity;
    }
    let right = pages as f64 * (page_width + 36.) - 36.;
    let lower = drawing.lower;
    let template = base
        .replace("@@SEED@@", &format!("{:X}", drawing.handle))
        .replace("@@YMIN@@", &lower.to_string())
        .replace("@@XMAX@@", &right.to_string())
        .replace("@@VX@@", &(right / 2.).to_string())
        .replace("@@VY@@", &((14. + lower) / 2.).to_string())
        .replace(
            "@@VH@@",
            &((20. - lower).max(right / 1.35) * 1.07).ceil().to_string(),
        )
        .replace('\n', "\r\n");
    let (before, after) = template
        .split_once("@@ENTITIES@@")
        .ok_or("DXF 缺少实体段")?;
    let mut output = Vec::with_capacity(before.len() + drawing.entities.len() + after.len());
    output.extend_from_slice(before.as_bytes());
    output.extend_from_slice(drawing.entities.as_bytes());
    output.extend_from_slice(after.as_bytes());
    Ok(output)
}

// Decode MTEXT font/format runs and UTF-16 \U+XXXX units before splitting paragraphs.
fn tag_candidates(mut input: &str, output: &mut Vec<String>) {
    let mut plain = Vec::with_capacity(input.len());
    while !input.is_empty() {
        if let Some(tail) = input.strip_prefix('\\') {
            if let Some(code) = tail.strip_prefix("U+").or_else(|| tail.strip_prefix("u+"))
                && let Some(hex) = code.get(..4)
                && let Ok(unit) = u16::from_str_radix(hex, 16)
            {
                plain.push(unit);
                input = &code[4..];
                continue;
            }
            if let Some(rest) = tail.strip_prefix('P') {
                plain.push(b'\n' as u16);
                input = rest;
                continue;
            }
            if tail.starts_with(['f', 'F', 'H', 'C', 'W', 'Q', 'A'])
                && let Some((_, rest)) = tail.split_once(';')
            {
                input = rest;
                continue;
            }
        }
        let ch = input.chars().next().unwrap();
        if !matches!(ch, '{' | '}') {
            plain.extend_from_slice(ch.encode_utf16(&mut [0; 2]));
        }
        input = &input[ch.len_utf8()..];
    }
    let text = String::from_utf16_lossy(&plain);
    for candidate in text.lines() {
        if candidate
            .matches(['-', '－', '–', '—', '−', '‑'])
            .take(3)
            .count()
            == 3
        {
            output.push(candidate.trim().to_owned());
        }
    }
}

/// Extract candidate tags from TEXT, ATTRIB and MTEXT in ENTITIES only.
/// Binary DXF/DWG is outside this string API and returns no candidates.
pub fn dxf_tags(text: &str) -> Vec<String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if text.starts_with("AutoCAD Binary") || text.starts_with("AC10") {
        return vec![];
    }
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines = normalized.lines();
    let mut result = Vec::new();
    let mut in_section = false;
    let mut entities = false;
    let mut is_text = false;
    let mut content = String::new();
    while let (Some(code), Some(value)) = (lines.next(), lines.next()) {
        let value = value.trim();
        match code.trim() {
            "0" => {
                if !content.is_empty() {
                    tag_candidates(&content, &mut result);
                    content.clear();
                }
                in_section = value == "SECTION";
                if in_section || value == "ENDSEC" {
                    entities = false;
                }
                is_text = entities && matches!(value, "TEXT" | "MTEXT" | "ATTRIB");
            }
            "2" if in_section => entities = value == "ENTITIES",
            "1" | "3" if is_text => content.push_str(value),
            _ => {}
        }
    }
    if !content.is_empty() {
        tag_candidates(&content, &mut result);
    }
    result
}
