//! Gráficos dibujados directamente con el painter de egui.
//!
//! Reglas de honestidad visual:
//! - El eje Y siempre se etiqueta con sus valores (nunca se insinúa un cero).
//! - Los huecos reales de datos se dibujan como huecos, no se interpolan.
//! - El hover muestra el valor exacto de la muestra más cercana.

use crate::theme::Palette;
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontFamily, FontId, Pos2, Rect, Response, Sense, Shape,
    Stroke, StrokeKind, Ui, Vec2,
};

const MAX_POINTS: usize = 1100;

/// Hora UTC `HH:MM:SS` a partir de un epoch en segundos.
pub fn clock(epoch: u64) -> String {
    let s = epoch % 86_400;
    format!("{:02}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60)
}

fn decimate(points: &[(u64, f32)], max: usize) -> Vec<(u64, f32)> {
    if points.len() <= max {
        return points.to_vec();
    }
    let stride = (points.len() as f32 / max as f32).ceil() as usize;
    let mut out = Vec::with_capacity(max + 2);
    for (i, p) in points.iter().enumerate() {
        if i % stride == 0 {
            out.push(*p);
        }
    }
    if let Some(last) = points.last() {
        if out.last().map(|p| p.0) != Some(last.0) {
            out.push(*last);
        }
    }
    out
}

/// Relleno degradado bajo una polilínea.
fn fill_under(painter: &egui::Painter, pts: &[Pos2], bottom: f32, color: Color32, strength: f32) {
    if pts.len() < 2 {
        return;
    }
    let top_color = color.gamma_multiply(strength);
    let fade = color.gamma_multiply(0.0);
    let mut mesh = egui::Mesh::default();
    for p in pts {
        mesh.colored_vertex(*p, top_color);
        mesh.colored_vertex(Pos2::new(p.x, bottom), fade);
    }
    for i in 0..pts.len() - 1 {
        let a = (2 * i) as u32;
        mesh.add_triangle(a, a + 1, a + 2);
        mesh.add_triangle(a + 1, a + 3, a + 2);
    }
    painter.add(Shape::from(mesh));
}

fn dot(painter: &egui::Painter, at: Pos2, color: Color32) {
    painter.circle_filled(at, 5.0, color.gamma_multiply(0.25));
    painter.circle_filled(at, 2.6, color);
}

// ---------------------------------------------------------------------------
// Sparkline (sin ejes, para tarjetas KPI)
// ---------------------------------------------------------------------------

pub fn sparkline(ui: &mut Ui, height: f32, p: &Palette, values: &[f32], color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    if rect.width() < 8.0 || rect.height() < 6.0 {
        return;
    }
    let painter = ui.painter();

    if values.len() < 2 {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "sin serie",
            FontId::new(9.5, FontFamily::Proportional),
            p.text_faint.gamma_multiply(0.8),
        );
        return;
    }

    let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
    for v in values {
        lo = lo.min(*v);
        hi = hi.max(*v);
    }
    let span = (hi - lo).max(1e-6);
    let pad = span * 0.18;
    lo -= pad;
    hi += pad;

    let n = values.len();
    let stride = ((n as f32 / (rect.width() / 2.0).max(2.0)).ceil() as usize).max(1);
    let mut pts = Vec::with_capacity(n / stride + 2);
    let mut i = 0;
    while i < n {
        let x = rect.left() + rect.width() * (i as f32 / (n - 1) as f32);
        let y = rect.bottom() - (values[i] - lo) / (hi - lo) * rect.height();
        pts.push(Pos2::new(x, y));
        i += stride;
    }
    if pts.last().map(|p| p.x) != Some(rect.right()) {
        let y = rect.bottom() - (values[n - 1] - lo) / (hi - lo) * rect.height();
        pts.push(Pos2::new(rect.right(), y));
    }

    fill_under(painter, &pts, rect.bottom(), color, 0.32);
    painter.add(Shape::line(pts.clone(), Stroke::new(1.8_f32, color)));
    if let Some(last) = pts.last() {
        painter.circle_filled(*last, 2.4, color);
    }
}

// ---------------------------------------------------------------------------
// Barras de actividad
// ---------------------------------------------------------------------------

/// Mini gráfico de barras para actividad (conteos por intervalo).
pub fn bar_spark(ui: &mut Ui, height: f32, p: &Palette, values: &[f32], color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    if rect.width() < 8.0 || rect.height() < 6.0 {
        return;
    }
    let painter = ui.painter();
    if values.is_empty() {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "sin serie",
            FontId::new(9.5, FontFamily::Proportional),
            p.text_faint.gamma_multiply(0.8),
        );
        return;
    }
    let max = values.iter().copied().fold(0.0_f32, f32::max).max(1.0);
    let n = values.len();
    let gap = (rect.width() / n as f32 * 0.24).clamp(1.0, 3.0);
    let bw = ((rect.width() - gap * (n.saturating_sub(1)) as f32) / n as f32).max(1.0);
    for (i, v) in values.iter().enumerate() {
        let ratio = (v / max).clamp(0.0, 1.0);
        let h = (ratio * rect.height()).max(2.0);
        let x = rect.left() + i as f32 * (bw + gap);
        let bar = Rect::from_min_max(
            Pos2::new(x, rect.bottom() - h),
            Pos2::new(x + bw, rect.bottom()),
        );
        painter.rect_filled(
            bar,
            CornerRadius::same(2),
            color.gamma_multiply(0.30 + 0.65 * ratio),
        );
    }
}

// ---------------------------------------------------------------------------
// Gráfico de tendencia con ejes
// ---------------------------------------------------------------------------

pub struct TrendData<'a> {
    pub points: &'a [(u64, f32)],
    pub color: Color32,
    pub unit: &'a str,
    pub decimals: usize,
    /// Segundos sin datos a partir de los cuales se abre un hueco.
    pub gap_secs: u64,
    pub empty: &'a str,
    /// 0..1: revela la serie de izquierda a derecha (animación de entrada).
    pub reveal: f32,
}

pub fn trend(ui: &mut Ui, height: f32, p: &Palette, d: TrendData<'_>) -> Response {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    if rect.width() < 80.0 {
        return response;
    }
    let painter = ui.painter();
    let plot = Rect::from_min_max(
        Pos2::new(rect.left() + 46.0, rect.top() + 10.0),
        Pos2::new(rect.right() - 12.0, rect.bottom() - 20.0),
    );
    if plot.width() < 20.0 || plot.height() < 20.0 {
        return response;
    }

    let font_tiny = FontId::new(10.0, FontFamily::Proportional);

    if d.points.len() < 2 {
        painter.text(
            plot.center(),
            Align2::CENTER_CENTER,
            d.empty,
            FontId::new(12.0, FontFamily::Proportional),
            p.text_faint,
        );
        return response;
    }

    let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
    for (_, v) in d.points {
        lo = lo.min(*v);
        hi = hi.max(*v);
    }
    if !lo.is_finite() || !hi.is_finite() {
        return response;
    }
    let span = hi - lo;
    let pad = if span.abs() < 1e-6 { 1.0 } else { span * 0.12 };
    lo -= pad;
    hi += pad;

    let t0 = d.points.first().map(|p| p.0).unwrap_or(0);
    let t1 = d.points.last().map(|p| p.0).unwrap_or(t0 + 1);
    let t_span = (t1.saturating_sub(t0)).max(1) as f32;

    // Revelado progresivo: la escala se calcula con la serie completa para que
    // el eje no baile mientras la línea se dibuja de izquierda a derecha.
    let visible = ((d.points.len() as f32) * d.reveal.clamp(0.0, 1.0)).ceil() as usize;
    let shown = &d.points[..visible.min(d.points.len())];

    let y_of = |v: f32| plot.bottom() - (v - lo) / (hi - lo) * plot.height();
    let x_of = |ts: u64| plot.left() + (ts.saturating_sub(t0) as f32 / t_span) * plot.width();

    // Rejilla horizontal + etiquetas del eje Y.
    for k in 0..=2 {
        let frac = k as f32 / 2.0;
        let y = plot.bottom() - frac * plot.height();
        painter.line_segment(
            [Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)],
            Stroke::new(1.0_f32, p.grid),
        );
        let value = lo + (hi - lo) * frac;
        painter.text(
            Pos2::new(plot.left() - 8.0, y),
            Align2::RIGHT_CENTER,
            format!("{:.*}", d.decimals, value),
            font_tiny.clone(),
            p.text_faint,
        );
    }

    // Rejilla vertical.
    for k in 1..=3 {
        let x = plot.left() + plot.width() * (k as f32 / 4.0);
        painter.line_segment(
            [Pos2::new(x, plot.top()), Pos2::new(x, plot.bottom())],
            Stroke::new(1.0_f32, p.grid),
        );
    }

    // Etiquetas de tiempo.
    painter.text(
        Pos2::new(plot.left(), rect.bottom() - 2.0),
        Align2::LEFT_BOTTOM,
        clock(t0),
        font_tiny.clone(),
        p.text_faint,
    );
    painter.text(
        Pos2::new(plot.right(), rect.bottom() - 2.0),
        Align2::RIGHT_BOTTOM,
        clock(t1),
        font_tiny.clone(),
        p.text_faint,
    );

    // Serie decimada y partida en segmentos cuando hay huecos reales.
    if shown.len() < 2 {
        return response;
    }
    let points = decimate(shown, MAX_POINTS);
    let mut segments: Vec<Vec<Pos2>> = Vec::new();
    let mut current: Vec<Pos2> = Vec::new();
    let mut prev_ts: Option<u64> = None;
    for (ts, v) in &points {
        if prev_ts.is_some_and(|prev| ts.saturating_sub(prev) > d.gap_secs) && !current.is_empty() {
            segments.push(std::mem::take(&mut current));
        }
        current.push(Pos2::new(x_of(*ts), y_of(*v)));
        prev_ts = Some(*ts);
    }
    if !current.is_empty() {
        segments.push(current);
    }

    for seg in &segments {
        if seg.len() >= 2 {
            fill_under(painter, seg, plot.bottom(), d.color, 0.17);
            painter.add(Shape::line(seg.clone(), Stroke::new(2.0_f32, d.color)));
        } else if let Some(only) = seg.first() {
            painter.circle_filled(*only, 2.5, d.color);
        }
    }

    if let Some((ts, v)) = points.last() {
        let at = Pos2::new(x_of(*ts), y_of(*v));
        dot(painter, at, d.color);
        // Etiqueta del último valor.
        let txt = format!("{:.*} {}", d.decimals, v, d.unit);
        let galley =
            painter.layout_no_wrap(txt, FontId::new(11.0, FontFamily::Proportional), d.color);
        let chip = Rect::from_min_size(
            Pos2::new(plot.right() - galley.size().x - 18.0, plot.top() + 2.0),
            Vec2::new(galley.size().x + 16.0, galley.size().y + 8.0),
        );
        painter.rect_filled(chip, CornerRadius::same(7), p.card);
        painter.rect_stroke(
            chip,
            CornerRadius::same(7),
            Stroke::new(1.0_f32, d.color.gamma_multiply(0.5)),
            StrokeKind::Inside,
        );
        painter.galley(
            Pos2::new(chip.left() + 8.0, chip.center().y - galley.size().y / 2.0),
            galley,
            d.color,
        );
    }

    // Hover: línea vertical + valor exacto de la muestra más cercana.
    if let Some(pos) = response.hover_pos() {
        if plot.contains(pos) {
            let target = t0 as f32 + (pos.x - plot.left()) / plot.width() * t_span;
            let nearest = points
                .iter()
                .min_by(|a, b| {
                    (a.0 as f32 - target)
                        .abs()
                        .partial_cmp(&(b.0 as f32 - target).abs())
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .copied();
            if let Some((ts, v)) = nearest {
                let at = Pos2::new(x_of(ts), y_of(v));
                painter.line_segment(
                    [Pos2::new(at.x, plot.top()), Pos2::new(at.x, plot.bottom())],
                    Stroke::new(1.0_f32, p.border_strong),
                );
                painter.circle_filled(at, 3.2, d.color);
                painter.circle_stroke(at, 5.5, Stroke::new(1.0_f32, d.color.gamma_multiply(0.55)));

                let txt = format!("{:.*} {}  ·  {}", d.decimals, v, d.unit, clock(ts));
                let galley = painter.layout_no_wrap(
                    txt,
                    FontId::new(11.0, FontFamily::Proportional),
                    p.text,
                );
                let chip = Rect::from_min_size(
                    Pos2::new(plot.left() + 6.0, plot.top() + 2.0),
                    Vec2::new(galley.size().x + 16.0, galley.size().y + 8.0),
                );
                painter.rect_filled(chip, CornerRadius::same(7), p.card);
                painter.rect_stroke(
                    chip,
                    CornerRadius::same(7),
                    Stroke::new(1.0_f32, p.border),
                    StrokeKind::Inside,
                );
                painter.galley(
                    Pos2::new(chip.left() + 8.0, chip.center().y - galley.size().y / 2.0),
                    galley,
                    p.text,
                );
            }
        }
    }

    response
}

// ---------------------------------------------------------------------------
// Anillo de progreso
// ---------------------------------------------------------------------------

/// Anillo tipo gauge con el valor en el centro y una etiqueta inferior.
pub struct RingData<'a> {
    pub fraction: f32,
    pub color: Color32,
    pub value: &'a str,
    pub unit: &'a str,
    pub label: &'a str,
}

pub fn ring(ui: &mut Ui, size: f32, p: &Palette, d: RingData<'_>) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(size, size + 18.0), Sense::hover());
    let painter = ui.painter();
    let center = Pos2::new(rect.center().x, rect.top() + size / 2.0);
    let radius = size / 2.0 - 8.0;
    let thickness = (size * 0.075).clamp(5.0, 10.0);
    let start = 135f32.to_radians();
    let sweep = 270f32.to_radians();
    let steps = 90usize;

    let arc = |frac: f32| -> Vec<Pos2> {
        let n = ((steps as f32) * frac).max(2.0) as usize;
        (0..=n)
            .map(|i| {
                let a = start + sweep * (i as f32 / steps as f32);
                center + Vec2::new(a.cos(), a.sin()) * radius
            })
            .collect()
    };

    painter.add(Shape::line(
        arc(1.0),
        Stroke::new(thickness, p.border_strong),
    ));
    let f = d.fraction.clamp(0.0, 1.0);
    if f > 0.004 {
        painter.add(Shape::line(arc(f), Stroke::new(thickness, d.color)));
        // Punto inicial redondeado.
        if let Some(first) = arc(f).first() {
            painter.circle_filled(*first, thickness / 2.0, d.color);
        }
    }

    painter.text(
        Pos2::new(center.x, center.y - 6.0),
        Align2::CENTER_CENTER,
        d.value,
        FontId::new(size * 0.21, FontFamily::Proportional),
        p.text,
    );
    painter.text(
        Pos2::new(center.x, center.y + size * 0.13),
        Align2::CENTER_CENTER,
        d.unit,
        FontId::new(10.5, FontFamily::Proportional),
        p.text_muted,
    );
    painter.text(
        Pos2::new(rect.center().x, rect.bottom()),
        Align2::CENTER_BOTTOM,
        d.label,
        FontId::new(11.0, FontFamily::Proportional),
        p.text_muted,
    );

    response
}
