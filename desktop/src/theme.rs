//! Visual design tokens, typography, icons, and controls matching forward-it.hackthe.world.
use std::sync::Arc;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontData, FontDefinitions, FontFamily, FontId,
    Frame, IconData, Margin, Pos2, Rect, Response, RichText, Sense, Shape, Stroke, StrokeKind,
    TextEdit, Ui, Vec2, Widget, pos2, vec2,
};

// Palette from web/public/palette.css, web/public/docs.css, and web/public/assets/ui/base.css
pub const BG: Color32 = Color32::from_rgb(17, 20, 25); // --p-bg: #111419
pub const SUNKEN: Color32 = Color32::from_rgb(12, 14, 18); // --sunken: #0c0e12
pub const TOPBAR: Color32 = Color32::from_rgb(21, 25, 32); // subtle elevated header bar
pub const SURFACE: Color32 = Color32::from_rgb(24, 28, 35); // --p-surface: #181c23
pub const RAISED: Color32 = Color32::from_rgb(32, 37, 45); // --u-fill-2
pub const HOVER: Color32 = Color32::from_rgb(40, 47, 58); // --u-fill-3
pub const LINE: Color32 = Color32::from_rgb(35, 39, 47); // --u-line
pub const BORDER: Color32 = Color32::from_rgb(42, 48, 58); // --u-border
pub const LINE_STRONG: Color32 = Color32::from_rgb(60, 66, 78); // --line-strong

pub const STRONG: Color32 = Color32::from_rgb(243, 245, 248); // --strong: #f3f5f8
pub const INK: Color32 = Color32::from_rgb(230, 233, 238); // --p-ink: #e6e9ee
pub const MUTED: Color32 = Color32::from_rgb(154, 163, 176); // --p-muted: #9aa3b0
pub const SOFT: Color32 = Color32::from_rgb(118, 128, 143); // --u-soft

pub const ACCENT: Color32 = Color32::from_rgb(142, 174, 219); // --p-accent: #8eaedb
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(163, 191, 228);
pub const ACCENT_ACTIVE: Color32 = Color32::from_rgb(122, 157, 206);
pub const ACCENT_INK: Color32 = Color32::from_rgb(17, 20, 25); // --p-accent-ink: #111419
pub const ACCENT_TEXT: Color32 = Color32::from_rgb(168, 194, 228); // --u-accent-text
pub const ACCENT_DIM: Color32 = Color32::from_rgb(27, 37, 52); // --accent-dim: #1b2534
pub const ACCENT_BORDER: Color32 = Color32::from_rgb(46, 64, 96); // #2e4060

pub const SAGE: Color32 = Color32::from_rgb(147, 180, 157); // --sage: #93b49d
pub const SAGE_BG: Color32 = Color32::from_rgb(24, 35, 29);
pub const SAGE_BORDER: Color32 = Color32::from_rgb(43, 65, 51);

pub const WARN: Color32 = Color32::from_rgb(201, 207, 134); // --warn: #c9cf86
pub const WARN_BG: Color32 = Color32::from_rgb(36, 37, 26);
pub const WARN_BORDER: Color32 = Color32::from_rgb(69, 71, 45);

pub const ROSE: Color32 = Color32::from_rgb(212, 142, 152); // --rose: #d48e98
pub const ROSE_BG: Color32 = Color32::from_rgb(39, 27, 31);
pub const ROSE_BORDER: Color32 = Color32::from_rgb(77, 47, 55);

pub const RADIUS_SM: u8 = 4;
pub const RADIUS_MD: u8 = 6;
pub const RADIUS_LG: u8 = 8;

const OUTFIT_REGULAR: &[u8] = include_bytes!("../assets/fonts/Outfit-Regular.ttf");
const OUTFIT_MEDIUM: &[u8] = include_bytes!("../assets/fonts/Outfit-Medium.ttf");
const OUTFIT_SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/Outfit-SemiBold.ttf");
const DM_MONO_REGULAR: &[u8] = include_bytes!("../assets/fonts/DMMono-Regular.ttf");
const DM_MONO_MEDIUM: &[u8] = include_bytes!("../assets/fonts/DMMono-Medium.ttf");

pub fn font_medium() -> FontFamily {
    FontFamily::Name("medium".into())
}

pub fn font_semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

pub fn font_mono_medium() -> FontFamily {
    FontFamily::Name("mono_medium".into())
}

pub fn text_medium(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text)
        .font(FontId::new(size, font_medium()))
        .color(color)
}

pub fn text_mono(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text)
        .font(FontId::new(size, FontFamily::Monospace))
        .color(color)
}

pub fn text_mono_medium(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text)
        .font(FontId::new(size, font_mono_medium()))
        .color(color)
}

pub fn apply(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "outfit-regular".into(),
        Arc::new(FontData::from_static(OUTFIT_REGULAR)),
    );
    fonts.font_data.insert(
        "outfit-medium".into(),
        Arc::new(FontData::from_static(OUTFIT_MEDIUM)),
    );
    fonts.font_data.insert(
        "outfit-semibold".into(),
        Arc::new(FontData::from_static(OUTFIT_SEMIBOLD)),
    );
    fonts.font_data.insert(
        "dm-mono-regular".into(),
        Arc::new(FontData::from_static(DM_MONO_REGULAR)),
    );
    fonts.font_data.insert(
        "dm-mono-medium".into(),
        Arc::new(FontData::from_static(DM_MONO_MEDIUM)),
    );

    let prop_fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mono_fallback = fonts
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();

    let mut proportional = vec!["outfit-regular".into()];
    proportional.extend(prop_fallback.clone());
    fonts.families.insert(FontFamily::Proportional, proportional);

    let mut medium = vec!["outfit-medium".into(), "outfit-regular".into()];
    medium.extend(prop_fallback.clone());
    fonts.families.insert(font_medium(), medium);

    let mut semibold = vec![
        "outfit-semibold".into(),
        "outfit-medium".into(),
        "outfit-regular".into(),
    ];
    semibold.extend(prop_fallback);
    fonts.families.insert(font_semibold(), semibold);

    let mut monospace = vec!["dm-mono-regular".into()];
    monospace.extend(mono_fallback.clone());
    fonts.families.insert(FontFamily::Monospace, monospace);

    let mut mono_medium = vec!["dm-mono-medium".into(), "dm-mono-regular".into()];
    mono_medium.extend(mono_fallback);
    fonts.families.insert(font_mono_medium(), mono_medium);

    ctx.set_fonts(fonts);

    let mut visuals = egui::Visuals::dark();
    visuals.override_text_color = Some(INK);
    visuals.weak_text_color = Some(MUTED);
    visuals.hyperlink_color = ACCENT;
    visuals.warn_fg_color = WARN;
    visuals.error_fg_color = ROSE;
    visuals.panel_fill = BG;
    visuals.window_fill = SURFACE;
    visuals.window_stroke = Stroke::new(1.0, BORDER);
    visuals.window_corner_radius = CornerRadius::same(RADIUS_LG);
    visuals.menu_corner_radius = CornerRadius::same(RADIUS_MD);
    visuals.extreme_bg_color = SUNKEN;
    visuals.faint_bg_color = SURFACE;
    visuals.code_bg_color = SUNKEN;
    visuals.selection.bg_fill = ACCENT_DIM;
    visuals.selection.stroke = Stroke::new(1.0, ACCENT);
    visuals.popup_shadow = egui::Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(140),
    };
    visuals.window_shadow = egui::Shadow {
        offset: [0, 14],
        blur: 36,
        spread: 0,
        color: Color32::from_black_alpha(170),
    };

    visuals.widgets.noninteractive.bg_fill = SURFACE;
    visuals.widgets.noninteractive.weak_bg_fill = SURFACE;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, INK);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(RADIUS_MD);

    visuals.widgets.inactive.bg_fill = SURFACE;
    visuals.widgets.inactive.weak_bg_fill = SURFACE;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, INK);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(RADIUS_MD);

    visuals.widgets.hovered.bg_fill = RAISED;
    visuals.widgets.hovered.weak_bg_fill = RAISED;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, LINE_STRONG);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, STRONG);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(RADIUS_MD);
    visuals.widgets.hovered.expansion = 0.0;

    visuals.widgets.active.bg_fill = HOVER;
    visuals.widgets.active.weak_bg_fill = HOVER;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, STRONG);
    visuals.widgets.active.corner_radius = CornerRadius::same(RADIUS_MD);
    visuals.widgets.active.expansion = 0.0;

    visuals.widgets.open.bg_fill = RAISED;
    visuals.widgets.open.weak_bg_fill = RAISED;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, ACCENT);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0, STRONG);
    visuals.widgets.open.corner_radius = CornerRadius::same(RADIUS_MD);

    ctx.set_theme(egui::Theme::Dark);
    ctx.set_visuals(visuals);

    ctx.style_mut(|style| {
        style.text_styles.insert(
            egui::TextStyle::Body,
            FontId::new(13.5, FontFamily::Proportional),
        );
        style.text_styles.insert(
            egui::TextStyle::Button,
            FontId::new(13.0, font_medium()),
        );
        style.text_styles.insert(
            egui::TextStyle::Small,
            FontId::new(12.0, FontFamily::Proportional),
        );
        style.text_styles.insert(
            egui::TextStyle::Monospace,
            FontId::new(13.0, FontFamily::Monospace),
        );
        style.text_styles.insert(
            egui::TextStyle::Heading,
            FontId::new(17.0, font_medium()),
        );
        style.spacing.item_spacing = Vec2::new(10.0, 8.0);
        style.spacing.interact_size.y = 30.0;
        style.spacing.button_padding = Vec2::new(12.0, 6.0);
        style.spacing.combo_width = 240.0;
        style.spacing.scroll = egui::style::ScrollStyle {
            floating: true,
            bar_width: 6.0,
            floating_width: 4.0,
            foreground_color: false,
            ..Default::default()
        };
        style.visuals.text_cursor.stroke = Stroke::new(1.5, ACCENT);
    });
}

// ---------------------------------------------------------------------------
// Brand mark, vector icons, and window icon
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
pub enum Icon {
    Overview,
    Forwards,
    Relay,
    Help,
    Search,
    Check,
    Alert,
    Plus,
    Close,
    External,
}

/// Paints the website's `data-mark="dots"` brand mark (3 circles + 1 rounded square).
pub fn paint_brand_mark(painter: &egui::Painter, rect: Rect, color: Color32) {
    let s = rect.width().min(rect.height()) / 24.0;
    let ox = rect.left();
    let oy = rect.top();
    let p = |x: f32, y: f32| pos2(ox + x * s, oy + y * s);
    painter.circle_filled(p(6.5, 6.5), 4.5 * s, color);
    painter.circle_filled(p(17.5, 6.5), 4.5 * s, color);
    painter.circle_filled(p(6.5, 17.5), 4.5 * s, color);
    let sq = Rect::from_min_max(p(13.0, 13.0), p(22.0, 22.0));
    painter.rect_filled(sq, CornerRadius::same((1.6 * s).round().max(1.0) as u8), color);
}

/// Paints crisp 1.5px stroke icons matching web/public/index.html.
pub fn paint_icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let s = rect.width().min(rect.height()) / 16.0;
    let ox = rect.left();
    let oy = rect.top();
    let p = |x: f32, y: f32| pos2(ox + x * s, oy + y * s);
    let stroke = Stroke::new((1.5 * s).max(1.2), color);
    match icon {
        Icon::Overview => {
            painter.circle_stroke(p(8.0, 8.0), 5.5 * s, stroke);
            painter.add(Shape::line(
                vec![p(8.0, 5.0), p(8.0, 8.0), p(10.2, 9.6)],
                stroke,
            ));
        }
        Icon::Forwards => {
            painter.line_segment([p(2.5, 8.0), p(12.0, 8.0)], stroke);
            painter.add(Shape::line(
                vec![p(8.5, 4.5), p(12.0, 8.0), p(8.5, 11.5)],
                stroke,
            ));
        }
        Icon::Relay => {
            let r = CornerRadius::same((1.5 * s).round().max(1.0) as u8);
            painter.rect_stroke(
                Rect::from_min_max(p(2.5, 3.0), p(13.5, 7.0)),
                r,
                stroke,
                StrokeKind::Middle,
            );
            painter.rect_stroke(
                Rect::from_min_max(p(2.5, 9.0), p(13.5, 13.0)),
                r,
                stroke,
                StrokeKind::Middle,
            );
        }
        Icon::Help => {
            painter.circle_stroke(p(8.0, 8.0), 5.5 * s, stroke);
            painter.add(Shape::line(
                vec![
                    p(6.4, 6.4),
                    p(7.1, 5.4),
                    p(8.3, 5.2),
                    p(9.4, 5.9),
                    p(9.3, 7.1),
                    p(8.0, 7.9),
                    p(8.0, 9.0),
                ],
                stroke,
            ));
            painter.circle_filled(p(8.0, 11.1), 0.95 * s, color);
        }
        Icon::Search => {
            painter.circle_stroke(p(7.0, 7.0), 4.3 * s, stroke);
            painter.line_segment([p(10.2, 10.2), p(13.4, 13.4)], stroke);
        }
        Icon::Check => {
            painter.add(Shape::line(
                vec![p(3.5, 8.4), p(6.4, 11.3), p(12.6, 4.9)],
                stroke,
            ));
        }
        Icon::Alert => {
            painter.circle_stroke(p(8.0, 8.0), 5.5 * s, stroke);
            painter.line_segment([p(8.0, 5.1), p(8.0, 8.6)], stroke);
            painter.circle_filled(p(8.0, 10.9), 0.95 * s, color);
        }
        Icon::Plus => {
            painter.line_segment([p(8.0, 3.5), p(8.0, 12.5)], stroke);
            painter.line_segment([p(3.5, 8.0), p(12.5, 8.0)], stroke);
        }
        Icon::Close => {
            painter.line_segment([p(4.2, 4.2), p(11.8, 11.8)], stroke);
            painter.line_segment([p(11.8, 4.2), p(4.2, 11.8)], stroke);
        }
        Icon::External => {
            painter.line_segment([p(5.0, 11.0), p(11.5, 4.5)], stroke);
            painter.add(Shape::line(
                vec![p(6.8, 4.5), p(11.5, 4.5), p(11.5, 9.2)],
                stroke,
            ));
        }
    }
}

/// Generates a 64x64 RGBA window icon matching web/public/favicon.svg.
pub fn window_icon() -> IconData {
    const SIZE: usize = 64;
    let mut rgba = vec![0u8; SIZE * SIZE * 4];
    let bg = [142u8, 174, 219]; // #8eaedb
    let fg = [15u8, 23, 36]; // #0f1724
    let r = 14.0_f32;
    let half = (SIZE as f32) * 0.5;

    let dist_seg = |px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32| -> f32 {
        let vx = bx - ax;
        let vy = by - ay;
        let wx = px - ax;
        let wy = py - ay;
        let denom = (vx * vx + vy * vy).max(1e-6);
        let t = ((wx * vx + wy * vy) / denom).clamp(0.0, 1.0);
        let dx = px - (ax + t * vx);
        let dy = py - (ay + t * vy);
        (dx * dx + dy * dy).sqrt()
    };

    let strokes = [
        // Three forward arrows scaled 2x from 32x32 viewBox
        (16.0, 22.0, 34.0, 22.0),
        (34.0, 22.0, 28.0, 16.0),
        (16.0, 32.0, 40.0, 32.0),
        (40.0, 32.0, 34.0, 26.0),
        (16.0, 42.0, 48.0, 42.0),
        (48.0, 42.0, 42.0, 36.0),
    ];

    for y in 0..SIZE {
        for x in 0..SIZE {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            // Signed distance to rounded rect [0..64, 0..64] with radius 14
            let qx = (px - half).abs() - (half - r);
            let qy = (py - half).abs() - (half - r);
            let sd_rect =
                (qx.max(0.0).hypot(qy.max(0.0))) + qx.max(qy).min(0.0) - r;
            let alpha = (0.5 - sd_rect).clamp(0.0, 1.0);
            if alpha <= 0.0 {
                continue;
            }
            let mut min_d = f32::MAX;
            for (ax, ay, bx, by) in strokes {
                min_d = min_d.min(dist_seg(px, py, ax, ay, bx, by));
            }
            let stroke_cov = (2.25 - min_d).clamp(0.0, 1.0);
            let idx = (y * SIZE + x) * 4;
            for c in 0..3 {
                let blended = bg[c] as f32 * (1.0 - stroke_cov) + fg[c] as f32 * stroke_cov;
                rgba[idx + c] = blended.round() as u8;
            }
            rgba[idx + 3] = (alpha * 255.0).round() as u8;
        }
    }
    IconData {
        rgba,
        width: SIZE as u32,
        height: SIZE as u32,
    }
}

// ---------------------------------------------------------------------------
// Frames
// ---------------------------------------------------------------------------

pub fn card_frame() -> Frame {
    Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(RADIUS_LG))
        .inner_margin(Margin::same(18))
}

pub fn subcard_frame() -> Frame {
    Frame::new()
        .fill(TOPBAR)
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(CornerRadius::same(RADIUS_MD))
        .inner_margin(Margin::same(14))
}

pub fn metric_frame() -> Frame {
    Frame::new()
        .fill(TOPBAR)
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(CornerRadius::same(RADIUS_MD))
        .inner_margin(Margin::symmetric(14, 12))
}

pub fn share_frame() -> Frame {
    Frame::new()
        .fill(ACCENT_DIM)
        .stroke(Stroke::new(1.0, ACCENT_BORDER))
        .corner_radius(CornerRadius::same(RADIUS_MD))
        .inner_margin(Margin::symmetric(14, 12))
}

pub fn warn_frame() -> Frame {
    Frame::new()
        .fill(WARN_BG)
        .stroke(Stroke::new(1.0, WARN_BORDER))
        .corner_radius(CornerRadius::same(RADIUS_MD))
        .inner_margin(Margin::symmetric(14, 12))
}

pub fn sage_frame() -> Frame {
    Frame::new()
        .fill(SAGE_BG)
        .stroke(Stroke::new(1.0, SAGE_BORDER))
        .corner_radius(CornerRadius::same(RADIUS_MD))
        .inner_margin(Margin::symmetric(14, 12))
}

pub fn code_frame() -> Frame {
    Frame::new()
        .fill(SUNKEN)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(RADIUS_MD))
        .inner_margin(Margin::symmetric(12, 10))
}

pub fn modal_frame() -> Frame {
    Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0, LINE_STRONG))
        .corner_radius(CornerRadius::same(RADIUS_LG))
        .inner_margin(Margin::same(22))
        .shadow(egui::Shadow {
            offset: [0, 16],
            blur: 40,
            spread: 0,
            color: Color32::from_black_alpha(190),
        })
}

// ---------------------------------------------------------------------------
// Styled Buttons (matching website's tonal / accent / ink button system)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
pub enum BtnKind {
    /// Solid steel blue (#8eaedb) with dark #111419 ink — main action
    Primary,
    /// Solid crisp light (#e6e9ee) with dark #111419 ink — .ui-btn (Pause, Copy, Stop service)
    Ink,
    /// Tonal dark surface with hairline border — secondary actions
    Secondary,
    /// Transparent ghost text — Remove / Cancel / subtle actions
    Quiet,
    /// Destructive rose button for final confirmation
    Danger,
}

pub struct StyledButton<'a> {
    label: &'a str,
    kind: BtnKind,
    height: f32,
    pad_x: f32,
    font_size: f32,
    icon: Option<Icon>,
    fill_width: bool,
}

impl<'a> StyledButton<'a> {
    pub fn primary(label: &'a str) -> Self {
        Self::new(label, BtnKind::Primary)
    }

    pub fn ink(label: &'a str) -> Self {
        Self::new(label, BtnKind::Ink)
    }

    pub fn secondary(label: &'a str) -> Self {
        Self::new(label, BtnKind::Secondary)
    }

    pub fn quiet(label: &'a str) -> Self {
        Self::new(label, BtnKind::Quiet)
    }

    pub fn danger(label: &'a str) -> Self {
        Self::new(label, BtnKind::Danger)
    }

    fn new(label: &'a str, kind: BtnKind) -> Self {
        Self {
            label,
            kind,
            height: 32.0,
            pad_x: 14.0,
            font_size: 13.0,
            icon: None,
            fill_width: false,
        }
    }

    pub fn small(mut self) -> Self {
        self.height = 26.0;
        self.pad_x = 10.0;
        self.font_size = 12.5;
        self
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    #[allow(dead_code)]
    pub fn fill_width(mut self) -> Self {
        self.fill_width = true;
        self
    }
}

impl Widget for StyledButton<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let enabled = ui.is_enabled();
        let font = FontId::new(self.font_size, font_medium());
        let galley = ui
            .painter()
            .layout_no_wrap(self.label.to_owned(), font, Color32::WHITE);
        let icon_w = if self.icon.is_some() { 18.0 } else { 0.0 };
        let desired_w = (galley.size().x + icon_w + self.pad_x * 2.0).max(self.height);
        let width = if self.fill_width {
            ui.available_width().max(desired_w)
        } else {
            desired_w
        };
        let (rect, response) = ui.allocate_exact_size(vec2(width, self.height), Sense::click());
        if enabled && response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if ui.is_rect_visible(rect) {
            let hovered = enabled && response.hovered();
            let active = enabled && response.is_pointer_button_down_on();
            let (bg, border, fg) = match self.kind {
                BtnKind::Primary => {
                    if !enabled {
                        (
                            Color32::from_rgb(41, 52, 66),
                            Color32::from_rgb(56, 70, 88),
                            Color32::from_rgb(132, 147, 168),
                        )
                    } else if active {
                        (ACCENT_ACTIVE, Color32::TRANSPARENT, ACCENT_INK)
                    } else if hovered {
                        (ACCENT_HOVER, Color32::TRANSPARENT, ACCENT_INK)
                    } else {
                        (ACCENT, Color32::TRANSPARENT, ACCENT_INK)
                    }
                }
                BtnKind::Ink => {
                    if !enabled {
                        (RAISED, BORDER, SOFT)
                    } else if active {
                        (Color32::from_rgb(205, 210, 218), Color32::TRANSPARENT, BG)
                    } else if hovered {
                        (STRONG, Color32::TRANSPARENT, BG)
                    } else {
                        (INK, Color32::TRANSPARENT, BG)
                    }
                }
                BtnKind::Secondary => {
                    if !enabled {
                        (TOPBAR, LINE, SOFT)
                    } else if active {
                        (HOVER, LINE_STRONG, STRONG)
                    } else if hovered {
                        (RAISED, LINE_STRONG, STRONG)
                    } else {
                        (Color32::from_rgb(28, 33, 41), BORDER, INK)
                    }
                }
                BtnKind::Quiet => {
                    if !enabled {
                        (Color32::TRANSPARENT, Color32::TRANSPARENT, SOFT)
                    } else if active {
                        (RAISED, Color32::TRANSPARENT, STRONG)
                    } else if hovered {
                        (SURFACE, Color32::TRANSPARENT, STRONG)
                    } else {
                        (Color32::TRANSPARENT, Color32::TRANSPARENT, MUTED)
                    }
                }
                BtnKind::Danger => {
                    if !enabled {
                        (ROSE_BG, ROSE_BORDER, SOFT)
                    } else if active {
                        (Color32::from_rgb(186, 114, 126), Color32::TRANSPARENT, BG)
                    } else if hovered {
                        (Color32::from_rgb(224, 158, 168), Color32::TRANSPARENT, BG)
                    } else {
                        (ROSE, Color32::TRANSPARENT, BG)
                    }
                }
            };

            let radius = CornerRadius::same(RADIUS_MD);
            let painter = ui.painter();
            if bg != Color32::TRANSPARENT {
                painter.rect_filled(rect, radius, bg);
            }
            if border != Color32::TRANSPARENT {
                painter.rect_stroke(rect, radius, Stroke::new(1.0, border), StrokeKind::Inside);
            }
            if response.has_focus() {
                painter.rect_stroke(
                    rect.expand(1.5),
                    CornerRadius::same(RADIUS_MD + 1),
                    Stroke::new(1.5, ACCENT),
                    StrokeKind::Outside,
                );
            }

            let content_w = galley.size().x + icon_w;
            let mut cursor_x = rect.center().x - content_w * 0.5;
            if let Some(icon) = self.icon {
                let icon_rect = Rect::from_center_size(
                    pos2(cursor_x + 6.5, rect.center().y),
                    vec2(13.0, 13.0),
                );
                paint_icon(painter, icon_rect, icon, fg);
                cursor_x += icon_w;
            }
            let text_pos = pos2(cursor_x, rect.center().y - galley.size().y * 0.5);
            let galley = ui
                .painter()
                .layout_no_wrap(self.label.to_owned(), FontId::new(self.font_size, font_medium()), fg);
            painter.galley(text_pos, galley, fg);
        }
        response
    }
}

// ---------------------------------------------------------------------------
// Status chips, avatars, step badges, segmented controls, and fields
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChipTone {
    Listening,
    Accent,
    Paused,
    Waiting,
    Error,
    Muted,
}

/// Renders a website-style status pill: `• Listening`, `• Paused`, `• Waiting`, etc.
pub fn status_chip(ui: &mut Ui, label: &str, tone: ChipTone) {
    let (bg, border, fg, dot) = match tone {
        ChipTone::Listening => (SAGE_BG, SAGE_BORDER, SAGE, SAGE),
        ChipTone::Accent => (ACCENT_DIM, ACCENT_BORDER, ACCENT_TEXT, ACCENT),
        ChipTone::Paused => (RAISED, LINE_STRONG, INK, INK),
        ChipTone::Waiting => (WARN_BG, WARN_BORDER, WARN, WARN),
        ChipTone::Error => (ROSE_BG, ROSE_BORDER, ROSE, ROSE),
        ChipTone::Muted => (TOPBAR, LINE, MUTED, SOFT),
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), FontId::new(12.0, font_medium()), fg);
    let size = vec2(galley.size().x + 26.0, 23.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(RADIUS_MD), bg);
        p.rect_stroke(
            rect,
            CornerRadius::same(RADIUS_MD),
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
        p.circle_filled(pos2(rect.left() + 10.0, rect.center().y), 3.0, dot);
        p.galley(
            pos2(rect.left() + 18.0, rect.center().y - galley.size().y * 0.5),
            galley,
            fg,
        );
    }
}

pub fn rule_status_display(status: &str, has_error: bool) -> (&'static str, ChipTone) {
    if has_error || status.eq_ignore_ascii_case("error") || status.contains("error") {
        return ("Relay error", ChipTone::Error);
    }
    match status {
        "running" => ("Listening", ChipTone::Listening),
        "paused" => ("Paused", ChipTone::Paused),
        "applying" => ("Applying", ChipTone::Accent),
        "engine starting" => ("Engine starting", ChipTone::Waiting),
        "waiting for relay" | "waiting" => ("Waiting", ChipTone::Waiting),
        _ => ("Waiting", ChipTone::Muted),
    }
}

/// Website `.ui-avatar` initials badge in 5 muted non-clashing tones.
pub fn initials_for(name: &str) -> String {
    let words: Vec<&str> = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|part| !part.is_empty())
        .collect();
    let mut out = String::new();
    if words.len() >= 2 {
        if let Some(c) = words[0].chars().next() {
            out.push(c.to_ascii_uppercase());
        }
        if let Some(c) = words[1].chars().next() {
            out.push(c.to_ascii_uppercase());
        }
    } else if let Some(first) = words.first() {
        for c in first.chars().take(2) {
            out.push(c.to_ascii_uppercase());
        }
    }
    if out.is_empty() {
        out.push_str("AP");
    }
    out
}

pub fn paint_avatar(painter: &egui::Painter, center: Pos2, radius: f32, name: &str, is_udp: bool) {
    const TONES: [(Color32, Color32, Color32); 5] = [
        // 4: Steel blue (TCP)
        (
            Color32::from_rgb(33, 48, 66),
            Color32::from_rgb(144, 180, 218),
            Color32::from_rgb(54, 78, 106),
        ),
        // 3: Sage teal (UDP)
        (
            Color32::from_rgb(30, 52, 44),
            Color32::from_rgb(142, 186, 160),
            Color32::from_rgb(48, 82, 68),
        ),
        // 1: Warm ochre
        (
            Color32::from_rgb(54, 46, 34),
            Color32::from_rgb(200, 176, 138),
            Color32::from_rgb(82, 70, 50),
        ),
        // 2: Olive
        (
            Color32::from_rgb(42, 51, 34),
            Color32::from_rgb(174, 192, 136),
            Color32::from_rgb(66, 80, 52),
        ),
        // 5: Muted rose-clay
        (
            Color32::from_rgb(56, 39, 41),
            Color32::from_rgb(206, 152, 158),
            Color32::from_rgb(86, 58, 62),
        ),
    ];
    let hash = name
        .bytes()
        .fold(0usize, |acc, b| acc.wrapping_mul(31).wrapping_add(b as usize));
    let tone = if is_udp {
        TONES[1 + (hash % 3)]
    } else {
        TONES[hash % TONES.len()]
    };
    painter.circle_filled(center, radius, tone.0);
    painter.circle_stroke(center, radius, Stroke::new(1.0, tone.2));
    let initials = initials_for(name);
    painter.text(
        center,
        Align2::CENTER_CENTER,
        initials,
        FontId::new(radius * 0.88, font_semibold()),
        tone.1,
    );
}

/// Circular step number badge matching `setup-1440.png` (`.d-n`).
pub fn step_heading(ui: &mut Ui, number: u8, title: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let (rect, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
        if ui.is_rect_visible(rect) {
            let p = ui.painter();
            p.circle_filled(rect.center(), 12.5, TOPBAR);
            p.circle_stroke(rect.center(), 12.5, Stroke::new(1.0, LINE_STRONG));
            p.text(
                rect.center(),
                Align2::CENTER_CENTER,
                number.to_string(),
                FontId::new(12.5, font_mono_medium()),
                ACCENT,
            );
        }
        ui.label(text_medium(title, 16.5, STRONG));
    });
}

/// Website `.fi-seg` segmented control (TCP | UDP | TCP + UDP).
pub fn segmented_control(ui: &mut Ui, current: &mut String, options: &[(&str, &str)]) -> bool {
    let mut changed = false;
    Frame::new()
        .fill(SUNKEN)
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(CornerRadius::same(RADIUS_MD))
        .inner_margin(Margin::same(2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (value, label) in options {
                    let selected = current == value;
                    let fg = if selected { STRONG } else { MUTED };
                    let galley = ui
                        .painter()
                        .layout_no_wrap((*label).to_owned(), FontId::new(12.5, font_medium()), fg);
                    let (rect, resp) =
                        ui.allocate_exact_size(vec2(galley.size().x + 24.0, 26.0), Sense::click());
                    if ui.is_enabled() && resp.hovered() {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }
                    if ui.is_rect_visible(rect) {
                        let p = ui.painter();
                        if selected {
                            p.rect_filled(rect, CornerRadius::same(RADIUS_SM), SURFACE);
                            p.rect_stroke(
                                rect,
                                CornerRadius::same(RADIUS_SM),
                                Stroke::new(1.0, LINE_STRONG),
                                StrokeKind::Inside,
                            );
                        } else if ui.is_enabled() && resp.hovered() {
                            p.rect_filled(rect, CornerRadius::same(RADIUS_SM), TOPBAR);
                        }
                        let text_color = if selected {
                            STRONG
                        } else if ui.is_enabled() && resp.hovered() {
                            INK
                        } else {
                            MUTED
                        };
                        let galley = p.layout_no_wrap(
                            (*label).to_owned(),
                            FontId::new(12.5, font_medium()),
                            text_color,
                        );
                        p.galley(
                            pos2(
                                rect.center().x - galley.size().x * 0.5,
                                rect.center().y - galley.size().y * 0.5,
                            ),
                            galley,
                            text_color,
                        );
                    }
                    if resp.clicked() && !selected {
                        *current = (*value).into();
                        changed = true;
                    }
                }
            });
        });
    changed
}

/// Website `.fi-field` input: muted label, sunken DM Mono input well, optional hint below.
pub fn mono_field(
    ui: &mut Ui,
    label: &str,
    value: &mut String,
    placeholder: &str,
    helper: Option<&str>,
) -> Response {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        ui.label(text_medium(label, 12.0, MUTED));
        let response = ui.add(
            TextEdit::singleline(value)
                .font(FontId::new(13.0, FontFamily::Monospace))
                .text_color(STRONG)
                .hint_text(text_mono(placeholder, 13.0, SOFT))
                .margin(Margin::symmetric(10, 8))
                .desired_width(f32::INFINITY),
        );
        if let Some(note) = helper {
            ui.label(RichText::new(note).size(11.5).color(SOFT));
        }
        response
    })
    .inner
}

/// Large Outfit Regular page heading matching the website's editorial rhythm.
pub fn page_heading(ui: &mut Ui, title: &str, description: &str) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        ui.label(RichText::new(title).size(28.0).color(STRONG));
        ui.label(RichText::new(description).size(13.5).color(MUTED));
    });
    ui.add_space(16.0);
}

/// Crisp 1px horizontal hairline divider.
pub fn hairline(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter()
            .line_segment([rect.left_center(), rect.right_center()], Stroke::new(1.0, LINE));
    }
}

/// Inline key-value spec row (matching `.d-fields` / `.d-spec` on the website).
pub fn spec_row(ui: &mut Ui, key: &str, value: &str, mono_value: bool) {
    let total_w = ui.available_width();
    let key_w = 136.0;
    let val_w = (total_w - key_w - 12.0).max(120.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        ui.allocate_ui_with_layout(
            vec2(key_w, 20.0),
            egui::Layout::left_to_right(egui::Align::Min),
            |ui| {
                ui.label(text_mono(key, 12.0, STRONG));
            },
        );
        ui.vertical(|ui| {
            ui.set_width(val_w);
            let rt = if mono_value {
                text_mono(value, 12.5, INK)
            } else {
                RichText::new(value).size(12.5).color(MUTED)
            };
            ui.add(egui::Label::new(rt).wrap());
        });
    });
}
