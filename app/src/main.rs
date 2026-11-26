mod api;
mod ble;
mod charts;
mod config;
mod link;
mod sensors;
mod serial;
mod theme;

use api::ApiLink;
use ble::BleLink;
use charts::{bar_spark, ring, sparkline, trend, RingData, TrendData};
use config::{Config, LinkMode, Server, Theme, MAX_INTERVAL_MS, MIN_INTERVAL_MS};
use eframe::egui::{
    self, Align, Color32, CornerRadius, Frame, Layout, Margin, RichText, Sense, Stroke, Vec2,
};
use link::Link;
use sensors::{Channel, Family as SensorFamily, SensorKind, Support};
use serial::{Event, SerialLink};
use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::Receiver;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use theme::{Icon, Palette};

const MAX_READINGS: usize = 5000;

#[derive(PartialEq, Eq, Clone, Copy)]
enum Tab {
    Dashboard,
    Config,
    Link,
    Servers,
    Data,
}

impl Tab {
    fn title(self) -> &'static str {
        match self {
            Tab::Dashboard => "Panel de control",
            Tab::Config => "Configuración",
            Tab::Link => "Enlace",
            Tab::Servers => "Servidores",
            Tab::Data => "Datos",
        }
    }

    fn subtitle(self) -> &'static str {
        match self {
            Tab::Dashboard => "Telemetría ambiental y de gas en tiempo real",
            Tab::Config => "Pines, muestreo y envío de configuración al ESP32",
            Tab::Link => "Cable, Bluetooth LE o Wi-Fi",
            Tab::Servers => "Destinos de telemetría y prueba de conectividad",
            Tab::Data => "Historial de muestras y exportación",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Tab::Dashboard => Icon::Dashboard,
            Tab::Config => Icon::Sliders,
            Tab::Link => Icon::Link,
            Tab::Servers => Icon::Servers,
            Tab::Data => Icon::Table,
        }
    }

    fn index(self) -> usize {
        match self {
            Tab::Dashboard => 0,
            Tab::Config => 1,
            Tab::Link => 2,
            Tab::Servers => 3,
            Tab::Data => 4,
        }
    }
}

#[derive(PartialEq, Eq, Clone, Copy)]
enum Metric {
    Temp,
    Hum,
    Gas,
}

impl Metric {
    fn title(self) -> &'static str {
        match self {
            Metric::Temp => "Temperatura",
            Metric::Hum => "Humedad",
            Metric::Gas => "Gas MQ (A0)",
        }
    }
}

/// Estado de un sensor del inventario frente al firmware actual.
#[derive(PartialEq, Eq, Clone, Copy)]
enum SensorStatus {
    Active,
    Disabled,
    Fault,
    Standby,
    NeedsFirmware,
}

impl SensorStatus {
    fn label(self) -> &'static str {
        match self {
            SensorStatus::Active => "Activo",
            SensorStatus::Disabled => "Desactivado",
            SensorStatus::Fault => "Falla",
            SensorStatus::Standby => "En espera",
            SensorStatus::NeedsFirmware => "Requiere firmware",
        }
    }

    fn color(self, p: &Palette) -> Color32 {
        match self {
            SensorStatus::Active => p.ok,
            SensorStatus::Disabled => p.text_faint,
            SensorStatus::Fault => p.danger,
            SensorStatus::Standby => p.text_muted,
            SensorStatus::NeedsFirmware => p.warn,
        }
    }
}

/// Acción que puede disparar una tarjeta del inventario.
#[derive(Clone, Copy)]
enum SensorAction {
    Remove,
    Toggle,
}

#[derive(Clone)]
struct Sample {
    ts: u64,
    t: Option<f32>,
    h: Option<f32>,
    mq_a0: Option<u16>,
    mq_do: Option<u8>,
    dht_ok: Option<bool>,
}

struct App {
    cfg: Config,
    tab: Tab,
    ports: Vec<String>,
    link: Option<Link>,
    status: String,
    log: VecDeque<String>,
    readings: VecDeque<Sample>,
    notice: Option<String>,
    probes: Receiver<(usize, String)>,
    probe_tx: std::sync::mpsc::Sender<(usize, String)>,
    probe_result: Option<(usize, String)>,
    applied_theme: Option<Theme>,
    metric: Metric,
    log_open: bool,
    started: u64,
    /// Pestaña y tiempos para la transición de entrada del contenido.
    last_tab: Tab,
    page_started: f64,
    /// Métrica y tiempo para el revelado del gráfico.
    chart_metric: Metric,
    chart_started: f64,
    /// Catálogo de sensores: visibilidad, búsqueda y filtro de familia.
    sensor_modal: bool,
    sensor_query: String,
    sensor_family: Option<SensorFamily>,
    /// Fuerza el catálogo al inicio la primera vez que se abre.
    sensor_scroll_top: bool,
    /// Texturas PNG de los sensores, cargadas una vez al arrancar.
    sensor_textures: HashMap<SensorKind, egui::TextureHandle>,
    /// Intentos de maximizar al abrir (Wayland ignora el primer frame).
    maximize_attempts: u8,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let (cfg, notice) = Config::load();
        let (probe_tx, probes) = std::sync::mpsc::channel();
        let ports = serial::available_ports();
        let sensor_textures = sensors::load_textures(&cc.egui_ctx);
        Self {
            cfg,
            tab: Tab::Dashboard,
            ports,
            link: None,
            status: "Desconectado".into(),
            log: VecDeque::new(),
            readings: VecDeque::new(),
            notice,
            probes,
            probe_tx,
            probe_result: None,
            applied_theme: None,
            metric: Metric::Temp,
            log_open: true,
            started: now_secs(),
            last_tab: Tab::Dashboard,
            page_started: -1.0,
            chart_metric: Metric::Temp,
            chart_started: -1.0,
            sensor_modal: false,
            sensor_query: String::new(),
            sensor_family: None,
            sensor_scroll_top: false,
            sensor_textures,
            maximize_attempts: 0,
        }
    }

    fn palette(&self) -> Palette {
        theme::palette(self.cfg.theme)
    }

    fn push_log(&mut self, msg: impl Into<String>) {
        self.log.push_back(msg.into());
        while self.log.len() > 300 {
            self.log.pop_front();
        }
    }

    fn set_status(&mut self, s: impl Into<String>) {
        self.status = s.into();
    }

    fn connect(&mut self) -> Result<(), String> {
        if let Some(old) = self.link.take() {
            old.close();
        }
        self.set_status("Conectando…");

        let link = match self.cfg.link {
            LinkMode::Cable => {
                let port = self.cfg.serial_port.trim().to_string();
                if port.is_empty() {
                    return Err("Selecciona un puerto serie".into());
                }
                let l = SerialLink::open(&port, self.cfg.baud)?;
                self.push_log(format!("Conectado a {port} @ {}", self.cfg.baud));
                Link::Serial(l)
            }
            LinkMode::Ble => {
                let l = BleLink::open(&self.cfg.ble_name)?;
                self.push_log(format!("Buscando BLE «{}»…", self.cfg.ble_name));
                Link::Ble(l)
            }
            LinkMode::Wifi => {
                let interval =
                    Duration::from_millis((self.cfg.sample_interval_ms as u64).max(2000));
                let l = ApiLink::open(&self.cfg.server_url, interval)?;
                self.push_log(format!("Consultando la API {}", self.cfg.server_url));
                Link::Api(l)
            }
        };
        self.link = Some(link);
        Ok(())
    }

    fn disconnect(&mut self) {
        if let Some(link) = self.link.take() {
            let label = link.label();
            link.close();
            self.push_log(format!("Desconectado de {label}"));
        }
        self.set_status("Desconectado");
    }

    fn poll_link(&mut self) {
        let Some(link) = &self.link else { return };
        let events = link.poll();
        let mut closed: Option<String> = None;
        for ev in events {
            match ev {
                Event::Opened(label) => {
                    self.set_status(format!("Conectado — {label}"));
                    self.push_log(format!("Enlace abierto: {label}"));
                }
                Event::Line(l) => self.push_log(format!("< {l}")),
                Event::Reading(r) => {
                    self.readings.push_back(Sample {
                        ts: r.ts.unwrap_or_else(now_secs),
                        t: r.t,
                        h: r.h,
                        mq_a0: r
                            .mq_a0
                            .map(|v| v.round().clamp(0.0, u16::MAX as f32) as u16),
                        mq_do: r.mq_do,
                        dht_ok: r.dht_ok,
                    });
                    while self.readings.len() > MAX_READINGS {
                        self.readings.pop_front();
                    }
                }
                Event::Closed(reason) => closed = Some(reason),
            }
        }
        if let Some(reason) = closed {
            self.link = None;
            self.set_status("Desconectado");
            self.push_log(format!("Enlace cerrado: {reason}"));
        }
    }

    fn has_write_link(&self) -> bool {
        self.link
            .as_ref()
            .map(|link| link.writable())
            .unwrap_or(false)
    }

    fn send_payload(&mut self, payload: &str, shown: &str, ok: &str) {
        match self.link.as_ref() {
            Some(link) if link.writable() => match link.send(payload) {
                Ok(()) => {
                    self.push_log(format!("> {shown}"));
                    self.notice = Some(ok.into());
                }
                Err(e) => self.notice = Some(format!("No se pudo enviar: {e}")),
            },
            Some(_) => {
                self.notice =
                    Some("El enlace Wi-Fi es de solo lectura: configura por Cable o BLE".into());
            }
            None => self.notice = Some("Conecta primero un enlace Cable o BLE".into()),
        }
    }

    fn send_config(&mut self) {
        let payload = self.cfg.to_device_payload();
        self.send_payload(&payload, &payload, "Configuración enviada al dispositivo");
    }

    fn send_wifi_config(&mut self) {
        let payload = self.cfg.to_wifi_payload();
        let shown = redact_wifi_pass(&payload);
        self.send_payload(
            &payload,
            &shown,
            "Configuración Wi-Fi enviada al dispositivo",
        );
    }

    fn send_ble_config(&mut self) {
        let payload = self.cfg.to_ble_payload();
        self.send_payload(
            &payload,
            &payload,
            "Configuración BLE enviada al dispositivo",
        );
    }

    fn probe_api(&mut self) {
        let url = self.cfg.server_url.clone();
        let result = serial::probe_server(&url, Duration::from_millis(900)).unwrap_or_else(|e| e);
        self.notice = Some(format!("API {url}: {result}"));
    }

    fn save_csv(&mut self) {
        let path = dirs::document_dir()
            .unwrap_or_else(|| std::path::PathBuf::from("."))
            .join("sensornode-datos.csv");
        let mut out = String::from("epoch,temperatura_c,humedad_pct,mq_a0,mq_do\n");
        for s in &self.readings {
            out.push_str(&format!(
                "{},{},{},{},{}\n",
                s.ts,
                s.t.map(|v| format!("{v:.2}")).unwrap_or_default(),
                s.h.map(|v| format!("{v:.2}")).unwrap_or_default(),
                s.mq_a0.map(|v| v.to_string()).unwrap_or_default(),
                s.mq_do.map(|v| v.to_string()).unwrap_or_default(),
            ));
        }
        match std::fs::write(&path, out) {
            Ok(()) => self.notice = Some(format!("CSV guardado en {}", path.display())),
            Err(e) => self.notice = Some(format!("No se pudo escribir CSV: {e}")),
        }
    }

    fn probe(&mut self, idx: usize) {
        let Some(server) = self.cfg.servers.get(idx).cloned() else {
            return;
        };
        let tx = self.probe_tx.clone();
        std::thread::spawn(move || {
            let res =
                serial::probe_server(&server.url, Duration::from_millis(900)).unwrap_or_else(|e| e);
            let _ = tx.send((idx, res));
        });
    }

    fn set_theme(&mut self, theme: Theme) {
        if self.cfg.theme != theme {
            self.cfg.theme = theme;
            if let Err(e) = self.cfg.save() {
                self.notice = Some(e);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Shell de la aplicación
// ---------------------------------------------------------------------------

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.maximize_attempts < 30 {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
            self.maximize_attempts += 1;
        }
        if self.applied_theme != Some(self.cfg.theme) {
            theme::apply(ctx, self.cfg.theme);
            self.applied_theme = Some(self.cfg.theme);
        }

        self.poll_link();
        while let Ok(res) = self.probes.try_recv() {
            self.probe_result = Some(res);
        }
        if self.link.is_some() {
            // Refresco periódico mientras hay enlace activo.
            ctx.request_repaint_after(Duration::from_millis(150));
        }

        let now = ctx.input(|i| i.time);
        if self.page_started < 0.0 {
            self.page_started = now;
        }
        if self.last_tab != self.tab {
            self.last_tab = self.tab;
            self.page_started = now;
        }
        let progress = (((now - self.page_started) / 0.30) as f32).clamp(0.0, 1.0);
        let page = 1.0 - (1.0 - progress).powi(3);
        if progress < 1.0 {
            ctx.request_repaint();
        }

        let p = self.palette();
        self.top_bar(ctx, p);
        self.log_panel(ctx, p);
        self.sidebar(ctx, p);

        egui::CentralPanel::default()
            .frame(Frame::new().fill(p.surface()).inner_margin(Margin {
                left: 20,
                right: 20,
                top: 16,
                bottom: 16,
            }))
            .show(ctx, |ui| {
                // Transición de vista: fundido + desplazamiento de 8 px.
                let avail = ui.available_width();
                let max_w = match self.tab {
                    Tab::Dashboard => 1560.0,
                    _ => 1120.0,
                };
                let width = avail.min(max_w);
                let pad = ((avail - width) / 2.0).max(0.0);
                ui.horizontal_top(|ui| {
                    if pad > 0.5 {
                        ui.add_space(pad);
                    }
                    ui.vertical(|ui| {
                        ui.set_width(width);
                        ui.set_opacity(page);
                        ui.add_space((1.0 - page) * 8.0);
                        self.view_body(ui, p);
                    });
                });
            });

        self.sensor_modal(ctx, p);
    }
}

impl App {
    /// Cuerpo de la vista activa (separado para aplicar el ancho máximo).
    fn view_body(&mut self, ui: &mut egui::Ui, p: Palette) {
        match self.tab {
            Tab::Dashboard => self.ui_dashboard(ui, p),
            Tab::Config => self.ui_config(ui, p),
            Tab::Link => self.ui_link(ui, p),
            Tab::Servers => self.ui_servers(ui, p),
            Tab::Data => self.ui_data(ui, p),
        }
    }
}

impl App {
    fn top_bar(&mut self, ctx: &egui::Context, p: Palette) {
        egui::TopBottomPanel::top("barra")
            .frame(Frame::new().fill(p.bg).inner_margin(Margin {
                left: 20,
                right: 20,
                top: 12,
                bottom: 0,
            }))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(self.tab.title())
                                .size(23.0)
                                .strong()
                                .color(p.text),
                        );
                        ui.label(
                            RichText::new(self.tab.subtitle())
                                .size(12.0)
                                .color(p.text_muted),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if self.link.is_some()
                            && theme::ghost_button(ui, &p, "Desconectar").clicked()
                        {
                            self.disconnect();
                        }
                        theme::pill(ui, &p, &format!("{} muestras", self.readings.len()), None);
                        let (text, dot) = if self.link.is_some() {
                            let pulse =
                                0.55 + 0.45 * ((ui.input(|i| i.time) * 2.4).sin() as f32).abs();
                            ("Enlace activo".to_string(), p.ok.gamma_multiply(pulse))
                        } else {
                            ("Sin enlace".to_string(), p.text_faint)
                        };
                        theme::pill(ui, &p, &text, Some(dot));
                    });
                });
                ui.add_space(10.0);
                ui.painter().hline(
                    ui.max_rect().x_range(),
                    ui.max_rect().bottom(),
                    Stroke::new(1.0_f32, p.border),
                );
            });
    }

    fn log_panel(&mut self, ctx: &egui::Context, p: Palette) {
        let open = ctx.animate_bool_with_time(
            egui::Id::new("registro-abierto"),
            self.log_open,
            theme::MOTION,
        );
        egui::TopBottomPanel::bottom("estado")
            .frame(Frame::new().fill(p.bg_alt).inner_margin(Margin {
                left: 20,
                right: 20,
                top: 2,
                bottom: 8,
            }))
            .show(ctx, |ui| {
                ui.spacing_mut().interact_size.y = 24.0;
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.painter().hline(
                    ui.max_rect().x_range(),
                    ui.max_rect().top(),
                    Stroke::new(1.0_f32, p.border),
                );
                ui.horizontal(|ui| {
                    theme::overline(ui, &p, "Registro");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let label = if self.log_open { "Ocultar" } else { "Mostrar" };
                        if theme::link_button(ui, &p, label).clicked() {
                            self.log_open = !self.log_open;
                        }
                        ui.label(
                            RichText::new(format!("{} líneas", self.log.len()))
                                .size(10.0)
                                .color(p.text_faint),
                        );
                        if let Some(n) = &self.notice {
                            ui.label(RichText::new(n).size(10.5).color(p.accent));
                        }
                    });
                });
                if open > 0.01 {
                    // Pocas líneas: se dibujan sin ScrollArea para que el panel
                    // se ajuste al contenido. Con muchas, se fija y se ancla abajo.
                    if self.log.len() <= 6 {
                        if self.log.is_empty() {
                            ui.label(
                                RichText::new("Sin actividad todavía.")
                                    .size(10.5)
                                    .color(p.text_faint),
                            );
                        }
                        for line in &self.log {
                            ui.label(
                                RichText::new(line)
                                    .monospace()
                                    .size(10.5)
                                    .color(p.text_muted),
                            );
                        }
                    } else {
                        egui::ScrollArea::vertical()
                            .max_height(58.0 * open)
                            .auto_shrink([false, true])
                            .stick_to_bottom(true)
                            .show(ui, |ui| {
                                for line in &self.log {
                                    ui.label(
                                        RichText::new(line)
                                            .monospace()
                                            .size(10.5)
                                            .color(p.text_muted),
                                    );
                                }
                            });
                    }
                    ui.add_space(4.0);
                } else {
                    ui.add_space(2.0);
                }
            });
    }

    fn sidebar(&mut self, ctx: &egui::Context, p: Palette) {
        egui::SidePanel::left("menu")
            .resizable(false)
            .exact_width(232.0)
            .frame(Frame::new().fill(p.bg_alt).inner_margin(Margin {
                left: 14,
                right: 14,
                top: 18,
                bottom: 14,
            }))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
                    ui.painter()
                        .rect_filled(rect, CornerRadius::same(18), p.primary_container());
                    theme::paint_brand(ui.painter(), rect, p.primary());
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("SensorNode")
                                .size(16.5)
                                .strong()
                                .color(p.text),
                        );
                        ui.label(
                            RichText::new("RS · Unidad sensorial")
                                .size(10.0)
                                .color(p.text_muted),
                        );
                    });
                });

                ui.add_space(22.0);
                theme::overline(ui, &p, "Navegación");
                ui.add_space(8.0);

                let tabs = [
                    Tab::Dashboard,
                    Tab::Config,
                    Tab::Link,
                    Tab::Servers,
                    Tab::Data,
                ];
                let items = [
                    (Tab::Dashboard.icon(), "Panel"),
                    (Tab::Config.icon(), "Configuración"),
                    (Tab::Link.icon(), "Enlace"),
                    (Tab::Servers.icon(), "Servidores"),
                    (Tab::Data.icon(), "Datos"),
                ];
                if let Some(i) = theme::nav_list(ui, &p, self.tab.index(), &items) {
                    self.tab = tabs[i];
                }

                // Empuja el pie al fondo sin superponerlo a la navegación cuando
                // la ventana es muy baja (p. ej. mosaico de un WM).
                ui.add_space((ui.available_height() - 198.0).max(6.0));
                theme::overline(ui, &p, "Apariencia");
                ui.add_space(6.0);
                if let Some(t) = theme::theme_toggle(ui, &p, self.cfg.theme) {
                    self.set_theme(t);
                }
                ui.add_space(10.0);
                if theme::wide_ghost_button(ui, &p, "Guardar en el PC").clicked() {
                    self.notice = Some(match self.cfg.save() {
                        Ok(path) => format!("Guardado en {}", path.display()),
                        Err(e) => e,
                    });
                }
                ui.add_space(8.0);
                ui.label(
                    RichText::new(concat!("v", env!("CARGO_PKG_VERSION"), " · MIT"))
                        .size(9.5)
                        .color(p.text_faint),
                );
            });
    }
}

// ---------------------------------------------------------------------------
// Panel de control
// ---------------------------------------------------------------------------

impl App {
    fn ui_dashboard(&mut self, ui: &mut egui::Ui, p: Palette) {
        let temps: Vec<(u64, f32)> = self
            .readings
            .iter()
            .filter_map(|s| s.t.map(|v| (s.ts, v)))
            .collect();
        let hums: Vec<(u64, f32)> = self
            .readings
            .iter()
            .filter_map(|s| s.h.map(|v| (s.ts, v)))
            .collect();
        let gas: Vec<(u64, f32)> = self
            .readings
            .iter()
            .filter_map(|s| s.mq_a0.map(|v| (s.ts, v as f32)))
            .collect();

        egui::ScrollArea::vertical()
            .id_salt("panel-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("Resumen de la sesión")
                                .size(17.0)
                                .strong()
                                .color(p.text),
                        );
                        ui.label(
                            RichText::new(format!(
                                "Inicio {} UTC · {} lecturas almacenadas",
                                charts::clock(self.started),
                                self.readings.len()
                            ))
                            .size(11.0)
                            .color(p.text_muted),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if theme::primary_button(ui, &p, "Exportar CSV").clicked() {
                            self.save_csv();
                        }
                    });
                });
                ui.add_space(10.0);

                self.sensors_overview(ui, &p, &temps, &hums, &gas);
                ui.add_space(12.0);

                self.kpi_row(ui, &p, &temps, &hums, &gas);
                ui.add_space(12.0);

                let total = ui.available_width();
                if total >= 780.0 {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        let right_w = (total * 0.34).clamp(270.0, 360.0);
                        let left_w = (total - right_w - 12.0).max(320.0);
                        ui.vertical(|ui| {
                            ui.set_width(left_w);
                            self.trend_card(ui, &p, &temps, &hums, &gas);
                        });
                        ui.add_space(12.0);
                        ui.vertical(|ui| {
                            ui.set_width(right_w);
                            self.now_card(ui, &p, &temps, &hums);
                        });
                    });
                } else {
                    self.trend_card(ui, &p, &temps, &hums, &gas);
                    ui.add_space(12.0);
                    self.now_card(ui, &p, &temps, &hums);
                }

                ui.add_space(12.0);
                self.recent_card(ui, &p);
                ui.add_space(6.0);
            });
    }

    fn kpi_row(
        &self,
        ui: &mut egui::Ui,
        p: &Palette,
        temps: &[(u64, f32)],
        hums: &[(u64, f32)],
        gas: &[(u64, f32)],
    ) {
        let temp_last = temps.last().map(|(_, v)| *v);
        let hum_last = hums.last().map(|(_, v)| *v);
        let gas_last = gas.last().map(|(_, v)| *v);

        let temp_spark: Vec<f32> = temps
            .iter()
            .rev()
            .take(140)
            .rev()
            .map(|(_, v)| *v)
            .collect();
        let hum_spark: Vec<f32> = hums.iter().rev().take(140).rev().map(|(_, v)| *v).collect();
        let gas_spark: Vec<f32> = gas.iter().rev().take(140).rev().map(|(_, v)| *v).collect();

        let temp_foot = match stats(temps) {
            Some((min, _, max)) => format!("mín {min:.1} · máx {max:.1} °C"),
            None => "Sin datos válidos del DHT22".to_string(),
        };
        let hum_foot = match stats(hums) {
            Some((min, _, max)) => format!("mín {min:.1} · máx {max:.1} %"),
            None => "Sin datos válidos del DHT22".to_string(),
        };
        let gas_foot = match gas.last() {
            Some(_) => {
                let do_txt = match self.readings.back().and_then(|s| s.mq_do) {
                    Some(1) => "DO alto",
                    Some(0) => "DO bajo",
                    _ => "DO —",
                };
                format!(
                    "{do_txt} · {:.0} ADC de pico",
                    stats(gas).map(|s| s.2).unwrap_or(0.0)
                )
            }
            None => "Sin datos del sensor MQ".to_string(),
        };

        let elapsed = now_secs().saturating_sub(self.started).max(1);
        let rate = self.readings.len() as f32 / elapsed as f32 * 60.0;
        let activity =
            activity_buckets(&self.readings.iter().map(|s| s.ts).collect::<Vec<_>>(), 28);
        let samples_foot = if self.readings.is_empty() {
            format!(
                "Intervalo configurado {:.1} s",
                self.cfg.sample_interval_ms as f32 / 1000.0
            )
        } else {
            format!(
                "{rate:.0} muestras/min · intervalo {:.1} s",
                self.cfg.sample_interval_ms as f32 / 1000.0
            )
        };

        // Cifras animadas: cada muestra nueva interpola el valor en lugar de
        // saltar. `animate_value_with_time` arranca en 0 y llega al objetivo.
        let temp_txt = temp_last
            .map(|v| {
                let a = ui.ctx().animate_value_with_time(
                    egui::Id::new("kpi-temp"),
                    v,
                    theme::MOTION_SLOW,
                );
                format!("{a:.1}")
            })
            .unwrap_or_else(|| "—".into());
        let hum_txt = hum_last
            .map(|v| {
                let a = ui.ctx().animate_value_with_time(
                    egui::Id::new("kpi-hum"),
                    v,
                    theme::MOTION_SLOW,
                );
                format!("{a:.1}")
            })
            .unwrap_or_else(|| "—".into());
        let gas_txt = gas_last
            .map(|v| {
                let a = ui.ctx().animate_value_with_time(
                    egui::Id::new("kpi-gas"),
                    v,
                    theme::MOTION_SLOW,
                );
                format!("{a:.0}")
            })
            .unwrap_or_else(|| "—".into());
        let count_txt = format!(
            "{:.0}",
            ui.ctx().animate_value_with_time(
                egui::Id::new("kpi-count"),
                self.readings.len() as f32,
                theme::MOTION_SLOW
            )
        );

        let two_rows = ui.available_width() < 860.0;
        if !two_rows {
            ui.columns(4, |cols| {
                kpi_card(
                    &mut cols[0],
                    p,
                    Kpi {
                        title: "Temperatura",
                        value: &temp_txt,
                        unit: "°C",
                        accent: p.temp,
                        spark: &temp_spark,
                        bars: false,
                        footnote: &temp_foot,
                    },
                );
                kpi_card(
                    &mut cols[1],
                    p,
                    Kpi {
                        title: "Humedad",
                        value: &hum_txt,
                        unit: "%",
                        accent: p.hum,
                        spark: &hum_spark,
                        bars: false,
                        footnote: &hum_foot,
                    },
                );
                kpi_card(
                    &mut cols[2],
                    p,
                    Kpi {
                        title: "Gas MQ · A0",
                        value: &gas_txt,
                        unit: "ADC",
                        accent: p.gas,
                        spark: &gas_spark,
                        bars: false,
                        footnote: &gas_foot,
                    },
                );
                kpi_card(
                    &mut cols[3],
                    p,
                    Kpi {
                        title: "Muestras",
                        value: &count_txt,
                        unit: "lecturas",
                        accent: p.accent,
                        spark: &activity,
                        bars: true,
                        footnote: &samples_foot,
                    },
                );
            });
        } else {
            ui.columns(2, |cols| {
                kpi_card(
                    &mut cols[0],
                    p,
                    Kpi {
                        title: "Temperatura",
                        value: &temp_txt,
                        unit: "°C",
                        accent: p.temp,
                        spark: &temp_spark,
                        bars: false,
                        footnote: &temp_foot,
                    },
                );
                kpi_card(
                    &mut cols[1],
                    p,
                    Kpi {
                        title: "Humedad",
                        value: &hum_txt,
                        unit: "%",
                        accent: p.hum,
                        spark: &hum_spark,
                        bars: false,
                        footnote: &hum_foot,
                    },
                );
            });
            ui.add_space(10.0);
            ui.columns(2, |cols| {
                kpi_card(
                    &mut cols[0],
                    p,
                    Kpi {
                        title: "Gas MQ · A0",
                        value: &gas_txt,
                        unit: "ADC",
                        accent: p.gas,
                        spark: &gas_spark,
                        bars: false,
                        footnote: &gas_foot,
                    },
                );
                kpi_card(
                    &mut cols[1],
                    p,
                    Kpi {
                        title: "Muestras",
                        value: &count_txt,
                        unit: "lecturas",
                        accent: p.accent,
                        spark: &activity,
                        bars: true,
                        footnote: &samples_foot,
                    },
                );
            });
        }
    }

    fn trend_card(
        &mut self,
        ui: &mut egui::Ui,
        p: &Palette,
        temps: &[(u64, f32)],
        hums: &[(u64, f32)],
        gas: &[(u64, f32)],
    ) {
        let (series, color, unit, decimals) = match self.metric {
            Metric::Temp => (temps, p.temp, "°C", 1),
            Metric::Hum => (hums, p.hum, "%", 1),
            Metric::Gas => (gas, p.gas, "ADC", 0),
        };

        // Al cambiar de métrica, la línea se redibuja de izquierda a derecha.
        let now = ui.ctx().input(|i| i.time);
        if self.chart_started < 0.0 {
            self.chart_started = now;
        }
        if self.chart_metric != self.metric {
            self.chart_metric = self.metric;
            self.chart_started = now;
        }
        let progress = (((now - self.chart_started) / 0.55) as f32).clamp(0.0, 1.0);
        let reveal = 1.0 - (1.0 - progress).powi(3);
        if progress < 1.0 {
            ui.ctx().request_repaint();
        }

        theme::card(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Tendencia").size(17.0).strong().color(p.text));
                    ui.label(
                        RichText::new(format!(
                            "{} · {} muestras válidas",
                            self.metric.title(),
                            series.len()
                        ))
                        .size(11.0)
                        .color(p.text_muted),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if theme::chip(ui, p, self.metric == Metric::Gas, p.gas, "Gas").clicked() {
                        self.metric = Metric::Gas;
                    }
                    if theme::chip(ui, p, self.metric == Metric::Hum, p.hum, "Humedad").clicked() {
                        self.metric = Metric::Hum;
                    }
                    if theme::chip(ui, p, self.metric == Metric::Temp, p.temp, "Temp.").clicked() {
                        self.metric = Metric::Temp;
                    }
                });
            });
            ui.add_space(8.0);

            let gap = (self.cfg.sample_interval_ms as u64 / 1000 * 3).max(15);
            trend(
                ui,
                248.0,
                p,
                TrendData {
                    points: series,
                    color,
                    unit,
                    decimals,
                    gap_secs: gap,
                    empty: "Sin muestras todavía. Conecta el ESP32 para ver la tendencia.",
                    reveal,
                },
            );

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(6.0);
            match stats(series) {
                Some((min, avg, max)) => {
                    ui.horizontal(|ui| {
                        for (label, value) in [("Mínimo", min), ("Media", avg), ("Máximo", max)] {
                            ui.vertical(|ui| {
                                theme::overline(ui, p, label);
                                ui.label(
                                    RichText::new(format!("{value:.*} {unit}", decimals))
                                        .size(13.0)
                                        .color(p.text),
                                );
                            });
                            ui.add_space(20.0);
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new("Eje Y con escala automática")
                                    .size(9.5)
                                    .color(p.text_faint),
                            );
                        });
                    });
                }
                None => {
                    ui.label(
                        RichText::new("Sin estadísticas: no hay datos válidos para esta métrica.")
                            .size(11.0)
                            .color(p.text_faint),
                    );
                }
            }
        });
    }

    fn now_card(&self, ui: &mut egui::Ui, p: &Palette, temps: &[(u64, f32)], hums: &[(u64, f32)]) {
        let temp_last = temps.last().map(|(_, v)| *v);
        let hum_last = hums.last().map(|(_, v)| *v);
        let last_sample = self.readings.back();

        theme::card(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new("Ahora").size(17.0).strong().color(p.text));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (label, color) = if self.link.is_some() {
                        let pulse = 0.55 + 0.45 * ((ui.input(|i| i.time) * 2.4).sin() as f32).abs();
                        ("Enlace activo", p.ok.gamma_multiply(pulse))
                    } else {
                        ("Sin enlace", p.text_faint)
                    };
                    theme::pill(ui, p, label, Some(color));
                });
            });
            ui.add_space(10.0);

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let avail = ui.available_width();
                let size = ((avail - 8.0) / 2.0).clamp(78.0, 124.0);
                let pad = ((avail - size * 2.0 - 8.0) / 2.0).max(0.0);
                ui.add_space(pad);
                let temp_anim = temp_last.map(|v| {
                    ui.ctx().animate_value_with_time(
                        egui::Id::new("ring-temp"),
                        v,
                        theme::MOTION_SLOW,
                    )
                });
                let tf = temp_anim
                    .map(|v| ((v + 10.0) / 55.0).clamp(0.0, 1.0))
                    .unwrap_or(0.0);
                let temp_val = temp_anim
                    .map(|v| format!("{v:.1}"))
                    .unwrap_or_else(|| "—".into());
                ring(
                    ui,
                    size,
                    p,
                    RingData {
                        fraction: tf,
                        color: p.temp,
                        value: &temp_val,
                        unit: "°C",
                        label: "Temperatura",
                    },
                );
                let hum_anim = hum_last.map(|v| {
                    ui.ctx().animate_value_with_time(
                        egui::Id::new("ring-hum"),
                        v,
                        theme::MOTION_SLOW,
                    )
                });
                let hf = hum_anim.map(|v| (v / 100.0).clamp(0.0, 1.0)).unwrap_or(0.0);
                let hum_val = hum_anim
                    .map(|v| format!("{v:.1}"))
                    .unwrap_or_else(|| "—".into());
                ring(
                    ui,
                    size,
                    p,
                    RingData {
                        fraction: hf,
                        color: p.hum,
                        value: &hum_val,
                        unit: "%",
                        label: "Humedad",
                    },
                );
            });

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(4.0);

            let (do_text, do_color) = match last_sample.and_then(|s| s.mq_do) {
                Some(1) => ("ALTO · sobre umbral".to_string(), p.warn),
                Some(0) => ("BAJO".to_string(), p.ok),
                _ => ("—".to_string(), p.text_faint),
            };
            self.info_row(ui, p, "MQ DO", &do_text, do_color);
            self.info_row(
                ui,
                p,
                "Intervalo",
                &format!("{:.1} s", self.cfg.sample_interval_ms as f32 / 1000.0),
                p.text,
            );
            self.info_row(
                ui,
                p,
                "Última lectura",
                &last_sample
                    .map(|s| format!("{} UTC", charts::clock(s.ts)))
                    .unwrap_or_else(|| "—".to_string()),
                p.text,
            );
            self.info_row(
                ui,
                p,
                "Enlace",
                if self.link.is_some() {
                    &self.status
                } else {
                    "Desconectado"
                },
                if self.link.is_some() {
                    p.ok
                } else {
                    p.text_muted
                },
            );
        });
    }

    fn info_row(&self, ui: &mut egui::Ui, p: &Palette, label: &str, value: &str, color: Color32) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(label).size(11.5).color(p.text_muted));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(value).size(11.5).color(color));
            });
        });
    }

    fn recent_card(&mut self, ui: &mut egui::Ui, p: &Palette) {
        theme::card(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Últimas muestras")
                        .size(17.0)
                        .strong()
                        .color(p.text),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if theme::text_button(ui, p, "Ver todo").clicked() {
                        self.tab = Tab::Data;
                    }
                });
            });
            ui.add_space(8.0);
            if self.readings.is_empty() {
                ui.label(
                    RichText::new("Todavía no se ha recibido ninguna muestra.")
                        .size(11.5)
                        .color(p.text_faint),
                );
                return;
            }
            egui::Grid::new("ultimas")
                .num_columns(5)
                .spacing([20.0, 5.0])
                .striped(true)
                .show(ui, |ui| {
                    for h in ["Hora UTC", "Temp. °C", "Humedad %", "MQ A0", "MQ DO"] {
                        ui.label(RichText::new(h).size(10.0).color(p.text_muted));
                    }
                    ui.end_row();
                    for s in self.readings.iter().rev().take(6) {
                        ui.label(
                            RichText::new(charts::clock(s.ts))
                                .monospace()
                                .size(11.0)
                                .color(p.text_muted),
                        );
                        ui.label(
                            RichText::new(fmt_opt(s.t, 1))
                                .monospace()
                                .size(11.0)
                                .color(p.text),
                        );
                        ui.label(
                            RichText::new(fmt_opt(s.h, 1))
                                .monospace()
                                .size(11.0)
                                .color(p.text),
                        );
                        ui.label(
                            RichText::new(
                                s.mq_a0.map(|v| v.to_string()).unwrap_or_else(|| "—".into()),
                            )
                            .monospace()
                            .size(11.0)
                            .color(p.text),
                        );
                        ui.label(
                            RichText::new(
                                s.mq_do.map(|v| v.to_string()).unwrap_or_else(|| "—".into()),
                            )
                            .monospace()
                            .size(11.0)
                            .color(p.text),
                        );
                        ui.end_row();
                    }
                });
        });
    }
}

// ---------------------------------------------------------------------------
// Configuración
// ---------------------------------------------------------------------------

impl App {
    fn ui_config(&mut self, ui: &mut egui::Ui, p: Palette) {
        egui::ScrollArea::vertical()
            .id_salt("config-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                self.sensors_config_card(ui, &p);
                ui.add_space(12.0);
                ui.columns(2, |cols| {
                    let p1 = p;
                    theme::card(&p1).show(&mut cols[0], |ui| {
                        ui.set_width(ui.available_width());
                        ui.set_min_height(206.0);
                        ui.label(RichText::new("Pines GPIO").size(17.0).strong().color(p1.text));
                        ui.label(
                            RichText::new("Deben coincidir con el cableado del firmware.")
                                .size(10.5)
                                .color(p1.text_muted),
                        );
                        ui.add_space(10.0);
                        field(ui, &p1, "DHT22 · DATA", |ui| {
                            ui.add_sized(
                                [92.0, 26.0],
                                egui::DragValue::new(&mut self.cfg.dht22_pin)
                                    .range(0..=39)
                                    .speed(0.1),
                            );
                        });
                        field(ui, &p1, "MQ · A0 (analógico)", |ui| {
                            ui.add_sized(
                                [92.0, 26.0],
                                egui::DragValue::new(&mut self.cfg.mq_a0_pin)
                                    .range(0..=39)
                                    .speed(0.1),
                            );
                        });
                        field(ui, &p1, "MQ · DO (digital)", |ui| {
                            ui.add_sized(
                                [92.0, 26.0],
                                egui::DragValue::new(&mut self.cfg.mq_do_pin)
                                    .range(0..=39)
                                    .speed(0.1),
                            );
                        });
                        ui.add_space(6.0);
                        theme::inset(&p1).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                RichText::new("ADC1 en GPIO32–39 es obligatorio para MQ en modo analógico.")
                                    .size(10.0)
                                    .color(p1.text_muted),
                            );
                        });
                    });

                    let p2 = p;
                    theme::card(&p2).show(&mut cols[1], |ui| {
                        ui.set_width(ui.available_width());
                        ui.set_min_height(206.0);
                        ui.label(
                            RichText::new("Muestreo").size(17.0).strong().color(p2.text),
                        );
                        ui.label(
                            RichText::new("Intervalo entre lecturas del ESP32.")
                                .size(10.5)
                                .color(p2.text_muted),
                        );
                        ui.add_space(10.0);
                        field(ui, &p2, "Intervalo", |ui| {
                            ui.add_sized(
                                [104.0, 26.0],
                                egui::DragValue::new(&mut self.cfg.sample_interval_ms)
                                    .range(MIN_INTERVAL_MS..=MAX_INTERVAL_MS)
                                    .speed(50.0)
                                    .suffix(" ms"),
                            );
                        });
                        field(ui, &p2, "Equivale a", |ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{:.1} s · {:.0}/min",
                                    self.cfg.sample_interval_ms as f32 / 1000.0,
                                    60_000.0 / self.cfg.sample_interval_ms.max(1) as f32
                                ))
                                .size(11.5)
                                .color(p2.text_muted),
                            );
                        });
                        let writable = self.has_write_link();
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            ui.add_enabled_ui(writable, |ui| {
                                if theme::primary_button(ui, &p2, "Enviar al ESP32").clicked() {
                                    self.send_config();
                                }
                            });
                            if theme::tonal_button(ui, &p2, "Ver JSON").clicked() {
                                self.notice = Some(self.cfg.to_device_payload());
                            }
                        });
                        if !writable {
                            ui.label(
                                RichText::new("Conecta Cable o BLE para enviar al ESP32.")
                                    .size(10.0)
                                    .color(p2.warn),
                            );
                        } else {
                            ui.label(
                                RichText::new(
                                    "«Guardar en el PC» solo guarda aquí; para aplicarlo en el ESP32 usa «Enviar al ESP32».",
                                )
                                .size(10.0)
                                .color(p2.text_muted),
                            );
                        }
                    });
                });

                ui.add_space(12.0);
                theme::card(&p).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new("Notas de cableado").size(17.0).strong().color(p.text));
                    ui.add_space(6.0);
                    for note in [
                        "DHT22 necesita pull-up de 4.7 kΩ a 3V3.",
                        "Si el módulo MQ se alimenta a 5 V, A0 debe pasar por un divisor antes de GPIO34.",
                        "Los sensores MQ requieren 24–48 h de burn-in antes de calibrar.",
                    ] {
                        ui.label(RichText::new(format!("•  {note}")).size(11.0).color(p.text_muted));
                    }
                });
                ui.add_space(6.0);
            });
    }
}

// ---------------------------------------------------------------------------
// Sensores: inventario, catálogo e ilustraciones
// ---------------------------------------------------------------------------

impl App {
    /// Estado de un sensor frente al firmware actual.
    fn sensor_status(&self, kind: SensorKind) -> SensorStatus {
        if self.cfg.is_disabled(kind) {
            return SensorStatus::Disabled;
        }
        if kind.support() == Support::NeedsFirmware {
            return SensorStatus::NeedsFirmware;
        }
        match kind.channel() {
            Some(channel) if self.cfg.active_channel(channel) == Some(kind) => {
                if self.channel_fault(kind) {
                    SensorStatus::Fault
                } else {
                    SensorStatus::Active
                }
            }
            Some(_) => SensorStatus::Standby,
            None => SensorStatus::NeedsFirmware,
        }
    }

    /// ¿La última muestra del canal llegó sin dato válido?
    fn channel_fault(&self, kind: SensorKind) -> bool {
        let Some(last) = self.readings.back() else {
            return false;
        };
        match kind.channel() {
            Some(Channel::Climate) => match last.dht_ok {
                Some(ok) => !ok,
                None => last.t.is_none() || last.h.is_none(),
            },
            Some(Channel::Gas) => last.mq_a0.is_none(),
            None => false,
        }
    }

    fn sensors_config_card(&mut self, ui: &mut egui::Ui, p: &Palette) {
        theme::card(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Sensores")
                            .size(17.0)
                            .strong()
                            .color(p.text),
                    );
                    ui.label(
                        RichText::new(
                            "Inventario de sensores conectados al ESP32, con su imagen y estado.",
                        )
                        .size(10.5)
                        .color(p.text_muted),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if theme::primary_button(ui, p, "Agregar sensor").clicked() {
                        self.sensor_modal = true;
                        self.sensor_query.clear();
                        self.sensor_scroll_top = true;
                    }
                });
            });
            ui.add_space(10.0);

            if self.cfg.sensors.is_empty() {
                theme::inset(p).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(
                            "Sin sensores declarados. Usa «Agregar sensor» para abrir el catálogo.",
                        )
                        .size(11.0)
                        .color(p.text_muted),
                    );
                });
            } else {
                let entries = self.cfg.sensors.clone();
                let gap = 12.0;
                let cols = if ui.available_width() >= 760.0 { 2 } else { 1 };
                let card_w =
                    ((ui.available_width() - gap * (cols - 1) as f32) / cols as f32).max(240.0);
                let mut pending = None;
                egui::Grid::new("sensores-config")
                    .num_columns(cols)
                    .spacing([gap, gap])
                    .show(ui, |ui| {
                        for (i, kind) in entries.iter().copied().enumerate() {
                            let status = self.sensor_status(kind);
                            let pins = self.cfg.sensor_pins(kind);
                            let disabled = self.cfg.is_disabled(kind);
                            let texture = self.sensor_textures.get(&kind);
                            if let Some(action) = sensor_config_tile(
                                ui, p, kind, status, &pins, disabled, texture, card_w,
                            ) {
                                pending = Some((kind, action));
                            }
                            if (i + 1) % cols == 0 {
                                ui.end_row();
                            }
                        }
                        if entries.len() % cols != 0 {
                            ui.end_row();
                        }
                    });
                if let Some((kind, action)) = pending {
                    let message = match action {
                        SensorAction::Remove => {
                            self.cfg.remove_sensor(kind);
                            format!("{} retirado del inventario", kind.name())
                        }
                        SensorAction::Toggle => {
                            self.cfg.toggle_sensor(kind);
                            if self.cfg.is_disabled(kind) {
                                format!("{} desactivado", kind.name())
                            } else {
                                format!("{} activado", kind.name())
                            }
                        }
                    };
                    match self.cfg.save() {
                        Ok(_) => self.notice = Some(message),
                        Err(e) => self.notice = Some(e),
                    }
                }
            }

            let missing_climate = self.cfg.active_channel(Channel::Climate).is_none();
            let missing_gas = self.cfg.active_channel(Channel::Gas).is_none();
            if missing_climate || missing_gas {
                ui.add_space(8.0);
                theme::inset(p).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let mut text = String::from("Aviso: ");
                    if missing_climate {
                        text.push_str("no hay un DHT22 activo; ");
                    }
                    if missing_gas {
                        text.push_str("no hay un MQ activo; ");
                    }
                    text.push_str(
                        "el firmware sigue leyendo los pines de «Pines GPIO» hasta que cambies sensors.cpp.",
                    );
                    ui.label(RichText::new(text).size(10.0).color(p.warn));
                });
            }
        });
    }

    fn sensors_overview(
        &mut self,
        ui: &mut egui::Ui,
        p: &Palette,
        temps: &[(u64, f32)],
        hums: &[(u64, f32)],
        gas: &[(u64, f32)],
    ) {
        theme::card(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Sensores conectados")
                            .size(17.0)
                            .strong()
                            .color(p.text),
                    );
                    ui.label(
                        RichText::new(
                            "Imagen, tipo y última lectura de cada sensor del inventario.",
                        )
                        .size(10.5)
                        .color(p.text_muted),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if theme::text_button(ui, p, "Administrar").clicked() {
                        self.tab = Tab::Config;
                    }
                });
            });
            ui.add_space(10.0);

            if self.cfg.sensors.is_empty() {
                ui.label(
                    RichText::new("No hay sensores en el inventario.")
                        .size(11.0)
                        .color(p.text_faint),
                );
                return;
            }

            let entries = self.cfg.sensors.clone();
            let gap = 12.0;
            let width = ui.available_width();
            let cols = if width >= 1080.0 {
                3
            } else if width >= 720.0 {
                2
            } else {
                1
            };
            let card_w = ((width - gap * (cols - 1) as f32) / cols as f32).max(220.0);
            egui::Grid::new("sensores-overview")
                .num_columns(cols)
                .spacing([gap, gap])
                .show(ui, |ui| {
                    for (i, kind) in entries.iter().copied().enumerate() {
                        let status = self.sensor_status(kind);
                        let value = self.sensor_value(kind, temps, hums, gas);
                        let pins = self.cfg.sensor_pins(kind);
                        let texture = self.sensor_textures.get(&kind);
                        sensor_overview_tile(
                            ui, p, kind, status, &pins, &value, texture, card_w,
                        );
                        if (i + 1) % cols == 0 {
                            ui.end_row();
                        }
                    }
                    if entries.len() % cols != 0 {
                        ui.end_row();
                    }
                });
        });
    }

    fn sensor_value(
        &self,
        kind: SensorKind,
        temps: &[(u64, f32)],
        hums: &[(u64, f32)],
        gas: &[(u64, f32)],
    ) -> String {
        match self.sensor_status(kind) {
            SensorStatus::Disabled => return "Desactivado por el usuario".into(),
            SensorStatus::Fault => {
                return match kind.channel() {
                    Some(Channel::Climate) => "Falla: el DHT22 no respondió".into(),
                    Some(Channel::Gas) => "Falla: sin lectura del MQ".into(),
                    None => "Falla de lectura".into(),
                }
            }
            SensorStatus::NeedsFirmware => return "No leído por el firmware actual".into(),
            SensorStatus::Standby => return "En espera (un sensor por canal)".into(),
            SensorStatus::Active => {}
        }
        match kind.channel() {
            Some(Channel::Climate) => {
                let t = temps.last().map(|(_, v)| *v);
                let h = hums.last().map(|(_, v)| *v);
                match (t, h) {
                    (Some(t), Some(h)) => format!("{t:.1} °C · {h:.1} %"),
                    (Some(t), None) => format!("{t:.1} °C"),
                    (None, Some(h)) => format!("{h:.1} %"),
                    (None, None) => "Sin lectura".into(),
                }
            }
            Some(Channel::Gas) => match gas.last() {
                Some((_, v)) => {
                    let do_txt = match self.readings.back().and_then(|s| s.mq_do) {
                        Some(1) => "DO alto",
                        Some(0) => "DO bajo",
                        _ => "DO —",
                    };
                    format!("{v:.0} ADC · {do_txt}")
                }
                None => "Sin lectura".into(),
            },
            None => "—".into(),
        }
    }

    fn sensor_modal(&mut self, ctx: &egui::Context, p: Palette) {
        if !self.sensor_modal {
            return;
        }

        let panel_w = (ctx.screen_rect().width() - 96.0).clamp(300.0, 980.0);
        let mut close = false;
        let mut add = None;

        let response = egui::Modal::new(egui::Id::new("catalogo-sensores"))
            .frame(theme::card(&p))
            .show(ctx, |ui| {
                ui.set_width(panel_w);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("Agregar sensor")
                                .size(20.0)
                                .strong()
                                .color(p.text),
                        );
                        ui.label(
                            RichText::new(
                                "Compatible con ESP32 · elige una tarjeta para sumarla al inventario.",
                            )
                            .size(11.0)
                            .color(p.text_muted),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if theme::ghost_button(ui, &p, "Cerrar").clicked() {
                            close = true;
                        }
                    });
                });
                ui.add_space(10.0);

                ui.add(
                    egui::TextEdit::singleline(&mut self.sensor_query)
                        .desired_width(panel_w)
                        .hint_text("Buscar por nombre, gas, interfaz…"),
                );
                ui.add_space(8.0);

                ui.horizontal_wrapped(|ui| {
                    let filters = [
                        (None, "Todos", p.primary()),
                        (Some(SensorFamily::Climate), "Clima", p.hum),
                        (Some(SensorFamily::Gas), "Gas", p.gas),
                        (Some(SensorFamily::Other), "Otros", p.warn),
                    ];
                    for (id, label, dot) in filters {
                        if theme::chip(ui, &p, self.sensor_family == id, dot, label).clicked() {
                            self.sensor_family = id;
                        }
                    }
                });
                ui.add_space(8.0);

                let filtered: Vec<SensorKind> = SensorKind::ALL
                    .iter()
                    .copied()
                    .filter(|k| self.sensor_family.map_or(true, |f| k.family() == f))
                    .filter(|k| k.matches(&self.sensor_query))
                    .collect();

                if filtered.is_empty() {
                    theme::inset(&p).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            RichText::new("Ningún sensor coincide con la búsqueda.")
                                .size(11.0)
                                .color(p.text_muted),
                        );
                    });
                    return;
                }

                let cols = if panel_w >= 900.0 {
                    3
                } else if panel_w >= 560.0 {
                    2
                } else {
                    1
                };
                let gap = 12.0;
                let card_w = ((panel_w - gap * (cols - 1) as f32) / cols as f32).max(240.0);
                let max_list_h = (ctx.screen_rect().height() - 300.0).clamp(200.0, 560.0);
                let mut scroll = egui::ScrollArea::vertical()
                    .id_salt("catalogo-scroll")
                    .max_height(max_list_h)
                    .auto_shrink([false, true]);
                if self.sensor_scroll_top {
                    scroll = scroll.vertical_scroll_offset(0.0);
                    self.sensor_scroll_top = false;
                }
                scroll.show(ui, |ui| {
                        egui::Grid::new("catalogo-grid")
                            .num_columns(cols)
                            .spacing([gap, gap])
                            .show(ui, |ui| {
                                for (i, kind) in filtered.iter().copied().enumerate() {
                                    let owned = self.cfg.has_sensor(kind);
                                    let texture = self.sensor_textures.get(&kind);
                                    if sensor_catalog_card(ui, &p, kind, owned, texture, card_w) {
                                        add = Some(kind);
                                    }
                                    if (i + 1) % cols == 0 {
                                        ui.end_row();
                                    }
                                }
                                if filtered.len() % cols != 0 {
                                    ui.end_row();
                                }
                            });
                    });
            });

        if close || response.backdrop_response.clicked() {
            self.sensor_modal = false;
        }
        if let Some(kind) = add {
            if self.cfg.add_sensor(kind) {
                match self.cfg.save() {
                    Ok(_) => self.notice = Some(format!("{} agregado al inventario", kind.name())),
                    Err(e) => self.notice = Some(e),
                }
            }
        }
    }
}

fn sensor_config_tile(
    ui: &mut egui::Ui,
    p: &Palette,
    kind: SensorKind,
    status: SensorStatus,
    pins: &str,
    disabled: bool,
    texture: Option<&egui::TextureHandle>,
    card_w: f32,
) -> Option<SensorAction> {
    let mut action = None;
    egui::Frame::new()
        .fill(p.surface_container_low())
        .stroke(Stroke::new(
            1.0_f32,
            theme::mix(p.outline_variant(), p.surface_container_low(), 0.2),
        ))
        .corner_radius(CornerRadius::same(theme::R_CHIP))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_width((card_w - 24.0).max(180.0));
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(62.0), Sense::hover());
                    sensors::paint_sensor(ui, rect, kind, texture, p);
                    ui.add_space(10.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(kind.title()).size(14.5).strong().color(p.text));
                        ui.label(
                            RichText::new(format!("Modelo {} · {}", kind.name(), kind.interface()))
                                .size(9.5)
                                .color(p.text_muted),
                        );
                        ui.add_space(3.0);
                        ui.label(RichText::new(kind.measures()).size(10.0).color(p.text_faint));
                    });
                });
                ui.add_space(6.0);
                ui.label(RichText::new(format!("Pines · {pins}")).size(10.5).color(p.text));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    theme::pill(ui, p, status.label(), Some(status.color(p)));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if theme::text_button(ui, p, "Quitar").clicked() {
                            action = Some(SensorAction::Remove);
                        }
                        let toggle = if disabled { "Activar" } else { "Desactivar" };
                        if theme::text_button(ui, p, toggle).clicked() {
                            action = Some(SensorAction::Toggle);
                        }
                    });
                });
                if kind.support() == Support::NeedsFirmware {
                    ui.label(
                        RichText::new("El firmware aún no lo lee")
                            .size(9.5)
                            .color(p.warn),
                    );
                }
            });
        });
    action
}

fn sensor_overview_tile(
    ui: &mut egui::Ui,
    p: &Palette,
    kind: SensorKind,
    status: SensorStatus,
    pins: &str,
    value: &str,
    texture: Option<&egui::TextureHandle>,
    card_w: f32,
) {
    egui::Frame::new()
        .fill(p.surface_container_low())
        .stroke(Stroke::new(
            1.0_f32,
            theme::mix(p.outline_variant(), p.surface_container_low(), 0.2),
        ))
        .corner_radius(CornerRadius::same(theme::R_CHIP))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_width((card_w - 24.0).max(190.0));
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(72.0), Sense::hover());
                    sensors::paint_sensor(ui, rect, kind, texture, p);
                    ui.add_space(10.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(kind.title()).size(15.0).strong().color(p.text));
                        ui.label(
                            RichText::new(format!("Modelo {}", kind.name()))
                                .size(10.0)
                                .color(p.text_muted),
                        );
                        ui.label(
                            RichText::new(format!(
                                "{} · {}",
                                kind.family().label(),
                                kind.interface()
                            ))
                            .size(9.5)
                            .color(p.text_faint),
                        );
                        ui.add_space(3.0);
                        theme::pill(ui, p, status.label(), Some(status.color(p)));
                    });
                });
                ui.add_space(6.0);
                theme::overline(ui, p, "Pines");
                ui.label(RichText::new(pins).size(10.5).color(p.text));
                ui.add_space(3.0);
                theme::overline(ui, p, "Última lectura");
                ui.label(RichText::new(value).size(11.5).color(p.text));
                ui.add_space(3.0);
                theme::overline(ui, p, "Notas de cableado");
                ui.label(RichText::new(kind.note()).size(9.5).color(p.text_faint));
            });
        });
}

fn sensor_catalog_card(
    ui: &mut egui::Ui,
    p: &Palette,
    kind: SensorKind,
    owned: bool,
    texture: Option<&egui::TextureHandle>,
    card_w: f32,
) -> bool {
    let mut add = false;
    egui::Frame::new()
        .fill(p.surface_container_low())
        .stroke(Stroke::new(
            1.0_f32,
            theme::mix(p.outline_variant(), p.surface_container_low(), 0.2),
        ))
        .corner_radius(CornerRadius::same(theme::R_CHIP))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_width((card_w - 24.0).max(200.0));
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(64.0), Sense::hover());
                    sensors::paint_sensor(ui, rect, kind, texture, p);
                    ui.add_space(10.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(kind.title()).size(14.5).strong().color(p.text));
                        ui.label(
                            RichText::new(format!(
                                "Modelo {} · {} · {}",
                                kind.name(),
                                kind.interface(),
                                kind.supply()
                            ))
                            .size(9.5)
                            .color(p.text_muted),
                        );
                        ui.label(RichText::new(kind.measures()).size(10.0).color(p.text_faint));
                    });
                });
                ui.add_space(5.0);
                ui.label(RichText::new(kind.note()).size(9.5).color(p.text_faint));
                ui.add_space(7.0);
                ui.horizontal(|ui| {
                    let color = match kind.support() {
                        Support::Active => p.ok,
                        Support::NeedsFirmware => p.warn,
                    };
                    theme::pill(ui, p, kind.support().label(), Some(color));
                    if owned {
                        theme::pill(ui, p, "Agregado", Some(p.ok));
                    } else if theme::tonal_button(ui, p, "Agregar").clicked() {
                        add = true;
                    }
                });
            });
        });
    add
}

// ---------------------------------------------------------------------------
// Enlace
// ---------------------------------------------------------------------------

impl App {
    fn ui_link(&mut self, ui: &mut egui::Ui, p: Palette) {
        egui::ScrollArea::vertical()
            .id_salt("link-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                theme::card(&p).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new("Modo de enlace")
                            .size(17.0)
                            .strong()
                            .color(p.text),
                    );
                    ui.label(
                        RichText::new("Tres enlaces: cable serie, Bluetooth LE y Wi-Fi (API HTTP).")
                            .size(10.5)
                            .color(p.text_muted),
                    );
                    ui.add_space(10.0);
                    ui.columns(3, |cols| {
                        if theme::mode_card(
                            &mut cols[0],
                            &p,
                            self.cfg.link == LinkMode::Cable,
                            "Cable (USB)",
                            "Enlace serie directo",
                            "Disponible",
                        )
                        .clicked()
                        {
                            self.cfg.link = LinkMode::Cable;
                        }
                        if theme::mode_card(
                            &mut cols[1],
                            &p,
                            self.cfg.link == LinkMode::Ble,
                            "Bluetooth LE",
                            "GATT sobre ESP32",
                            "Disponible",
                        )
                        .clicked()
                        {
                            self.cfg.link = LinkMode::Ble;
                        }
                        if theme::mode_card(
                            &mut cols[2],
                            &p,
                            self.cfg.link == LinkMode::Wifi,
                            "Wi-Fi",
                            "HTTP al servidor",
                            "API",
                        )
                        .clicked()
                        {
                            self.cfg.link = LinkMode::Wifi;
                        }
                    });
                });

                ui.add_space(12.0);
                theme::card(&p).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    match self.cfg.link {
                        LinkMode::Cable => {
                            ui.label(
                                RichText::new(format!(
                                    "Enlace serie · {}",
                                    self.cfg.link.label()
                                ))
                                .size(17.0)
                                .strong()
                                .color(p.text),
                            );
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Puerto").size(11.5).color(p.text_muted),
                                );
                                egui::ComboBox::from_id_salt("puerto")
                                    .selected_text(if self.cfg.serial_port.is_empty() {
                                        "—".to_string()
                                    } else {
                                        self.cfg.serial_port.clone()
                                    })
                                    .show_ui(ui, |ui| {
                                        for port in &self.ports {
                                            let port = port.clone();
                                            ui.selectable_value(
                                                &mut self.cfg.serial_port,
                                                port.clone(),
                                                port,
                                            );
                                        }
                                    });
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Actualizar")
                                                .size(11.0)
                                                .color(p.text_muted),
                                        )
                                        .frame(false),
                                    )
                                    .clicked()
                                {
                                    self.ports = serial::available_ports();
                                }
                                ui.add_space(8.0);
                                ui.label(
                                    RichText::new("Baudios").size(11.5).color(p.text_muted),
                                );
                                ui.add_sized(
                                    [96.0, 26.0],
                                    egui::DragValue::new(&mut self.cfg.baud)
                                        .range(9600..=921_600)
                                        .speed(100.0),
                                );
                            });

                            ui.add_space(10.0);
                            ui.horizontal(|ui| {
                                if self.link.is_none() {
                                    if theme::primary_button(ui, &p, "Conectar").clicked() {
                                        if let Err(e) = self.connect() {
                                            self.notice = Some(e);
                                        }
                                    }
                                } else if theme::ghost_button(ui, &p, "Desconectar").clicked() {
                                    self.disconnect();
                                }
                                let (text, color) = if self.link.is_some() {
                                    (self.status.clone(), p.ok)
                                } else {
                                    ("Desconectado".to_string(), p.text_faint)
                                };
                                theme::pill(ui, &p, &text, Some(color));
                            });

                            ui.add_space(10.0);
                            theme::inset(&p).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(
                                    RichText::new(
                                        "Los dispositivos suelen aparecer como /dev/ttyUSB0 o /dev/ttyACM0. Si no aparecen, verifica el grupo uucp/dialout.",
                                    )
                                    .size(10.5)
                                    .color(p.text_muted),
                                );
                            });
                        }
                        LinkMode::Ble => {
                            ui.label(
                                RichText::new("Bluetooth LE").size(17.0).strong().color(p.text),
                            );
                            ui.label(
                                RichText::new(
                                    "El ESP32 anuncia el servicio NUS; la app se conecta por nombre y recibe el JSON por notificaciones.",
                                )
                                .size(10.5)
                                .color(p.text_muted),
                            );
                            ui.add_space(8.0);
                            field(ui, &p, "Nombre del dispositivo", |ui| {
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.cfg.ble_name)
                                        .desired_width(220.0)
                                        .hint_text("SensorNode-RS"),
                                );
                            });
                            ui.checkbox(&mut self.cfg.ble_enabled, "Activar BLE en el ESP32");
                            let writable = self.has_write_link();
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                ui.add_enabled_ui(writable, |ui| {
                                    if theme::primary_button(ui, &p, "Guardar en el ESP32").clicked()
                                    {
                                        self.send_ble_config();
                                    }
                                });
                                if self.link.is_none() {
                                    if theme::ghost_button(ui, &p, "Conectar por BLE").clicked() {
                                        if let Err(e) = self.connect() {
                                            self.notice = Some(e);
                                        }
                                    }
                                } else if theme::ghost_button(ui, &p, "Desconectar").clicked() {
                                    self.disconnect();
                                }
                                let (text, color) = if self.link.is_some() {
                                    (self.status.clone(), p.ok)
                                } else {
                                    ("Desconectado".to_string(), p.text_faint)
                                };
                                theme::pill(ui, &p, &text, Some(color));
                            });
                            if !writable {
                                ui.label(
                                    RichText::new(
                                        "Sin enlace de escritura: conecta Cable o BLE para guardar en el ESP32.",
                                    )
                                    .size(10.0)
                                    .color(p.warn),
                                );
                            }
                            ui.add_space(10.0);
                            theme::inset(&p).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(
                                    RichText::new(
                                        "El JSON se entrega troceado en notificaciones de 20 bytes y la app lo reensambla. El nombre debe coincidir con el del firmware; el sistema debe permitir el acceso al adaptador Bluetooth.",
                                    )
                                    .size(10.5)
                                    .color(p.text_muted),
                                );
                            });
                        }
                        LinkMode::Wifi => {
                            ui.label(RichText::new("Wi-Fi").size(17.0).strong().color(p.text));
                            ui.label(
                                RichText::new(
                                    "El ESP32 se conecta a la red y publica cada muestra en la API; la app lee /api/readings.",
                                )
                                .size(10.5)
                                .color(p.text_muted),
                            );
                            ui.add_space(8.0);
                            field(ui, &p, "SSID", |ui| {
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.cfg.wifi_ssid)
                                        .desired_width(220.0)
                                        .hint_text("nombre de la red"),
                                );
                            });
                            field(ui, &p, "Contraseña", |ui| {
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.cfg.wifi_pass)
                                        .password(true)
                                        .desired_width(220.0)
                                        .hint_text("contraseña Wi-Fi"),
                                );
                            });
                            field(ui, &p, "URL del servidor", |ui| {
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.cfg.server_url)
                                        .desired_width(300.0)
                                        .hint_text("http://192.168.1.174:8080"),
                                );
                            });
                            ui.checkbox(&mut self.cfg.wifi_enabled, "Activar Wi-Fi en el ESP32");
                            let writable = self.has_write_link();
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                ui.add_enabled_ui(writable, |ui| {
                                    if theme::primary_button(ui, &p, "Guardar en el ESP32").clicked()
                                    {
                                        self.send_wifi_config();
                                    }
                                });
                                if theme::ghost_button(ui, &p, "Probar alcance").clicked() {
                                    self.probe_api();
                                }
                                if self.link.is_none() {
                                    if theme::ghost_button(ui, &p, "Conectar a la API").clicked() {
                                        if let Err(e) = self.connect() {
                                            self.notice = Some(e);
                                        }
                                    }
                                } else if theme::ghost_button(ui, &p, "Desconectar").clicked() {
                                    self.disconnect();
                                }
                                let (text, color) = if self.link.is_some() {
                                    (self.status.clone(), p.ok)
                                } else {
                                    ("Desconectado".to_string(), p.text_faint)
                                };
                                theme::pill(ui, &p, &text, Some(color));
                            });
                            if !writable {
                                ui.label(
                                    RichText::new(
                                        "Sin enlace de escritura: conecta Cable o BLE para guardar en el ESP32.",
                                    )
                                    .size(10.0)
                                    .color(p.warn),
                                );
                            }
                            ui.add_space(10.0);
                            theme::inset(&p).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(
                                    RichText::new(
                                        "Guardar envía SSID, contraseña y URL al ESP32 por Cable o BLE. El enlace Wi-Fi de la app es de solo lectura; la contraseña no se escribe en el registro. El ESP32 guarda todo en NVS: al desconectar el USB y alimentarlo aparte, se reconecta solo.",
                                    )
                                    .size(10.5)
                                    .color(p.text_muted),
                                );
                            });
                        }
                    }
                });
                ui.add_space(6.0);
            });
    }
}

// ---------------------------------------------------------------------------
// Servidores
// ---------------------------------------------------------------------------

impl App {
    fn ui_servers(&mut self, ui: &mut egui::Ui, p: Palette) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("Servidores de destino")
                        .size(18.0)
                        .strong()
                        .color(p.text),
                );
                ui.label(
                    RichText::new(
                        "La Raspberry Pi 4 recibe la telemetría y sirve el dashboard web.",
                    )
                    .size(10.5)
                    .color(p.text_muted),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::primary_button(ui, &p, "Añadir servidor").clicked() {
                    self.cfg.servers.push(Server {
                        name: format!("Servidor {}", self.cfg.servers.len() + 1),
                        url: String::new(),
                    });
                }
            });
        });
        ui.add_space(10.0);

        theme::card(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if self.cfg.servers.is_empty() {
                ui.add_space(16.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("No hay servidores configurados todavía.")
                            .size(12.5)
                            .color(p.text_muted),
                    );
                    ui.label(
                        RichText::new(
                            "Añade la IP de la Raspberry Pi 4 para probar la conectividad TCP.",
                        )
                        .size(10.5)
                        .color(p.text_faint),
                    );
                });
                ui.add_space(16.0);
                return;
            }

            let mut remove: Option<usize> = None;
            let mut probe: Option<usize> = None;
            for (i, s) in self.cfg.servers.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut s.name)
                            .desired_width(130.0)
                            .hint_text("nombre"),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut s.url)
                            .desired_width((ui.available_width() - 190.0).max(120.0))
                            .hint_text("http://192.168.1.50:8080"),
                    );
                    if theme::ghost_button(ui, &p, "Probar").clicked() {
                        probe = Some(i);
                    }
                    if theme::danger_button(ui, &p, "Eliminar").clicked() {
                        remove = Some(i);
                    }
                });
                if let Some((pi, res)) = &self.probe_result {
                    if *pi == i {
                        let ok = res.starts_with("OK");
                        ui.horizontal(|ui| {
                            ui.add_space(2.0);
                            ui.label(
                                RichText::new(format!("Resultado: {res}"))
                                    .size(10.5)
                                    .color(if ok { p.ok } else { p.danger }),
                            );
                        });
                    }
                }
                ui.add_space(2.0);
                ui.separator();
            }
            if let Some(i) = remove {
                self.cfg.servers.remove(i);
            }
            if let Some(i) = probe {
                self.probe(i);
            }
        });
    }
}

// ---------------------------------------------------------------------------
// Datos
// ---------------------------------------------------------------------------

impl App {
    fn ui_data(&mut self, ui: &mut egui::Ui, p: Palette) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("Muestras recibidas")
                        .size(18.0)
                        .strong()
                        .color(p.text),
                );
                ui.label(
                    RichText::new(format!(
                        "{} lecturas · exportación CSV con época UTC",
                        self.readings.len()
                    ))
                    .size(10.5)
                    .color(p.text_muted),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::danger_button(ui, &p, "Limpiar").clicked() {
                    self.readings.clear();
                }
                if theme::primary_button(ui, &p, "Exportar CSV").clicked() {
                    self.save_csv();
                }
            });
        });
        ui.add_space(10.0);

        theme::card(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if self.readings.is_empty() {
                ui.add_space(18.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("Sin datos")
                            .size(17.0)
                            .strong()
                            .color(p.text_muted),
                    );
                    ui.label(
                        RichText::new(
                            "Conecta el ESP32 por cable y espera las primeras líneas JSON.",
                        )
                        .size(11.0)
                        .color(p.text_faint),
                    );
                });
                ui.add_space(18.0);
                return;
            }

            let height = (ui.available_height() - 10.0).max(140.0);
            egui::ScrollArea::vertical()
                .id_salt("tabla-datos")
                .max_height(height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let col_w = ((ui.available_width() - 4.0 * 24.0) / 5.0).max(110.0);
                    egui::Grid::new("datos")
                        .num_columns(5)
                        .spacing([24.0, 6.0])
                        .min_col_width(col_w)
                        .striped(true)
                        .show(ui, |ui| {
                            for h in ["Hora UTC", "Temp. °C", "Humedad %", "MQ A0", "MQ DO"] {
                                ui.label(RichText::new(h).size(10.5).color(p.text_muted));
                            }
                            ui.end_row();

                            for s in self.readings.iter().rev().take(MAX_READINGS) {
                                ui.label(
                                    RichText::new(charts::clock(s.ts))
                                        .monospace()
                                        .size(11.0)
                                        .color(p.text_muted),
                                );
                                ui.label(
                                    RichText::new(fmt_opt(s.t, 1))
                                        .monospace()
                                        .size(11.0)
                                        .color(p.text),
                                );
                                ui.label(
                                    RichText::new(fmt_opt(s.h, 1))
                                        .monospace()
                                        .size(11.0)
                                        .color(p.text),
                                );
                                ui.label(
                                    RichText::new(
                                        s.mq_a0
                                            .map(|v| v.to_string())
                                            .unwrap_or_else(|| "—".into()),
                                    )
                                    .monospace()
                                    .size(11.0)
                                    .color(p.text),
                                );
                                ui.label(
                                    RichText::new(
                                        s.mq_do
                                            .map(|v| v.to_string())
                                            .unwrap_or_else(|| "—".into()),
                                    )
                                    .monospace()
                                    .size(11.0)
                                    .color(p.text),
                                );
                                ui.end_row();
                            }
                        });
                });
        });
    }
}

// ---------------------------------------------------------------------------
// Piezas reutilizables
// ---------------------------------------------------------------------------

struct Kpi<'a> {
    title: &'a str,
    value: &'a str,
    unit: &'a str,
    accent: Color32,
    spark: &'a [f32],
    /// Dibuja barras (actividad) en lugar de una línea.
    bars: bool,
    footnote: &'a str,
}

fn kpi_card(ui: &mut egui::Ui, p: &Palette, k: Kpi<'_>) {
    theme::card(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(RichText::new(k.title).size(12.0).color(p.text_muted));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                // Punto de dato con halo, como `.dot` de la web.
                ui.painter()
                    .circle_filled(rect.center(), 6.5, k.accent.gamma_multiply(0.14));
                ui.painter().circle_filled(rect.center(), 3.5, k.accent);
            });
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            ui.label(RichText::new(k.value).size(30.0).color(p.text));
            ui.label(RichText::new(k.unit).size(11.5).color(p.text_muted));
        });
        ui.label(RichText::new(k.footnote).size(10.5).color(p.text_faint));
        ui.add_space(8.0);
        if k.bars {
            bar_spark(ui, 36.0, p, k.spark, k.accent);
        } else {
            sparkline(ui, 36.0, p, k.spark, k.accent);
        }
    });
}

fn field(ui: &mut egui::Ui, p: &Palette, label: &str, value: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(11.5).color(p.text_muted));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            value(ui);
        });
    });
}

fn stats(points: &[(u64, f32)]) -> Option<(f32, f32, f32)> {
    if points.is_empty() {
        return None;
    }
    let (mut min, mut max) = (f32::INFINITY, f32::NEG_INFINITY);
    let mut sum = 0f64;
    for (_, v) in points {
        min = min.min(*v);
        max = max.max(*v);
        sum += *v as f64;
    }
    Some((min, (sum / points.len() as f64) as f32, max))
}

fn activity_buckets(timestamps: &[u64], buckets: usize) -> Vec<f32> {
    if timestamps.len() < 2 || buckets == 0 {
        return Vec::new();
    }
    let t0 = timestamps[0];
    let t1 = *timestamps.last().unwrap_or(&t0);
    let span = t1.saturating_sub(t0).max(1) as f32;
    let mut out = vec![0f32; buckets];
    for ts in timestamps {
        let idx = (((ts.saturating_sub(t0)) as f32 / span) * buckets as f32) as usize;
        out[idx.min(buckets - 1)] += 1.0;
    }
    out
}

fn fmt_opt(v: Option<f32>, decimals: usize) -> String {
    v.map(|v| format!("{v:.decimals$}"))
        .unwrap_or_else(|| "—".into())
}

/// Oculta la contraseña Wi-Fi en el registro de la app.
fn redact_wifi_pass(payload: &str) -> String {
    match serde_json::from_str::<serde_json::Value>(payload) {
        Ok(mut value) => {
            value["pass"] = serde_json::Value::String("***".into());
            value.to_string()
        }
        Err(_) => "{\"cmd\":\"wifi\",\"pass\":\"***\"}".into(),
    }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1200.0, 800.0])
            .with_min_inner_size([860.0, 540.0])
            .with_position([0.0, 0.0])
            .with_maximized(true)
            .with_title("SensorNode RS"),
        persist_window: false,
        ..Default::default()
    };
    eframe::run_native(
        "SensorNode RS",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}
