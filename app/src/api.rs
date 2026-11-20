//! Enlace Wi-Fi: lectura de la telemetría desde la API HTTP del servidor.
//!
//! El ESP32 publica cada muestra en `POST /api/readings`; la app consulta
//! `GET /api/readings` y alimenta el mismo flujo de eventos que el enlace serie.

use crate::serial::{Event, Reading};
use std::collections::HashSet;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

pub struct ApiLink {
    events: Receiver<Event>,
    stop: Arc<AtomicBool>,
    base: String,
}

struct Target {
    host: String,
    port: u16,
    path: String,
}

fn parse_http(url: &str) -> Result<Target, String> {
    let s = url.trim();
    let rest = s
        .strip_prefix("http://")
        .ok_or("La API debe usar http:// en la LAN (HTTPS aún no está soportado)")?;
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    if authority.is_empty() {
        return Err("URL de API vacía".into());
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) if !h.is_empty() => (
            h.to_string(),
            p.parse::<u16>()
                .map_err(|_| format!("Puerto inválido: {p}"))?,
        ),
        _ => (authority.to_string(), 80),
    };
    Ok(Target {
        host,
        port,
        path: if path.is_empty() {
            "/".into()
        } else {
            path.into()
        },
    })
}

fn dechunk(body: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut rest = body;
    loop {
        let pos = rest
            .windows(2)
            .position(|w| w == b"\r\n")
            .ok_or("Chunked inválido: falta CRLF")?;
        let size_text = std::str::from_utf8(&rest[..pos]).map_err(|_| "Chunked inválido")?;
        let size =
            usize::from_str_radix(size_text.trim(), 16).map_err(|_| "Chunked inválido: tamaño")?;
        rest = &rest[pos + 2..];
        if size == 0 {
            break;
        }
        if rest.len() < size {
            return Err("Chunked truncado".into());
        }
        out.extend_from_slice(&rest[..size]);
        rest = &rest[size..];
        if rest.starts_with(b"\r\n") {
            rest = &rest[2..];
        }
    }
    Ok(out)
}

fn http_get(url: &str, timeout: Duration) -> Result<String, String> {
    let target = parse_http(url)?;
    let addr = format!("{}:{}", target.host, target.port);
    let socket = addr
        .to_socket_addrs()
        .map_err(|e| format!("No se pudo resolver {addr}: {e}"))?
        .next()
        .ok_or_else(|| format!("Sin direcciones para {addr}"))?;
    let mut stream = TcpStream::connect_timeout(&socket, timeout)
        .map_err(|e| format!("No se pudo conectar a {addr}: {e}"))?;
    stream
        .set_read_timeout(Some(timeout))
        .map_err(|e| e.to_string())?;
    stream
        .set_write_timeout(Some(timeout))
        .map_err(|e| e.to_string())?;

    let request = format!(
        "GET {} HTTP/1.0\r\nHost: {}\r\nAccept: application/json\r\nUser-Agent: sensornode-rs/{}\r\nConnection: close\r\n\r\n",
        target.path,
        target.host,
        env!("CARGO_PKG_VERSION")
    );
    stream
        .write_all(request.as_bytes())
        .map_err(|e| format!("Error de escritura: {e}"))?;

    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .map_err(|e| format!("Error de lectura: {e}"))?;
    if raw.is_empty() {
        return Err("Respuesta vacía del servidor".into());
    }
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("Respuesta HTTP sin cabeceras completas")?;
    let head = String::from_utf8_lossy(&raw[..split]).to_string();
    let body = &raw[split + 4..];
    let status = head.lines().next().unwrap_or_default();
    if !status.contains(" 200 ") {
        return Err(format!("HTTP: {status}"));
    }
    if head
        .to_ascii_lowercase()
        .contains("transfer-encoding: chunked")
    {
        let decoded = dechunk(body)?;
        Ok(String::from_utf8_lossy(&decoded).to_string())
    } else {
        Ok(String::from_utf8_lossy(body).to_string())
    }
}

fn parse_readings(body: &str) -> Result<Vec<Reading>, String> {
    let value: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("JSON inválido: {e}"))?;
    let items = if let Some(arr) = value.as_array() {
        arr.clone()
    } else if let Some(arr) = value.get("readings").and_then(|v| v.as_array()) {
        arr.clone()
    } else {
        return Err("La API no devolvió un array ni {readings: [...]}".into());
    };

    let mut out = Vec::new();
    for item in items {
        if let Ok(mut reading) = serde_json::from_value::<Reading>(item) {
            // La API entrega milisegundos; la app trabaja en segundos.
            if let Some(ts) = reading.ts {
                if ts > 10_000_000_000 {
                    reading.ts = Some(ts / 1000);
                }
            }
            out.push(reading);
        }
    }
    Ok(out)
}

impl ApiLink {
    pub fn open(base: &str, interval: Duration) -> Result<Self, String> {
        let base = base.trim().trim_end_matches('/').to_string();
        let endpoint = format!("{base}/api/readings?limit=200");
        parse_http(&endpoint)?; // valida antes de lanzar el hilo

        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let label = format!("WiFi · {base}");

        thread::spawn(move || {
            let interval = interval.max(Duration::from_secs(2));
            let mut opened = false;
            let mut down = false;
            let mut seen: HashSet<String> = HashSet::new();

            loop {
                if flag.load(Ordering::Relaxed) {
                    return;
                }
                match http_get(&endpoint, Duration::from_secs(4))
                    .and_then(|body| parse_readings(&body))
                {
                    Ok(readings) => {
                        if !opened {
                            opened = true;
                            let _ = tx.send(Event::Opened(label.clone()));
                        }
                        if down {
                            down = false;
                            let _ = tx.send(Event::Line("API: conexión recuperada".into()));
                        }
                        for reading in readings {
                            let key = match (reading.ts, reading.seq) {
                                (Some(ts), Some(seq)) => format!("{ts}:{seq}"),
                                (Some(ts), None) => format!("{ts}"),
                                _ => String::new(),
                            };
                            if key.is_empty() || seen.insert(key) {
                                let _ = tx.send(Event::Reading(reading));
                            }
                        }
                        if seen.len() > 4096 {
                            seen.clear();
                        }
                    }
                    Err(err) => {
                        if !opened {
                            let _ = tx.send(Event::Closed(format!(
                                "No se pudo conectar a la API: {err}"
                            )));
                            return;
                        }
                        if !down {
                            down = true;
                            let _ = tx.send(Event::Line(format!("API: {err} (reintentando)")));
                        }
                    }
                }

                // Espera interrumpible para cerrar sin bloquear la UI.
                let mut waited = Duration::ZERO;
                while waited < interval {
                    if flag.load(Ordering::Relaxed) {
                        return;
                    }
                    thread::sleep(Duration::from_millis(200));
                    waited += Duration::from_millis(200);
                }
            }
        });

        Ok(Self {
            events: rx,
            stop,
            base,
        })
    }

    pub fn poll(&self) -> Vec<Event> {
        let mut out = Vec::new();
        while let Ok(ev) = self.events.try_recv() {
            out.push(ev);
        }
        out
    }

    pub fn send(&self, _line: &str) -> Result<(), String> {
        Err("El enlace Wi-Fi es de solo lectura; configura por cable o BLE".into())
    }

    pub fn close(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    pub fn label(&self) -> String {
        format!("WiFi · {}", self.base)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parsea_url_http() {
        let t = parse_http("http://192.168.1.174:8080/api/readings?limit=200").unwrap();
        assert_eq!(t.host, "192.168.1.174");
        assert_eq!(t.port, 8080);
        assert_eq!(t.path, "/api/readings?limit=200");
        assert!(parse_http("https://example.com").is_err());
    }

    #[test]
    fn dechunk_basico() {
        let body = b"4\r\n{\"a\"\r\n3\r\n:1}\r\n0\r\n\r\n";
        let out = dechunk(body).unwrap();
        assert_eq!(String::from_utf8(out).unwrap(), "{\"a\":1}");
    }

    #[test]
    fn lee_de_un_servidor_http_real() {
        use std::io::{Read as _, Write as _};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        thread::spawn(move || {
            if let Ok((mut socket, _)) = listener.accept() {
                let mut buf = [0u8; 1024];
                let _ = socket.read(&mut buf);
                let body = r#"{"readings":[{"ts":1763590000123,"temp":24.1,"hum":60.2,"gas":1300,"mq_do":0}]}"#;
                let response = format!(
                    "HTTP/1.0 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = socket.write_all(response.as_bytes());
            }
        });

        let link = ApiLink::open(&format!("http://{addr}"), Duration::from_secs(2)).unwrap();
        let mut opened = false;
        let mut reading = false;
        for _ in 0..50 {
            for event in link.poll() {
                match event {
                    Event::Opened(_) => opened = true,
                    Event::Reading(r) => {
                        assert_eq!(r.t, Some(24.1));
                        assert_eq!(r.ts, Some(1763590000));
                        reading = true;
                    }
                    _ => {}
                }
            }
            if opened && reading {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        link.close();
        assert!(opened, "no llegó Event::Opened");
        assert!(reading, "no llegó la muestra");
    }

    #[test]
    fn parsea_respuesta_de_la_api() {
        let body = r#"{"readings":[{"ts":1763590000123,"temp":24.1,"hum":60.2,"gas":1300,"mq_do":0},{"ts":1763590005123,"t":24.2,"h":60.0,"mq_a0":1305}]}"#;
        let readings = parse_readings(body).unwrap();
        assert_eq!(readings.len(), 2);
        assert_eq!(readings[0].ts, Some(1763590000));
        assert_eq!(readings[1].mq_a0, Some(1305.0));
    }
}
