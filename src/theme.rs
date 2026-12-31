//! Visual language for GoldWatcher: graphite surfaces, acid lime accents and
//! an industrial, instrument-panel look.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Margin,
    RichText, Stroke, TextStyle, Vec2, Visuals,
};

pub const CJK_FONT: &[u8] = include_bytes!("../assets/GoldWatcherSans-Regular.otf");

pub const BG: Color32 = Color32::from_rgb(11, 12, 13);
pub const SURFACE: Color32 = Color32::from_rgb(18, 19, 20);
pub const SURFACE_2: Color32 = Color32::from_rgb(26, 28, 28);
pub const SURFACE_3: Color32 = Color32::from_rgb(36, 38, 38);
pub const BORDER: Color32 = Color32::from_rgb(58, 61, 61);
pub const BORDER_SOFT: Color32 = Color32::from_rgb(40, 42, 42);
/// Primary acid accent. The historical name is kept to avoid touching every
/// call site; visually this is the lime from the acid-industrial palette.
pub const GOLD: Color32 = Color32::from_rgb(197, 250, 49);
pub const GOLD_BRIGHT: Color32 = Color32::from_rgb(231, 255, 154);
pub const GOLD_DIM: Color32 = Color32::from_rgb(122, 150, 34);
pub const TEXT: Color32 = Color32::from_rgb(236, 236, 232);
pub const MUTED: Color32 = Color32::from_rgb(154, 158, 156);
pub const FAINT: Color32 = Color32::from_rgb(106, 110, 108);
pub const GREEN: Color32 = Color32::from_rgb(79, 224, 90);
pub const RED: Color32 = Color32::from_rgb(255, 59, 78);
pub const BLUE: Color32 = Color32::from_rgb(92, 123, 255);
pub const ORANGE: Color32 = Color32::from_rgb(244, 132, 12);
pub const CYAN: Color32 = Color32::from_rgb(152, 216, 196);
pub const VIOLET: Color32 = Color32::from_rgb(204, 140, 236);

/// Per-market identification colour, mirroring the workspace strips of the
/// acid-industrial reference skin.
pub fn market_accent(market: crate::model::MarketId) -> Color32 {
    use crate::model::MarketId;
    match market {
        MarketId::London => GOLD,
        MarketId::NewYork => ORANGE,
        MarketId::Shanghai => CYAN,
        MarketId::ShanghaiTd => VIOLET,
        MarketId::Shfe => BLUE,
    }
}

pub fn alpha(color: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), a)
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "noto-cjk".to_owned(),
        FontData::from_static(CJK_FONT).into(),
    );
    if let Some(family) = fonts.families.get_mut(&FontFamily::Proportional) {
        family.push("noto-cjk".to_owned());
    }
    if let Some(family) = fonts.families.get_mut(&FontFamily::Monospace) {
        family.push("noto-cjk".to_owned());
    }
    if let Some((bytes, index)) = system_cjk_font() {
        let mut data = FontData::from_owned(bytes);
        data.index = index;
        fonts.font_data.insert("system-cjk".to_owned(), data.into());
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            if let Some(list) = fonts.families.get_mut(&family) {
                list.push("system-cjk".to_owned());
            }
        }
    }
    ctx.set_fonts(fonts);

    let mut style = (*ctx.style()).clone();
    let mut visuals = Visuals::dark();
    visuals.panel_fill = BG;
    visuals.window_fill = SURFACE;
    visuals.extreme_bg_color = Color32::from_rgb(6, 7, 8);
    visuals.faint_bg_color = SURFACE_2;
    visuals.code_bg_color = SURFACE_2;
    visuals.selection.bg_fill = alpha(GOLD, 80);
    visuals.selection.stroke = Stroke::new(1.0_f32, GOLD_BRIGHT);
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.window_corner_radius = CornerRadius::same(2);
    visuals.menu_corner_radius = CornerRadius::same(2);
    visuals.hyperlink_color = GOLD;
    visuals.warn_fg_color = ORANGE;
    visuals.error_fg_color = RED;

    visuals.widgets.noninteractive.bg_fill = SURFACE;
    visuals.widgets.noninteractive.weak_bg_fill = SURFACE;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(2);

    visuals.widgets.inactive.bg_fill = SURFACE_2;
    visuals.widgets.inactive.weak_bg_fill = SURFACE_2;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(2);

    visuals.widgets.hovered.bg_fill = SURFACE_3;
    visuals.widgets.hovered.weak_bg_fill = SURFACE_3;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, GOLD);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, GOLD_BRIGHT);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(2);

    visuals.widgets.active.bg_fill = SURFACE_3;
    visuals.widgets.active.weak_bg_fill = SURFACE_3;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, GOLD);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, GOLD_BRIGHT);
    visuals.widgets.active.corner_radius = CornerRadius::same(2);

    visuals.widgets.open.bg_fill = SURFACE_3;
    visuals.widgets.open.weak_bg_fill = SURFACE_3;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, GOLD_DIM);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, GOLD_BRIGHT);
    visuals.widgets.open.corner_radius = CornerRadius::same(2);

    style.visuals = visuals;
    style.spacing.item_spacing = Vec2::new(10.0, 10.0);
    style.spacing.button_padding = Vec2::new(12.0, 6.0);
    style.spacing.interact_size.y = 28.0;
    style.spacing.slider_width = 160.0;
    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(23.0, FontFamily::Proportional),
    );
    style
        .text_styles
        .insert(TextStyle::Body, FontId::new(14.0, FontFamily::Proportional));
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(13.5, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(11.5, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::new(13.0, FontFamily::Monospace),
    );
    ctx.set_style(style);
}

/// Load a system CJK font as a fallback for user-entered names containing
/// characters outside the bundled common-Chinese subset.
fn system_cjk_font() -> Option<(Vec<u8>, u32)> {
    #[cfg(target_os = "linux")]
    let candidates: &[(&str, u32)] = &[
        ("/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc", 2),
        ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 2),
        ("/usr/share/fonts/wenquanyi/wqy-zenhei/wqy-zenhei.ttc", 0),
        ("/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc", 0),
    ];
    #[cfg(target_os = "windows")]
    let candidates: &[(&str, u32)] = &[
        ("C:\\Windows\\Fonts\\msyh.ttc", 0),
        ("C:\\Windows\\Fonts\\msyh.ttf", 0),
        ("C:\\Windows\\Fonts\\simhei.ttf", 0),
        ("C:\\Windows\\Fonts\\simsun.ttc", 0),
    ];
    #[cfg(target_os = "macos")]
    let candidates: &[(&str, u32)] = &[
        ("/System/Library/Fonts/PingFang.ttc", 0),
        ("/System/Library/Fonts/Hiragino Sans GB.ttc", 0),
    ];
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    let candidates: &[(&str, u32)] = &[];

    for (path, index) in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            return Some((bytes, *index));
        }
    }
    None
}

pub fn card() -> Frame {
    Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(2)
        .inner_margin(Margin::symmetric(16, 14))
}

pub fn card_tight() -> Frame {
    Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER_SOFT))
        .corner_radius(2)
        .inner_margin(Margin::symmetric(13, 10))
}

pub fn title(text: impl Into<String>) -> RichText {
    RichText::new(text)
        .size(14.5)
        .color(TEXT)
        .family(FontFamily::Monospace)
        .strong()
}

pub fn label(text: impl Into<String>) -> RichText {
    RichText::new(text)
        .size(11.5)
        .color(MUTED)
        .family(FontFamily::Monospace)
}

pub fn tiny(text: impl Into<String>) -> RichText {
    RichText::new(text)
        .size(10.0)
        .color(FAINT)
        .family(FontFamily::Monospace)
}

pub fn gold_label(text: impl Into<String>) -> RichText {
    RichText::new(text)
        .size(10.5)
        .color(GOLD)
        .family(FontFamily::Monospace)
        .strong()
}

pub fn big_money(text: impl Into<String>) -> RichText {
    RichText::new(text)
        .size(38.0)
        .color(TEXT)
        .family(FontFamily::Monospace)
}

pub fn primary_button(text: impl Into<String>) -> egui::Button<'static> {
    egui::Button::new(
        RichText::new(text.into())
            .size(13.0)
            .color(Color32::from_rgb(26, 20, 8))
            .strong(),
    )
    .fill(GOLD)
    .stroke(Stroke::new(1.0_f32, GOLD_BRIGHT))
    .corner_radius(2)
}

pub fn ghost_button(text: impl Into<String>) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text.into()).size(12.0).color(MUTED))
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(2)
}

pub fn subtle_button(text: impl Into<String>) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text.into()).size(12.0).color(MUTED))
        .fill(SURFACE_2)
        .stroke(Stroke::new(1.0_f32, BORDER_SOFT))
        .corner_radius(2)
}

pub fn tiny_button(text: impl Into<String>) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text.into()).size(9.5).color(MUTED))
        .fill(SURFACE_2)
        .stroke(Stroke::new(1.0_f32, BORDER_SOFT))
        .corner_radius(1)
        .small()
}

pub fn direction_color(value: f64) -> Color32 {
    if value > 0.0 {
        GREEN
    } else if value < 0.0 {
        RED
    } else {
        MUTED
    }
}

pub fn status_pill(
    ui: &mut egui::Ui,
    text: impl Into<String>,
    color: Color32,
    dot: bool,
) -> egui::Response {
    let text = text.into();
    Frame::new()
        .fill(alpha(color, 22))
        .stroke(Stroke::new(1.0_f32, alpha(color, 95)))
        .corner_radius(2)
        .inner_margin(Margin::symmetric(9, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if dot {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(5.0), egui::Sense::hover());
                    ui.painter().rect_filled(rect, 0.0, color);
                    ui.add_space(1.0);
                }
                ui.label(
                    RichText::new(text)
                        .size(10.5)
                        .color(color)
                        .family(FontFamily::Monospace)
                        .strong(),
                );
            });
        })
        .response
}

pub fn ambient(ui: &egui::Ui) {
    let rect = ui.max_rect();
    let painter = ui.painter();
    // Instrument-panel grid: faint rules plus plus-marks at alternating nodes.
    let step = 46.0;
    let mut x = rect.left() + step;
    while x < rect.right() {
        painter.line_segment(
            [egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
            Stroke::new(1.0_f32, alpha(BORDER_SOFT, 70)),
        );
        x += step;
    }
    let mut y = rect.top() + step;
    while y < rect.bottom() {
        painter.line_segment(
            [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
            Stroke::new(1.0_f32, alpha(BORDER_SOFT, 70)),
        );
        y += step;
    }
    let mark = alpha(BORDER, 160);
    let mut y = rect.top() + step;
    let mut row = 0;
    while y < rect.bottom() {
        let mut x = rect.left() + step * if row % 2 == 0 { 2.0 } else { 1.0 };
        while x < rect.right() {
            painter.line_segment(
                [egui::pos2(x - 3.0, y), egui::pos2(x + 3.0, y)],
                Stroke::new(1.0_f32, mark),
            );
            painter.line_segment(
                [egui::pos2(x, y - 3.0), egui::pos2(x, y + 3.0)],
                Stroke::new(1.0_f32, mark),
            );
            x += step * 2.0;
        }
        y += step;
        row += 1;
    }
    // Very soft acid glows in opposite corners.
    let center = egui::pos2(rect.right() - 100.0, rect.top() + 30.0);
    for i in (0..6).rev() {
        let radius = 120.0 + i as f32 * 42.0;
        painter.circle_filled(center, radius, alpha(GOLD, 2 + (6 - i) as u8));
    }
    let center2 = egui::pos2(rect.left() + 40.0, rect.bottom() - 40.0);
    for i in (0..4).rev() {
        let radius = 110.0 + i as f32 * 46.0;
        painter.circle_filled(center2, radius, alpha(ORANGE, 1 + (4 - i) as u8));
    }
}

pub fn divider(ui: &mut egui::Ui) {
    ui.add_space(2.0);
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 0.0, BORDER_SOFT);
    ui.add_space(2.0);
}

pub fn change_chip(ui: &mut egui::Ui, value: f64, text: impl Into<String>) {
    let color = direction_color(value);
    Frame::new()
        .fill(alpha(color, 22))
        .stroke(Stroke::new(1.0_f32, alpha(color, 85)))
        .corner_radius(2)
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.label(
                RichText::new(text.into())
                    .size(11.5)
                    .color(color)
                    .family(FontFamily::Monospace)
                    .strong(),
            );
        });
}
