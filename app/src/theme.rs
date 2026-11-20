//! Identidad visual de SensorNode RS: paleta, estilos y componentes dibujados.
//!
//! Dos temas (claro/oscuro) comparten la misma estructura de color para que la
//! app se sienta igual en ambos: verde esmeralda como acento, neutros cálidos y
//! una serie de colores por magnitud (temperatura, humedad, gas).

use crate::config::Theme;
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontFamily, FontId, Margin, Pos2, Rect, Response, Sense,
    Shadow, Stroke, StrokeKind, TextStyle, Ui, Vec2,
};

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
}

pub fn palette(theme: Theme) -> Palette {
    match theme {
        Theme::Dark => Palette {
            dark: true,
            bg: Color32::from_rgb(0x0A, 0x10, 0x0E),
            bg_alt: Color32::from_rgb(0x0D, 0x15, 0x13),
            card: Color32::from_rgb(0x12, 0x1B, 0x18),
            card_alt: Color32::from_rgb(0x0F, 0x18, 0x15),
            border: Color32::from_rgb(0x1F, 0x2B, 0x27),
            border_strong: Color32::from_rgb(0x2C, 0x3B, 0x35),
            hover: Color32::from_rgb(0x17, 0x22, 0x1E),
            text: Color32::from_rgb(0xE8, 0xF0, 0xEC),
            text_muted: Color32::from_rgb(0x93, 0xA6, 0x9E),
            text_faint: Color32::from_rgb(0x66, 0x77, 0x6F),
            accent: Color32::from_rgb(0x4F, 0xD1, 0xA5),
            accent_soft: Color32::from_rgb(0x16, 0x33, 0x2B),
            accent_text: Color32::from_rgb(0x05, 0x20, 0x1A),
            temp: Color32::from_rgb(0xF0, 0xA4, 0x6B),
            hum: Color32::from_rgb(0x6F, 0xB8, 0xE8),
            gas: Color32::from_rgb(0xB7, 0x9B, 0xF0),
            ok: Color32::from_rgb(0x4F, 0xD1, 0xA5),
            warn: Color32::from_rgb(0xE5, 0xB5, 0x67),
            danger: Color32::from_rgb(0xE5, 0x76, 0x6C),
            grid: Color32::from_rgb(0x1B, 0x27, 0x23),
        },
        Theme::Light => Palette {
            dark: false,
            bg: Color32::from_rgb(0xF4, 0xF6, 0xF3),
            bg_alt: Color32::from_rgb(0xEE, 0xF1, 0xED),
            card: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            card_alt: Color32::from_rgb(0xF7, 0xF9, 0xF6),
            border: Color32::from_rgb(0xE2, 0xE7, 0xE1),
            border_strong: Color32::from_rgb(0xCF, 0xD8, 0xD0),
            hover: Color32::from_rgb(0xE9, 0xEE, 0xE9),
            text: Color32::from_rgb(0x14, 0x20, 0x1A),
            text_muted: Color32::from_rgb(0x5C, 0x6B, 0x62),
            text_faint: Color32::from_rgb(0x8B, 0x97, 0x8F),
            accent: Color32::from_rgb(0x0F, 0x7A, 0x63),
            accent_soft: Color32::from_rgb(0xDC, 0xEF, 0xE8),
            accent_text: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            temp: Color32::from_rgb(0xB4, 0x5F, 0x2C),
            hum: Color32::from_rgb(0x2A, 0x63, 0x8F),
            gas: Color32::from_rgb(0x6E, 0x50, 0x99),
            ok: Color32::from_rgb(0x1B, 0x7A, 0x50),
            warn: Color32::from_rgb(0x9C, 0x66, 0x14),
            danger: Color32::from_rgb(0xA8, 0x3A, 0x32),
            grid: Color32::from_rgb(0xEC, 0xEF, 0xEA),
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
            FontId::new(20.0, FontFamily::Proportional),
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

    style.spacing.item_spacing = Vec2::new(10.0, 10.0);
    style.spacing.button_padding = Vec2::new(12.0, 7.0);
    style.spacing.interact_size.y = 30.0;
    style.spacing.menu_margin = Margin::same(6);
    style.animation_time = 0.12;

    let mut v = if p.dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    v.dark_mode = p.dark;
    v.panel_fill = p.bg;
    v.window_fill = p.card;
    v.extreme_bg_color = if p.dark {
        Color32::from_rgb(0x08, 0x0D, 0x0B)
    } else {
        Color32::from_rgb(0xFF, 0xFF, 0xFF)
    };
    v.text_edit_bg_color = Some(v.extreme_bg_color);
    v.code_bg_color = p.card_alt;
    v.faint_bg_color = p.card_alt;
    v.weak_text_color = Some(p.text_muted);
    v.window_stroke = Stroke::new(1.0_f32, p.border);
    v.window_corner_radius = CornerRadius::same(12);
    v.menu_corner_radius = CornerRadius::same(10);
    v.selection = egui::style::Selection {
        bg_fill: p.accent_soft,
        stroke: Stroke::new(1.0_f32, p.accent),
    };
    v.hyperlink_color = p.accent;
    v.warn_fg_color = p.warn;
    v.error_fg_color = p.danger;
    v.striped = true;
    v.slider_trailing_fill = true;
    v.window_shadow = Shadow {
        offset: [0, 10],
        blur: 28,
        spread: 0,
        color: Color32::from_black_alpha(if p.dark { 90 } else { 22 }),
    };
    v.popup_shadow = Shadow {
        offset: [0, 4],
        blur: 16,
        spread: 0,
        color: Color32::from_black_alpha(if p.dark { 110 } else { 30 }),
    };

    let radius = CornerRadius::same(8);
    v.widgets.noninteractive = egui::style::WidgetVisuals {
        bg_fill: p.card_alt,
        weak_bg_fill: p.card_alt,
        bg_stroke: Stroke::new(1.0_f32, p.border),
        fg_stroke: Stroke::new(1.0_f32, p.text),
        corner_radius: radius,
        expansion: 0.0,
    };
    v.widgets.inactive = egui::style::WidgetVisuals {
        bg_fill: p.card_alt,
        weak_bg_fill: p.card_alt,
        bg_stroke: Stroke::new(1.0_f32, p.border),
        fg_stroke: Stroke::new(1.0_f32, p.text),
        corner_radius: radius,
        expansion: 0.0,
    };
    v.widgets.hovered = egui::style::WidgetVisuals {
        bg_fill: p.hover,
        weak_bg_fill: p.hover,
        bg_stroke: Stroke::new(1.0_f32, p.border_strong),
        fg_stroke: Stroke::new(1.0_f32, p.text),
        corner_radius: radius,
        expansion: 0.0,
    };
    v.widgets.active = egui::style::WidgetVisuals {
        bg_fill: p.accent_soft,
        weak_bg_fill: p.accent_soft,
        bg_stroke: Stroke::new(1.0_f32, p.accent),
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

pub fn card(p: &Palette) -> egui::Frame {
    egui::Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(16))
        .shadow(Shadow {
            offset: [0, 1],
            blur: 3,
            spread: 0,
            color: Color32::from_black_alpha(if p.dark { 40 } else { 10 }),
        })
}

pub fn inset(p: &Palette) -> egui::Frame {
    egui::Frame::new()
        .fill(p.card_alt)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(12))
}

/// Etiqueta pequeña en mayúsculas que titula una sección.
pub fn overline(ui: &mut Ui, p: &Palette, text: &str) {
    ui.label(
        egui::RichText::new(text.to_uppercase())
            .size(9.5)
            .color(p.text_faint),
    );
}

// ---------------------------------------------------------------------------
// Botones y chips
// ---------------------------------------------------------------------------

pub fn primary_button(ui: &mut Ui, p: &Palette, text: &str) -> Response {
    ui.add(
        egui::Button::new(egui::RichText::new(text).size(13.0).color(p.accent_text))
            .fill(p.accent)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(9))
            .min_size(Vec2::new(0.0, 32.0)),
    )
}

pub fn ghost_button(ui: &mut Ui, p: &Palette, text: &str) -> Response {
    ui.add(
        egui::Button::new(egui::RichText::new(text).size(13.0).color(p.text))
            .fill(p.card)
            .stroke(Stroke::new(1.0_f32, p.border))
            .corner_radius(CornerRadius::same(9))
            .min_size(Vec2::new(0.0, 32.0)),
    )
}

pub fn danger_button(ui: &mut Ui, p: &Palette, text: &str) -> Response {
    ui.add(
        egui::Button::new(egui::RichText::new(text).size(13.0).color(p.danger))
            .fill(p.card)
            .stroke(Stroke::new(1.0_f32, p.border))
            .corner_radius(CornerRadius::same(9))
            .min_size(Vec2::new(0.0, 32.0)),
    )
}

/// Botón tipo píldora para el selector de métrica del gráfico.
pub fn chip(ui: &mut Ui, p: &Palette, selected: bool, dot: Color32, text: &str) -> Response {
    let font = FontId::new(12.0, FontFamily::Proportional);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, p.text);
    let w = galley.size().x + 34.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 28.0), Sense::click());
    let painter = ui.painter();
    let (bg, border, fg) = if selected {
        (dot.gamma_multiply(0.18), dot, p.text)
    } else if resp.hovered() {
        (p.hover, p.border_strong, p.text)
    } else {
        (p.card_alt, p.border, p.text_muted)
    };
    painter.rect_filled(rect, CornerRadius::same(14), bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(14),
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );
    painter.circle_filled(Pos2::new(rect.left() + 13.0, rect.center().y), 3.5, dot);
    painter.galley(
        Pos2::new(rect.left() + 22.0, rect.center().y - galley.size().y / 2.0),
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
    let extra = if dot.is_some() { 14.0 } else { 0.0 };
    let w = galley.size().x + 20.0 + extra;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 24.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(12), p.card_alt);
    painter.rect_stroke(
        rect,
        CornerRadius::same(12),
        Stroke::new(1.0_f32, p.border),
        StrokeKind::Inside,
    );
    let mut x = rect.left() + 10.0;
    if let Some(c) = dot {
        painter.circle_filled(Pos2::new(x + 3.0, rect.center().y), 3.5, c);
        x += 14.0;
    }
    painter.galley(
        Pos2::new(x, rect.center().y - galley.size().y / 2.0),
        galley,
        p.text,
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

/// Elemento de navegación de la barra lateral.
pub fn nav_item(ui: &mut Ui, p: &Palette, selected: bool, icon: Icon, label: &str) -> Response {
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 38.0), Sense::click());
    let painter = ui.painter();

    if selected {
        painter.rect_filled(rect, CornerRadius::same(9), p.accent_soft);
        painter.rect_filled(
            Rect::from_min_size(
                Pos2::new(rect.left() + 4.0, rect.center().y - 8.0),
                Vec2::new(3.0, 16.0),
            ),
            CornerRadius::same(2),
            p.accent,
        );
    } else if resp.hovered() {
        painter.rect_filled(rect, CornerRadius::same(9), p.hover);
    }

    let icon_color = if selected { p.accent } else { p.text_muted };
    paint_icon(
        painter,
        Rect::from_center_size(
            Pos2::new(rect.left() + 23.0, rect.center().y),
            Vec2::splat(16.0),
        ),
        icon,
        icon_color,
    );
    let color = if selected { p.text } else { p.text_muted };
    painter.text(
        Pos2::new(rect.left() + 42.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::new(13.0, FontFamily::Proportional),
        color,
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// Selector segmentado Claro / Oscuro. Devuelve el tema elegido al hacer clic.
pub fn theme_toggle(ui: &mut Ui, p: &Palette, current: Theme) -> Option<Theme> {
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 32.0), Sense::click());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(9), p.card);
    painter.rect_stroke(
        rect,
        CornerRadius::same(9),
        Stroke::new(1.0_f32, p.border),
        StrokeKind::Inside,
    );

    let half = rect.width() / 2.0;
    let segs = [
        (Theme::Light, Icon::Sun, "Claro"),
        (Theme::Dark, Icon::Moon, "Oscuro"),
    ];
    for (i, (theme, icon, label)) in segs.iter().enumerate() {
        let seg = Rect::from_min_size(
            Pos2::new(rect.left() + half * i as f32 + 3.0, rect.top() + 3.0),
            Vec2::new(half - 6.0, rect.height() - 6.0),
        );
        let active = current == *theme;
        if active {
            painter.rect_filled(seg, CornerRadius::same(7), p.accent);
        }
        let fg = if active { p.accent_text } else { p.text_muted };
        paint_icon_on(
            painter,
            Rect::from_center_size(
                Pos2::new(seg.left() + 16.0, seg.center().y),
                Vec2::splat(13.0),
            ),
            *icon,
            fg,
            if active { p.accent } else { p.card },
        );
        painter.text(
            Pos2::new(seg.left() + 28.0, seg.center().y),
            Align2::LEFT_CENTER,
            *label,
            FontId::new(11.0, FontFamily::Proportional),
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
