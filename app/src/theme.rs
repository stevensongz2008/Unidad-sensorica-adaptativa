//! Identidad visual de SensorNode RS: tokens Material Design 3, componentes y
//! microinteracciones dibujadas con el painter de egui.
//!
//! La paleta replica `web/styles.css` (esmeralda como `primary`, superficies
//! tonales, naranja/azul/violeta como colores de dato). Los roles MD3 se exponen
//! como métodos (`surface_container`, `outline_variant`, …) para que el código
//! nuevo no dependa de los nombres heredados (`card`, `border`, `accent`).

use crate::config::Theme;
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontFamily, FontId, Margin, Pos2, Rect, Response, Sense,
    Shadow, Stroke, StrokeKind, TextStyle, Ui, Vec2,
};

// ---------------------------------------------------------------------------
// Tokens de forma y movimiento
// ---------------------------------------------------------------------------

/// Radio de tarjeta (28 px, como `.card` de la web).
pub const R_CARD: u8 = 28;
/// Radio de controles y navegación: píldora (46 px de alto).
pub const R_CONTROL: u8 = 23;
/// Radio de inputs y contenedores pequeños (16 px).
pub const R_INPUT: u8 = 16;
/// Radio de chips y elementos pequeños (píldora).
pub const R_CHIP: u8 = 19;
/// Radio de bloques hundidos (20 px).
pub const R_INSET: u8 = 20;
/// Alto de un botón (46 px, `--control-height`).
pub const H_CONTROL: f32 = 46.0;

/// Transición corta: hover, cambio de color.
pub const MOTION_FAST: f32 = 0.12;
/// Transición normal: selección, paneles, tema.
pub const MOTION: f32 = 0.22;
/// Transición larga: cifras y anillos.
pub const MOTION_SLOW: f32 = 0.45;

/// Colores de la interfaz. `Copy` para poder pasarla libremente por las vistas.
#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub bg: Color32,
    pub bg_alt: Color32,
    pub card: Color32,
    pub card_alt: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub hover: Color32,
    pub text: Color32,
    pub text_muted: Color32,
    pub text_faint: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub accent_text: Color32,
    pub temp: Color32,
    pub hum: Color32,
    pub gas: Color32,
    pub ok: Color32,
    pub warn: Color32,
    pub danger: Color32,
    pub grid: Color32,
    /// Superficie más baja del ramp tonal (inputs, fondo hundido).
    pub surface_container_lowest: Color32,
}

impl Palette {
    // Roles MD3 mapeados a la paleta existente.
    pub fn primary(&self) -> Color32 {
        self.accent
    }
    pub fn on_primary(&self) -> Color32 {
        self.accent_text
    }
    pub fn primary_container(&self) -> Color32 {
        self.accent_soft
    }
    pub fn on_primary_container(&self) -> Color32 {
        self.text
    }
    pub fn surface(&self) -> Color32 {
        self.bg
    }
    pub fn on_surface(&self) -> Color32 {
        self.text
    }
    pub fn on_surface_variant(&self) -> Color32 {
        self.text_muted
    }
    pub fn surface_container_low(&self) -> Color32 {
        self.card_alt
    }
    pub fn surface_container(&self) -> Color32 {
        self.card
    }
    pub fn surface_container_high(&self) -> Color32 {
        self.hover
    }
    pub fn outline(&self) -> Color32 {
        self.border_strong
    }
    pub fn outline_variant(&self) -> Color32 {
        self.border
    }
    pub fn error(&self) -> Color32 {
        self.danger
    }
}

/// Mezcla lineal de dos colores (incluye alfa) para state layers suaves.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(
        f(a.r(), b.r()),
        f(a.g(), b.g()),
        f(a.b(), b.b()),
        f(a.a(), b.a()),
    )
}

pub fn palette(theme: Theme) -> Palette {
    match theme {
        Theme::Dark => Palette {
            dark: true,
            bg: Color32::from_rgb(0x11, 0x14, 0x11),
            bg_alt: Color32::from_rgb(0x19, 0x1E, 0x1A),
            card: Color32::from_rgb(0x1D, 0x24, 0x1F),
            card_alt: Color32::from_rgb(0x25, 0x2D, 0x27),
            border: Color32::from_rgb(0x34, 0x3E, 0x36),
            border_strong: Color32::from_rgb(0x4A, 0x57, 0x4C),
            hover: Color32::from_rgb(0x30, 0x3A, 0x32),
            text: Color32::from_rgb(0xE3, 0xE9, 0xDF),
            text_muted: Color32::from_rgb(0xB6, 0xC2, 0xB5),
            text_faint: Color32::from_rgb(0x92, 0x9F, 0x91),
            accent: Color32::from_rgb(0xB6, 0xD0, 0xAD),
            accent_soft: Color32::from_rgb(0x34, 0x4B, 0x37),
            accent_text: Color32::from_rgb(0x1C, 0x35, 0x21),
            temp: Color32::from_rgb(0xF2, 0xBD, 0x91),
            hum: Color32::from_rgb(0xA9, 0xC9, 0xE8),
            gas: Color32::from_rgb(0xC9, 0xB8, 0xE8),
            ok: Color32::from_rgb(0xB6, 0xD0, 0xAD),
            warn: Color32::from_rgb(0xE8, 0xC5, 0x8C),
            danger: Color32::from_rgb(0xF0, 0xB6, 0xAD),
            grid: Color32::from_rgb(0x30, 0x3A, 0x32),
            surface_container_lowest: Color32::from_rgb(0x0C, 0x0F, 0x0C),
        },
        Theme::Light => Palette {
            dark: false,
            bg: Color32::from_rgb(0xF5, 0xF7, 0xF1),
            bg_alt: Color32::from_rgb(0xED, 0xF1, 0xE9),
            card: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            card_alt: Color32::from_rgb(0xEE, 0xF3, 0xE9),
            border: Color32::from_rgb(0xDC, 0xE4, 0xD8),
            border_strong: Color32::from_rgb(0xC5, 0xD1, 0xC0),
            hover: Color32::from_rgb(0xE6, 0xED, 0xE1),
            text: Color32::from_rgb(0x19, 0x1F, 0x19),
            text_muted: Color32::from_rgb(0x59, 0x66, 0x57),
            text_faint: Color32::from_rgb(0x68, 0x76, 0x65),
            accent: Color32::from_rgb(0x49, 0x6B, 0x4D),
            accent_soft: Color32::from_rgb(0xDC, 0xE9, 0xD8),
            accent_text: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            temp: Color32::from_rgb(0x99, 0x5B, 0x2F),
            hum: Color32::from_rgb(0x42, 0x69, 0x89),
            gas: Color32::from_rgb(0x68, 0x56, 0x8B),
            ok: Color32::from_rgb(0x42, 0x6B, 0x48),
            warn: Color32::from_rgb(0x8A, 0x64, 0x1F),
            danger: Color32::from_rgb(0xA7, 0x47, 0x3D),
            grid: Color32::from_rgb(0xE5, 0xEB, 0xE1),
            surface_container_lowest: Color32::from_rgb(0xFF, 0xFF, 0xFF),
        },
    }
}

/// Aplica tipografía, espaciado y colores al contexto de egui.
pub fn apply(ctx: &egui::Context, theme: Theme) {
    let p = palette(theme);
    // Fija la preferencia para que egui no herede el tema del sistema y
    // `set_style` escriba en la ranura correcta (clara u oscura).
    ctx.set_theme(if p.dark {
        egui::ThemePreference::Dark
    } else {
        egui::ThemePreference::Light
    });
    let mut style = (*ctx.style()).clone();

    style.text_styles = [
        (
            TextStyle::Heading,
            FontId::new(22.0, FontFamily::Proportional),
        ),
        (TextStyle::Body, FontId::new(13.5, FontFamily::Proportional)),
        (
            TextStyle::Button,
            FontId::new(13.0, FontFamily::Proportional),
        ),
        (
            TextStyle::Small,
            FontId::new(11.0, FontFamily::Proportional),
        ),
        (
            TextStyle::Monospace,
            FontId::new(12.5, FontFamily::Monospace),
        ),
    ]
    .into();

    // Espaciado 8dp: gaps de 8, controles de 46 px.
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(16.0, 10.0);
    style.spacing.interact_size.y = H_CONTROL;
    style.spacing.menu_margin = Margin::same(8);
    style.spacing.scroll.bar_width = 8.0;
    style.animation_time = 0.16;

    let mut v = if p.dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    v.dark_mode = p.dark;
    v.panel_fill = p.bg;
    v.window_fill = p.card;
    v.extreme_bg_color = p.surface_container_lowest;
    v.text_edit_bg_color = Some(p.surface_container_lowest);
    v.code_bg_color = p.card_alt;
    v.faint_bg_color = p.card_alt;
    v.weak_text_color = Some(p.text_muted);
    v.window_stroke = Stroke::new(1.0_f32, p.outline_variant());
    v.window_corner_radius = CornerRadius::same(R_CARD);
    v.menu_corner_radius = CornerRadius::same(R_INSET);
    v.selection = egui::style::Selection {
        bg_fill: p.primary_container(),
        stroke: Stroke::new(1.0_f32, p.primary()),
    };
    v.hyperlink_color = p.primary();
    v.warn_fg_color = p.warn;
    v.error_fg_color = p.error();
    v.striped = true;
    v.slider_trailing_fill = true;
    v.window_shadow = Shadow {
        offset: [0, 14],
        blur: 36,
        spread: 0,
        color: Color32::from_black_alpha(if p.dark { 90 } else { 24 }),
    };
    v.popup_shadow = Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(if p.dark { 110 } else { 30 }),
    };

    let radius = CornerRadius::same(R_INPUT);
    v.widgets.noninteractive = egui::style::WidgetVisuals {
        bg_fill: p.card_alt,
        weak_bg_fill: p.card_alt,
        bg_stroke: Stroke::new(1.0_f32, p.outline_variant()),
        fg_stroke: Stroke::new(1.0_f32, p.text),
        corner_radius: radius,
        expansion: 0.0,
    };
    v.widgets.inactive = egui::style::WidgetVisuals {
        bg_fill: p.surface_container_low(),
        weak_bg_fill: p.surface_container_low(),
        bg_stroke: Stroke::new(1.0_f32, p.outline_variant()),
        fg_stroke: Stroke::new(1.0_f32, p.text),
        corner_radius: radius,
        expansion: 0.0,
    };
    v.widgets.hovered = egui::style::WidgetVisuals {
        bg_fill: p.surface_container_high(),
        weak_bg_fill: p.surface_container_high(),
        bg_stroke: Stroke::new(1.0_f32, p.outline()),
        fg_stroke: Stroke::new(1.0_f32, p.text),
        corner_radius: radius,
        expansion: 0.0,
    };
    v.widgets.active = egui::style::WidgetVisuals {
        bg_fill: p.primary_container(),
        weak_bg_fill: p.primary_container(),
        bg_stroke: Stroke::new(1.0_f32, p.primary()),
        fg_stroke: Stroke::new(1.0_f32, p.text),
        corner_radius: radius,
        expansion: 0.0,
    };
    v.widgets.open = v.widgets.active;

    style.visuals = v;
    ctx.set_style(style);
}

// ---------------------------------------------------------------------------
// Contenedores
// ---------------------------------------------------------------------------

/// Tarjeta: `surface-container` + borde + radio 20, como `.card` de la web.
pub fn card(p: &Palette) -> egui::Frame {
    egui::Frame::new()
        .fill(p.surface_container())
        .stroke(Stroke::new(
            1.0_f32,
            mix(p.outline_variant(), p.surface_container(), 0.18),
        ))
        .corner_radius(CornerRadius::same(R_CARD))
        .inner_margin(Margin::same(24))
        .shadow(Shadow {
            offset: [0, 8],
            blur: 24,
            spread: 0,
            color: Color32::from_black_alpha(if p.dark { 28 } else { 9 }),
        })
}

/// Bloque hundido: notas, ayudas y estados vacíos.
pub fn inset(p: &Palette) -> egui::Frame {
    egui::Frame::new()
        .fill(p.surface_container_low())
        .stroke(Stroke::new(
            1.0_f32,
            mix(p.outline_variant(), p.surface_container_low(), 0.2),
        ))
        .corner_radius(CornerRadius::same(R_INSET))
        .inner_margin(Margin::same(16))
}

/// Etiqueta pequeña en mayúsculas que titula una sección.
pub fn overline(ui: &mut Ui, p: &Palette, text: &str) {
    ui.label(
        egui::RichText::new(text.to_uppercase())
            .size(10.5)
            .color(p.text_faint),
    );
}

// ---------------------------------------------------------------------------
// Botones
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    Filled,
    Tonal,
    Outlined,
    Text,
    Danger,
}

fn button_impl(
    ui: &mut Ui,
    p: &Palette,
    kind: ButtonKind,
    text: &str,
    full_width: bool,
) -> Response {
    let font = FontId::new(13.0, FontFamily::Proportional);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, p.on_surface());
    let w = if full_width {
        ui.available_width()
    } else {
        (galley.size().x + 34.0).max(68.0)
    };
    let enabled = ui.is_enabled();
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, H_CONTROL), sense);

    let (base, mut fg, stroke) = match kind {
        ButtonKind::Filled => (p.primary(), p.on_primary(), Stroke::NONE),
        ButtonKind::Tonal => (
            p.primary_container(),
            p.on_primary_container(),
            Stroke::NONE,
        ),
        ButtonKind::Outlined => (
            p.surface_container(),
            p.on_surface(),
            Stroke::new(1.0_f32, p.outline()),
        ),
        ButtonKind::Text => (Color32::TRANSPARENT, p.primary(), Stroke::NONE),
        ButtonKind::Danger => (
            p.surface_container(),
            p.error(),
            Stroke::new(1.0_f32, p.outline()),
        ),
    };
    let mut base = base;
    let mut stroke = stroke;
    if !enabled {
        fg = p.on_surface().gamma_multiply(0.38);
        if matches!(kind, ButtonKind::Filled | ButtonKind::Tonal) {
            base = p.on_surface().gamma_multiply(0.12);
        }
        stroke = Stroke::new(1.0_f32, p.outline_variant());
    }

    let hover = ui
        .ctx()
        .animate_bool_with_time(resp.id, enabled && resp.hovered(), MOTION_FAST);
    let press = ui.ctx().animate_bool_with_time(
        resp.id.with("press"),
        enabled && resp.is_pointer_button_down_on(),
        0.08,
    );

    let radius = CornerRadius::same(R_CONTROL);
    let painter = ui.painter();
    if base != Color32::TRANSPARENT {
        painter.rect_filled(rect, radius, base);
    }
    if stroke != Stroke::NONE {
        painter.rect_stroke(rect, radius, stroke, StrokeKind::Inside);
    }
    let layer = 0.08 * hover + 0.10 * press;
    if layer > 0.002 {
        painter.rect_filled(rect, radius, fg.gamma_multiply(layer));
    }

    let galley = painter.layout_no_wrap(
        text.to_owned(),
        FontId::new(13.0, FontFamily::Proportional),
        fg,
    );
    painter.galley(
        Pos2::new(
            rect.center().x - galley.size().x / 2.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        fg,
    );

    if resp.hovered() && enabled {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

pub fn primary_button(ui: &mut Ui, p: &Palette, text: &str) -> Response {
    button_impl(ui, p, ButtonKind::Filled, text, false)
}

pub fn tonal_button(ui: &mut Ui, p: &Palette, text: &str) -> Response {
    button_impl(ui, p, ButtonKind::Tonal, text, false)
}

pub fn ghost_button(ui: &mut Ui, p: &Palette, text: &str) -> Response {
    button_impl(ui, p, ButtonKind::Outlined, text, false)
}

pub fn danger_button(ui: &mut Ui, p: &Palette, text: &str) -> Response {
    button_impl(ui, p, ButtonKind::Danger, text, false)
}

pub fn text_button(ui: &mut Ui, p: &Palette, text: &str) -> Response {
    button_impl(ui, p, ButtonKind::Text, text, false)
}

pub fn wide_ghost_button(ui: &mut Ui, p: &Palette, text: &str) -> Response {
    button_impl(ui, p, ButtonKind::Outlined, text, true)
}

/// Enlace de texto compacto (sin caja), para acciones secundarias de una línea.
pub fn link_button(ui: &mut Ui, p: &Palette, text: &str) -> Response {
    let font = FontId::new(11.0, FontFamily::Proportional);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, p.primary());
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(galley.size().x + 8.0, 24.0), Sense::click());
    let hover = ui
        .ctx()
        .animate_bool_with_time(resp.id, resp.hovered(), MOTION_FAST);
    let fg = mix(p.text_muted, p.primary(), hover.max(0.35));
    let painter = ui.painter();
    if hover > 0.002 {
        painter.rect_filled(
            rect,
            CornerRadius::same(R_CHIP),
            p.primary().gamma_multiply(0.08 * hover),
        );
    }
    painter.galley(
        Pos2::new(
            rect.center().x - galley.size().x / 2.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        fg,
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// Botón tipo chip para el selector de métrica del gráfico.
pub fn chip(ui: &mut Ui, p: &Palette, selected: bool, dot: Color32, text: &str) -> Response {
    let font = FontId::new(12.5, FontFamily::Proportional);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, p.text);
    let w = galley.size().x + 40.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 38.0), Sense::click());
    let hover = ui
        .ctx()
        .animate_bool_with_time(resp.id, resp.hovered(), MOTION_FAST);
    let active = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("sel"), selected, MOTION);

    let base = mix(p.surface_container_low(), p.hover, hover);
    let bg = mix(base, p.primary_container(), active);
    let fg = mix(p.text_muted, p.text, hover.max(active));
    let radius = CornerRadius::same(R_CHIP);
    let painter = ui.painter();
    painter.rect_filled(rect, radius, bg);
    let dot_alpha = 0.55 + 0.45 * active.max(hover);
    painter.circle_filled(
        Pos2::new(rect.left() + 15.0, rect.center().y),
        3.5,
        dot.gamma_multiply(dot_alpha),
    );
    painter.galley(
        Pos2::new(rect.left() + 24.0, rect.center().y - galley.size().y / 2.0),
        galley,
        fg,
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// Píldora informativa con punto de estado opcional.
pub fn pill(ui: &mut Ui, p: &Palette, text: &str, dot: Option<Color32>) -> Response {
    let font = FontId::new(11.5, FontFamily::Proportional);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, p.text);
    let extra = if dot.is_some() { 15.0 } else { 0.0 };
    let w = galley.size().x + 22.0 + extra;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 30.0), Sense::hover());
    let painter = ui.painter();
    let radius = CornerRadius::same(15);
    painter.rect_filled(rect, radius, p.surface_container_low());
    let mut x = rect.left() + 11.0;
    if let Some(c) = dot {
        painter.circle_filled(
            Pos2::new(x + 3.0, rect.center().y),
            6.0,
            c.gamma_multiply(0.16),
        );
        painter.circle_filled(Pos2::new(x + 3.0, rect.center().y), 3.5, c);
        x += 15.0;
    }
    painter.galley(
        Pos2::new(x, rect.center().y - galley.size().y / 2.0),
        galley,
        p.on_surface_variant(),
    );
    resp
}

// ---------------------------------------------------------------------------
// Iconos dibujados (sin depender de fuentes de emoji)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
pub enum Icon {
    Dashboard,
    Sliders,
    Chip,
    Link,
    Servers,
    Table,
    Sun,
    Moon,
}

pub fn paint_icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    paint_icon_on(painter, rect, icon, color, Color32::TRANSPARENT);
}

/// Igual que [`paint_icon`] pero con un color de fondo para recortes (luna).
pub fn paint_icon_on(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32, bg: Color32) {
    let s = rect.width().min(rect.height());
    let c = rect.center();
    let r = s * 0.5;
    let w = (s * 0.09).max(1.3);
    let stroke = Stroke::new(w, color);

    match icon {
        Icon::Dashboard => {
            let bottom = c.y + r * 0.75;
            for (i, k) in [0.55f32, 1.05, 0.78].iter().enumerate() {
                let x = c.x - r * 0.55 + i as f32 * r * 0.55;
                painter.line_segment(
                    [Pos2::new(x, bottom), Pos2::new(x, bottom - r * 1.4 * k)],
                    Stroke::new(w * 1.7, color),
                );
            }
            painter.line_segment(
                [
                    Pos2::new(c.x - r * 0.85, bottom + w),
                    Pos2::new(c.x + r * 0.85, bottom + w),
                ],
                Stroke::new(w, color.gamma_multiply(0.45)),
            );
        }
        Icon::Sliders => {
            for i in 0..3 {
                let y = c.y - r * 0.5 + i as f32 * r * 0.5;
                painter.line_segment(
                    [Pos2::new(c.x - r * 0.8, y), Pos2::new(c.x + r * 0.8, y)],
                    Stroke::new(w * 0.85, color.gamma_multiply(0.7)),
                );
                let k = [(-0.4f32), 0.35, (-0.05)][i];
                painter.circle_filled(Pos2::new(c.x + k * r, y), w * 1.9, color);
            }
        }
        Icon::Chip => {
            let body = Rect::from_center_size(c, Vec2::new(r * 1.30, r * 1.10));
            painter.rect_stroke(body, CornerRadius::same(2), stroke, StrokeKind::Inside);
            for i in 0..3 {
                let y = c.y + (i as f32 - 1.0) * r * 0.35;
                painter.line_segment(
                    [
                        Pos2::new(body.left() - r * 0.28, y),
                        Pos2::new(body.left(), y),
                    ],
                    Stroke::new(w * 0.75, color),
                );
                painter.line_segment(
                    [
                        Pos2::new(body.right(), y),
                        Pos2::new(body.right() + r * 0.28, y),
                    ],
                    Stroke::new(w * 0.75, color),
                );
            }
            painter.circle_filled(c, w * 0.8, color);
        }
        Icon::Link => {
            painter.circle_stroke(
                Pos2::new(c.x - r * 0.38, c.y),
                r * 0.42,
                Stroke::new(w, color),
            );
            painter.circle_stroke(
                Pos2::new(c.x + r * 0.38, c.y),
                r * 0.42,
                Stroke::new(w, color),
            );
            painter.line_segment(
                [Pos2::new(c.x - r * 0.1, c.y), Pos2::new(c.x + r * 0.1, c.y)],
                Stroke::new(w, color),
            );
        }
        Icon::Servers => {
            for i in 0..2 {
                let y = c.y - r * 0.45 + i as f32 * r * 0.72;
                let rr = Rect::from_center_size(Pos2::new(c.x, y), Vec2::new(r * 1.6, r * 0.52));
                painter.rect_stroke(rr, CornerRadius::same(2), stroke, StrokeKind::Inside);
                painter.circle_filled(Pos2::new(rr.right() - r * 0.2, y), w * 0.9, color);
            }
        }
        Icon::Table => {
            let rr = Rect::from_center_size(c, Vec2::splat(r * 1.55));
            painter.rect_stroke(rr, CornerRadius::same(2), stroke, StrokeKind::Inside);
            painter.line_segment(
                [
                    Pos2::new(rr.left(), rr.top() + rr.height() * 0.34),
                    Pos2::new(rr.right(), rr.top() + rr.height() * 0.34),
                ],
                Stroke::new(w * 0.8, color.gamma_multiply(0.75)),
            );
            for i in 1..3 {
                let x = rr.left() + rr.width() * (i as f32 / 3.0);
                painter.line_segment(
                    [
                        Pos2::new(x, rr.top() + rr.height() * 0.34),
                        Pos2::new(x, rr.bottom()),
                    ],
                    Stroke::new(w * 0.8, color.gamma_multiply(0.75)),
                );
            }
        }
        Icon::Sun => {
            painter.circle_stroke(c, r * 0.36, Stroke::new(w, color));
            for i in 0..8 {
                let a = std::f32::consts::TAU * (i as f32 / 8.0);
                let d = Vec2::new(a.cos(), a.sin());
                painter.line_segment(
                    [c + d * (r * 0.58), c + d * (r * 0.82)],
                    Stroke::new(w, color),
                );
            }
        }
        Icon::Moon => {
            painter.circle_filled(c, r * 0.66, color);
            // Recorta un círculo desplazado con el fondo para formar el creciente.
            painter.circle_filled(c + Vec2::new(r * 0.42, -r * 0.36), r * 0.58, bg);
        }
    }
}

/// Marca de la app: tres barras ascendentes dentro del cuadrado de acento.
pub fn paint_brand(painter: &egui::Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let r = rect.width() * 0.22;
    for (i, k) in [0.50f32, 0.95, 0.72].iter().enumerate() {
        let x = c.x - r + i as f32 * r;
        let h = rect.height() * 0.30 * k;
        painter.line_segment(
            [Pos2::new(x, c.y + h / 2.0), Pos2::new(x, c.y - h / 2.0)],
            Stroke::new(2.6_f32, color),
        );
    }
}

/// Navegación vertical con indicador deslizante y state layers animados.
/// Devuelve el índice clicado, si lo hay.
pub fn nav_list(
    ui: &mut Ui,
    p: &Palette,
    selected: usize,
    items: &[(Icon, &str)],
) -> Option<usize> {
    let width = ui.available_width();
    let row_h = 46.0;
    let gap = 4.0;
    let n = items.len();
    let total = n as f32 * row_h + (n.saturating_sub(1)) as f32 * gap;
    let (group, _) = ui.allocate_exact_size(Vec2::new(width, total), Sense::hover());

    let target = selected as f32 * (row_h + gap);
    let y = ui
        .ctx()
        .animate_value_with_time(ui.id().with("nav-indicator"), target, MOTION);
    let pill = Rect::from_min_size(
        Pos2::new(group.left(), group.top() + y),
        Vec2::new(group.width(), row_h),
    );
    let radius = CornerRadius::same(R_CONTROL);
    let painter = ui.painter();
    painter.rect_filled(pill, radius, p.primary_container());

    let mut clicked = None;
    for (i, (icon, label)) in items.iter().enumerate() {
        let row = Rect::from_min_size(
            Pos2::new(group.left(), group.top() + i as f32 * (row_h + gap)),
            Vec2::new(group.width(), row_h),
        );
        let resp = ui.interact(row, ui.id().with(("nav-item", i)), Sense::click());
        let hover =
            ui.ctx()
                .animate_bool_with_time(resp.id, resp.hovered() && i != selected, MOTION_FAST);
        if hover > 0.002 {
            painter.rect_filled(row, radius, p.hover.gamma_multiply(0.9 * hover));
        }
        let active = i == selected;
        let fg = if active {
            p.text
        } else {
            mix(p.text_muted, p.text, hover)
        };
        paint_icon(
            painter,
            Rect::from_center_size(
                Pos2::new(row.left() + 26.0, row.center().y),
                Vec2::splat(18.0),
            ),
            *icon,
            if active { p.primary() } else { fg },
        );
        painter.text(
            Pos2::new(row.left() + 48.0, row.center().y),
            Align2::LEFT_CENTER,
            *label,
            FontId::new(13.5, FontFamily::Proportional),
            fg,
        );
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

/// Selector segmentado Claro / Oscuro con píldora deslizante.
pub fn theme_toggle(ui: &mut Ui, p: &Palette, current: Theme) -> Option<Theme> {
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 46.0), Sense::click());
    let target = if current == Theme::Light { 0.0 } else { 1.0 };
    let f = ui
        .ctx()
        .animate_value_with_time(ui.id().with("theme-segment"), target, MOTION);
    let painter = ui.painter();
    let outer = CornerRadius::same(R_CONTROL);
    painter.rect_filled(rect, outer, p.surface_container_low());

    let inner_w = rect.width() - 8.0;
    let seg_w = inner_w / 2.0;
    let pill = Rect::from_min_size(
        Pos2::new(rect.left() + 4.0 + f * seg_w, rect.top() + 4.0),
        Vec2::new(seg_w, rect.height() - 8.0),
    );
    painter.rect_filled(
        pill,
        CornerRadius::same(R_CONTROL - 4),
        p.primary_container(),
    );

    let segs = [
        (Theme::Light, Icon::Sun, "Claro"),
        (Theme::Dark, Icon::Moon, "Oscuro"),
    ];
    for (i, (theme, icon, label)) in segs.iter().enumerate() {
        let seg = Rect::from_min_size(
            Pos2::new(rect.left() + 4.0 + seg_w * i as f32, rect.top() + 4.0),
            Vec2::new(seg_w, rect.height() - 8.0),
        );
        let active = current == *theme;
        let fg = if active { p.text } else { p.text_muted };
        paint_icon_on(
            painter,
            Rect::from_center_size(
                Pos2::new(seg.left() + 16.0, seg.center().y),
                Vec2::splat(14.0),
            ),
            *icon,
            if active { p.primary() } else { fg },
            if active {
                p.primary_container()
            } else {
                p.surface_container_low()
            },
        );
        painter.text(
            Pos2::new(seg.left() + 29.0, seg.center().y),
            Align2::LEFT_CENTER,
            *label,
            FontId::new(11.5, FontFamily::Proportional),
            fg,
        );
    }

    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            return Some(if pos.x < rect.center().x {
                Theme::Light
            } else {
                Theme::Dark
            });
        }
    }
    None
}

/// Tarjeta de modo de enlace con hover y selección animados.
pub fn mode_card(
    ui: &mut Ui,
    p: &Palette,
    selected: bool,
    title: &str,
    subtitle: &str,
    badge: &str,
) -> Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 88.0), Sense::click());
    let hover = ui
        .ctx()
        .animate_bool_with_time(resp.id, resp.hovered(), MOTION_FAST);
    let active = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("sel"), selected, MOTION);

    let base = mix(p.surface_container_low(), p.surface_container_high(), hover);
    let bg = mix(base, p.primary_container(), active);
    let border = mix(p.outline_variant(), p.primary(), active);
    let radius = CornerRadius::same(R_INSET + 2);
    let painter = ui.painter();
    painter.rect_filled(rect, radius, bg);
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );

    let dot = Pos2::new(rect.left() + 18.0, rect.top() + 23.0);
    painter.circle_stroke(
        dot,
        6.0,
        Stroke::new(
            1.5_f32,
            mix(p.outline(), p.primary(), active.max(hover * 0.4)),
        ),
    );
    if active > 0.02 {
        painter.circle_filled(dot, 3.0 * active, p.primary());
    }
    painter.text(
        Pos2::new(rect.left() + 32.0, rect.top() + 23.0),
        Align2::LEFT_CENTER,
        title,
        FontId::new(13.0, FontFamily::Proportional),
        p.text,
    );
    painter.text(
        Pos2::new(rect.left() + 14.0, rect.top() + 46.0),
        Align2::LEFT_TOP,
        subtitle,
        FontId::new(10.5, FontFamily::Proportional),
        p.text_muted,
    );

    if !badge.is_empty() {
        let galley = painter.layout_no_wrap(
            badge.to_owned(),
            FontId::new(9.5, FontFamily::Proportional),
            p.text_faint,
        );
        let bw = galley.size().x + 14.0;
        let br = Rect::from_min_size(
            Pos2::new(rect.right() - bw - 10.0, rect.bottom() - 26.0),
            Vec2::new(bw, 18.0),
        );
        painter.rect_filled(br, CornerRadius::same(R_CHIP + 2), p.surface_container());
        painter.rect_stroke(
            br,
            CornerRadius::same(R_CHIP + 2),
            Stroke::new(1.0_f32, p.outline_variant()),
            StrokeKind::Inside,
        );
        painter.galley(
            Pos2::new(br.left() + 7.0, br.center().y - galley.size().y / 2.0),
            galley,
            p.text_faint,
        );
    }

    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}
