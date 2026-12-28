use super::*;
use egui::{
    CentralPanel, Context, Event, Frame, ImeEvent, Key, Modifiers, PointerButton, Pos2, RawInput,
    Rect, UiBuilder, pos2, vec2,
};

fn fixture() -> (Value, Value) {
    let p = json!({"version":2,"id":"demo","lines":[
        {"id":"line-a","dn":"25","grade":"G1","tag":"TEST-A-25-G1","media":"TEST","ins":"H","seq":"A",
         "items":[
            {"id":"a","cat":"AGZ","name":"无缝钢管","unit":"m","qty":"12.5","weight":"1.5"},
            {"id":"b","cat":"FFL","name":"法兰","qty":"2","unit":"片","joints":"1","gasket":"3"},
            {"id":"c","cat":"EQT","qty":"0","name":"过滤器","unit":"个"}
         ]},
        {"id":"line-b","tag":"TEST-B-50-G2","dn":"50","grade":"G2","items":[
            {"id":"d","cat":"CWT","qty":"","name":"弯头"},
            {"id":"e","cat":"BFM","qty":"-1","name":"球阀"},
            {"id":"f","cat":"FFL","qty":"4","name":"平焊法兰","joints":"2"},
            {"id":"g","cat":"GSK","qty":"1","name":"垫片"}
        ]}
    ]});
    // Deliberately shuffled draft rows, as in a filtered/rebuilt report.
    let r = json!({"draft":[
        {"id":"c","status":"zero"},{"id":"a","status":"ok"},{"id":"b","status":"ok"},
        {"id":"g","status":"removed"},{"id":"e","status":"held","reason":"数量无效"},
        {"id":"d","status":"blank"},{"id":"f","status":"ok"}],
        "resolved":{
            "a":{"name":"无缝钢管","qty":12.5,"spec":"Φ32×3","material":"演示钢","standard":"TEST-1"},
            "d":{"name":"弯头","spec":"DN50,90°","qty":0,"dn":"50"},
            "e":{"spec":"V1 DN50","dn":"50"}
        }
    });
    (p, r)
}

fn key_with(key: Key, shift: bool) -> Event {
    Event::Key {
        key,
        physical_key: Some(key),
        pressed: true,
        repeat: false,
        modifiers: Modifiers {
            shift,
            ..Modifiers::NONE
        },
    }
}

fn key(k: Key) -> Event {
    key_with(k, false)
}

fn text(s: &str) -> Event {
    Event::Text(s.into())
}

fn edit(id: &str, field: &str, value: &str) -> Value {
    json!({"kind":"edit","id":id,"field":field,"value":value})
}

fn select(id: &str) -> Value {
    json!({"kind":"select","id":id})
}

/// Runs real egui input, layout, hit testing, focus and painting with no
/// integration, OS input device or window.
struct Harness {
    ctx: Context,
    p: Value,
    r: Value,
    grid: EntryGrid,
    area: Rect,
    compact: bool,
    classic: bool,
    tick: usize,
    focused: bool,
    output: Option<egui::FullOutput>,
}

impl Harness {
    fn new() -> Self {
        let (p, r) = fixture();
        Self {
            ctx: Context::default(),
            p,
            r,
            grid: EntryGrid::default(),
            area: Rect::from_min_size(pos2(35., 42.), vec2(830., 290.)),
            compact: false,
            classic: false,
            tick: 0,
            focused: true,
            output: None,
        }
    }
    fn frame(&mut self, events: Vec<Event>) -> Vec<Value> {
        self.tick += 1;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280., 800.))),
            time: Some(self.tick as f64 / 60.),
            focused: self.focused,
            events,
            ..Default::default()
        };
        let mut result = Vec::new();
        self.output = Some(self.ctx.run(input, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let mut region = ui.new_child(UiBuilder::new().max_rect(self.area));
                result.extend(self.grid.show(
                    &mut region,
                    &self.p,
                    &self.r,
                    self.compact,
                    self.classic,
                ));
                assert_eq!(region.min_rect(), self.area);
            });
        }));
        result
    }
    fn idle(&mut self) {
        assert!(self.frame(vec![]).is_empty());
    }
    fn geometry(&self) -> Layout {
        let mut view = self.area.shrink(1.);
        view.max -= Vec2::splat(if self.compact { 11. } else { 13. });
        Layout::new(
            view,
            Metrics::new(self.compact, self.classic),
            &self.grid.index,
            self.grid.offset,
        )
    }
    fn point(&self, row: usize, col: usize) -> Pos2 {
        let geometry = self.geometry();
        let cell = geometry.cell(self.grid.index.rows[row].top, col);
        let visible = cell.intersect(geometry.clip(col, false));
        assert!(
            visible.is_positive(),
            "cell {row} {col} outside {:?}",
            geometry.offset
        );
        visible.center()
    }
    fn click(&mut self, pos: Pos2) -> Vec<Value> {
        let pointer = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let mut out = self.frame(vec![Event::PointerMoved(pos), pointer(true)]);
        out.extend(self.frame(vec![pointer(false)]));
        out
    }
    fn start(&mut self, id: &str) {
        self.grid.select(id, true);
        self.idle();
        assert_eq!(self.grid.selected(), id);
        assert_eq!(self.grid.editor.as_ref().unwrap().col, QTY);
    }
}

#[test]
fn v1_and_v2_keep_raw_blanks_and_resolved_details_separate() {
    let (mut p, r) = fixture();
    for version in [1, 2] {
        p["version"] = json!(version);
        let ix = Index::build(&p, &r, 30., 6.);
        assert_eq!(ix.rows.len(), 7);
        let record = ix.data(0, &p, &r);
        let values: Vec<_> = (0..COLUMNS.len()).map(|c| record.value(c)).collect();
        assert_eq!(
            values,
            [
                "TEST-A-25-G1",
                "无缝钢管",
                "12.5",
                "",
                "25",
                "",
                "",
                "",
                "G1",
                "1",
                "TEST",
                "H",
                "m",
                "1.5",
                "18.75",
                "A",
                "AGZ",
                "",
                "",
                "",
                ""
            ]
        );
        assert_eq!(record.title(3, ""), "正式表将带出 Φ32×3");
        assert_eq!(record.title(6, ""), "正式表将带出 演示钢");
        assert_eq!(ix.data(3, &p, &r).value(QTY), "");
        assert_eq!(ix.data(3, &p, &r).value(3), "90°");
        assert_eq!(ix.data(4, &p, &r).value(3), "V1");
        assert_eq!(ix.data(6, &p, &r).value(16), "GDP");
        assert_eq!(record.total(Some(("qty", "2.145"))), "3.218");
    }
}

#[test]
fn enter_returns_edit_before_selection_and_flush_is_idempotent() {
    let mut h = Harness::new();
    h.start("a");
    assert!(h.frame(vec![text("4.75")]).is_empty());
    assert_eq!(
        h.frame(vec![key(Key::Enter)]),
        [edit("a", "qty", "4.75"), select("b")]
    );
    assert_eq!(h.grid.selected(), "b");
    h.idle();
    assert_eq!(
        h.frame(vec![text("7"), key_with(Key::Enter, true)]),
        [edit("b", "qty", "7"), select("a")]
    );
    assert!(h.frame(vec![text("0")]).is_empty());
    assert_eq!(h.grid.flush(), Some(edit("a", "qty", "0")));
    assert_eq!(h.grid.flush(), None);
    h.idle();
}

#[test]
fn click_replaces_whole_unicode_cell_and_lost_focus_commits_once() {
    let mut h = Harness::new();
    h.idle();
    let pos = h.point(1, 1);
    assert_eq!(h.click(pos), [select("b")]);
    assert!(h.frame(vec![text("法兰甲")]).is_empty());
    assert_eq!(
        h.click(h.point(2, QTY)),
        [edit("b", "name", "法兰甲"), select("c")]
    );
    assert!(h.frame(vec![text("1")]).is_empty());
    assert_eq!(h.click(pos2(950., 650.)), [edit("c", "qty", "1")]);
    h.idle();
    assert!(h.grid.flush().is_none());
}

#[test]
fn chinese_ime_preedit_is_not_a_commit_or_a_navigation() {
    let mut h = Harness::new();
    h.idle();
    h.click(h.point(0, 1));
    h.idle();
    assert!(
        h.frame(vec![
            Event::Ime(ImeEvent::Enabled),
            Event::Ime(ImeEvent::Preedit("fa".into())),
            key(Key::Enter)
        ])
        .is_empty()
    );
    assert!(
        h.frame(vec![
            Event::Ime(ImeEvent::Commit("阀门".into())),
            key(Key::Enter)
        ])
        .is_empty()
    );
    assert_eq!(h.grid.selected(), "a");
    assert_eq!(
        h.frame(vec![key(Key::Enter)]),
        [edit("a", "name", "阀门"), select("b")]
    );
    h.idle();
    h.frame(vec![
        Event::Ime(ImeEvent::Enabled),
        Event::Ime(ImeEvent::Preedit("gu".into())),
    ]);
    assert_eq!(h.grid.flush(), None);
}

#[test]
fn ime_commit_and_next_preedit_in_one_frame_preserve_only_confirmed_text() {
    for cancel in [false, true] {
        let mut h = Harness::new();
        h.idle();
        h.click(h.point(0, 1));
        h.idle();
        h.frame(vec![
            Event::Ime(ImeEvent::Enabled),
            Event::Ime(ImeEvent::Preedit("fa".into())),
        ]);
        h.frame(vec![
            Event::Ime(ImeEvent::Preedit(String::new())),
            Event::Ime(ImeEvent::Commit("阀".into())),
            Event::Ime(ImeEvent::Disabled),
            Event::Ime(ImeEvent::Enabled),
            Event::Ime(ImeEvent::Preedit("men".into())),
        ]);
        if cancel {
            h.frame(vec![Event::Ime(ImeEvent::Disabled)]);
        }
        assert_eq!(h.click(pos2(950., 650.)), [edit("a", "name", "阀")]);
        assert!(h.grid.flush().is_none());
    }
}

#[test]
fn ime_rapid_commits_keep_cursor_order_and_ignore_the_confirmation_enter() {
    let mut h = Harness::new();
    h.idle();
    h.click(h.point(0, 1));
    h.idle();
    assert!(
        h.frame(vec![
            text("A-"),
            Event::Ime(ImeEvent::Enabled),
            Event::Ime(ImeEvent::Preedit("fa".into())),
            Event::Ime(ImeEvent::Commit("阀".into())),
            Event::Ime(ImeEvent::Preedit("men".into())),
            Event::Ime(ImeEvent::Commit("门".into())),
            Event::Ime(ImeEvent::Disabled),
            key(Key::Enter),
        ])
        .is_empty()
    );
    assert_eq!(
        h.frame(vec![key(Key::Enter)]),
        [edit("a", "name", "A-阀门"), select("b")]
    );
}

#[test]
fn ime_cancellation_neither_loses_prior_typing_nor_swallows_later_typing() {
    let mut h = Harness::new();
    h.idle();
    h.click(h.point(0, 1));
    h.idle();
    h.frame(vec![
        text("V-"),
        Event::Ime(ImeEvent::Enabled),
        Event::Ime(ImeEvent::Preedit("fa".into())),
    ]);
    h.frame(vec![Event::Ime(ImeEvent::Disabled), text("201")]);
    assert_eq!(h.grid.flush(), Some(edit("a", "name", "V-201")));
}

#[test]
fn ime_preedit_is_visible_at_the_caret_without_changing_the_model_or_undo() {
    let mut h = Harness::new();
    h.idle();
    h.click(h.point(0, 1));
    h.idle();
    h.frame(vec![
        Event::Ime(ImeEvent::Enabled),
        Event::Ime(ImeEvent::Preedit("fa".into())),
    ]);
    let frame = h.output.as_ref().unwrap();
    let ime = frame.platform_output.ime.as_ref().unwrap();
    assert!(ime.rect.contains(ime.cursor_rect.center()));
    assert!(
        frame
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "fa"))
    );
    assert_eq!(h.grid.editor.as_ref().unwrap().text, "无缝钢管");
    h.frame(vec![
        Event::Ime(ImeEvent::Commit("阀".into())),
        Event::Ime(ImeEvent::Disabled),
    ]);
    let mut undo = key(Key::Z);
    if let Event::Key { modifiers, .. } = &mut undo {
        *modifiers = Modifiers::CTRL | Modifiers::COMMAND;
    }
    h.frame(vec![undo]);
    assert_eq!(h.grid.editor.as_ref().unwrap().text, "无缝钢管");
    assert!(h.grid.flush().is_none());
}

#[test]
fn quantities_have_different_states_and_invalid_edits_are_not_coerced() {
    let (p, mut r) = fixture();
    let ix = Index::build(&p, &r, 30., 6.);
    assert_eq!(
        (0..ix.rows.len())
            .map(|n| ix.data(n, &p, &r).quantity(None))
            .collect::<Vec<_>>(),
        [
            Quantity::Ok,
            Quantity::Ok,
            Quantity::Zero,
            Quantity::Blank,
            Quantity::Held,
            Quantity::Ok,
            Quantity::Removed
        ]
    );
    assert_eq!(ix.data(4, &p, &r).title(QTY, "-1"), "-1  ·  数量无效");
    for (s, status) in [
        ("", Quantity::Blank),
        (" ", Quantity::Blank),
        ("0", Quantity::Zero),
        ("0.000", Quantity::Zero),
        ("0.005", Quantity::Ok),
        ("1234567.999", Quantity::Ok),
        ("12345678", Quantity::Held),
        ("1.0001", Quantity::Held),
        ("1.", Quantity::Held),
        ("x", Quantity::Held),
        ("-1", Quantity::Held),
    ] {
        assert_eq!(ix.data(0, &p, &r).quantity(Some(s)), status, "{s}");
    }
    assert_eq!(ix.data(1, &p, &r).quantity(Some("1.5")), Quantity::Held);
    r["fits"] = json!([{"state":"异常","id":"b"}]);
    let ix = Index::build(&p, &r, 30., 6.);
    assert_eq!(ix.data(1, &p, &r).quantity(None), Quantity::Held);
}

#[test]
fn jump_preserves_original_id_and_reordering_preserves_uncommitted_input() {
    let mut h = Harness::new();
    h.start("a");
    h.frame(vec![text("5.375")]);
    h.p["lines"].as_array_mut().unwrap().reverse();
    h.r["draft"].as_array_mut().unwrap().reverse();
    h.grid.invalidate();
    h.compact = true;
    h.classic = true;
    h.idle();
    assert_eq!(h.grid.editor.as_ref().unwrap().text, "5.375");
    assert_eq!(h.grid.index.by_id["a"], 4);
    h.grid.select("a", true);
    h.idle();
    h.grid.select("f", true);
    assert_eq!(h.frame(vec![]), [edit("a", "qty", "5.375")]);
    assert_eq!(h.grid.editor.as_ref().unwrap().text, "4");
    h.frame(vec![text("6")]);
    h.grid.select("d", false);
    assert_eq!(h.frame(vec![]), [edit("f", "qty", "6")]);
    assert!(h.grid.flush().is_none());
}

#[test]
fn deleted_row_and_reused_id_across_projects_never_receive_an_old_value() {
    let mut h = Harness::new();
    h.start("b");
    h.frame(vec![text("99")]);
    h.p["lines"][0]["items"].as_array_mut().unwrap().remove(1);
    h.grid.invalidate();
    h.idle();
    assert!(h.grid.editor.is_none());
    assert!(h.grid.flush().is_none());
    h.start("a");
    h.frame(vec![text("723")]);
    h.p["id"] = json!("another-project");
    h.p["lines"][0]["items"][0]["qty"] = json!("6");
    h.grid.select("a", true);
    h.idle();
    assert_eq!(h.grid.editor.as_ref().unwrap().text, "6");
    h.grid.reset();
    assert_eq!(h.grid.selected(), "");
    assert!(h.grid.flush().is_none());
    h.p["lines"] = json!([]);
    h.r = Value::Null;
    h.idle();
    assert_eq!(h.grid.selected(), "");
}

#[test]
fn flange_navigation_skips_all_non_flange_rows_in_both_directions() {
    for col in [18, 19] {
        let mut h = Harness::new();
        h.idle();
        h.grid.offset.x = 9000.;
        h.idle();
        let pinned = h.point(1, 0);
        assert_eq!(h.click(h.point(1, col)), [select("b")]);
        assert_eq!(
            h.frame(vec![text("4"), key(Key::Enter)]),
            [edit("b", COLUMNS[col].key, "4"), select("f")]
        );
        h.idle();
        assert_eq!(h.grid.editor.as_ref().unwrap().col, col);
        assert_eq!(
            h.frame(vec![text("5"), key_with(Key::Enter, true)]),
            [edit("f", COLUMNS[col].key, "5"), select("b")]
        );
        h.idle();
        assert_eq!(h.point(1, 0), pinned);
        assert!(h.frame(vec![key(Key::ArrowUp)]).is_empty());
        assert_eq!(h.grid.selected(), "b");
        assert!(h.grid.editor.is_none());
        assert_eq!(h.click(h.point(2, col)), [select("c")]);
        assert!(h.grid.editor.is_none());
    }
}

#[test]
fn double_click_tag_launches_details_but_editable_column_does_not() {
    let mut h = Harness::new();
    h.idle();
    let tag = h.point(1, 0);
    assert_eq!(h.click(tag), [select("b")]);
    let result = h.click(tag);
    assert_eq!(result.last(), Some(&json!({"kind":"detail","id":"b"})));
    assert!(h.grid.editor.is_none());
    let qty = h.point(2, QTY);
    assert_eq!(h.click(qty), [select("c")]);
    assert!(h.click(qty).iter().all(|event| event["kind"] != "detail"));
    assert_eq!(h.grid.editor.as_ref().unwrap().id, "c");
}

#[test]
fn one_frame_burst_stays_in_order_without_duplicate_writes() {
    let mut h = Harness::new();
    h.start("a");
    assert_eq!(
        h.frame(vec![
            text("1.25"),
            key(Key::Enter),
            text("9"),
            key(Key::Enter),
            text("2")
        ]),
        [
            edit("a", "qty", "1.25"),
            select("b"),
            edit("b", "qty", "9"),
            select("c")
        ]
    );
    h.idle();
    h.idle();
    assert_eq!(h.grid.flush(), Some(edit("c", "qty", "2")));
    assert!(h.grid.flush().is_none());
}

#[test]
fn keyboard_arrow_tab_and_shift_tab_use_editable_columns_only() {
    let mut h = Harness::new();
    h.start("a");
    h.idle();
    assert_eq!(h.frame(vec![key(Key::ArrowDown)]), [select("b")]);
    h.idle();
    h.idle();
    assert_eq!(h.frame(vec![key(Key::ArrowUp)]), [select("a")]);
    h.idle();
    h.idle();
    assert_eq!(
        h.frame(vec![text("5"), key(Key::Tab)]),
        [edit("a", "qty", "5")]
    );
    h.idle();
    h.idle();
    assert_eq!(h.grid.editor.as_ref().unwrap().col, 3);
    assert!(h.frame(vec![key_with(Key::Tab, true)]).is_empty());
    h.idle();
    assert_eq!(h.grid.editor.as_ref().unwrap().col, QTY);
    let ix = &h.grid.index;
    assert_eq!(ix.tab(0, 8, false), Some((0, 12)));
    assert_eq!(ix.tab(0, 17, false), Some((0, 20)));
    assert_eq!(ix.tab(1, 17, false), Some((1, 18)));
    assert_eq!(ix.tab(1, 20, false), Some((2, 1)));
    assert_eq!(ix.tab(0, 1, true), None);
}

#[test]
fn app_blur_finishes_active_edit_and_no_op_blur_is_silent() {
    let mut h = Harness::new();
    h.start("a");
    h.frame(vec![text("12.5")]);
    assert!(h.grid.flush().is_none());
    h.start("b");
    h.frame(vec![text("12")]);
    h.focused = false;
    assert_eq!(h.frame(vec![]), [edit("b", "qty", "12")]);
    assert!(h.grid.flush().is_none());
}

#[test]
fn layout_has_fixed_header_and_tag_and_group_breaks_are_not_data() {
    let (p, r) = fixture();
    for compact in [false, true] {
        for classic in [false, true] {
            let metrics = Metrics::new(compact, classic);
            let ix = Index::build(&p, &r, metrics.row, metrics.gap);
            let view = Rect::from_min_size(pos2(157., 39.), vec2(420., 132.));
            let mut layout = Layout::new(view, metrics, &ix, Vec2::ZERO);
            let fixed = layout.heading(0);
            let title = layout.heading(3);
            assert_eq!(ix.hit(3. * metrics.row + 1.), None);
            assert_eq!(layout.hit(fixed.center(), &ix), None);
            layout.reveal(ix.rows[6].top, Some(20));
            assert_eq!(layout.heading(0), fixed);
            assert_eq!(layout.heading(3).top(), title.top());
            assert!(layout.heading(3).left() < title.left());
            let last = layout.cell(ix.rows[6].top, 20);
            assert!(
                layout.body.contains_rect(last),
                "offset {:?}, right {:.8} vs {:.8}, bottom {:.8} vs {:.8}",
                layout.offset,
                last.right(),
                layout.body.right(),
                last.bottom(),
                layout.body.bottom()
            );
            assert_eq!(layout.hit(last.center(), &ix), Some((6, 20)));
            assert_eq!(
                layout.hit(pos2(fixed.center().x, last.center().y), &ix),
                Some((6, 0))
            );
            layout.reveal(ix.rows[0].top, Some(QTY));
            assert!(layout.clip(QTY, false).contains_rect(layout.cell(0., QTY)));
        }
    }
}

fn large(count: usize) -> Harness {
    let mut h = Harness::new();
    h.p = json!({"version":2,"id":"perf","lines":[{"id":"test","tag":"SYNTHETIC-A","items":
        (0..count).map(|i|json!({"id":format!("r{i}"),"cat":if i%5000==0{"FFL"}else{"AGZ"},"qty":i.to_string()})).collect::<Vec<_>>()
    }]});
    h.r = Value::Null;
    h
}

#[test]
fn fifty_thousand_rows_reveal_scroll_and_paint_only_the_viewport() {
    let mut h = large(50_000);
    h.area = Rect::from_min_size(pos2(115., 94.), vec2(435., 183.));
    h.idle();
    let signature = h.grid.index.rows.as_ptr();
    let shapes = h.output.as_ref().unwrap().shapes.len();
    assert!(shapes < 350, "unexpected virtual paint count {shapes}");
    assert_eq!(h.grid.index.vertical(0, 18, false), Some(5000));
    assert_eq!(h.grid.index.vertical(45_000, 19, true), Some(40_000));
    h.start("r49999");
    h.idle();
    let g = h.geometry();
    assert!(h.grid.offset.y > 1_400_000.);
    let last = g.cell(h.grid.index.rows[49999].top, QTY);
    assert!(g.clip(QTY, false).contains_rect(last));
    assert!(h.output.as_ref().unwrap().shapes.len() < 350);
    assert_eq!(h.grid.index.rows.as_ptr(), signature);
    assert_eq!(
        h.frame(vec![text("15.625"), key(Key::Enter)]),
        [edit("r49999", "qty", "15.625")]
    );
    h.grid.select("r0", false);
    h.idle();
    assert_eq!(h.grid.offset.y, 0.);
    assert!(h.grid.editor.is_none());
}

#[test]
fn wheel_moves_both_axes_and_preserves_the_visible_frozen_column() {
    let mut h = large(400);
    h.idle();
    let pos = h.point(1, 1);
    let pinned = h.geometry().heading(0);
    let before = h.geometry().heading(2);
    let wheel = Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(-400., -90.),
        modifiers: Modifiers::NONE,
    };
    h.frame(vec![Event::PointerMoved(pos), wheel]);
    for _ in 0..30 {
        h.idle();
    }
    let g = h.geometry();
    assert!(
        h.grid.offset.x > 1. && h.grid.offset.y > 1.,
        "offset {:?}",
        h.grid.offset
    );
    assert_eq!(g.heading(0), pinned);
    assert!(g.heading(2).left() < before.left());
    let first = h
        .grid
        .index
        .visible(g.offset.y, g.offset.y + g.body.height())
        .start
        + 1;
    let click = h.point(first, 0);
    assert_eq!(h.click(click), [select(&format!("r{first}"))]);
    h.start("r240");
    h.idle();
    let g = h.geometry();
    assert!(
        g.clip(QTY, false)
            .contains_rect(g.cell(h.grid.index.rows[240].top, QTY))
    );
}

#[test]
fn nested_rect_boundaries_never_draw_on_the_surrounding_ui() {
    let mut h = Harness::new();
    for (w, height) in [
        (810., 265.),
        (443., 127.),
        (195., 90.),
        (82., 68.),
        (19., 20.),
    ] {
        for &(compact, classic) in &[(false, false), (true, false), (false, true), (true, true)] {
            h.area = Rect::from_min_size(pos2(97., 113.), vec2(w, height));
            h.compact = compact;
            h.classic = classic;
            h.grid.select("b", true);
            h.idle();
            let output = h.output.as_ref().unwrap();
            for shape in &output.shapes {
                if matches!(shape.shape, egui::Shape::Noop) {
                    continue;
                }
                // The central panel background is not part of this control.
                let painted = shape
                    .shape
                    .visual_bounding_rect()
                    .intersect(shape.clip_rect);
                if painted.is_positive() && painted.size() != vec2(1280., 800.) {
                    assert!(
                        h.area.expand(0.01).contains_rect(painted),
                        "{painted:?} beyond {:?}",
                        h.area
                    );
                }
            }
        }
    }
}

#[test]
fn opening_click_never_replays_text_typed_in_another_control() {
    let mut h = Harness::new();
    h.idle();
    let pos = h.point(1, QTY);
    let pointer = |pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    assert_eq!(
        h.frame(vec![
            text("unrelated"),
            Event::PointerMoved(pos),
            pointer(true),
            pointer(false),
            text("4")
        ]),
        [select("b")]
    );
    assert_eq!(h.grid.flush(), Some(edit("b", "qty", "4")));
}

#[test]
fn a_host_action_can_reveal_and_focus_even_on_a_fast_tap() {
    let mut h = Harness::new();
    h.idle();
    let pos = pos2(25.0, 24.0);
    let pointer = |pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    h.grid.select("b", true);
    h.frame(vec![
        Event::PointerMoved(pos),
        pointer(true),
        pointer(false),
    ]);
    h.idle();
    h.frame(vec![text("6")]);
    assert_eq!(h.grid.flush(), Some(edit("b", "qty", "6")));
}

#[test]
fn same_frame_round_trip_uses_the_just_committed_value() {
    let mut h = Harness::new();
    h.start("a");
    assert_eq!(
        h.frame(vec![
            text("1.375"),
            key(Key::Enter),
            text("2"),
            key_with(Key::Enter, true)
        ]),
        [edit("a", "qty", "1.375"), select("b"), select("a")]
    );
    assert_eq!(h.grid.editor.as_ref().unwrap().text, "1.375");
    assert!(h.grid.flush().is_none());
}

#[test]
fn immediate_save_after_a_burst_includes_the_new_cell() {
    let mut h = Harness::new();
    h.start("a");
    let out = h.frame(vec![text("1.25"), key(Key::Enter), text("3")]);
    assert_eq!(out, [edit("a", "qty", "1.25"), select("b")]);
    assert_eq!(h.grid.flush(), Some(edit("b", "qty", "3")));
    assert_eq!(h.grid.flush(), None);
}

/// Optional independent verification. TC_GRID_CASE accepts a read-only
/// .tcproj, or "-" for a stream of JSON {project, report, rows} where rows
/// is the reference matrix in entry column order. No fixture is bundled.
#[test]
#[ignore = "requires an external TC_GRID_CASE file or JSON stream"]
fn supplied_project() {
    let path = std::env::var_os("TC_GRID_CASE").expect("set TC_GRID_CASE");
    let input: Value = if path == "-" {
        serde_json::from_reader(std::io::stdin().lock()).expect("invalid case stream")
    } else {
        let bytes = std::fs::read(path).expect("fixture unreadable");
        serde_json::from_slice(bytes.strip_prefix(&[239, 187, 191]).unwrap_or(&bytes))
            .expect("invalid fixture")
    };
    let mut h = Harness::new();
    let mut bundle = input;
    if bundle["project"].is_object() {
        h.r = bundle["report"].take();
        h.p = bundle["project"].take();
    } else {
        h.r = Value::Null;
        h.p = bundle.take();
    }
    h.idle();
    let count = list(&h.p["lines"])
        .iter()
        .map(|l| list(&l["items"]).len())
        .sum::<usize>();
    assert!(count > 0);
    assert_eq!(h.grid.index.rows.len(), count);
    if let Some(matrix) = bundle["rows"].as_array() {
        assert_eq!(matrix.len(), count);
        let mut failures = [0usize; COLUMNS.len()];
        for (n, values) in matrix.iter().enumerate() {
            assert_eq!(list(values).len(), COLUMNS.len());
            let row = h.grid.index.data(n, &h.p, &h.r);
            for col in 0..COLUMNS.len() {
                if Some(row.value(col).as_ref()) != values[col].as_str() {
                    failures[col] += 1;
                }
            }
        }
        assert_eq!(failures, [0; COLUMNS.len()], "per-column mismatch counts");
        eprintln!("checked {} display cells", count * COLUMNS.len());
    }
    for row in [0, count / 2, count - 1] {
        let id = h.grid.index.rows[row].id.to_string();
        h.start(&id);
        h.idle();
        assert!(h.grid.flush().is_none());
    }
    eprintln!(
        "verified {} lines, {count} materials",
        h.grid.index.line_count
    );
}

#[test]
fn source_valve_model_with_its_own_dn_is_kept_verbatim() {
    let (mut p, mut r) = fixture();
    p["lines"][1]["media"] = json!("abc");
    p["valves"] = json!([{"物料代号":"ABC","管道等级":"G2","阀门型号":"V1 DN50"}]);
    p["media"] = json!([{"物料代号":"ABC","阀门型号":"V2,DN50"}]);
    let ix = Index::build(&p, &r, 30., 6.);
    assert_eq!(ix.data(4, &p, &r).value(3), "V1 DN50");
    r["resolved"]["e"]["useMedium"] = json!(true);
    assert_eq!(ix.data(4, &p, &r).value(3), "V2,DN50");
    p["lines"][1]["items"][1]["spec"] = json!("custom");
    assert_eq!(ix.data(4, &p, &r).value(3), "custom");
}

#[test]
fn valid_quantity_with_a_material_or_assembly_warning_stays_flagged_while_focused() {
    let (p, mut r) = fixture();
    r["fits"] = json!([{"id":"b","state":"异常"}]);
    r["draft"][1]["status"] = json!("held");
    let ix = Index::build(&p, &r, 30., 6.);
    assert_eq!(ix.data(0, &p, &r).quantity(Some("12.5")), Quantity::Held);
    assert_eq!(ix.data(1, &p, &r).quantity(Some("2")), Quantity::Held);
}

#[test]
fn same_frame_switch_does_not_send_old_keystrokes_to_the_new_row() {
    let mut h = Harness::new();
    h.start("a");
    h.idle();
    let pos = h.point(1, QTY);
    let pointer = |pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let output = h.frame(vec![
        text("5.25"),
        Event::PointerMoved(pos),
        pointer(true),
        pointer(false),
        text("8"),
    ]);
    assert_eq!(output, [edit("a", "qty", "5.25"), select("b")]);
    h.idle();
    assert_eq!(h.grid.flush(), Some(edit("b", "qty", "8")));
}

#[test]
fn cancelled_ime_and_pasted_text_are_applied_once() {
    let mut h = Harness::new();
    h.idle();
    h.click(h.point(3, 1));
    h.idle();
    h.frame(vec![
        Event::Ime(ImeEvent::Enabled),
        Event::Ime(ImeEvent::Preedit("g".into())),
    ]);
    h.frame(vec![Event::Ime(ImeEvent::Disabled)]);
    assert_eq!(h.grid.flush(), None);
    h.idle();
    h.click(h.point(2, 1));
    h.idle();
    h.frame(vec![Event::Paste("临时\n名称".into())]);
    assert_eq!(h.grid.flush(), Some(edit("c", "name", "临时 名称")));
}

#[test]
fn navigation_does_not_leave_egui_undo_buffers_for_departed_cells() {
    let mut h = Harness::new();
    h.start("a");
    h.idle();
    let initial = h.grid.editor.as_ref().unwrap().widget.unwrap();
    assert!(egui::text_edit::TextEditState::load(&h.ctx, initial).is_some());
    h.frame(vec![text("9.0"), key(Key::Enter)]);
    h.idle();
    assert!(egui::text_edit::TextEditState::load(&h.ctx, initial).is_none());
}

#[test]
fn weight_rounding_matches_positive_half_up_without_inventing_near_ties() {
    let (mut p, r) = fixture();
    let index = Index::build(&p, &r, 30., 6.);
    for (qty, weight, expected) in [
        ("0.5", "0.125", "0.063"),
        ("1.5", "0.125", "0.188"),
        ("1.15", "0.87", "1"),
        ("87.458", "0.018", "1.574"),
        ("10.01", "0.1", "1.001"),
        ("0", "0.125", "0"),
        ("", "1.0", ""),
        ("42", "2.5", "105"),
    ] {
        p["lines"][0]["items"][0]["qty"] = json!(qty);
        p["lines"][0]["items"][0]["weight"] = json!(weight);
        let row = index.data(0, &p, &r);
        assert_eq!(row.value(14), expected, "{qty} x {weight}");
    }
}

#[test]
fn narrow_pane_can_show_tag_name_and_quantity_together() {
    let mut h = Harness::new();
    for width in [405., 505., 780.] {
        for compact in [true, false] {
            h.compact = compact;
            h.area = Rect::from_min_size(pos2(15., 30.), vec2(width, 200.));
            h.start("f");
            h.idle();
            let g = h.geometry();
            for col in [0, 1, QTY] {
                assert!(
                    g.clip(col, false)
                        .contains_rect(g.cell(h.grid.index.rows[5].top, col))
                );
            }
        }
    }
}
