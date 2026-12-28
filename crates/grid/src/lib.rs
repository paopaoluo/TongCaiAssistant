//! Native virtualized materials worksheet for format 1 and 2 projects.
//!
//! Keep one [EntryGrid] per open project. Apply edit events in order, then
//! call [EntryGrid::invalidate] after updating the project or report. Before
//! saving or replacing the project, apply [EntryGrid::flush] if it returns
//! an event. The grid performs no file I/O and never mutates input data.
#![forbid(unsafe_code)]

mod edit;
mod ime;
mod layout;
mod model;
mod paint;
#[cfg(test)]
mod tests;

use edit::{Editor, Movement};
use egui::{
    Align, Color32, CursorIcon, FontId, Id, ScrollArea, Sense, StrokeKind, Ui, UiBuilder, Vec2,
    scroll_area::{ScrollBarVisibility, ScrollSource},
};
pub use ime::ImeDraft;
use layout::{Layout, Metrics};
use model::{COLUMNS, Index, QTY, Quantity, list};
use paint::{Sheet, Theme};
use serde_json::{Value, json};

/// Selection and the live edit are identified by material id, never by a
/// recycled display index. Only row coordinates and lookup indices persist.
#[derive(Default)]
pub struct EntryGrid {
    selected: String,
    editor: Option<Editor>,
    released: Option<Id>,
    jump: Option<bool>,
    reveal: bool,
    dirty: bool,
    index: Index,
    offset: Vec2,
    last_click: Option<(String, usize, egui::Pos2)>,
}

impl EntryGrid {
    /// Reveal an item on the next draw. An outgoing edit is emitted first.
    /// Re-selecting an active quantity does not replace unfinished input.
    pub fn select(&mut self, id: &str, focus_qty: bool) {
        id.clone_into(&mut self.selected);
        self.jump = Some(focus_qty);
    }

    pub fn selected(&self) -> &str {
        &self.selected
    }

    /// Discard all local state. Call flush before this when saving changes.
    pub fn reset(&mut self) {
        let released = self
            .editor
            .as_ref()
            .and_then(|e| e.widget)
            .or(self.released);
        *self = Self {
            released,
            ..Self::default()
        };
    }

    /// Refresh indexing on the next frame without replacing an active draft.
    pub fn invalidate(&mut self) {
        self.dirty = true;
    }

    /// Finish the active edit once. Repeated calls or an untouched cell
    /// return None. An unconfirmed input method candidate is never saved.
    pub fn flush(&mut self) -> Option<Value> {
        let edit = self.editor.take()?;
        self.released = edit.widget.or(self.released);
        edit.event()
    }

    fn finish(&mut self, ui: &Ui, events: &mut Vec<Value>) {
        events.extend(self.flush());
        self.release_focus(ui);
    }

    fn release_focus(&mut self, ui: &Ui) {
        if let Some(id) = self.released.take() {
            ui.memory_mut(|m| {
                m.surrender_focus(id);
                // A long input session must not leave an undo buffer per cell.
                m.data.remove::<egui::text_edit::TextEditState>(id);
            });
        }
    }

    fn open(&mut self, p: &Value, r: &Value, row: usize, col: usize, events: &[Value]) {
        let id = self.index.rows[row].id.as_ref();
        let value = events
            .iter()
            .rev()
            .find(|e| e["kind"] == "edit" && e["id"] == id && e["field"] == COLUMNS[col].key)
            .and_then(|e| e["value"].as_str())
            .map(str::to_owned)
            .unwrap_or_else(|| self.index.data(row, p, r).value(col).into_owned());
        self.editor = Some(Editor::new(id, col, value));
        self.reveal = true;
    }

    fn sync(&mut self, ui: &Ui, p: &Value, r: &Value, metrics: Metrics, events: &mut Vec<Value>) {
        if self.index.row_height != 0. && self.index.project != p["id"].as_str().unwrap_or_default()
        {
            // Different projects can have the same item ids. Never carry a draft across.
            let jump = self.jump.map(|focus| (self.selected.clone(), focus));
            self.reset();
            if let Some((id, focus)) = jump {
                self.select(&id, focus);
            }
        }
        self.release_focus(ui);
        if self.dirty
            || self.index.row_height != metrics.row
            || self.index.gap != metrics.gap
            || self.index.line_count != list(&p["lines"]).len()
            || self.index.draft_count != list(&r["draft"]).len()
        {
            self.index = Index::build(p, r, metrics.row, metrics.gap);
            self.dirty = false;
            if let Some(e) = &self.editor {
                let valid = self
                    .index
                    .by_id
                    .get(e.id.as_str())
                    .is_some_and(|&i| COLUMNS[e.col].editable(self.index.rows[i].flange));
                if !valid {
                    // A removed row must not commit its value into the replacement at its index.
                    self.released = e.widget;
                    self.editor = None;
                    self.release_focus(ui);
                } else {
                    self.reveal = true;
                }
            }
        }
        let target = self.index.by_id.get(self.selected.as_str()).copied();
        if target.is_none() {
            self.selected = self
                .index
                .rows
                .first()
                .map(|row| row.id.to_string())
                .unwrap_or_default();
        }
        if let Some(focus) = self.jump.take() {
            if self
                .editor
                .as_ref()
                .is_some_and(|e| e.id != self.selected || (focus && e.col != QTY))
            {
                self.finish(ui, events);
            }
            if focus
                && self.editor.is_none()
                && let Some(row) = target
            {
                self.open(p, r, row, QTY, events);
            }
            self.reveal = true;
        }
    }

    /// Consume the full available rectangle of the supplied UI. The caller
    /// owns all surrounding commands and may embed this in a smaller panel.
    ///
    /// Events are JSON objects: select/detail have an id and edit has an id,
    /// field and the complete new string value, including explicit zero/blank.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        p: &Value,
        r: &Value,
        compact: bool,
        classic: bool,
    ) -> Vec<Value> {
        let metrics = Metrics::new(compact, classic);
        let theme = Theme::new(classic);
        let mut events = Vec::new();
        self.sync(ui, p, r, metrics, &mut events);
        let outer = ui.available_rect_before_wrap();
        if !outer.is_finite() || !outer.is_positive() {
            return events;
        }
        ui.allocate_rect(outer, Sense::hover());
        let mut pane = ui.new_child(
            UiBuilder::new()
                .id_salt("tc-grid")
                .max_rect(outer.shrink(1.))
                .layout(egui::Layout::top_down(Align::Min)),
        );
        pane.set_clip_rect(outer.intersect(ui.clip_rect()));
        let style = pane.style_mut();
        style.visuals.clip_rect_margin = 0.;
        style.visuals.extreme_bg_color = Color32::from_rgb(237, 241, 247);
        style.visuals.widgets.inactive.bg_fill = Color32::from_rgb(116, 136, 170);
        style.visuals.widgets.hovered.bg_fill = paint::BLUE;
        style.visuals.widgets.active.bg_fill = theme.focus;
        style.spacing.scroll = egui::style::ScrollStyle {
            bar_width: if compact { 9. } else { 11. },
            bar_inner_margin: 1.,
            bar_outer_margin: 1.,
            handle_min_length: 18.,
            ..egui::style::ScrollStyle::solid()
        };
        let bar = style.spacing.scroll.allocated_width();
        let mut view = outer.shrink(1.);
        view.max -= Vec2::splat(bar);
        if view.width() < 32. || view.height() < metrics.heading + 1. {
            return events;
        }
        let mut layout = Layout::new(view, metrics, &self.index, self.offset);
        if self.reveal {
            self.reveal = false;
            if let Some(i) = self.index.by_id.get(self.selected.as_str()) {
                layout.reveal(self.index.rows[*i].top, self.editor.as_ref().map(|e| e.col));
            }
        }
        let result = ScrollArea::both()
            .id_salt("entry-sheet")
            .auto_shrink([false, false])
            .min_scrolled_width(0.)
            .min_scrolled_height(0.)
            .scroll_bar_visibility(ScrollBarVisibility::AlwaysVisible)
            .scroll_source(ScrollSource {
                drag: false,
                ..ScrollSource::ALL
            })
            .animated(false)
            .scroll_offset(layout.offset)
            .show_viewport(&mut pane, |ui, viewport| {
                ui.set_min_size(layout.size);
                // The scroll area is nested; clip both headers and input hit areas
                // even if the outer panel is partially beyond another viewport.
                ui.set_clip_rect(view.intersect(ui.clip_rect()));
                layout.offset = viewport.min.to_vec2();
                self.draw(ui, &layout, p, r, theme, &mut events);
            });
        self.offset = result.state.offset;
        ui.painter_at(outer)
            .rect_stroke(outer, 0, (1., theme.rule), StrokeKind::Inside);
        events
    }

    fn draw(
        &mut self,
        ui: &mut Ui,
        g: &Layout,
        p: &Value,
        r: &Value,
        theme: Theme,
        events: &mut Vec<Value>,
    ) {
        let response = ui.interact(g.view, ui.make_persistent_id("sheet-cells"), Sense::click());
        let hover = response.hover_pos().and_then(|pos| g.hit(pos, &self.index));
        if let Some(editor) = &mut self.editor
            && let Some(&i) = self.index.by_id.get(editor.id.as_str())
        {
            let visible = g
                .cell(self.index.rows[i].top, editor.col)
                .intersect(g.clip(editor.col, false))
                .intersect(ui.clip_rect());
            let pressed_outside = editor.widget.is_some()
                && ui.input(|i| {
                    i.pointer.primary_pressed()
                        && i.pointer
                            .interact_pos()
                            .is_some_and(|pos| !visible.contains(pos))
                });
            let prefix_move = if pressed_outside {
                let rect = g.cell(self.index.rows[i].top, editor.col).shrink(2.);
                editor.before_pointer(ui, rect, FontId::proportional(g.metrics.font))
            } else {
                None
            };
            let focus_moved = editor
                .widget
                .is_some_and(|id| !ui.memory(|m| m.has_focus(id)));
            if let Some(step) = prefix_move {
                self.advance(ui, g, p, r, events, step);
            }
            if !visible.is_positive() || pressed_outside || focus_moved || !ui.is_enabled() {
                self.finish(ui, events);
            }
        }
        if let Some((n, col)) = hover {
            let cursor = if COLUMNS[col].editable(self.index.rows[n].flange) {
                CursorIcon::Text
            } else {
                CursorIcon::PointingHand
            };
            ui.ctx().set_cursor_icon(cursor);
        }
        if response.clicked()
            && let Some(pos) = response.interact_pointer_pos()
            && let Some((n, col)) = g.hit(pos, &self.index)
        {
            let same = self
                .editor
                .as_ref()
                .is_some_and(|e| e.id == self.index.rows[n].id.as_ref() && e.col == col);
            if !same {
                self.finish(ui, events);
                let row = &self.index.rows[n];
                row.id.as_ref().clone_into(&mut self.selected);
                // egui's click count is global to the pointer. A rapid click
                // on a different row or column is not a request for details.
                let double = response.double_clicked()
                    && self.last_click.as_ref().is_some_and(|(id, field, point)| {
                        id == &self.selected && *field == col && point.distance(pos) <= 6.
                    });
                self.last_click = Some((self.selected.clone(), col, pos));
                events.push(json!({"kind":"select","id":self.selected}));
                if COLUMNS[col].editable(row.flange) {
                    self.open(p, r, n, col, events);
                } else if double {
                    events.push(json!({"kind":"detail","id":self.selected}));
                }
            }
        }
        let sheet = Sheet {
            index: &self.index,
            layout: g,
            theme,
            project: p,
            report: r,
            selected: &self.selected,
            editor: self.editor.as_ref(),
            hover,
            changes: events,
        };
        if let Some(tip) = sheet.paint(ui) {
            response.on_hover_text_at_pointer(tip);
        }
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let Some(&row) = self.index.by_id.get(editor.id.as_str()) else {
            return;
        };
        let col = editor.col;
        let cell = g.cell(self.index.rows[row].top, col);
        let clip = g.clip(col, false);
        let record = self.index.data(row, p, r);
        let mut content = cell.shrink(2.);
        if col == QTY && record.quantity(Some(&editor.text)) == Quantity::Held {
            content.min.x += 12.; // reserve the warning marker
        }
        let target = editor.show(
            ui,
            content,
            clip,
            FontId::proportional(g.metrics.font),
            theme.ink,
        );
        let bad = col == QTY && record.quantity(Some(&editor.text)) == Quantity::Held;
        paint::focus(ui, cell, clip, theme, bad);
        if let Some(movement) = target {
            self.advance(ui, g, p, r, events, movement);
        }
    }

    /// Drain batched input now, so even an immediate save sees the final
    /// cell. Each iteration consumes one navigation key and never recurses.
    fn advance(
        &mut self,
        ui: &mut Ui,
        g: &Layout,
        p: &Value,
        r: &Value,
        events: &mut Vec<Value>,
        mut step: Movement,
    ) {
        ui.ctx().request_repaint();
        while let Some(editor) = self.editor.as_mut() {
            let row = self.index.by_id[editor.id.as_str()];
            let col = editor.col;
            let pending = std::mem::take(&mut editor.deferred);
            let next = match step {
                Movement::Vertical(back) => self.index.vertical(row, col, back).map(|i| (i, col)),
                Movement::Tab(back) => self.index.tab(row, col, back),
                Movement::Finish => None,
            };
            self.finish(ui, events);
            let Some((n, c)) = next else { break };
            if n != row {
                self.selected = self.index.rows[n].id.to_string();
                events.push(json!({"kind":"select","id":self.selected}));
            }
            self.open(p, r, n, c, events);
            if pending.is_empty() {
                break;
            }
            let rect = g.cell(self.index.rows[n].top, c).shrink(2.);
            let Some(next_step) = self.editor.as_mut().and_then(|edit| {
                edit.feed(ui, rect, FontId::proportional(g.metrics.font), pending)
            }) else {
                break;
            };
            step = next_step;
        }
    }
}
