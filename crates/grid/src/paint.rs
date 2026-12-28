use crate::{
    edit::Editor,
    layout::Layout,
    model::{COLUMNS, Index, QTY, Quantity},
};
use egui::{
    Align, Color32, FontId, Painter, Rect, Shape, Stroke, StrokeKind, Ui, pos2, text::LayoutJob,
    vec2,
};
use serde_json::Value;
use std::borrow::Cow;

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}
pub(super) const BLUE: Color32 = rgb(0x526798);
pub(super) const ORANGE: Color32 = rgb(0xf39800);
const WARN: Color32 = rgb(0x963819);
const PAPER: Color32 = rgb(0xfcfdff);

#[derive(Clone, Copy)]
pub(super) struct Theme {
    pub classic: bool,
    pub ink: Color32,
    pub rule: Color32,
    pub heading: Color32,
    pub selected: Color32,
    pub focus: Color32,
    muted: Color32,
    stripe: Color32,
}

impl Theme {
    pub fn new(classic: bool) -> Self {
        if classic {
            Self {
                classic,
                ink: rgb(0x151c28),
                rule: rgb(0x727b87),
                heading: rgb(0xe2e8f1),
                selected: rgb(0xfff294),
                focus: rgb(0x18579c),
                muted: rgb(0x475568),
                stripe: PAPER,
            }
        } else {
            Self {
                classic,
                ink: rgb(0x242f42),
                rule: rgb(0xd8e0eb),
                heading: rgb(0xe9eef7),
                selected: rgb(0xd7e6fb),
                focus: rgb(0x294c90),
                muted: rgb(0x52647d),
                stripe: rgb(0xf5f8fc),
            }
        }
    }
}

fn label(
    painter: &Painter,
    rect: Rect,
    text: &str,
    font: f32,
    color: Color32,
    align: Align,
) -> bool {
    if text.is_empty() || rect.width() < 1. {
        return false;
    }
    let mut job = LayoutJob::simple_singleline(text.into(), FontId::proportional(font), color);
    job.wrap.max_width = rect.width();
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = painter.layout_job(job);
    let size = galley.size();
    let x = match align {
        Align::Min => rect.left(),
        Align::Center => rect.center().x - size.x * 0.5,
        Align::Max => rect.right() - size.x,
    };
    let elided = galley.elided;
    painter.galley(pos2(x, rect.center().y - size.y * 0.5), galley, color);
    elided
}

pub(super) struct Sheet<'a> {
    pub index: &'a Index,
    pub layout: &'a Layout,
    pub theme: Theme,
    pub project: &'a Value,
    pub report: &'a Value,
    pub selected: &'a str,
    pub editor: Option<&'a Editor>,
    pub hover: Option<(usize, usize)>,
    pub changes: &'a [Value],
}

impl Sheet<'_> {
    fn header(&self, ui: &Ui) {
        let g = self.layout;
        let t = self.theme;
        let p = ui.painter_at(g.view);
        let mut header = g.view;
        header.max.y = g.body.top();
        p.rect_filled(header, 0, t.heading);
        let mut fixed = header;
        fixed.max.x = g.frozen;
        if !t.classic {
            p.rect_filled(fixed, 0, BLUE);
        }
        let moving = ui.painter_at(g.clip(1, true));
        for (col, def) in COLUMNS.iter().enumerate() {
            let rect = g.heading(col);
            let painter = if col == 0 { &p } else { &moving };
            if !rect.intersects(painter.clip_rect()) {
                continue;
            }
            let ink = match col {
                0 if !t.classic => PAPER,
                QTY => {
                    painter.rect_filled(rect, 0, rgb(0xffe6a6));
                    painter.hline(rect.x_range(), rect.bottom() - 1., (2., ORANGE));
                    rgb(0x613f0c)
                }
                _ => t.ink,
            };
            label(
                painter,
                rect.shrink2(vec2(3., 0.)),
                def.title,
                g.metrics.font,
                ink,
                Align::Center,
            );
            painter.vline(rect.right() - 0.5, rect.y_range(), (1., t.rule));
        }
        p.hline(
            header.x_range(),
            header.bottom() - 0.5,
            (1., if t.classic { t.rule } else { rgb(0xa8b8d2) }),
        );
    }

    /// Paint only intersecting rows and columns. One clip per pane keeps the
    /// moving cells from ever drawing over the fixed marker, tag or headings.
    pub fn paint(&self, ui: &Ui) -> Option<String> {
        let g = self.layout;
        let t = self.theme;
        let body = ui.painter_at(g.body);
        let moving = ui.painter_at(g.clip(1, false));
        let first = self.index.visible(g.offset.y, g.offset.y + g.body.height());
        let mut tip = None;
        body.rect_filled(g.body, 0, PAPER);
        if self.index.rows.is_empty() {
            label(
                &body,
                g.body.shrink(8.),
                "暂无材料行，导入管号或新增管段后即可录入",
                g.metrics.font,
                t.muted,
                Align::Center,
            );
        }
        for i in first {
            let row = &self.index.rows[i];
            let rect = g.row(row.top);
            let record = self.index.data(i, self.project, self.report);
            let selected = row.id.as_ref() == self.selected;
            let hovered = self.hover.is_some_and(|(n, _)| n == i);
            let active = self.editor.filter(|e| e.id == row.id.as_ref());
            // A clicked cell loses focus before the host can apply its edit.
            // Echo it during this draw only. Subsequent frames use the model.
            let recent = self
                .changes
                .iter()
                .rev()
                .find(|v| v["kind"] == "edit" && v["id"] == row.id.as_ref())
                .and_then(|v| Some((v["field"].as_str()?, v["value"].as_str()?)));
            let editing = active
                .map(|e| (COLUMNS[e.col].key, e.text.as_str()))
                .or(recent);
            let qty = editing.filter(|(k, _)| *k == "qty").map(|(_, v)| v);
            let status = record.quantity(qty);
            let fill = if selected {
                t.selected
            } else if hovered {
                rgb(0xeaf1fc)
            } else if i % 2 == 0 {
                PAPER
            } else {
                t.stripe
            };
            if i > 0 && self.index.rows[i - 1].line != row.line {
                let gap =
                    Rect::from_min_max(rect.left_top() - vec2(0., g.metrics.gap), rect.right_top());
                body.rect_filled(gap, 0, t.heading);
            }
            body.rect_filled(rect, 0, fill);
            let mut marker = rect;
            marker.max.x = marker.left() + g.metrics.marker;
            body.rect_filled(marker, 0, if selected { BLUE } else { t.heading });
            if selected {
                let c = marker.center();
                body.add(Shape::convex_polygon(
                    vec![c + vec2(-2., -4.), c + vec2(3., 0.), c + vec2(-2., 4.)],
                    PAPER,
                    Stroke::NONE,
                ));
            }
            for (col, def) in COLUMNS.iter().enumerate() {
                let cell = g.cell(row.top, col);
                let painter = if col == 0 { &body } else { &moving };
                if !cell.intersects(painter.clip_rect()) {
                    continue;
                }
                let mut content = cell.shrink2(vec2(6., 0.));
                let mut ink = if col == 0 || (t.classic && matches!(def.key, "dn" | "pn" | "spec"))
                {
                    rgb(0x304b78)
                } else if !def.editable(row.flange) {
                    t.muted
                } else {
                    t.ink
                };
                if col == QTY {
                    let (bg, fg) = match status {
                        Quantity::Zero => (rgb(0xeff2f5), rgb(0x546278)),
                        Quantity::Blank => (rgb(0xfff3cd), rgb(0x77500f)),
                        Quantity::Held => (rgb(0xffe2cc), WARN),
                        Quantity::Removed => (rgb(0xf2eef0), rgb(0x795464)),
                        Quantity::Ok if selected => (rgb(0xffe298), rgb(0x49330b)),
                        Quantity::Ok => (rgb(0xfff5d8), rgb(0x49330b)),
                    };
                    painter.rect_filled(cell, 0, bg);
                    ink = fg;
                    if status == Quantity::Held {
                        let c = pos2(cell.left() + 8., cell.center().y);
                        painter.circle_filled(c, 5.8, WARN);
                        painter.vline(c.x, c.y - 3.3..=c.y + 0.6, (1.5, PAPER));
                        painter.circle_filled(c + vec2(0., 2.8), 0.9, PAPER);
                        content.min.x += 10.;
                    }
                }
                painter.vline(cell.right() - 0.5, cell.y_range(), (1., t.rule));
                if active.is_some_and(|e| e.col == col) {
                    continue;
                }
                let value = if let Some((_, s)) = recent.filter(|(k, _)| *k == def.key) {
                    Cow::Borrowed(s)
                } else if def.key == "sum" {
                    record.total(editing)
                } else {
                    record.value(col)
                };
                let display = match def.key {
                    "qty" if status == Quantity::Blank => "未填",
                    "qty" if status == Quantity::Held && value.is_empty() => "待补",
                    "name" if value.is_empty() => {
                        ink = WARN;
                        record.missing_name()
                    }
                    "joints" if row.flange && value.is_empty() => {
                        ink = t.muted;
                        if self.project["takeoff"] == "observed" {
                            "随法兰栏"
                        } else {
                            "手填副数"
                        }
                    }
                    _ => value.as_ref(),
                };
                let elided = label(
                    painter,
                    content,
                    display,
                    g.metrics.font,
                    ink,
                    if def.right() { Align::Max } else { Align::Min },
                );
                if col == QTY && status == Quantity::Removed {
                    painter.hline(content.x_range(), content.center().y, (1., ink));
                }
                if self.hover == Some((i, col)) && (elided || col == QTY || value.is_empty()) {
                    let title = record.title(col, &value);
                    if !title.is_empty() {
                        tip = Some(title);
                    }
                }
            }
            body.hline(
                rect.x_range(),
                rect.bottom() - 0.5,
                (1., if selected { BLUE } else { t.rule }),
            );
            if selected {
                body.hline(rect.x_range(), rect.top() + 0.5, (1., BLUE));
            }
        }
        self.header(ui);
        if !self.index.rows.is_empty() {
            ui.painter_at(g.view).vline(
                g.frozen - 0.5,
                g.view.y_range(),
                (1., if t.classic { t.rule } else { rgb(0xa1b3cf) }),
            );
        }
        tip
    }
}

pub(super) fn focus(ui: &Ui, rect: Rect, clip: Rect, theme: Theme, invalid: bool) {
    let p = ui.painter_at(clip);
    let color = if invalid { WARN } else { theme.focus };
    p.rect_stroke(rect, 0, (2., color), StrokeKind::Inside);
    if !invalid && !theme.classic {
        p.hline(
            rect.left() + 2.0..=rect.right() - 2.0,
            rect.bottom() - 2.5,
            (1., ORANGE),
        );
    }
}
