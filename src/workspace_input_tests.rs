//! Drive the real application frame, including keyboard routing, using an isolated demo store.
use super::*;
use egui::{Context, Event, ImeEvent, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape};
use tempfile::TempDir;

struct Host {
    app: App,
    ctx: Context,
    frame: u32,
    _root: TempDir,
}

fn key_with(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: Some(key),
        pressed: true,
        repeat: false,
        modifiers,
    }
}

fn key(k: Key) -> Event {
    key_with(k, Modifiers::NONE)
}

fn ctrl(k: Key) -> Event {
    key_with(k, Modifiers::CTRL | Modifiers::COMMAND)
}

fn text(value: &str) -> Event {
    Event::Text(value.into())
}

impl Host {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let mut host = Self {
            app: App::new(root.path(), None, true, Default::default()).unwrap(),
            ctx: Context::default(),
            frame: 0,
            _root: root,
        };
        host.run(vec![]);
        host.run(vec![]);
        host
    }

    fn run(&mut self, events: Vec<Event>) -> egui::FullOutput {
        self.frame += 1;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1376., 866.))),
            time: Some(self.frame as f64 / 30.),
            focused: true,
            events,
            ..Default::default()
        };
        self.ctx.run(input, |ctx| self.app.show(ctx))
    }

    // Locate the sidebar by its rendered text, without depending on auto-generated ids.
    fn click(&mut self, label: &str) {
        let mut pos = self
            .run(vec![])
            .shapes
            .iter()
            .filter_map(|item| match &item.shape {
                Shape::Text(t) if t.galley.text() == label => Some(t.pos + t.galley.size() / 2.),
                _ => None,
            })
            .max_by(|a, b| a.x.total_cmp(&b.x))
            .unwrap_or_else(|| panic!("missing field {label}"));
        if matches!(label, "起点" | "终点") {
            pos.x += 70.;
        }
        let pointer = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.run(vec![Event::PointerMoved(pos), pointer(true)]);
        self.run(vec![pointer(false)]);
    }

    fn click_field(&mut self, label: &str) -> egui::Id {
        self.click(label);
        self.ctx.memory(|m| m.focused()).expect("text field focus")
    }
}

#[test]
fn endpoints_keep_focus_and_do_not_exchange_keystrokes_when_draft_appears() {
    let mut h = Host::new();
    let old_start = h.app.editor.start.clone();
    let end = h.click_field("终点");
    h.run(vec![ctrl(Key::A), text("E")]);
    for c in ["1", "0", "2"] {
        h.run(vec![text(c)]);
        assert_eq!(h.ctx.memory(|m| m.focused()), Some(end));
    }
    h.run(vec![key(Key::Enter)]);
    assert_eq!(h.app.document()["lines"][0]["end"], "E102");
    assert_eq!(h.app.document()["lines"][0]["start"], old_start);
    let start = h.click_field("起点");
    assert_ne!(start, end);
    h.run(vec![ctrl(Key::A), text("V")]);
    h.run(vec![text("203")]);
    assert_eq!(h.ctx.memory(|m| m.focused()), Some(start));
    h.run(vec![ctrl(Key::S)]);
    assert_eq!(h.app.document()["lines"][0]["start"], "V203");
    assert_eq!(h.app.document()["lines"][0]["end"], "E102");
    assert!(!h.app.has_endpoint_draft());
}

#[test]
fn tag_undo_stays_in_the_current_line_and_still_works_within_the_field() {
    let mut h = Host::new();
    let old = h.app.editor.tag.clone();
    let other = txt(&h.app.document()["lines"][1]["tag"]);
    let other_id = txt(&h.app.document()["lines"][1]["items"][0]["id"]);
    let a = h.click_field(&old);
    let updated = "DEMO-Z091-25-TC1-H";
    h.run(vec![ctrl(Key::A), text(updated)]);
    h.run(vec![key(Key::Enter)]);
    assert_eq!(h.app.document()["lines"][0]["tag"], updated);
    h.app.position(&other_id, false);
    let b = h.click_field(&other);
    h.run(vec![ctrl(Key::Z)]);
    assert_eq!(h.app.editor.tag, other);
    assert_ne!(a, b);
    h.run(vec![ctrl(Key::A), text("另一个草稿")]);
    h.run(vec![ctrl(Key::Z)]);
    assert_eq!(h.app.editor.tag, other);
    assert_eq!(h.app.document()["lines"][0]["tag"], updated);
}

#[test]
fn restoring_a_draft_must_not_submit_it_on_mouse_down_or_escape() {
    let mut h = Host::new();
    let original = h.app.editor.end.clone();
    let rev = h.app.store.rev;
    for by_button in [true, false] {
        h.click_field("终点");
        h.run(vec![ctrl(Key::A), text("未提交的终点")]);
        assert!(h.app.has_endpoint_draft());
        if by_button {
            h.click("还原");
        } else {
            h.run(vec![key(Key::Escape)]);
        }
        assert_eq!(h.app.store.rev, rev);
        assert_eq!(h.app.document()["lines"][0]["end"], original);
        assert_eq!(h.app.editor.end, original);
    }
}

#[test]
fn same_line_id_in_a_different_project_never_reuses_a_local_undo_buffer() {
    let mut h = Host::new();
    let mut other = h.app.document().clone();
    other["id"] = tc_mto::uid().into();
    other["lines"][0]["end"] = "另一工程".into();
    let old_id = h.click_field("终点");
    h.run(vec![ctrl(Key::A), text("原工程修改")]);
    h.app.save().unwrap();
    h.app.store.switch(other, false).unwrap();
    h.app.reset_editor();
    let new_id = h.click_field("终点");
    assert_ne!(old_id, new_id);
    h.run(vec![ctrl(Key::Z)]);
    assert_eq!(h.app.editor.end, "另一工程");
}

#[test]
fn invalid_tag_keeps_the_draft_and_exposes_the_recovery_action() {
    let mut h = Host::new();
    let original = h.app.editor.tag.clone();
    h.app.editor.tag = txt(&h.app.document()["lines"][1]["tag"]);
    h.app.editor.side_hidden = true;
    let err = h.app.save().unwrap_err();
    assert!(err.contains("相同管号已存在") && err.contains("还原"));
    assert!(!h.app.editor.side_hidden);
    assert!(h.app.has_endpoint_draft());
    h.click("还原");
    assert_eq!(h.app.editor.tag, original);
    assert!(!h.app.has_endpoint_draft());
}

#[test]
fn endpoint_preedit_never_enters_project_in_save_or_row_selection() {
    let mut h = Host::new();
    let old_start = h.app.editor.start.clone();
    let next = txt(&h.app.document()["lines"][1]["items"][0]["id"]);
    h.click_field("起点");
    h.run(vec![ctrl(Key::A)]);
    h.run(vec![
        Event::Ime(ImeEvent::Enabled),
        Event::Ime(ImeEvent::Preedit("lu".into())),
    ]);
    h.run(vec![ctrl(Key::S)]);
    assert_eq!(h.app.document()["lines"][0]["start"], old_start);
    h.app.entry.select(&next, false);
    h.app
        .apply_grid_event(serde_json::json!({"kind":"select","id":next}))
        .unwrap();
    assert_eq!(h.app.document()["lines"][0]["start"], old_start);
    assert_eq!(h.app.editor.start, h.app.document()["lines"][1]["start"]);
}

#[test]
fn endpoint_ime_commits_only_confirmed_words_then_survives_save_and_reopen() {
    let mut h = Host::new();
    h.click_field("起点");
    h.run(vec![
        ctrl(Key::A),
        Event::Ime(ImeEvent::Enabled),
        Event::Ime(ImeEvent::Preedit("lu".into())),
    ]);
    h.run(vec![
        Event::Ime(ImeEvent::Commit("炉".into())),
        Event::Ime(ImeEvent::Preedit("qian".into())),
    ]);
    h.run(vec![ctrl(Key::S)]);
    assert_eq!(h.app.document()["lines"][0]["start"], "炉");
    h.run(vec![
        Event::Ime(ImeEvent::Commit("前".into())),
        Event::Ime(ImeEvent::Disabled),
    ]);
    h.run(vec![key(Key::Enter)]);
    h.app.save().unwrap();
    let path = h._root.path();
    let reopened = App::new(path, None, true, Default::default()).unwrap();
    assert_eq!(reopened.document()["lines"][0]["start"], "炉前");
}

#[test]
fn filter_enter_does_not_trigger_a_row_action_but_the_next_table_enter_does() {
    let mut h = Host::new();
    h.app.dispatch("lines").unwrap();
    h.run(vec![ctrl(Key::F)]);
    h.run(vec![]);
    assert!(h.ctx.wants_keyboard_input());
    h.run(vec![text("DEMO")]);
    h.run(vec![key(Key::Enter)]);
    assert_eq!(h.app.browser.query, "DEMO");
    assert!(h.app.modal.is_none());
    assert!(h.app.recent_error.is_none());
    assert!(!h.ctx.wants_keyboard_input());
    h.run(vec![key(Key::ArrowDown)]);
    h.run(vec![key(Key::Enter)]);
    assert!(h.app.modal.is_some());
}
