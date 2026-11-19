mod config;
mod serial;

use config::{Config, LinkMode, Server};
use eframe::egui;
use serial::{Event, SerialLink};
use std::collections::VecDeque;
use std::sync::mpsc::Receiver;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MAX_READINGS: usize = 5000;

#[derive(PartialEq, Eq, Clone, Copy)]
enum Tab {
    Config,
    Link,
    Servers,
    Data,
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
    link: Option<SerialLink>,
    status: String,
    log: VecDeque<String>,
    readings: VecDeque<Sample>,
    notice: Option<String>,
    probes: Receiver<(usize, String)>,
    probe_tx: std::sync::mpsc::Sender<(usize, String)>,
    probe_result: Option<(usize, String)>,
}

impl App {
    fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        let (cfg, notice) = Config::load();
        let (probe_tx, probes) = std::sync::mpsc::channel();
        let ports = serial::available_ports();
        Self {
            cfg,
            tab: Tab::Config,
            ports,
            link: None,
            status: "Desconectado".into(),
            log: VecDeque::new(),
            readings: VecDeque::new(),
            notice,
            probes,
            probe_tx,
            probe_result: None,
        }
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
        let port = self.cfg.serial_port.clone();
        if port.trim().is_empty() {
            return Err("Selecciona un puerto serie".into());
        }
        if let Some(old) = self.link.take() {
            old.close();
        }
        let link = SerialLink::open(port.trim(), self.cfg.baud)?;
        self.push_log(format!("Conectado a {} @ {}", link.port, self.cfg.baud));
        self.link = Some(link);
        Ok(())
    }

    fn disconnect(&mut self) {
        if let Some(link) = self.link.take() {
            link.close();
            self.push_log(format!("Desconectado de {}", link.port));
        }
        self.set_status("Desconectado");
    }

    fn poll_link(&mut self) {
        let Some(link) = &self.link else { return };
        let events = link.poll();
        let mut closed: Option<String> = None;
        for ev in events {
            match ev {
                Event::Opened(port) => {
                    let baud = self.cfg.baud;
                    self.set_status(format!("Conectado — {port} @ {baud}"));
                }
                Event::Line(l) => self.push_log(format!("< {l}")),
                Event::Reading(r) => {
                    self.readings.push_back(Sample {
                        ts: now_secs(),
                        t: r.t,
                        h: r.h,
                        mq_a0: r.mq_a0,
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

    fn send_config(&mut self) {
        let payload = self.cfg.to_device_payload();
        match self.link.as_ref().map(|l| l.send(&payload)) {
            Some(Ok(())) => {
                self.push_log(format!("> {payload}"));
                self.notice = Some("Configuración enviada al dispositivo".into());
            }
            Some(Err(e)) => self.notice = Some(format!("No se pudo enviar: {e}")),
            None => self.notice = Some("Conecta primero un enlace serie".into()),
        }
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
            let res = serial::probe_server(&server.url, Duration::from_millis(900))
                .unwrap_or_else(|e| e);
            let _ = tx.send((idx, res));
        });
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_link();
        while let Ok(res) = self.probes.try_recv() {
            self.probe_result = Some(res);
        }
        if self.link.is_some() {
            // Refresco periódico mientras hay enlace activo.
            ctx.request_repaint_after(Duration::from_millis(150));
        }

        egui::TopBottomPanel::top("barra").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("SensorNode RS");
                ui.separator();
                ui.label(format!("ESP32: {}", self.status));
                ui.separator();
                ui.label(format!("Muestras: {}", self.readings.len()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if self.link.is_some() {
                        if ui.button("Desconectar").clicked() {
                            self.disconnect();
                        }
                    }
                });
            });
        });

        egui::TopBottomPanel::bottom("estado").show(ctx, |ui| {
            if let Some(n) = &self.notice {
                ui.label(n);
            }
            ui.separator();
            egui::ScrollArea::vertical()
                .max_height(90.0)
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    for line in &self.log {
                        ui.label(line);
                    }
                });
        });

        egui::SidePanel::left("menu").resizable(false).show(ctx, |ui| {
            ui.add_space(6.0);
            ui.selectable_value(&mut self.tab, Tab::Config, "Configuración");
            ui.selectable_value(&mut self.tab, Tab::Link, "Enlace");
            ui.selectable_value(&mut self.tab, Tab::Servers, "Servidores");
            ui.selectable_value(&mut self.tab, Tab::Data, "Datos");
            ui.add_space(10.0);
            ui.separator();
            if ui.button("Guardar configuración").clicked() {
                self.notice = Some(match self.cfg.save() {
                    Ok(p) => format!("Guardado en {}", p.display()),
                    Err(e) => e,
                });
            }
        });

        egui::CentralPanel::default().show(ctx, |ui| match self.tab {
            Tab::Config => self.ui_config(ui),
            Tab::Link => self.ui_link(ui),
            Tab::Servers => self.ui_servers(ui),
            Tab::Data => self.ui_data(ui),
        });
    }
}

impl App {
    fn ui_config(&mut self, ui: &mut egui::Ui) {
        ui.heading("Sensores y muestreo");
        egui::Grid::new("pines").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
            ui.label("DHT22 (DATA) — GPIO");
            ui.add(egui::DragValue::new(&mut self.cfg.dht22_pin).range(0..=39));
            ui.end_row();

            ui.label("MQ (A0, analógico) — GPIO");
            ui.add(egui::DragValue::new(&mut self.cfg.mq_a0_pin).range(0..=39));
            ui.end_row();

            ui.label("MQ (DO, digital) — GPIO");
            ui.add(egui::DragValue::new(&mut self.cfg.mq_do_pin).range(0..=39));
            ui.end_row();

            ui.label("Intervalo de muestreo (ms)");
            ui.add(
                egui::DragValue::new(&mut self.cfg.sample_interval_ms)
                    .range(200..=600_000)
                    .speed(50.0),
            );
            ui.end_row();
        });

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button("Enviar configuración al ESP32").clicked() {
                self.send_config();
            }
            if ui.button("Ver JSON").clicked() {
                self.notice = Some(self.cfg.to_device_payload());
            }
        });

        ui.add_space(12.0);
        ui.separator();
        ui.label("Notas:");
        ui.label("• Los pines deben coincidir con el cableado del firmware.");
        ui.label("• ADC1 en GPIO32–39 es obligatorio para MQ en modo analógico.");
    }

    fn ui_link(&mut self, ui: &mut egui::Ui) {
        ui.heading("Modo de enlace");
        ui.horizontal(|ui| {
            ui.radio_value(&mut self.cfg.link, LinkMode::Cable, LinkMode::Cable.label());
            ui.radio_value(&mut self.cfg.link, LinkMode::Ble, LinkMode::Ble.label());
            ui.radio_value(&mut self.cfg.link, LinkMode::Wifi, LinkMode::Wifi.label());
        });
        ui.add_space(8.0);

        match self.cfg.link {
            LinkMode::Cable => {
                ui.horizontal(|ui| {
                    ui.label("Puerto:");
                    egui::ComboBox::from_id_salt("puerto")
                        .selected_text(if self.cfg.serial_port.is_empty() {
                            "—".to_string()
                        } else {
                            self.cfg.serial_port.clone()
                        })
                        .show_ui(ui, |ui| {
                            for p in &self.ports {
                                let p = p.clone();
                                ui.selectable_value(&mut self.cfg.serial_port, p.clone(), p);
                            }
                        });
                    if ui.button("↻").clicked() {
                        self.ports = serial::available_ports();
                    }
                    ui.label("Baudios:");
                    ui.add(egui::DragValue::new(&mut self.cfg.baud).range(9600..=921_600));
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if self.link.is_none() {
                        if ui.button("Conectar").clicked() {
                            if let Err(e) = self.connect() {
                                self.notice = Some(e);
                            }
                        }
                    } else if ui.button("Desconectar").clicked() {
                        self.disconnect();
                    }
                    ui.label(format!("Estado: {}", self.status));
                });
                ui.add_space(6.0);
                ui.label("Los dispositivos suelen aparecer como /dev/ttyUSB0 o /dev/ttyACM0.");
                ui.label("Si no aparecen, verifica el grupo uucp/dialout.");
            }
            LinkMode::Ble => {
                ui.label("Pendiente (v0.2): escaneo BLE y GATT sobre el servicio del ESP32.");
                ui.label("Mientras tanto utiliza el enlace Cable.");
            }
            LinkMode::Wifi => {
                egui::Grid::new("wifi").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
                    ui.label("SSID");
                    ui.text_edit_singleline(&mut self.cfg.wifi_ssid);
                    ui.end_row();
                });
                ui.label("Pendiente (v0.2): aprovisionamiento Wi-Fi y envío MQTT/HTTP.");
            }
        }
    }

    fn ui_servers(&mut self, ui: &mut egui::Ui) {
        ui.heading("Servidores de destino");
        ui.label("La Raspberry Pi 4 recibe la telemetría y sirve el dashboard.");
        ui.add_space(6.0);

        let mut remove: Option<usize> = None;
        let mut probe: Option<usize> = None;
        for (i, s) in self.cfg.servers.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut s.name).desired_width(140.0).hint_text("nombre"));
                ui.add(egui::TextEdit::singleline(&mut s.url).desired_width(300.0).hint_text("http://192.168.1.50:8080"));
                if ui.button("Probar").clicked() {
                    probe = Some(i);
                }
                if ui.button("Eliminar").clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            self.cfg.servers.remove(i);
        }
        if let Some(i) = probe {
            self.probe(i);
        }

        if let Some((i, res)) = &self.probe_result {
            if let Some(s) = self.cfg.servers.get(*i) {
                ui.label(format!("{} → {}", s.name, res));
            }
        }

        ui.add_space(6.0);
        if ui.button("Añadir servidor").clicked() {
            self.cfg.servers.push(Server {
                name: format!("Servidor {}", self.cfg.servers.len() + 1),
                url: String::new(),
            });
        }
    }

    fn ui_data(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("Datos recibidos");
            if ui.button("Exportar CSV").clicked() {
                self.save_csv();
            }
            if ui.button("Limpiar").clicked() {
                self.readings.clear();
            }
        });
        ui.add_space(6.0);

        if self.readings.is_empty() {
            ui.label("Sin datos. Conecta el ESP32 por cable y espera las primeras líneas JSON.");
            return;
        }

        egui::ScrollArea::vertical().show(ui, |ui| {
            egui::Grid::new("datos").num_columns(5).striped(true).show(ui, |ui| {
                ui.strong("Hora (UTC)");
                ui.strong("T °C");
                ui.strong("H %");
                ui.strong("MQ A0");
                ui.strong("MQ DO");
                ui.end_row();

                for s in self.readings.iter().rev().take(500) {
                    ui.label(fmt_time(s.ts));
                    ui.label(opt_f32(s.t));
                    ui.label(opt_f32(s.h));
                    ui.label(s.mq_a0.map(|v| v.to_string()).unwrap_or_default());
                    ui.label(s.mq_do.map(|v| v.to_string()).unwrap_or_default());
                    ui.end_row();
                }
            });
        });
    }
}

fn opt_f32(v: Option<f32>) -> String {
    v.map(|v| format!("{v:.1}")).unwrap_or_default()
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn fmt_time(epoch: u64) -> String {
    let secs = epoch % 86_400;
    format!("{:02}:{:02}:{:02}", secs / 3600, (secs % 3600) / 60, secs % 60)
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([960.0, 680.0])
            .with_min_inner_size([720.0, 480.0])
            .with_title("SensorNode RS"),
        ..Default::default()
    };
    eframe::run_native(
        "SensorNode RS",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}
