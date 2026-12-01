mod api;
mod ble;
mod charts;
mod config;
mod firmware;
mod link;
mod sensors;
mod serial;
mod theme;

use api::ApiLink;
use ble::BleLink;
use charts::{bar_spark, ring, sparkline, trend, RingData, TrendData};
use config::{
    is_adc_pin, pins_of, Config, LinkMode, Server, Theme, WireField, MAX_INTERVAL_MS, MAX_SENSORS,
    MIN_INTERVAL_MS,
};
use eframe::egui::{
    self, Align, Color32, CornerRadius, Frame, Layout, Margin, RichText, Sense, Stroke, Vec2,
};
use link::Link;
use sensors::{Channel, Family as SensorFamily, SensorKind, Support};
use serial::{Event, SerialLink};
use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use theme::{Icon, Palette};

const MAX_READINGS: usize = 5000;

#[derive(PartialEq, Eq, Clone, Copy)]
enum Tab {
    Dashboard,
    Config,
    Firmware,
    Link,
    Servers,
    Data,
}

impl Tab {
    fn title(self) -> &'static str {
        match self {
            Tab::Dashboard => "Panel de control",
            Tab::Config => "Configuración",
            Tab::Firmware => "Firmware",
            Tab::Link => "Enlace",
            Tab::Servers => "Servidores",
            Tab::Data => "Datos",
        }
    }

    fn subtitle(self) -> &'static str {
        match self {
            Tab::Dashboard => "Telemetría ambiental y de gas en tiempo real",
            Tab::Config => "Pines, muestreo y envío de configuración al ESP32",
            Tab::Firmware => "Generar la cabecera, compilar y flashear el ESP32",
            Tab::Link => "Cable, Bluetooth LE o Wi-Fi",
            Tab::Servers => "Destinos de telemetría y prueba de conectividad",
            Tab::Data => "Historial de muestras y exportación",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Tab::Dashboard => Icon::Dashboard,
            Tab::Config => Icon::Sliders,
            Tab::Firmware => Icon::Chip,
            Tab::Link => Icon::Link,
            Tab::Servers => Icon::Servers,
            Tab::Data => Icon::Table,
        }
    }

    fn index(self) -> usize {
        match self {
            Tab::Dashboard => 0,
            Tab::Config => 1,
            Tab::Firmware => 2,
            Tab::Link => 3,
            Tab::Servers => 4,
            Tab::Data => 5,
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
    NotCompiled,
}

impl SensorStatus {
    fn label(self) -> &'static str {
        match self {
            SensorStatus::Active => "Activo",
            SensorStatus::Disabled => "Desactivado",
            SensorStatus::Fault => "Falla",
            SensorStatus::Standby => "En espera",
            SensorStatus::NotCompiled => "Sin compilar",
        }
    }

    fn color(self, p: &Palette) -> Color32 {
        match self {
            SensorStatus::Active => p.ok,
            SensorStatus::Disabled => p.text_faint,
            SensorStatus::Fault => p.danger,
            SensorStatus::Standby => p.text_muted,
            SensorStatus::NotCompiled => p.warn,
        }
    }
}

/// Acción que puede disparar una tarjeta del inventario.
#[derive(Clone, Copy)]
enum SensorAction {
    Remove,
    Toggle,
}

/// Estado de la compilación del firmware.
enum BuildState {
    Idle,
    Running,
    Ok(String),
    Failed(String),
}

#[derive(Clone)]
struct Sample {
    ts: u64,
    reading: serial::Reading,
}

impl Sample {
    /// Valor de una clave del objeto aditivo `sensors`; si el firmware aún no
    /// lo emite (v0.2), cae a los campos legacy del dueño del canal.
    fn value_for(&self, kind: SensorKind, key: &str, legacy_owner: bool) -> Option<f64> {
        if let Some(value) = self.reading.sensor_value(kind.protocol_type(), key) {
            return Some(value);
        }
        if !legacy_owner || !self.reading.sensors.is_empty() {
            return None;
        }
        match (kind.family(), key) {
            (SensorFamily::Climate, "t") => self.reading.t.map(f64::from),
            (SensorFamily::Climate, "h") => self.reading.h.map(f64::from),
            (SensorFamily::Gas, "a0") => self.reading.mq_a0.map(f64::from),
            (SensorFamily::Gas, "do") => self.reading.mq_do.map(f64::from),
            _ => None,
        }
    }

    fn has_sensor(&self, kind: SensorKind) -> bool {
        self.reading.sensors.contains_key(kind.protocol_type())
    }

    /// ¿La muestra trae algún dato legacy de este canal? Sirve para encontrar
    /// la última lectura de un firmware que no emite `sensors`.
    fn has_legacy(&self, kind: SensorKind) -> bool {
        match kind.family() {
            SensorFamily::Climate => {
                self.reading.dht_ok.is_some()
                    || self.reading.t.is_some()
                    || self.reading.h.is_some()
            }
            SensorFamily::Gas => self.reading.mq_a0.is_some() || self.reading.mq_do.is_some(),
            SensorFamily::Other => false,
        }
    }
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
    /// Compilación/flasheo del firmware con arduino-cli.
    build: Option<firmware::BuildHandle>,
    build_log: VecDeque<String>,
    build_state: BuildState,
    build_phase: firmware::Phase,
    build_started: u64,
    build_header: String,
    firmware_dirty: bool,
    arduino_cli: Option<bool>,
    /// La cabecera generada necesita reescribirse tras un cambio.
    header_dirty: bool,
    header_change_at: Option<Instant>,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let (cfg, notice) = Config::load();
        let (probe_tx, probes) = std::sync::mpsc::channel();
        let ports = serial::available_ports();
        let sensor_textures = sensors::load_textures(&cc.egui_ctx);
        let firmware_dirty = !firmware::is_header_current(&cfg);
        let build_header = firmware::generate_header(&cfg);
        let arduino_cli = Some(firmware::arduino_cli_available());
        let header_dirty = firmware_dirty;
        let header_change_at = if header_dirty {
            Some(Instant::now())
        } else {
            None
        };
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
            build: None,
            build_log: VecDeque::new(),
            build_state: BuildState::Idle,
            build_phase: firmware::Phase::Compiling,
            build_started: 0,
            build_header,
            firmware_dirty,
            arduino_cli,
            header_dirty,
            header_change_at,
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

    fn push_build_log(&mut self, line: impl Into<String>) {
        push_build_line(&mut self.build_log, line);
    }

    fn mark_firmware_dirty(&mut self) {
        self.firmware_dirty = true;
        self.header_dirty = true;
        self.header_change_at = Some(Instant::now());
    }

    fn poll_firmware_build(&mut self, ctx: &egui::Context) {
        let Some(build) = self.build.take() else {
            return;
        };
        let mut finished = false;
        loop {
            match build.rx.try_recv() {
                Ok(event) => {
                    if apply_build_event(
                        &mut self.build_state,
                        &mut self.build_phase,
                        &mut self.build_log,
                        event,
                    ) {
                        finished = true;
                        break;
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    // El hilo murió sin mandar `Finished`: jamás dejamos la
                    // card en `Running`, porque eso bloquea los botones.
                    build_closed_without_result(&mut self.build_state, &mut self.build_log);
                    finished = true;
                    break;
                }
            }
        }
        if finished {
            self.firmware_dirty = match &self.build_state {
                BuildState::Ok(_) => self.build_header != firmware::generate_header(&self.cfg),
                _ => true,
            };
            // Refresco inmediato para que se vea el resultado sin depender
            // de que llegue un evento de entrada.
            ctx.request_repaint();
        } else {
            self.build = Some(build);
            ctx.request_repaint_after(Duration::from_millis(120));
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
                    if r.t.is_none()
                        && r.h.is_none()
                        && r.mq_a0.is_none()
                        && r.sensors.is_empty()
                    {
                        continue; // boot/status/ack no son muestras
                    }
                    let ts = r.ts.unwrap_or_else(now_secs);
                    self.readings.push_back(Sample { ts, reading: r });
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
                s.reading.t.map(|v| format!("{v:.2}")).unwrap_or_default(),
                s.reading.h.map(|v| format!("{v:.2}")).unwrap_or_default(),
                s.reading
                    .mq_a0
                    .map(|v| (v.round() as u16).to_string())
                    .unwrap_or_default(),
                s.reading.mq_do.map(|v| v.to_string()).unwrap_or_default(),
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
        self.poll_firmware_build(ctx);
        if self.header_dirty {
            ctx.request_repaint_after(Duration::from_millis(200));
            if let Some(at) = self.header_change_at {
                if at.elapsed() >= Duration::from_millis(700) {
                    match firmware::write_header(&self.cfg) {
                        Ok(path) => {
                            self.push_build_log(format!(
                                "Cabecera actualizada: {}",
                                path.display()
                            ));
                        }
                        Err(e) => {
                            self.push_build_log(format!(
                                "No se pudo actualizar la cabecera: {e}"
                            ));
                        }
                    }
                    self.header_dirty = false;
                    self.header_change_at = None;
                }
            }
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
            Tab::Firmware => self.ui_firmware(ui, p),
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
                    Tab::Firmware,
                    Tab::Link,
                    Tab::Servers,
                    Tab::Data,
                ];
                let items = [
                    (Tab::Dashboard.icon(), "Panel"),
                    (Tab::Config.icon(), "Configuración"),
                    (Tab::Firmware.icon(), "Firmware"),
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
            .filter_map(|s| s.reading.t.map(|v| (s.ts, v)))
            .collect();
        let hums: Vec<(u64, f32)> = self
            .readings
            .iter()
            .filter_map(|s| s.reading.h.map(|v| (s.ts, v)))
            .collect();
        let gas: Vec<(u64, f32)> = self
            .readings
            .iter()
            .filter_map(|s| s.reading.mq_a0.map(|v| (s.ts, v)))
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

                self.sensors_overview(ui, &p);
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
                let do_txt = match self.readings.back().and_then(|s| s.reading.mq_do) {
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

            let (do_text, do_color) = match last_sample.and_then(|s| s.reading.mq_do) {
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
                            RichText::new(fmt_opt(s.reading.t, 1))
                                .monospace()
                                .size(11.0)
                                .color(p.text),
                        );
                        ui.label(
                            RichText::new(fmt_opt(s.reading.h, 1))
                                .monospace()
                                .size(11.0)
                                .color(p.text),
                        );
                        ui.label(
                            RichText::new(
                                s.reading
                                    .mq_a0
                                    .map(|v| (v.round() as u16).to_string())
                                    .unwrap_or_else(|| "—".into()),
                            )
                            .monospace()
                            .size(11.0)
                            .color(p.text),
                        );
                        ui.label(
                            RichText::new(
                                s.reading.mq_do.map(|v| v.to_string()).unwrap_or_else(|| "—".into()),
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
        let wiring_before = self.cfg.wiring.clone();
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
                        ui.label(
                            RichText::new("Muestreo").size(17.0).strong().color(p1.text),
                        );
                        ui.label(
                            RichText::new("Intervalo entre lecturas del ESP32.")
                                .size(10.5)
                                .color(p1.text_muted),
                        );
                        ui.add_space(10.0);
                        field(ui, &p1, "Intervalo", |ui| {
                            ui.add_sized(
                                [104.0, 26.0],
                                egui::DragValue::new(&mut self.cfg.sample_interval_ms)
                                    .range(MIN_INTERVAL_MS..=MAX_INTERVAL_MS)
                                    .speed(50.0)
                                    .suffix(" ms"),
                            );
                        });
                        field(ui, &p1, "Equivale a", |ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{:.1} s · {:.0}/min",
                                    self.cfg.sample_interval_ms as f32 / 1000.0,
                                    60_000.0 / self.cfg.sample_interval_ms.max(1) as f32
                                ))
                                .size(11.5)
                                .color(p1.text_muted),
                            );
                        });
                        let writable = self.has_write_link();
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            ui.add_enabled_ui(writable, |ui| {
                                if theme::primary_button(ui, &p1, "Enviar al ESP32").clicked() {
                                    self.send_config();
                                }
                            });
                            if theme::tonal_button(ui, &p1, "Ver JSON").clicked() {
                                self.notice = Some(self.cfg.to_device_payload());
                            }
                        });
                        if !writable {
                            ui.label(
                                RichText::new("Conecta Cable o BLE para enviar al ESP32.")
                                    .size(10.0)
                                    .color(p1.warn),
                            );
                        } else {
                            ui.label(
                                RichText::new(
                                    "«Guardar en el PC» solo guarda aquí; para aplicarlo en el ESP32 usa «Enviar al ESP32».",
                                )
                                .size(10.0)
                                .color(p1.text_muted),
                            );
                        }
                    });

                    let p2 = p;
                    theme::card(&p2).show(&mut cols[1], |ui| {
                        ui.set_width(ui.available_width());
                        ui.set_min_height(206.0);
                        ui.label(
                            RichText::new("Notas de cableado")
                                .size(17.0)
                                .strong()
                                .color(p2.text),
                        );
                        ui.add_space(6.0);
                        for note in [
                            "Cada tarjeta escribe sus propios GPIO en generated_config.h; no hay pines globales.",
                            "ADC1 en GPIO32–39 es obligatorio para el MQ analógico con Wi-Fi activo.",
                            "DHT22 necesita pull-up de 4.7 kΩ a 3V3.",
                            "Si el módulo MQ se alimenta a 5 V, A0 debe pasar por un divisor antes del GPIO.",
                            "Los sensores MQ requieren 24–48 h de burn-in antes de calibrar.",
                        ] {
                            ui.label(
                                RichText::new(format!("•  {note}"))
                                    .size(10.5)
                                    .color(p2.text_muted),
                            );
                        }
                    });
                });
                ui.add_space(6.0);
            });
        if wiring_before != self.cfg.wiring {
            self.mark_firmware_dirty();
        }
    }
}

// ---------------------------------------------------------------------------
// Firmware
// ---------------------------------------------------------------------------

impl App {
    fn ui_firmware(&mut self, ui: &mut egui::Ui, p: Palette) {
        egui::ScrollArea::vertical()
            .id_salt("firmware-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                self.firmware_card(ui, &p);
                ui.add_space(12.0);
                theme::inset(&p).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new("Cómo funciona")
                            .size(12.0)
                            .strong()
                            .color(p.text),
                    );
                    ui.label(
                        RichText::new(
                            "1. La app escribe generated_config.h con una tabla de hasta 8 sensores del inventario, cada uno con sus pines.\n\
                             2. arduino-cli compila con el FQBN y deja el binario en dist/firmware.\n\
                             3. «Compilar y flashear» sube por el puerto serie, desconecta el enlace y reenvía pines/intervalo.\n\
                             Los pines se cambian en caliente; el tipo de sensor exige recompilar. El sketch compila, pero no se ha probado con hardware.",
                        )
                        .size(10.5)
                        .color(p.text_muted),
                    );
                });
                ui.add_space(6.0);
            });
    }
}

// ---------------------------------------------------------------------------
// Sensores: inventario, catálogo e ilustraciones
// ---------------------------------------------------------------------------

impl App {
    /// Estado de un sensor frente al firmware y su cableado.
    fn sensor_status(&self, kind: SensorKind) -> SensorStatus {
        if self.cfg.is_disabled(kind) {
            return SensorStatus::Disabled;
        }
        if !self.is_compiled(kind) {
            return SensorStatus::NotCompiled;
        }
        if self.sensor_fault(kind) {
            SensorStatus::Fault
        } else if self.latest_sample_for(kind).is_some() {
            SensorStatus::Active
        } else {
            // Compilado y cableado, pero aún no ha llegado ninguna muestra suya.
            SensorStatus::Standby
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
                            let disabled = self.cfg.is_disabled(kind);
                            let readout = self.sensor_readout(kind);
                            let texture = self.sensor_textures.get(&kind).cloned();
                            if let Some(action) = sensor_config_tile(
                                ui,
                                p,
                                kind,
                                status,
                                disabled,
                                texture.as_ref(),
                                &readout,
                                card_w,
                                &mut self.cfg,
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
                    self.mark_firmware_dirty();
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
                        text.push_str("el inventario no tiene un sensor de clima activo; ");
                    }
                    if missing_gas {
                        text.push_str("el inventario no tiene un sensor de gas activo; ");
                    }
                    text.push_str(
                        "la tabla del firmware se genera solo con los sensores declarados.",
                    );
                    ui.label(RichText::new(text).size(10.0).color(p.warn));
                });
            }
        });
    }

    fn start_firmware_build(&mut self, upload: bool) {
        if matches!(&self.build_state, BuildState::Running) {
            return;
        }
        if !self.arduino_cli.unwrap_or(false) {
            self.notice = Some(
                "arduino-cli no está instalado. Instálalo y ejecuta `arduino-cli core install esp32:esp32`."
                    .into(),
            );
            return;
        }
        let port = if upload {
            let port = self.cfg.serial_port.trim().to_string();
            if port.is_empty() {
                self.notice =
                    Some("Selecciona el puerto serie en Enlace y conecta el ESP32 por USB.".into());
                return;
            }
            Some(port)
        } else {
            None
        };
        if upload {
            self.disconnect();
        }
        self.build_header = firmware::generate_header(&self.cfg);
        self.build_log.clear();
        self.header_dirty = false;
        self.header_change_at = None;
        self.push_build_log(if upload {
            "Generando cabecera y compilando + flasheando…"
        } else {
            "Generando cabecera y compilando…"
        });
        self.build_started = now_secs();
        self.build_phase = firmware::Phase::Compiling;
        self.build_state = BuildState::Running;
        self.build = Some(firmware::compile(self.cfg.clone(), port));
    }

    /// Pide cancelar la compilación en curso; el hilo mata a arduino-cli y
    /// manda `Finished(Err(...))` en el siguiente sondeo (~100 ms).
    fn cancel_firmware_build(&mut self) {
        let Some(build) = &self.build else { return };
        if build.cancelling() {
            return;
        }
        build.cancel();
        self.push_build_log("Cancelando el proceso de arduino-cli…");
    }

    fn firmware_card(&mut self, ui: &mut egui::Ui, p: &Palette) {
        theme::card(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Firmware ESP32")
                            .size(17.0)
                            .strong()
                            .color(p.text),
                    );
                    ui.label(
                        RichText::new(
                            "Genera generated_config.h desde el inventario y compila con arduino-cli.",
                        )
                        .size(10.5)
                        .color(p.text_muted),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let cancelling = self
                        .build
                        .as_ref()
                        .is_some_and(firmware::BuildHandle::cancelling);
                    let phase = self.build_phase;
                    let (text, color) = match &self.build_state {
                        BuildState::Idle if self.firmware_dirty => ("Cambios sin compilar", p.warn),
                        BuildState::Idle => ("Sin cambios", p.text_faint),
                        BuildState::Running if cancelling => ("Cancelando…", p.warn),
                        BuildState::Running => (match phase {
                            firmware::Phase::Compiling => "Compilando…",
                            firmware::Phase::Uploading => "Flasheando…",
                        }, p.primary()),
                        BuildState::Ok(_) => ("Compilado", p.ok),
                        BuildState::Failed(_) => ("Error", p.danger),
                    };
                    theme::pill(ui, p, text, Some(color));
                });
            });
            ui.add_space(8.0);

            for line in firmware::summary(&self.cfg) {
                let color = if line.starts_with("Fuera:") || line.contains("sin pin") {
                    p.warn
                } else {
                    p.text_muted
                };
                ui.label(RichText::new(line).size(10.5).color(color));
            }
            ui.add_space(6.0);

            // Avisos no bloqueantes: strapping y sensores sin pin.
            for line in firmware::warnings(&self.cfg) {
                ui.label(
                    RichText::new(format!("Aviso: {line}"))
                        .size(10.0)
                        .color(p.warn),
                );
            }

            // «Compilado» cuenta las filas de la tabla: un sensor sin pin entra
            // como GEN_PIN_NONE y no se lee, así que se dice explícitamente.
            let sin_pin = self
                .cfg
                .sensors
                .iter()
                .filter(|kind| {
                    !self.cfg.is_disabled(**kind)
                        && !self
                            .cfg
                            .wiring_for(**kind)
                            .is_some_and(|wiring| wiring.is_complete())
                })
                .count();
            if sin_pin > 0 {
                ui.label(
                    RichText::new(format!(
                        "{sin_pin} sensor(es) sin pin no se leerán aunque la tabla los cuente: asígnales GPIO para compilarlos de verdad."
                    ))
                    .size(10.0)
                    .color(p.warn),
                );
            }
            ui.add_space(8.0);

            let running = matches!(&self.build_state, BuildState::Running);
            let cli_ok = self.arduino_cli.unwrap_or(false);
            let has_port = !self.cfg.serial_port.trim().is_empty();
            let validation = firmware::validate(&self.cfg);
            let pins_ok = validation.is_ok();
            ui.horizontal(|ui| {
                ui.add_enabled_ui(!running && cli_ok && pins_ok, |ui| {
                    if theme::primary_button(ui, p, "Compilar firmware").clicked() {
                        self.start_firmware_build(false);
                    }
                });
                ui.add_enabled_ui(!running && cli_ok && pins_ok && has_port, |ui| {
                    if theme::tonal_button(ui, p, "Compilar y flashear").clicked() {
                        self.start_firmware_build(true);
                    }
                });
                if running {
                    let cancelling = self
                        .build
                        .as_ref()
                        .is_some_and(firmware::BuildHandle::cancelling);
                    if theme::danger_button(ui, p, "Cancelar").clicked() {
                        self.cancel_firmware_build();
                    }
                    if cancelling {
                        ui.label(
                            RichText::new("Cancelando, esperando al proceso…")
                                .size(10.0)
                                .color(p.warn),
                        );
                    }
                }
                if theme::text_button(ui, p, "Ver cabecera").clicked() {
                    self.build_log.clear();
                    for line in firmware::generate_header(&self.cfg).lines() {
                        self.push_build_log(line.to_string());
                    }
                }
            });
            if !cli_ok {
                ui.label(
                    RichText::new(
                        "arduino-cli no está disponible. Instálalo y ejecuta `arduino-cli core install esp32:esp32`.",
                    )
                    .size(10.0)
                    .color(p.warn),
                );
            } else if !has_port {
                ui.label(
                    RichText::new(
                        "Para flashear, conecta el ESP32 por USB y selecciona el puerto en Enlace.",
                    )
                    .size(10.0)
                    .color(p.text_muted),
                );
            }
            if let Err(e) = &validation {
                ui.label(
                    RichText::new(format!("No se puede compilar: {e}"))
                        .size(10.0)
                        .color(p.danger),
                );
            }
            ui.label(
                RichText::new(
                    "Los pines también se aplican en caliente con «Enviar al ESP32». Compila cuando cambies de tipo de sensor, quites un canal o quieras fijar los valores por defecto en el binario.",
                )
                .size(10.0)
                .color(p.text_faint),
            );

            if let BuildState::Ok(path) = &self.build_state {
                ui.label(
                    RichText::new(format!("Binario: {path}"))
                        .monospace()
                        .size(9.5)
                        .color(p.ok),
                );
            }
            if let BuildState::Failed(err) = &self.build_state {
                ui.label(RichText::new(err).size(10.0).color(p.danger));
            }
            if matches!(&self.build_state, BuildState::Running) {
                let elapsed = now_secs().saturating_sub(self.build_started);
                let cancelling = self
                    .build
                    .as_ref()
                    .is_some_and(firmware::BuildHandle::cancelling);
                let limit = match self.build_phase {
                    firmware::Phase::Compiling => firmware::COMPILE_TIMEOUT,
                    firmware::Phase::Uploading => firmware::UPLOAD_TIMEOUT,
                };
                let text = if cancelling {
                    format!("Cancelando… {elapsed}s")
                } else {
                    format!(
                        "{}… {elapsed}s · límite {} min",
                        self.build_phase.label(),
                        limit.as_secs() / 60
                    )
                };
                ui.label(RichText::new(text).size(10.0).color(p.text_muted));
            }

            if !self.build_log.is_empty() {
                ui.add_space(8.0);
                theme::inset(p).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::ScrollArea::vertical()
                        .id_salt("firmware-log")
                        .max_height(180.0)
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            for line in &self.build_log {
                                ui.label(
                                    RichText::new(line)
                                        .monospace()
                                        .size(9.5)
                                        .color(p.text_muted),
                                );
                            }
                        });
                });
            }
        });
    }

    fn sensors_overview(&mut self, ui: &mut egui::Ui, p: &Palette) {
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
                        let value = self.sensor_readout(kind);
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

    /// ¿Entra este sensor en la tabla que compila el firmware? Queda fuera si
    /// está desactivado, si pasa del límite o si le falta algún pin obligatorio.
    fn is_compiled(&self, kind: SensorKind) -> bool {
        is_sensor_compiled(&self.cfg, kind)
    }

    /// Motivo por el que el sensor no entra en la tabla.
    fn not_compiled_reason(&self, kind: SensorKind) -> String {
        if !self
            .cfg
            .wiring_for(kind)
            .is_some_and(|wiring| wiring.is_complete())
        {
            return "Sin compilar: falta asignar un pin".into();
        }
        format!("Fuera del firmware (lee hasta {MAX_SENSORS} sensores)")
    }

    /// Última muestra que trae una lectura de este sensor. Se recorre hacia
    /// atrás porque el firmware puede emitir mapas parciales por iteración.
    fn latest_sample_for(&self, kind: SensorKind) -> Option<&Sample> {
        let legacy_owner = kind
            .channel()
            .is_some_and(|channel| self.cfg.pin_owner(channel) == Some(kind));
        self.readings.iter().rev().find(|sample| {
            sample.has_sensor(kind)
                || (legacy_owner && sample.reading.sensors.is_empty() && sample.has_legacy(kind))
        })
    }

    /// ¿La última muestra del sensor llegó sin dato válido? Un `null` es un
    /// fallo del sensor, nunca un cero.
    fn sensor_fault(&self, kind: SensorKind) -> bool {
        let Some(sample) = self.readings.back() else {
            return false;
        };
        if sample.has_sensor(kind) {
            return readout_fields(kind)
                .iter()
                .all(|(key, _)| sample.reading.sensor_value(kind.protocol_type(), key).is_none());
        }
        if !sample.reading.sensors.is_empty() {
            // El firmware emite el objeto aditivo pero esta muestra no incluyó
            // el sensor: aún no hay evidencia de fallo.
            return false;
        }
        match kind.channel() {
            Some(Channel::Climate) => match sample.reading.dht_ok {
                Some(ok) => !ok,
                None => sample.reading.t.is_none() || sample.reading.h.is_none(),
            },
            Some(Channel::Gas) => sample.reading.mq_a0.is_none(),
            None => false,
        }
    }

    /// Texto de la última lectura real del sensor, con «—» donde no hay dato.
    fn sensor_readout(&self, kind: SensorKind) -> String {
        match self.sensor_status(kind) {
            SensorStatus::Disabled => return "Desactivado por el usuario".into(),
            SensorStatus::NotCompiled => return self.not_compiled_reason(kind),
            SensorStatus::Standby => return "En espera: todavía no hay muestras".into(),
            SensorStatus::Active | SensorStatus::Fault => {}
        }
        let legacy_owner = kind
            .channel()
            .is_some_and(|channel| self.cfg.pin_owner(channel) == Some(kind));
        format_sensor_readout(kind, self.latest_sample_for(kind), legacy_owner)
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
                self.mark_firmware_dirty();
            }
        }
    }
}

/// Unidades con las que se pinta cada clave del objeto aditivo `sensors`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Readout {
    Celsius,
    Percent,
    Hpa,
    Adc,
    Digital,
    Motion,
}

impl Readout {
    fn format(self, value: f64) -> String {
        match self {
            Readout::Celsius => format!("{value:.1} °C"),
            Readout::Percent => format!("{value:.1} %"),
            Readout::Hpa => format!("{value:.1} hPa"),
            Readout::Adc => format!("{value:.0} ADC"),
            Readout::Digital => {
                if value >= 0.5 {
                    "DO alto".into()
                } else {
                    "DO bajo".into()
                }
            }
            Readout::Motion => {
                if value >= 0.5 {
                    "Movimiento".into()
                } else {
                    "Sin movimiento".into()
                }
            }
        }
    }
}

/// Claves del objeto `sensors` que se muestran por sensor, con su unidad.
fn readout_fields(kind: SensorKind) -> &'static [(&'static str, Readout)] {
    match kind {
        SensorKind::Dht11 | SensorKind::Dht22 => {
            &[("t", Readout::Celsius), ("h", Readout::Percent)]
        }
        SensorKind::Mq1
        | SensorKind::Mq2
        | SensorKind::Mq3
        | SensorKind::Mq4
        | SensorKind::Mq5
        | SensorKind::Mq6
        | SensorKind::Mq7
        | SensorKind::Mq8
        | SensorKind::Mq9
        | SensorKind::Mq135 => &[("a0", Readout::Adc), ("do", Readout::Digital)],
        SensorKind::Bmp280 => &[("t", Readout::Celsius), ("p", Readout::Hpa)],
        SensorKind::Ldr | SensorKind::SoilMoisture => {
            &[("percent", Readout::Percent), ("raw", Readout::Adc)]
        }
        SensorKind::Pir => &[("motion", Readout::Motion)],
    }
}

/// Texto de la última lectura real de un sensor. Sin muestra, clave ausente o
/// `null` (fallo del sensor) se pinta «—»: nunca se inventa un cero.
fn format_sensor_readout(kind: SensorKind, sample: Option<&Sample>, legacy_owner: bool) -> String {
    let Some(sample) = sample else {
        return "—".into();
    };
    readout_fields(kind)
        .iter()
        .map(|(key, readout)| match sample.value_for(kind, key, legacy_owner) {
            Some(value) => readout.format(value),
            None => "—".into(),
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

/// ¿Entra este sensor en la tabla que compila el firmware? Queda fuera si
/// está desactivado, si pasa del límite o si le falta algún pin obligatorio.
fn is_sensor_compiled(cfg: &Config, kind: SensorKind) -> bool {
    if cfg.is_disabled(kind) || kind.support() != Support::Active {
        return false;
    }
    if !cfg
        .wiring_for(kind)
        .is_some_and(|wiring| wiring.is_complete())
    {
        return false;
    }
    cfg.sensors
        .iter()
        .filter(|other| !cfg.is_disabled(**other) && other.support() == Support::Active)
        .position(|other| *other == kind)
        .is_some_and(|pos| pos < MAX_SENSORS)
}

/// GPIOs candidatos para un campo nuevo, de menos a más problemático.
fn candidate_pins(kind: SensorKind, slot: WireField) -> Vec<u8> {
    if is_adc_pin(kind, slot) {
        (32..=39).collect()
    } else {
        vec![
            4, 5, 13, 14, 16, 17, 18, 19, 21, 22, 23, 25, 26, 27, 32, 33, 34, 35, 36, 37, 38, 39,
        ]
    }
}

/// Primer GPIO libre para un campo; si no queda ninguno, el primero válido.
fn free_pin(cfg: &Config, kind: SensorKind, slot: WireField) -> u8 {
    let used = cfg.pins_in_use();
    candidate_pins(kind, slot)
        .into_iter()
        .find(|pin| !used.iter().any(|(taken, _)| taken == pin))
        .unwrap_or(if is_adc_pin(kind, slot) { 39 } else { 4 })
}

/// GPIO que el firmware rechaza de plano (flash SPI y strapping de tensión).
fn pin_reserved(pin: u8) -> Option<&'static str> {
    match pin {
        6..=11 => Some("está cableado a la flash SPI interna"),
        12 => Some("fija la tensión de la flash al arrancar (strapping)"),
        _ => None,
    }
}

/// Motivo por el que un GPIO repetido es un conflicto, o `None` si es único.
fn pin_conflict(cfg: &Config, kind: SensorKind, pin: u8) -> Option<String> {
    let mut same = 0usize;
    let mut other = None;
    for (used, owner) in cfg.pins_in_use() {
        if used != pin {
            continue;
        }
        if owner == kind {
            same += 1;
        } else if other.is_none() {
            other = Some(owner);
        }
    }
    if let Some(owner) = other {
        return Some(format!(
            "GPIO{pin} ya lo usa {}: cada sensor necesita su propio pin.",
            owner.name()
        ));
    }
    if same > 1 {
        return Some(format!(
            "GPIO{pin} está asignado a dos campos de {}.",
            kind.name()
        ));
    }
    None
}

/// Editor de los pines del sensor. Escribe con [`Config::set_pin`], así que los
/// globales espejo quedan al día. Devuelve `true` si cambió algún pin.
fn sensor_pin_editor(ui: &mut egui::Ui, p: &Palette, cfg: &mut Config, kind: SensorKind) -> bool {
    let mut changed = false;
    for slot in pins_of(kind) {
        let slot = *slot;
        field(ui, p, slot.label(), |ui| match cfg.pin(kind, slot) {
            Some(pin) => {
                let mut value = pin;
                let range = if is_adc_pin(kind, slot) {
                    32..=39
                } else {
                    0..=39
                };
                if ui
                    .add_sized(
                        [82.0, 26.0],
                        egui::DragValue::new(&mut value).range(range).speed(0.1),
                    )
                    .changed()
                {
                    cfg.set_pin(kind, slot, Some(value));
                    changed = true;
                }
                if theme::text_button(ui, p, "Quitar pin").clicked() {
                    cfg.set_pin(kind, slot, None);
                    changed = true;
                }
            }
            None => {
                if theme::tonal_button(ui, p, "Asignar pin").clicked() {
                    let pin = free_pin(cfg, kind, slot);
                    cfg.set_pin(kind, slot, Some(pin));
                    changed = true;
                }
            }
        });
    }

    let mut adc_hint = false;
    for slot in pins_of(kind) {
        let slot = *slot;
        adc_hint |= is_adc_pin(kind, slot);
        let Some(pin) = cfg.pin(kind, slot) else {
            continue;
        };
        if let Some(reason) = pin_reserved(pin) {
            ui.label(
                RichText::new(format!("GPIO{pin} no sirve: {reason}."))
                    .size(9.5)
                    .color(p.danger),
            );
        }
        if let Some(conflict) = pin_conflict(cfg, kind, pin) {
            ui.label(RichText::new(conflict).size(9.5).color(p.warn));
        }
    }
    if adc_hint {
        ui.label(
            RichText::new("ADC1: GPIO32–39 con Wi-Fi activo.")
                .size(9.5)
                .color(p.text_muted),
        );
    }
    changed
}

fn sensor_config_tile(
    ui: &mut egui::Ui,
    p: &Palette,
    kind: SensorKind,
    status: SensorStatus,
    disabled: bool,
    texture: Option<&egui::TextureHandle>,
    readout: &str,
    card_w: f32,
    cfg: &mut Config,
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
                theme::overline(ui, p, "Pines GPIO");
                if disabled {
                    ui.label(
                        RichText::new(cfg.sensor_pins(kind))
                            .size(10.5)
                            .color(p.text_muted),
                    );
                    ui.label(
                        RichText::new("Desactivado: no entra en la tabla del firmware.")
                            .size(9.5)
                            .color(p.text_faint),
                    );
                } else {
                    sensor_pin_editor(ui, p, cfg, kind);
                }
                if !cfg.wiring_for(kind).is_some_and(|wiring| wiring.is_complete()) {
                    ui.label(
                        RichText::new(
                            "Sin pin: no entra en la tabla y no se podrá leer hasta cablearlo.",
                        )
                        .size(9.5)
                        .color(p.warn),
                    );
                }
                ui.add_space(3.0);
                theme::overline(ui, p, "Última lectura");
                ui.label(RichText::new(readout).size(11.0).color(p.text));
                ui.add_space(4.0);
                theme::overline(ui, p, "Notas de cableado");
                ui.label(RichText::new(kind.note()).size(9.5).color(p.text_faint));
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
                ui.label(
                    RichText::new(kind.support().note())
                        .size(9.0)
                        .color(p.text_faint),
                );
                ui.add_space(7.0);
                ui.horizontal(|ui| {
                    theme::pill(ui, p, kind.support().label(), Some(p.ok));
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
                                    RichText::new(fmt_opt(s.reading.t, 1))
                                        .monospace()
                                        .size(11.0)
                                        .color(p.text),
                                );
                                ui.label(
                                    RichText::new(fmt_opt(s.reading.h, 1))
                                        .monospace()
                                        .size(11.0)
                                        .color(p.text),
                                );
                                ui.label(
                                    RichText::new(
                                        s.reading
                                            .mq_a0
                                            .map(|v| (v.round() as u16).to_string())
                                            .unwrap_or_else(|| "—".into()),
                                    )
                                    .monospace()
                                    .size(11.0)
                                    .color(p.text),
                                );
                                ui.label(
                                    RichText::new(
                                        s.reading
                                            .mq_do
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

/// Añade una línea al registro de compilación con tope de 400 entradas.
fn push_build_line(log: &mut VecDeque<String>, line: impl Into<String>) {
    log.push_back(line.into());
    while log.len() > 400 {
        log.pop_front();
    }
}

/// Aplica un evento de la compilación al estado de la card.
/// Devuelve `true` cuando el build terminó (éxito o error).
fn apply_build_event(
    state: &mut BuildState,
    phase: &mut firmware::Phase,
    log: &mut VecDeque<String>,
    event: firmware::BuildEvent,
) -> bool {
    match event {
        firmware::BuildEvent::Line(line) => {
            push_build_line(log, line);
            false
        }
        firmware::BuildEvent::Phase(next) => {
            *phase = next;
            push_build_line(log, format!("— {} —", next.label()));
            false
        }
        firmware::BuildEvent::Finished(Ok(path)) => {
            push_build_line(log, format!("Binario: {}", path.display()));
            *state = BuildState::Ok(path.display().to_string());
            true
        }
        firmware::BuildEvent::Finished(Err(e)) => {
            push_build_line(log, format!("Error: {e}"));
            *state = BuildState::Failed(e);
            true
        }
    }
}

/// El canal se cerró sin `Finished` (p. ej. el hilo murió): la card no puede
/// quedarse en `Running`, porque eso deshabilita los botones para siempre.
fn build_closed_without_result(state: &mut BuildState, log: &mut VecDeque<String>) {
    if !matches!(state, BuildState::Running) {
        return;
    }
    let msg = "El proceso de compilación terminó sin resultado. Vuelve a intentarlo; si se repite, ejecuta arduino-cli desde la terminal para ver el error.";
    push_build_line(log, format!("Error: {msg}"));
    *state = BuildState::Failed(msg.to_string());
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// Vacía el canal como lo hace `poll_firmware_build`, sin levantar egui.
    fn drenar(
        rx: &Receiver<firmware::BuildEvent>,
        state: &mut BuildState,
        phase: &mut firmware::Phase,
        log: &mut VecDeque<String>,
    ) -> bool {
        loop {
            match rx.try_recv() {
                Ok(event) => {
                    if apply_build_event(state, phase, log, event) {
                        return true;
                    }
                }
                Err(TryRecvError::Empty) => return false,
                Err(TryRecvError::Disconnected) => {
                    build_closed_without_result(state, log);
                    return true;
                }
            }
        }
    }

    #[test]
    fn canal_cerrado_sin_finished_pasa_a_failed() {
        let (tx, rx) = std::sync::mpsc::channel();
        drop(tx); // el hilo murió sin mandar Finished
        let mut state = BuildState::Running;
        let mut phase = firmware::Phase::Compiling;
        let mut log = VecDeque::new();

        assert!(drenar(&rx, &mut state, &mut phase, &mut log));
        assert!(
            matches!(state, BuildState::Failed(_)),
            "no puede quedarse en Running: los botones quedarían muertos"
        );
        assert!(
            log.iter().any(|line| line.contains("sin resultado")),
            "falta el mensaje para el usuario: {log:?}"
        );
    }

    #[test]
    fn finished_tiene_prioridad_sobre_la_desconexion() {
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(firmware::BuildEvent::Line("Sketch uses 1 byte".into()))
            .unwrap();
        tx.send(firmware::BuildEvent::Finished(Ok(PathBuf::from(
            "/tmp/firmware/sensornode.ino.bin",
        ))))
        .unwrap();
        drop(tx);
        let mut state = BuildState::Running;
        let mut phase = firmware::Phase::Compiling;
        let mut log = VecDeque::new();

        assert!(drenar(&rx, &mut state, &mut phase, &mut log));
        assert!(
            matches!(state, BuildState::Ok(_)),
            "el resultado real no debe pisarse con el aviso de desconexión"
        );
    }

    #[test]
    fn la_fase_de_flasheo_se_refleja_en_el_estado() {
        let mut state = BuildState::Running;
        let mut phase = firmware::Phase::Compiling;
        let mut log = VecDeque::new();
        let finished = apply_build_event(
            &mut state,
            &mut phase,
            &mut log,
            firmware::BuildEvent::Phase(firmware::Phase::Uploading),
        );
        assert!(!finished, "un cambio de fase no termina el build");
        assert_eq!(phase, firmware::Phase::Uploading);
        assert!(log.iter().any(|line| line.contains("Flasheando")));
    }

    #[test]
    fn el_error_del_proceso_deja_el_estado_en_failed() {
        let mut state = BuildState::Running;
        let mut phase = firmware::Phase::Compiling;
        let mut log = VecDeque::new();
        assert!(apply_build_event(
            &mut state,
            &mut phase,
            &mut log,
            firmware::BuildEvent::Finished(Err("arduino-cli terminó con exit status: 1".into())),
        ));
        match state {
            BuildState::Failed(msg) => assert!(msg.contains("exit status: 1")),
            _ => panic!("el estado debía ser Failed"),
        }
    }

    /// Muestra real del firmware multisensor, parseada con el parser de verdad.
    fn muestra(line: &str) -> Sample {
        Sample {
            ts: 0,
            reading: serde_json::from_str::<serial::Reading>(line).expect("línea JSON válida"),
        }
    }

    #[test]
    fn la_lectura_por_sensor_usa_su_unidad() {
        let s = muestra(
            r#"{"t":24.5,"h":60.1,"sensors":{"dht22":{"t":24.5,"h":60.1},
                "bmp280":{"t":23.9,"p":1013.2},"ldr":{"raw":2048,"percent":50.0},
                "pir":{"motion":false},"mq2":{"a0":1234,"do":1}}}"#,
        );
        assert_eq!(
            format_sensor_readout(SensorKind::Dht22, Some(&s), false),
            "24.5 °C · 60.1 %"
        );
        assert_eq!(
            format_sensor_readout(SensorKind::Bmp280, Some(&s), false),
            "23.9 °C · 1013.2 hPa"
        );
        assert_eq!(
            format_sensor_readout(SensorKind::Ldr, Some(&s), false),
            "50.0 % · 2048 ADC"
        );
        assert_eq!(
            format_sensor_readout(SensorKind::Mq2, Some(&s), false),
            "1234 ADC · DO alto"
        );
        assert_eq!(
            format_sensor_readout(SensorKind::Pir, Some(&s), false),
            "Sin movimiento"
        );
    }

    #[test]
    fn un_sensor_sin_dato_pinta_guion_y_nunca_cero() {
        let s = muestra(
            r#"{"sensors":{"dht22":{"t":null,"h":60.1},"bmp280":{"t":null,"p":null}}}"#,
        );
        assert_eq!(
            format_sensor_readout(SensorKind::Dht22, Some(&s), false),
            "— · 60.1 %"
        );
        assert_eq!(
            format_sensor_readout(SensorKind::Bmp280, Some(&s), false),
            "— · —"
        );
        // Sensor ausente del mapa y falta de muestras: «—», nunca 0.
        assert_eq!(
            format_sensor_readout(SensorKind::Ldr, Some(&s), false),
            "— · —"
        );
        assert_eq!(format_sensor_readout(SensorKind::Ldr, None, false), "—");
    }

    #[test]
    fn el_noveno_sensor_no_entra_en_la_tabla() {
        let mut cfg = Config::default();
        // Ocho caben; el noveno se queda fuera por MAX_SENSORS.
        let extra = [
            (SensorKind::Dht11, 13, None),
            (SensorKind::Mq1, 32, Some(26)),
            (SensorKind::Mq3, 33, Some(27)),
            (SensorKind::Mq4, 35, Some(14)),
            (SensorKind::Mq5, 36, Some(16)),
            (SensorKind::Mq6, 37, Some(17)),
            (SensorKind::Mq7, 38, Some(18)),
        ];
        for (kind, data, digital) in extra {
            assert!(cfg.add_sensor(kind));
            cfg.set_pin(kind, WireField::Data, Some(data));
            if let Some(pin) = digital {
                cfg.set_pin(kind, WireField::Digital, Some(pin));
            }
        }
        assert_eq!(cfg.sensors.len(), 9);
        assert!(is_sensor_compiled(&cfg, SensorKind::Mq6));
        assert!(
            !is_sensor_compiled(&cfg, SensorKind::Mq7),
            "el noveno no cabe: el firmware lee hasta {MAX_SENSORS}"
        );

        // Sin pin obligatorio tampoco compila, aunque quepa en el límite.
        cfg.set_pin(SensorKind::Mq6, WireField::Digital, None);
        assert!(is_sensor_compiled(&cfg, SensorKind::Mq6));
        cfg.set_pin(SensorKind::Mq6, WireField::Data, None);
        assert!(!is_sensor_compiled(&cfg, SensorKind::Mq6));

        // Desactivado queda fuera siempre.
        cfg.toggle_sensor(SensorKind::Dht22);
        assert!(!is_sensor_compiled(&cfg, SensorKind::Dht22));
    }
}
