mod api;
mod ble;
mod charts;
mod config;
mod link;
mod serial;
mod theme;

use api::ApiLink;
use ble::BleLink;
use charts::{ring, sparkline, trend, RingData, TrendData};
use config::{Config, LinkMode, Server, Theme, MAX_INTERVAL_MS, MIN_INTERVAL_MS};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontFamily, FontId, Frame, Layout, Margin, Pos2,
    Rect, RichText, Sense, Stroke, StrokeKind, Vec2,
};
use link::Link;
use serial::{Event, SerialLink};
use std::collections::VecDeque;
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

#[derive(Clone)]
struct Sample {
    ts: u64,
    t: Option<f32>,
    h: Option<f32>,
    mq_a0: Option<u16>,
    mq_do: Option<u8>,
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
}

impl App {
    fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        let (cfg, notice) = Config::load();
        let (probe_tx, probes) = std::sync::mpsc::channel();
        let ports = serial::available_ports();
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

        let p = self.palette();
        self.top_bar(ctx, p);
        self.log_panel(ctx, p);
        self.sidebar(ctx, p);

        egui::CentralPanel::default()
            .frame(Frame::new().fill(p.bg).inner_margin(Margin {
                left: 18,
                right: 18,
                top: 14,
                bottom: 14,
            }))
            .show(ctx, |ui| match self.tab {
                Tab::Dashboard => self.ui_dashboard(ui, p),
                Tab::Config => self.ui_config(ui, p),
                Tab::Link => self.ui_link(ui, p),
                Tab::Servers => self.ui_servers(ui, p),
                Tab::Data => self.ui_data(ui, p),
            });
    }
}

impl App {
    fn top_bar(&mut self, ctx: &egui::Context, p: Palette) {
        egui::TopBottomPanel::top("barra")
            .frame(Frame::new().fill(p.bg).inner_margin(Margin {
                left: 18,
                right: 18,
                top: 10,
                bottom: 0,
            }))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(self.tab.title())
                                .size(19.0)
                                .strong()
                                .color(p.text),
                        );
                        ui.label(
                            RichText::new(self.tab.subtitle())
                                .size(11.0)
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
                            ("Enlace activo".to_string(), p.ok)
                        } else {
                            ("Sin enlace".to_string(), p.text_faint)
                        };
                        theme::pill(ui, &p, &text, Some(dot));
                    });
                });
                ui.add_space(8.0);
                ui.painter().hline(
                    ui.max_rect().x_range(),
                    ui.max_rect().bottom(),
                    Stroke::new(1.0_f32, p.border),
                );
            });
    }

    fn log_panel(&mut self, ctx: &egui::Context, p: Palette) {
        egui::TopBottomPanel::bottom("estado")
            .frame(Frame::new().fill(p.bg_alt).inner_margin(Margin {
                left: 18,
                right: 18,
                top: 2,
                bottom: 6,
            }))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    theme::overline(ui, &p, "Registro");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let label = if self.log_open { "Ocultar" } else { "Mostrar" };
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(label).size(10.5).color(p.text_muted),
                                )
                                .frame(false),
                            )
                            .clicked()
                        {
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
                if self.log_open {
                    egui::ScrollArea::vertical()
                        .max_height(64.0)
                        .auto_shrink([false, true])
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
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
                        });
                } else {
                    ui.add_space(2.0);
                }
            });
    }

    fn sidebar(&mut self, ctx: &egui::Context, p: Palette) {
        egui::SidePanel::left("menu")
            .resizable(false)
            .exact_width(206.0)
            .frame(Frame::new().fill(p.bg_alt).inner_margin(Margin {
                left: 14,
                right: 14,
                top: 14,
                bottom: 14,
            }))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::hover());
                    ui.painter()
                        .rect_filled(rect, CornerRadius::same(10), p.accent);
                    theme::paint_brand(ui.painter(), rect, p.accent_text);
                    ui.add_space(2.0);
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("SensorNode")
                                .size(15.0)
                                .strong()
                                .color(p.text),
                        );
                        ui.label(
                            RichText::new("RS · Unidad sensorial")
                                .size(9.5)
                                .color(p.text_muted),
                        );
                    });
                });

                ui.add_space(18.0);
                theme::overline(ui, &p, "Navegación");
                ui.add_space(4.0);

                let tabs = [
                    (Tab::Dashboard, "Panel"),
                    (Tab::Config, "Configuración"),
                    (Tab::Link, "Enlace"),
                    (Tab::Servers, "Servidores"),
                    (Tab::Data, "Datos"),
                ];
                for (tab, label) in tabs {
                    if theme::nav_item(ui, &p, self.tab == tab, tab.icon(), label).clicked() {
                        self.tab = tab;
                    }
                    ui.add_space(2.0);
                }

                // Empuja el pie al fondo sin superponerlo a la navegación cuando
                // la ventana es muy baja (p. ej. mosaico de un WM).
                ui.add_space((ui.available_height() - 158.0).max(6.0));
                theme::overline(ui, &p, "Apariencia");
                ui.add_space(6.0);
                if let Some(t) = theme::theme_toggle(ui, &p, self.cfg.theme) {
                    self.set_theme(t);
                }
                ui.add_space(10.0);
                let w = ui.available_width();
                if ui
                    .add_sized(
                        [w, 32.0],
                        egui::Button::new(
                            RichText::new("Guardar en el PC").size(12.0).color(p.text),
                        )
                        .fill(p.card)
                        .stroke(Stroke::new(1.0_f32, p.border))
                        .corner_radius(CornerRadius::same(9)),
                    )
                    .clicked()
                {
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
                                .size(14.0)
                                .strong()
                                .color(p.text),
                        );
                        ui.label(
                            RichText::new(format!(
                                "Inicio {} UTC · {} lecturas almacenadas",
                                charts::clock(self.started),
                                self.readings.len()
                            ))
                            .size(10.5)
                            .color(p.text_muted),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if theme::ghost_button(ui, &p, "Exportar CSV").clicked() {
                            self.save_csv();
                        }
                    });
                });
                ui.add_space(10.0);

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

        let two_rows = ui.available_width() < 860.0;
        if !two_rows {
            ui.columns(4, |cols| {
                kpi_card(
                    &mut cols[0],
                    p,
                    Kpi {
                        title: "Temperatura",
                        value: &fmt_opt(temp_last, 1),
                        unit: "°C",
                        accent: p.temp,
                        spark: &temp_spark,
                        footnote: &temp_foot,
                    },
                );
                kpi_card(
                    &mut cols[1],
                    p,
                    Kpi {
                        title: "Humedad",
                        value: &fmt_opt(hum_last, 1),
                        unit: "%",
                        accent: p.hum,
                        spark: &hum_spark,
                        footnote: &hum_foot,
                    },
                );
                kpi_card(
                    &mut cols[2],
                    p,
                    Kpi {
                        title: "Gas MQ · A0",
                        value: &fmt_opt(gas_last, 0),
                        unit: "ADC",
                        accent: p.gas,
                        spark: &gas_spark,
                        footnote: &gas_foot,
                    },
                );
                kpi_card(
                    &mut cols[3],
                    p,
                    Kpi {
                        title: "Muestras",
                        value: &self.readings.len().to_string(),
                        unit: "lecturas",
                        accent: p.accent,
                        spark: &activity,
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
                        value: &fmt_opt(temp_last, 1),
                        unit: "°C",
                        accent: p.temp,
                        spark: &temp_spark,
                        footnote: &temp_foot,
                    },
                );
                kpi_card(
                    &mut cols[1],
                    p,
                    Kpi {
                        title: "Humedad",
                        value: &fmt_opt(hum_last, 1),
                        unit: "%",
                        accent: p.hum,
                        spark: &hum_spark,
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
                        value: &fmt_opt(gas_last, 0),
                        unit: "ADC",
                        accent: p.gas,
                        spark: &gas_spark,
                        footnote: &gas_foot,
                    },
                );
                kpi_card(
                    &mut cols[1],
                    p,
                    Kpi {
                        title: "Muestras",
                        value: &self.readings.len().to_string(),
                        unit: "lecturas",
                        accent: p.accent,
                        spark: &activity,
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

        theme::card(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Tendencia").size(14.0).strong().color(p.text));
                    ui.label(
                        RichText::new(format!(
                            "{} · {} muestras válidas",
                            self.metric.title(),
                            series.len()
                        ))
                        .size(10.5)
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
                ui.label(RichText::new("Ahora").size(14.0).strong().color(p.text));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (label, color) = if self.link.is_some() {
                        ("Enlace activo", p.ok)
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
                let tf = temp_last
                    .map(|v| ((v + 10.0) / 55.0).clamp(0.0, 1.0))
                    .unwrap_or(0.0);
                ring(
                    ui,
                    size,
                    p,
                    RingData {
                        fraction: tf,
                        color: p.temp,
                        value: &fmt_opt(temp_last, 1),
                        unit: "°C",
                        label: "Temperatura",
                    },
                );
                let hf = hum_last.map(|v| (v / 100.0).clamp(0.0, 1.0)).unwrap_or(0.0);
                ring(
                    ui,
                    size,
                    p,
                    RingData {
                        fraction: hf,
                        color: p.hum,
                        value: &fmt_opt(hum_last, 1),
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
                        .size(14.0)
                        .strong()
                        .color(p.text),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if theme::ghost_button(ui, p, "Ver todo").clicked() {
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
                ui.columns(2, |cols| {
                    let p1 = p;
                    theme::card(&p1).show(&mut cols[0], |ui| {
                        ui.set_width(ui.available_width());
                        ui.set_min_height(206.0);
                        ui.label(RichText::new("Pines GPIO").size(14.0).strong().color(p1.text));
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
                            RichText::new("Muestreo").size(14.0).strong().color(p2.text),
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
                            if theme::ghost_button(ui, &p2, "Ver JSON").clicked() {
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
                    ui.label(RichText::new("Notas de cableado").size(14.0).strong().color(p.text));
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
                            .size(14.0)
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
                        if mode_card(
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
                        if mode_card(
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
                        if mode_card(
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
                                .size(14.0)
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
                                RichText::new("Bluetooth LE").size(14.0).strong().color(p.text),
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
                            ui.label(RichText::new("Wi-Fi").size(14.0).strong().color(p.text));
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
                        .size(15.0)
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
                        .size(15.0)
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
                if theme::ghost_button(ui, &p, "Exportar CSV").clicked() {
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
                            .size(14.0)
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
    footnote: &'a str,
}

fn kpi_card(ui: &mut egui::Ui, p: &Palette, k: Kpi<'_>) {
    theme::card(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(RichText::new(k.title).size(11.5).color(p.text_muted));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                ui.painter().circle_filled(rect.center(), 3.5, k.accent);
            });
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(RichText::new(k.value).size(26.0).color(p.text));
            ui.label(RichText::new(k.unit).size(11.5).color(p.text_muted));
        });
        ui.label(RichText::new(k.footnote).size(10.0).color(p.text_faint));
        ui.add_space(6.0);
        sparkline(ui, 34.0, p, k.spark, k.accent);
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

fn mode_card(
    ui: &mut egui::Ui,
    p: &Palette,
    selected: bool,
    title: &str,
    subtitle: &str,
    badge: &str,
) -> egui::Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 86.0), Sense::click());
    let painter = ui.painter();
    let (bg, border) = if selected {
        (p.accent_soft, p.accent)
    } else if resp.hovered() {
        (p.hover, p.border_strong)
    } else {
        (p.card_alt, p.border)
    };
    painter.rect_filled(rect, CornerRadius::same(12), bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(12),
        Stroke::new(if selected { 1.5_f32 } else { 1.0_f32 }, border),
        StrokeKind::Inside,
    );

    let dot = Pos2::new(rect.left() + 18.0, rect.top() + 22.0);
    painter.circle_stroke(
        dot,
        6.0,
        Stroke::new(1.5_f32, if selected { p.accent } else { p.border_strong }),
    );
    if selected {
        painter.circle_filled(dot, 3.0, p.accent);
    }
    painter.text(
        Pos2::new(rect.left() + 32.0, rect.top() + 22.0),
        Align2::LEFT_CENTER,
        title,
        FontId::new(13.0, FontFamily::Proportional),
        p.text,
    );
    painter.text(
        Pos2::new(rect.left() + 14.0, rect.top() + 44.0),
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
            Pos2::new(rect.right() - bw - 10.0, rect.bottom() - 24.0),
            Vec2::new(bw, 16.0),
        );
        painter.rect_filled(br, CornerRadius::same(8), p.card);
        painter.rect_stroke(
            br,
            CornerRadius::same(8),
            Stroke::new(1.0_f32, p.border),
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
            .with_min_inner_size([900.0, 620.0])
            .with_title("SensorNode RS"),
        ..Default::default()
    };
    eframe::run_native(
        "SensorNode RS",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}
