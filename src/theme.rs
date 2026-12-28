//! Blue-grey drafting surfaces with a high-contrast orange material marker.
use egui::{
    Color32 as Color, Context, FontData, FontDefinitions, FontFamily, FontId, Pos2, Rect, RichText,
    Stroke, TextStyle, Ui, Vec2, pos2, vec2,
};
use std::sync::Arc;
pub const BLUE: Color = Color::from_rgb(79, 100, 150);
pub const DEEP: Color = Color::from_rgb(37, 54, 87);
pub const INK: Color = Color::from_rgb(33, 46, 63);
pub const ACCENT: Color = Color::from_rgb(242, 147, 18);
pub const MUTED: Color = Color::from_rgb(78, 96, 120);
pub const LINE: Color = Color::from_rgb(207, 217, 231);
pub const BG: Color = Color::from_rgb(240, 244, 249);
pub const PAPER: Color = Color::from_rgb(253, 254, 255);
pub const SOFT: Color = Color::from_rgb(229, 236, 249);
pub const WARM: Color = Color::from_rgb(255, 242, 216);
pub const AMBER: Color = Color::from_rgb(133, 70, 4);
pub const ERROR: Color = Color::from_rgb(165, 53, 48);
pub const OK: Color = Color::from_rgb(26, 105, 84);

pub fn font(size: f32) -> FontId {
    FontId::proportional(size)
}
pub fn label(text: impl Into<String>, size: f32, color: Color) -> RichText {
    RichText::new(text).font(font(size)).color(color)
}
pub fn configure(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let win = std::env::var_os("WINDIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| "C:\\Windows".into())
        .join("Fonts");
    for name in [
        "msyh.ttc",
        "msyh.ttf",
        "Deng.ttf",
        "simsun.ttc",
        "simhei.ttf",
    ] {
        if let Ok(data) = std::fs::read(win.join(name)) {
            fonts
                .font_data
                .insert("CJK".into(), Arc::new(FontData::from_owned(data)));
            for family in [FontFamily::Proportional, FontFamily::Monospace] {
                fonts.families.entry(family).or_default().push("CJK".into());
            }
            break;
        }
    }
    ctx.set_fonts(fonts);
    let mut v = egui::Visuals::light();
    v.panel_fill = BG;
    v.window_fill = PAPER;
    v.window_stroke = Stroke::new(1_f32, LINE);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1_f32, INK);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1_f32, LINE);
    v.widgets.inactive.fg_stroke = Stroke::new(1_f32, INK);
    v.widgets.inactive.bg_stroke = Stroke::new(1_f32, LINE);
    v.widgets.noninteractive.bg_fill = Color::from_rgb(235, 240, 247);
    v.widgets.inactive.fg_stroke = Stroke::new(1_f32, DEEP);
    v.widgets.inactive.weak_bg_fill = PAPER;
    v.widgets.inactive.bg_fill = Color::from_rgb(230, 236, 247);
    v.widgets.hovered.weak_bg_fill = SOFT;
    v.widgets.hovered.bg_fill = SOFT;
    v.widgets.hovered.bg_stroke = Stroke::new(1_f32, BLUE);
    v.widgets.hovered.fg_stroke = Stroke::new(1.4_f32, DEEP);
    v.widgets.active.bg_fill = SOFT;
    v.widgets.active.weak_bg_fill = SOFT;
    v.widgets.open.weak_bg_fill = SOFT;
    v.widgets.open.fg_stroke = Stroke::new(1_f32, DEEP);
    v.widgets.open.bg_fill = SOFT;
    v.selection.bg_fill = Color::from_rgb(180, 202, 241);
    v.selection.stroke = Stroke::new(1.4_f32, DEEP);
    v.extreme_bg_color = Color::from_rgb(241, 245, 251);
    v.hyperlink_color = BLUE;
    v.faint_bg_color = BG;
    v.warn_fg_color = AMBER;
    v.error_fg_color = ERROR;
    v.text_cursor.stroke = Stroke::new(1.4_f32, BLUE);
    ctx.set_theme(egui::Theme::Light);
    ctx.set_visuals_of(egui::Theme::Light, v);
    ctx.style_mut(|s| {
        s.animation_time = 0.105;
        s.spacing.button_padding = vec2(9., 4.);
        s.spacing.item_spacing = vec2(7., 6.);
        s.spacing.interact_size = vec2(32., 28.);
        s.spacing.combo_height = 310.;
        s.spacing.menu_width = 290.;
        s.spacing.menu_margin = egui::Margin::same(5);
        s.spacing.text_edit_width = 160.;
        for (k, size) in [
            (TextStyle::Body, 14.),
            (TextStyle::Button, 14.),
            (TextStyle::Heading, 20.),
            (TextStyle::Small, 12.),
        ] {
            s.text_styles.insert(k, font(size));
        }
    });
}
/// An original pipe tee and coupling. The mark contains no third-party graphic.
pub fn logo(ui: &mut Ui, side: f32) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(side), egui::Sense::hover());
    let p = ui.painter();
    let point = |x: f32, y: f32| pos2(r.left() + x * side / 40., r.top() + y * side / 40.);
    let block = |a: Pos2, b: Pos2, c: Color| {
        p.rect_filled(Rect::from_two_pos(a, b), 1., c);
    };
    block(point(2., 7.), point(28., 15.), BLUE);
    block(point(11., 14.), point(19., 33.), BLUE);
    block(point(8., 30.), point(22., 35.), BLUE);
    block(point(1., 4.), point(5., 18.), DEEP);
    p.add(egui::Shape::convex_polygon(
        vec![
            point(32., 4.),
            point(39., 4.),
            point(32., 19.),
            point(25., 19.),
        ],
        ACCENT,
        Stroke::NONE,
    ));
}
pub fn icon_pixel(x: f32, y: f32) -> [u8; 4] {
    let mut c = Color::TRANSPARENT;
    if ((2.0..28.0).contains(&x) && (7.0..15.0).contains(&y))
        || ((11.0..19.0).contains(&x) && (14.0..33.0).contains(&y))
        || ((8.0..22.0).contains(&x) && (30.0..35.0).contains(&y))
    {
        c = BLUE
    }
    if (1.0..5.0).contains(&x) && (4.0..18.0).contains(&y) {
        c = DEEP
    }
    if (4.0..19.0).contains(&y) && (32.0..39.0).contains(&(x + (y - 4.) * 7. / 15.)) {
        c = ACCENT
    }
    c.to_array()
}
pub fn app_icon(side: u32) -> egui::IconData {
    let rgba = (0..side * side)
        .flat_map(|i| {
            icon_pixel(
                (i % side) as f32 * 40. / side as f32,
                (i / side) as f32 * 40. / side as f32,
            )
        })
        .collect();
    egui::IconData {
        rgba,
        width: side,
        height: side,
    }
}
pub fn primary(ui: &mut Ui, name: &str) -> egui::Response {
    ui.add(
        egui::Button::new(label(name, 14., PAPER))
            .corner_radius(5)
            .fill(BLUE)
            .stroke(Stroke::new(1_f32, BLUE))
            .min_size(vec2(48., 29.)),
    )
}
pub fn quiet(ui: &mut Ui, name: &str) -> egui::Response {
    ui.add(
        egui::Button::new(label(name, 13., DEEP))
            .fill(PAPER)
            .stroke(Stroke::new(1_f32, LINE))
            .corner_radius(5)
            .min_size(vec2(47., 27.)),
    )
}
pub fn action(ui: &mut Ui, name: &str) -> egui::Response {
    ui.add(
        egui::Button::new(label(name, 13., BLUE))
            .frame(false)
            .min_size(vec2(36., 25.)),
    )
}
pub fn pill(ui: &mut Ui, text: &str, warn: bool) {
    let bg = if warn { WARM } else { SOFT };
    let fg = if warn { AMBER } else { BLUE };
    let w = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font(12.), fg)
        .size()
        .x
        + 16.;
    let (r, _) = ui.allocate_exact_size(vec2(w, 22.), egui::Sense::hover());
    ui.painter().rect_filled(r, 4., bg);
    ui.painter()
        .text(r.center(), egui::Align2::CENTER_CENTER, text, font(12.), fg);
}
pub fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(PAPER)
        .stroke(Stroke::new(1_f32, LINE))
        .corner_radius(9)
        .inner_margin(egui::Margin::symmetric(17, 14))
}
pub fn caption(ui: &mut Ui, title: &str) {
    ui.add_space(6.);
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(4., 16.), egui::Sense::hover());
        ui.painter().rect_filled(r, 1., ACCENT);
        ui.label(label(title, 15., DEEP).strong());
    });
    ui.add_space(4.);
}
pub fn toggle(ui: &mut Ui, current: bool, hint: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(43., 24.), egui::Sense::click());
    let t = ui.ctx().animate_bool_with_time(response.id, current, 0.11);
    let bg = if current {
        BLUE
    } else {
        Color::from_rgb(131, 146, 165)
    };
    ui.painter().rect_filled(
        rect,
        12.,
        if response.hovered() {
            bg.gamma_multiply(0.88)
        } else {
            bg
        },
    );
    ui.painter().circle_filled(
        pos2(rect.left() + 12. + 19. * t, rect.center().y),
        9.,
        PAPER,
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, current, hint)
    });
    response.on_hover_text(hint)
}
pub fn truncate(ui: &mut Ui, content: &str, width: f32, size: f32, color: Color) -> egui::Response {
    ui.add_sized(
        [width, 24.],
        egui::Label::new(label(content, size, color)).truncate(),
    )
    .on_hover_text(content)
}
