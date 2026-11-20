//! Abstracción de los tres enlaces: cable serie, Bluetooth LE y Wi-Fi (API).

use crate::api::ApiLink;
use crate::ble::BleLink;
use crate::serial::{Event, SerialLink};

pub enum Link {
    Serial(SerialLink),
    Ble(BleLink),
    Api(ApiLink),
}

impl Link {
    pub fn poll(&self) -> Vec<Event> {
        match self {
            Link::Serial(l) => l.poll(),
            Link::Ble(l) => l.poll(),
            Link::Api(l) => l.poll(),
        }
    }

    pub fn send(&self, line: &str) -> Result<(), String> {
        match self {
            Link::Serial(l) => l.send(line),
            Link::Ble(l) => l.send(line),
            Link::Api(l) => l.send(line),
        }
    }

    pub fn close(&self) {
        match self {
            Link::Serial(l) => l.close(),
            Link::Ble(l) => l.close(),
            Link::Api(l) => l.close(),
        }
    }

    /// Solo serie y BLE pueden enviar comandos; Wi-Fi es de solo lectura.
    pub fn writable(&self) -> bool {
        !matches!(self, Link::Api(_))
    }

    pub fn label(&self) -> String {
        match self {
            Link::Serial(l) => format!("Cable · {}", l.port),
            Link::Ble(l) => l.label(),
            Link::Api(l) => l.label(),
        }
    }
}
