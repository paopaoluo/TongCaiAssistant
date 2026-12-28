//! Keep the native IME candidate separate from the value and the text undo history.
use egui::{
    Event, Id, ImeEvent, Key, Response, TextEdit, Ui,
    text::CCursor,
    text_edit::{TextEditOutput, TextEditState},
};

/// State for one logical, single-line input. Reuse across frames, not across fields.
#[derive(Default)]
pub struct ImeDraft {
    owner: Option<Id>,
    preedit: String,
}

impl ImeDraft {
    pub fn composing(&self) -> bool {
        !self.preedit.is_empty()
    }

    /// The candidate is painted inline. Only confirmed text goes through TextEdit's
    /// normal selection, character limit and undo handling, even for a whole batch
    /// of commits and the next preedit in the same frame.
    pub fn show(&mut self, ui: &mut Ui, id: Id, edit: TextEdit<'_>) -> Response {
        if let Some(old) = self.owner.replace(id).filter(|old| *old != id) {
            self.preedit.clear();
            ui.memory_mut(|memory| {
                memory.surrender_focus(old);
                memory.data.remove::<TextEditState>(old);
            });
        }
        let focused = ui.memory(|memory| memory.has_focus(id));
        if !focused {
            self.preedit.clear();
        }
        let edit = edit.id(id);
        if !self.composing() && !ui.input(|i| i.events.iter().any(|e| matches!(e, Event::Ime(_)))) {
            return edit.show(ui).response;
        }

        // Never leave a synthetic Text event in the host's queue. Another field
        // can gain focus later in this frame, especially on a mouse click.
        let mut original = ui.input_mut(|input| {
            let original = std::mem::take(&mut input.events);
            let mut confirming = false;
            for event in &original {
                match event {
                    Event::Ime(ImeEvent::Preedit(s)) => self.preedit.clone_from(s),
                    Event::Ime(ImeEvent::Commit(s)) => {
                        self.preedit.clear();
                        confirming = true;
                        if !s.is_empty() && s != "\n" && s != "\r" {
                            input.events.push(Event::Text(s.clone()));
                        }
                    }
                    Event::Ime(ImeEvent::Disabled) => self.preedit.clear(),
                    Event::Ime(ImeEvent::Enabled) => {}
                    Event::Key {
                        key: Key::Enter, ..
                    } if confirming || self.composing() => {}
                    Event::Key {
                        key:
                            Key::Backspace
                            | Key::Delete
                            | Key::ArrowLeft
                            | Key::ArrowRight
                            | Key::ArrowUp
                            | Key::ArrowDown,
                        ..
                    } if self.composing() => {}
                    _ => input.events.push(event.clone()),
                }
            }
            original
        });
        let out = edit.show(ui);
        if focused || out.response.has_focus() {
            original.retain(|event| !matches!(event, Event::Ime(_)));
        }
        ui.input_mut(|input| input.events = original);
        if !out.response.has_focus() {
            self.preedit.clear();
        } else if self.composing() && ui.is_rect_visible(out.text_clip_rect) {
            self.paint_candidate(ui, &out);
        }
        out.response
    }

    fn paint_candidate(&self, ui: &Ui, out: &TextEditOutput) {
        let Some(cursor) = out.cursor_range else {
            return;
        };
        let range = cursor.as_sorted_char_range();
        let original = out.galley.text();
        let preview: String = original
            .chars()
            .take(range.start)
            .chain(self.preedit.chars())
            .chain(original.chars().skip(range.end))
            .collect();
        let font = out.galley.job.sections.first().map_or_else(
            || egui::TextStyle::Body.resolve(ui.style()),
            |s| s.format.font_id.clone(),
        );
        let clip = out.text_clip_rect;
        let painter = ui.painter_at(clip);
        let ink = ui.visuals().text_color();
        let galley = painter.layout_no_wrap(preview, font, ink);
        let start = galley.pos_from_cursor(CCursor::new(range.start)).left();
        let end = galley.pos_from_cursor(CCursor::new(range.start + self.preedit.chars().count()));
        let mut pos = out.galley_pos;
        pos.x = pos.x.min(clip.right() - end.left() - 1.);
        let caret = end.translate(pos.to_vec2());
        painter.rect_filled(clip, 0, ui.visuals().extreme_bg_color);
        painter.galley(pos, galley, ink);
        painter.hline(
            pos.x + start..=caret.left(),
            caret.bottom().min(clip.bottom()) - 1.,
            ui.visuals().text_cursor.stroke,
        );
        let transform = ui
            .ctx()
            .layer_transform_to_global(ui.layer_id())
            .unwrap_or_default();
        ui.output_mut(|o| {
            if let Some(ime) = &mut o.ime {
                ime.cursor_rect = transform * caret;
            }
        });
    }
}
