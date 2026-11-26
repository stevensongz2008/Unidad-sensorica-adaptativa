//! Enlace serie con el ESP32: lectura de líneas JSON y envío de comandos.

use serde::Deserialize;
use std::io::{BufRead, BufReader, Write};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

/// Acepta `true/false` (firmware) o `0/1` (la API los guarda como entero).
fn de_opt_bool<'de, D>(deserializer: D) -> Result<Option<bool>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(match value {
        Some(serde_json::Value::Bool(b)) => Some(b),
        Some(serde_json::Value::Number(n)) => Some(n.as_i64().unwrap_or(0) != 0),
        _ => None,
    })
}

/// Lectura recibida del ESP32.
/// Protocolo: una línea JSON por muestra, ej. {"t":25.3,"h":60.1,"mq_a0":1234,"mq_do":1}
#[derive(Deserialize, Clone, Debug, Default)]
pub struct Reading {
    /// Marca de tiempo en segundos (la API la entrega en ms; se normaliza antes).
    #[serde(default, alias = "epoch", alias = "timestamp")]
    pub ts: Option<u64>,
    /// Contador de muestras del ESP32; útil para deduplicar la API.
    #[serde(default)]
    pub seq: Option<u32>,
    #[serde(default, alias = "temp", alias = "temperature")]
    pub t: Option<f32>,
    #[serde(default, alias = "hum", alias = "humidity")]
    pub h: Option<f32>,
    #[serde(default, alias = "gas", alias = "mqA0", alias = "adc")]
    pub mq_a0: Option<f32>,
    #[serde(default, alias = "mqDo", alias = "do")]
    pub mq_do: Option<u8>,
    /// Reporte explícito del firmware; la API lo entrega como 0/1.
    #[serde(default, alias = "dhtOk", deserialize_with = "de_opt_bool")]
    pub dht_ok: Option<bool>,
}

pub enum Event {
    Opened(String),
    Line(String),
    Reading(Reading),
    Closed(String),
}

enum Cmd {
    Write(String),
    Close,
}

pub struct SerialLink {
    cmd_tx: Sender<Cmd>,
    events: Receiver<Event>,
    pub port: String,
}

impl SerialLink {
    pub fn open(port: &str, baud: u32) -> Result<Self, String> {
        let builder = serialport::new(port, baud).timeout(Duration::from_millis(100));
        let reader_port = builder
            .open()
            .map_err(|e| format!("No se pudo abrir {port}: {e}"))?;
        let mut write_port = reader_port
            .try_clone()
            .map_err(|e| format!("No se pudo clonar el puerto: {e}"))?;

        let (cmd_tx, cmd_rx) = mpsc::channel::<Cmd>();
        let (ev_tx, ev_rx) = mpsc::channel::<Event>();

        let port_name = port.to_string();
        thread::spawn(move || {
            let mut reader = BufReader::new(reader_port);
            let _ = ev_tx.send(Event::Opened(port_name.clone()));
            loop {
                // Comandos pendientes hacia el dispositivo.
                loop {
                    match cmd_rx.try_recv() {
                        Ok(Cmd::Write(line)) => {
                            let _ = write_port.write_all(format!("{line}\n").as_bytes());
                            let _ = write_port.flush();
                        }
                        Ok(Cmd::Close) => {
                            let _ =
                                ev_tx.send(Event::Closed("Enlace cerrado por el usuario".into()));
                            return;
                        }
                        Err(TryRecvError::Empty) => break,
                        Err(TryRecvError::Disconnected) => return,
                    }
                }

                let mut line = String::new();
                match reader.read_line(&mut line) {
                    Ok(0) => {
                        let _ = ev_tx.send(Event::Closed("El dispositivo cerró el puerto".into()));
                        return;
                    }
                    Ok(_) => {
                        let trimmed = line.trim();
                        if trimmed.is_empty() {
                            continue;
                        }
                        if let Ok(reading) = serde_json::from_str::<Reading>(trimmed) {
                            let _ = ev_tx.send(Event::Reading(reading));
                        } else {
                            let _ = ev_tx.send(Event::Line(trimmed.to_string()));
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::TimedOut => continue,
                    Err(e) => {
                        let _ = ev_tx.send(Event::Closed(format!("Error de lectura: {e}")));
                        return;
                    }
                }
            }
        });

        Ok(Self {
            cmd_tx,
            events: ev_rx,
            port: port.to_string(),
        })
    }

    pub fn send(&self, line: &str) -> Result<(), String> {
        self.cmd_tx
            .send(Cmd::Write(line.to_string()))
            .map_err(|_| "El enlace serie está cerrado".to_string())
    }

    /// Drena los eventos disponibles (no bloquea).
    pub fn poll(&self) -> Vec<Event> {
        let mut out = Vec::new();
        while let Ok(ev) = self.events.try_recv() {
            out.push(ev);
        }
        out
    }

    pub fn close(&self) {
        let _ = self.cmd_tx.send(Cmd::Close);
    }
}

impl Drop for SerialLink {
    fn drop(&mut self) {
        let _ = self.cmd_tx.send(Cmd::Close);
    }
}

/// Prueba TCP simple (sin dependencias HTTP) contra host:puerto de un servidor.
pub fn probe_server(url: &str, timeout: Duration) -> Result<String, String> {
    let (host, port) = parse_host_port(url)?;
    let addr = format!("{host}:{port}");
    let started = Instant::now();
    match std::net::TcpStream::connect_timeout(
        &addr
            .parse()
            .map_err(|_| format!("Dirección inválida: {addr}"))?,
        timeout,
    ) {
        Ok(_) => Ok(format!("OK — {} ms", started.elapsed().as_millis())),
        Err(e) => Err(format!("Sin conexión: {e}")),
    }
}

fn parse_host_port(url: &str) -> Result<(String, u16), String> {
    let s = url.trim();
    let s = s
        .strip_prefix("https://")
        .or_else(|| s.strip_prefix("http://"))
        .unwrap_or(s);
    let s = s.split('/').next().unwrap_or(s);
    if s.is_empty() {
        return Err("URL vacía".into());
    }
    match s.rsplit_once(':') {
        Some((host, port)) if !host.is_empty() => {
            let port: u16 = port
                .parse()
                .map_err(|_| format!("Puerto inválido: {port}"))?;
            Ok((host.to_string(), port))
        }
        _ => Ok((s.to_string(), 80)),
    }
}

pub fn available_ports() -> Vec<String> {
    serialport::available_ports()
        .map(|ports| ports.into_iter().map(|p| p.port_name).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parsea_urls_con_y_sin_esquema() {
        assert_eq!(
            parse_host_port("http://192.168.1.50:8080").unwrap(),
            ("192.168.1.50".into(), 8080)
        );
        assert_eq!(
            parse_host_port("https://pi.local/").unwrap(),
            ("pi.local".into(), 80)
        );
        assert_eq!(
            parse_host_port("10.0.0.2:9000").unwrap(),
            ("10.0.0.2".into(), 9000)
        );
        assert!(parse_host_port("").is_err());
    }

    #[test]
    fn lee_linea_de_muestra() {
        let r: Reading =
            serde_json::from_str(r#"{"t":24.7,"h":58.2,"mq_a0":1380,"mq_do":1}"#).unwrap();
        assert_eq!(r.t, Some(24.7));
        assert_eq!(r.mq_a0, Some(1380.0));
    }

    #[test]
    fn muestra_parcial_no_falla() {
        let r: Reading = serde_json::from_str(r#"{"mq_a0":900}"#).unwrap();
        assert_eq!(r.t, None);
        assert_eq!(r.mq_a0, Some(900.0));
    }

    #[test]
    fn acepta_aliases_de_la_api() {
        let line = r#"{"ts":1763590000,"seq":7,"temp":24.1,"humidity":61.5,"gas":1500,"mqDo":1}"#;
        let r: Reading = serde_json::from_str(line).unwrap();
        assert_eq!(r.ts, Some(1763590000));
        assert_eq!(r.seq, Some(7));
        assert_eq!(r.t, Some(24.1));
        assert_eq!(r.h, Some(61.5));
        assert_eq!(r.mq_a0, Some(1500.0));
        assert_eq!(r.mq_do, Some(1));
    }

    /// Línea real del firmware (firmware/sensornode v0.1.0): nulls y campos extra.
    #[test]
    fn compatible_con_el_firmware() {
        let line = r#"{"t":24.7,"h":58.2,"mq_a0":1380,"mq_do":1,"mq_mv":1112,"mq_rs":18970,"dht_ok":true,"seq":42,"up":210}"#;
        let r: Reading = serde_json::from_str(line).unwrap();
        assert_eq!(r.t, Some(24.7));
        assert_eq!(r.h, Some(58.2));
        assert_eq!(r.mq_do, Some(1));
        assert_eq!(r.dht_ok, Some(true));

        let faulty = r#"{"t":null,"h":null,"mq_a0":1380,"mq_do":1,"mq_mv":1112,"mq_rs":null,"dht_ok":false,"seq":43,"up":215}"#;
        let r: Reading = serde_json::from_str(faulty).unwrap();
        assert_eq!(r.t, None);
        assert_eq!(r.h, None);
        assert_eq!(r.mq_a0, Some(1380.0));
        assert_eq!(r.dht_ok, Some(false));
    }

    #[test]
    fn dht_ok_acepta_entero_de_la_api() {
        let r: Reading = serde_json::from_str(r#"{"t":24.0,"h":60.0,"dht_ok":1}"#).unwrap();
        assert_eq!(r.dht_ok, Some(true));
        let r: Reading = serde_json::from_str(r#"{"mq_a0":500,"dht_ok":0}"#).unwrap();
        assert_eq!(r.dht_ok, Some(false));
        let r: Reading = serde_json::from_str(r#"{"mq_a0":500}"#).unwrap();
        assert_eq!(r.dht_ok, None);
    }
}
