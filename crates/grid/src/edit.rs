use crate::{ImeDraft, model::COLUMNS};
use egui::{
    Align, Color32, Event, FontId, Id, ImeEvent, Key, Layout, Margin, Rect, TextEdit, Ui,
    UiBuilder,
    text::{CCursor, CCursorRange},
    text_edit::TextEditState,
};
use serde_json::{Value, json};

#[derive(Clone, Copy)]
pub(super) enum Movement {
    Vertical(bool),
    Tab(bool),
    Finish,
}

pub(super) struct Editor {
    pub id: String,
    pub col: usize,
    pub text: String,
    original: String,
    ime: ImeDraft,
    pub widget: Option<Id>,
    pub deferred: Vec<Event>,
}

impl Editor {
    pub fn new(id: &str, col: usize, value: String) -> Self {
        Self {
            id: id.to_owned(),
            col,
            text: value.clone(),
            original: value,
            ime: ImeDraft::default(),
            widget: None,
            deferred: Vec::new(),
        }
    }

    pub fn event(self) -> Option<Value> {
        let value = self.text;
        (value != self.original).then(
            || json!({"kind":"edit", "id":self.id, "field":COLUMNS[self.col].key, "value":value}),
        )
    }

    /// A whole click and text on both sides of it can arrive in one frame.
    /// Let the old TextEdit process its prefix with its native cursor and IME.
    pub fn before_pointer(&mut self, ui: &mut Ui, rect: Rect, font: FontId) -> Option<Movement> {
        let prefix = ui.input_mut(|input| {
            let at = input.events.iter().position(|event| {
                matches!(
                    event,
                    Event::PointerButton {
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        ..
                    }
                )
            })?;
            if !self.ime.composing() && !input.events[..at].iter().any(keyboard_event) {
                return None;
            }
            let mut rest = input.events.split_off(at);
            if self.ime.composing()
                && let Some(commit) = rest
                    .iter()
                    .position(|e| matches!(e, Event::Ime(ImeEvent::Commit(_))))
            {
                // Losing native focus may itself confirm the existing IME.
                input.events.push(rest.remove(commit));
            }
            Some(std::mem::replace(&mut input.events, rest))
        })?;
        let previous = ui.memory(|m| m.focused());
        if let Some(id) = self.widget {
            ui.memory_mut(|m| m.request_focus(id));
        }
        let movement = self.feed(ui, rect, font, prefix);
        if let Some(other) = previous.filter(|id| Some(*id) != self.widget) {
            ui.memory_mut(|m| m.request_focus(other));
        }
        movement
    }

    /// Run a split batch through the same native editor without a second
    /// paint. Both the pointer summary and the host's events are restored.
    pub fn feed(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        font: FontId,
        events: Vec<Event>,
    ) -> Option<Movement> {
        let old = ui.input_mut(|i| {
            (
                std::mem::take(&mut i.pointer),
                std::mem::replace(&mut i.events, events),
            )
        });
        let result = self.show(ui, rect, Rect::NOTHING, font, ui.visuals().text_color());
        ui.input_mut(|i| (i.pointer, i.events) = old);
        result
    }

    fn take_navigation(&mut self, ui: &Ui) -> Option<Movement> {
        let mut nav = None;
        ui.input_mut(|input| {
            // A scanner or typist can send "12 <Enter> 3" in one frame.
            // Only events before Enter belong to this TextEdit.
            let mut composing = self.ime.composing();
            input.events.retain(|event| {
                if nav.is_some() && keyboard_event(event) {
                    self.deferred.push(event.clone());
                    return false;
                }
                if matches!(
                    event,
                    Event::Ime(ImeEvent::Preedit(_) | ImeEvent::Commit(_))
                ) {
                    composing = true;
                }
                if let Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } = event
                    && !modifiers.command
                    && !modifiers.alt
                    && !modifiers.ctrl
                {
                    let direction = match key {
                        Key::Enter => Movement::Vertical(modifiers.shift),
                        Key::ArrowUp => Movement::Vertical(true),
                        Key::ArrowDown => Movement::Vertical(false),
                        Key::Tab => Movement::Tab(modifiers.shift),
                        _ => return true,
                    };
                    if !composing {
                        nav = Some(direction);
                    }
                    return false;
                }
                true
            });
        });
        nav
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        clip: Rect,
        font: FontId,
        color: Color32,
    ) -> Option<Movement> {
        let id = ui.make_persistent_id(("tc-grid-editor", &self.id, self.col));
        let newly_opened = self.widget != Some(id);
        if newly_opened {
            let mut state = TextEditState::default();
            state.cursor.set_char_range(Some(CCursorRange::two(
                CCursor::new(0),
                CCursor::new(self.text.chars().count()),
            )));
            state.store(ui.ctx(), id);
            self.widget = Some(id);
            ui.memory_mut(|m| m.request_focus(id));
            ui.ctx().request_repaint();
        } else if !ui.memory(|m| m.has_focus(id)) {
            return Some(Movement::Finish);
        }

        // When focus arrives from a host text field, only the keys after
        // the click belong to this cell. Return the prefix to the host.
        let prefix = if newly_opened {
            ui.input_mut(|i| {
                let at = i.events.iter().position(|e| {
                    matches!(
                        e,
                        Event::PointerButton {
                            button: egui::PointerButton::Primary,
                            pressed: true,
                            ..
                        }
                    )
                })?;
                (at > 0).then(|| i.events.drain(..at).collect::<Vec<_>>())
            })
        } else {
            None
        };
        let nav = self.take_navigation(ui);
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(rect)
                .layout(Layout::top_down(Align::Min)),
        );
        child.set_clip_rect(clip.intersect(rect).intersect(ui.clip_rect()));
        child.visuals_mut().selection.bg_fill = Color32::from_rgb(175, 206, 249);
        child.visuals_mut().text_cursor.stroke.color = color;
        let align = if COLUMNS[self.col].right() {
            Align::Max
        } else {
            Align::Min
        };
        // The sheet, not this newly inserted widget, handled the opening
        // click. Replaying it would move the caret or drop focus on fast taps.
        let pointer = if newly_opened && ui.input(|i| i.pointer.primary_pressed()) {
            Some(ui.input_mut(|i| std::mem::take(&mut i.pointer)))
        } else {
            None
        };
        let edit = TextEdit::singleline(&mut self.text)
            .font(font)
            .text_color(color)
            .char_limit(240)
            .desired_width(rect.width())
            .min_size(rect.size())
            .margin(Margin::symmetric(4, 0))
            .frame(false)
            .clip_text(true)
            .vertical_align(Align::Center)
            .horizontal_align(align)
            .lock_focus(true)
            .return_key(None);
        let response = self.ime.show(&mut child, id, edit);
        if let Some(pointer) = pointer {
            ui.input_mut(|i| i.pointer = pointer);
        }
        if let Some(mut prefix) = prefix {
            ui.input_mut(|i| {
                prefix.append(&mut i.events);
                i.events = prefix;
            });
        }

        if response.changed() {
            ui.ctx().request_repaint();
        }
        if response.lost_focus() || !ui.input(|i| i.focused) {
            Some(Movement::Finish)
        } else {
            nav
        }
    }
}

fn keyboard_event(event: &Event) -> bool {
    matches!(
        event,
        Event::Text(_)
            | Event::Paste(_)
            | Event::Copy
            | Event::Cut
            | Event::Ime(_)
            | Event::Key { .. }
    )
}
