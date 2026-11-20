//! Enlace Bluetooth LE: servicio NUS del ESP32 (notificaciones JSON + comandos).
//!
//! El firmware trocea cada línea JSON en notificaciones de 20 bytes; aquí se
//! reensambla por '\n'. Los comandos se envían en trozos de 20 bytes y el
//! firmware los acumula hasta '\n'.

use crate::serial::{Event, Reading};
use btleplug::api::{Central, Manager as _, Peripheral as _, ScanFilter, WriteType};
use btleplug::platform::{Manager, Peripheral};
use futures::StreamExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};
use tokio::sync::mpsc::unbounded_channel;
use uuid::Uuid;

const TX_UUID: &str = "6e400003-b5a3-f393-e0a9-e50e24dcca9e";
const RX_UUID: &str = "6e400002-b5a3-f393-e0a9-e50e24dcca9e";
const CHUNK: usize = 20;

pub struct BleLink {
    events: Receiver<Event>,
    commands: tokio::sync::mpsc::UnboundedSender<String>,
    stop: Arc<AtomicBool>,
    name: String,
}

fn parse_reading(line: &str) -> Option<Reading> {
    let reading: Reading = serde_json::from_str(line).ok()?;
    if reading.t.is_none()
        && reading.h.is_none()
        && reading.mq_a0.is_none()
        && reading.mq_do.is_none()
    {
        return None;
    }
    Some(reading)
}

async fn write_chunks(
    peripheral: &Peripheral,
    rx: &btleplug::api::Characteristic,
    line: &str,
) -> Result<(), String> {
    let mut data = line.as_bytes().to_vec();
    data.push(b'\n');
    for chunk in data.chunks(CHUNK) {
        peripheral
            .write(rx, chunk, WriteType::WithResponse)
            .await
            .map_err(|e| format!("No se pudo escribir el comando BLE: {e}"))?;
    }
    Ok(())
}

async fn find_device(
    adapter: &btleplug::platform::Adapter,
    name: &str,
) -> Result<Peripheral, String> {
    adapter
        .start_scan(ScanFilter::default())
        .await
        .map_err(|e| format!("No se pudo escanear BLE: {e}"))?;
    let deadline = Instant::now() + Duration::from_secs(10);

    loop {
        let peripherals = adapter
            .peripherals()
            .await
            .map_err(|e| format!("Error listando dispositivos BLE: {e}"))?;
        for peripheral in peripherals {
            if let Ok(Some(props)) = peripheral.properties().await {
                if props.local_name.as_deref() == Some(name) {
                    let _ = adapter.stop_scan().await;
                    return Ok(peripheral);
                }
            }
        }
        if Instant::now() >= deadline {
            let _ = adapter.stop_scan().await;
            return Err(format!("No se encontró el dispositivo BLE «{name}»"));
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
    }
}

async fn run(
    name: String,
    tx: std::sync::mpsc::Sender<Event>,
    mut commands: tokio::sync::mpsc::UnboundedReceiver<String>,
    stop: Arc<AtomicBool>,
) -> Result<(), String> {
    let manager = Manager::new()
        .await
        .map_err(|e| format!("BLE no disponible: {e}"))?;
    let adapters = manager
        .adapters()
        .await
        .map_err(|e| format!("No se pudieron listar adaptadores: {e}"))?;
    let adapter = adapters
        .into_iter()
        .next()
        .ok_or("No hay adaptador Bluetooth disponible")?;

    let peripheral = find_device(&adapter, &name).await?;
    peripheral
        .connect()
        .await
        .map_err(|e| format!("No se pudo conectar a «{name}»: {e}"))?;
    peripheral
        .discover_services()
        .await
        .map_err(|e| format!("No se pudieron descubrir servicios: {e}"))?;

    let tx_uuid = Uuid::parse_str(TX_UUID).map_err(|e| e.to_string())?;
    let rx_uuid = Uuid::parse_str(RX_UUID).map_err(|e| e.to_string())?;
    let characteristics = peripheral.characteristics();
    let tx_char = characteristics
        .iter()
        .find(|c| c.uuid == tx_uuid)
        .cloned()
        .ok_or("El dispositivo no expone la característica TX del servicio NUS")?;
    let rx_char = characteristics
        .iter()
        .find(|c| c.uuid == rx_uuid)
        .cloned()
        .ok_or("El dispositivo no expone la característica RX del servicio NUS")?;

    peripheral
        .subscribe(&tx_char)
        .await
        .map_err(|e| format!("No se pudo suscribir a las notificaciones: {e}"))?;

    let _ = tx.send(Event::Opened(format!("BLE · {name}")));

    let mut notifications = peripheral
        .notifications()
        .await
        .map_err(|e| format!("No se pudo abrir el flujo de notificaciones: {e}"))?;
    let mut buffer: Vec<u8> = Vec::new();

    loop {
        tokio::select! {
            maybe = notifications.next() => {
                match maybe {
                    Some(n) if n.uuid == tx_uuid => {
                        for byte in n.value {
                            if byte == b'\n' {
                                if !buffer.is_empty() {
                                    let line = String::from_utf8_lossy(&buffer).trim().to_string();
                                    buffer.clear();
                                    if !line.is_empty() {
                                        match parse_reading(&line) {
                                            Some(reading) => { let _ = tx.send(Event::Reading(reading)); }
                                            None => { let _ = tx.send(Event::Line(line)); }
                                        }
                                    }
                                }
                            } else if buffer.len() < 4096 {
                                buffer.push(byte);
                            } else {
                                buffer.clear();
                            }
                        }
                    }
                    Some(_) => {}
                    None => break,
                }
            }
            command = commands.recv() => {
                match command {
                    Some(line) => write_chunks(&peripheral, &rx_char, &line).await?,
                    None => break,
                }
            }
            _ = tokio::time::sleep(Duration::from_millis(300)) => {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                if !peripheral.is_connected().await.unwrap_or(false) {
                    break;
                }
            }
        }
        if stop.load(Ordering::Relaxed) {
            break;
        }
    }

    let _ = peripheral.disconnect().await;
    let _ = tx.send(Event::Closed("Enlace BLE cerrado".into()));
    Ok(())
}

impl BleLink {
    pub fn open(name: &str) -> Result<Self, String> {
        let name = name.trim().to_string();
        if name.is_empty() {
            return Err("Configura el nombre BLE del dispositivo".into());
        }
        let (events_tx, events_rx) = mpsc::channel();
        let (commands_tx, commands_rx) = unbounded_channel();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let thread_name = name.clone();

        thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build();
            let result = match runtime {
                Ok(rt) => rt.block_on(run(thread_name, events_tx.clone(), commands_rx, flag)),
                Err(e) => Err(format!("No se pudo iniciar el runtime BLE: {e}")),
            };
            if let Err(err) = result {
                let _ = events_tx.send(Event::Closed(format!("BLE: {err}")));
            }
        });

        Ok(Self {
            events: events_rx,
            commands: commands_tx,
            stop,
            name,
        })
    }

    pub fn poll(&self) -> Vec<Event> {
        let mut out = Vec::new();
        while let Ok(ev) = self.events.try_recv() {
            out.push(ev);
        }
        out
    }

    pub fn send(&self, line: &str) -> Result<(), String> {
        self.commands
            .send(line.to_string())
            .map_err(|_| "El enlace BLE está cerrado".to_string())
    }

    pub fn close(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    pub fn label(&self) -> String {
        format!("BLE · {}", self.name)
    }
}
