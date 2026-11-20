//! Configuración persistente de la unidad sensorial.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

/// Tema visual de la aplicación.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Theme {
    #[default]
    Dark,
    Light,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkMode {
    Cable,
    Ble,
    Wifi,
}

impl LinkMode {
    pub fn label(self) -> &'static str {
        match self {
            LinkMode::Cable => "Cable (Serial USB)",
            LinkMode::Ble => "Bluetooth LE",
            LinkMode::Wifi => "Wi-Fi",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Server {
    pub name: String,
    pub url: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Config {
    // Pines del ESP32 (según README: DHT22, MQ A0, MQ DO)
    pub dht22_pin: u8,
    pub mq_a0_pin: u8,
    pub mq_do_pin: u8,
    // Muestreo
    pub sample_interval_ms: u32,
    // Enlace
    pub link: LinkMode,
    pub baud: u32,
    pub serial_port: String,
    pub wifi_ssid: String,
    // Servidores de destino
    pub servers: Vec<Server>,
    /// Tema visual; `default` mantiene compatibles los config.json antiguos.
    #[serde(default)]
    pub theme: Theme,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            dht22_pin: 2,
            mq_a0_pin: 34,
            mq_do_pin: 25,
            sample_interval_ms: 5000,
            link: LinkMode::Cable,
            baud: 115200,
            serial_port: String::new(),
            wifi_ssid: String::new(),
            servers: Vec::new(),
            theme: Theme::Dark,
        }
    }
}

impl Config {
    pub fn path() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("sensornode-rs")
            .join("config.json")
    }

    /// Carga la configuración; si no existe o está corrupta devuelve la de defecto.
    pub fn load() -> (Self, Option<String>) {
        let path = Self::path();
        match fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str::<Config>(&text) {
                Ok(cfg) => (cfg, None),
                Err(e) => (
                    Config::default(),
                    Some(format!("Config corrupta ({}): se usó la de defecto", e)),
                ),
            },
            Err(_) => (Config::default(), None),
        }
    }

    pub fn save(&self) -> Result<PathBuf, String> {
        let path = Self::path();
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)
                .map_err(|e| format!("No se pudo crear {}: {e}", dir.display()))?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        fs::write(&path, json)
            .map_err(|e| format!("No se pudo escribir {}: {e}", path.display()))?;
        Ok(path)
    }

    /// JSON de configuración que se envía al ESP32 por el enlace activo.
    pub fn to_device_payload(&self) -> String {
        serde_json::json!({
            "cmd": "config",
            "dht22_pin": self.dht22_pin,
            "mq_a0_pin": self.mq_a0_pin,
            "mq_do_pin": self.mq_do_pin,
            "interval_ms": self.sample_interval_ms,
        })
        .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_contiene_pines_e_intervalo() {
        let cfg = Config::default();
        let v: serde_json::Value = serde_json::from_str(&cfg.to_device_payload()).unwrap();
        assert_eq!(v["cmd"], "config");
        assert_eq!(v["dht22_pin"], 2);
        assert_eq!(v["mq_a0_pin"], 34);
        assert_eq!(v["mq_do_pin"], 25);
        assert_eq!(v["interval_ms"], 5000);
    }

    #[test]
    fn serializa_y_deserializa() {
        let mut cfg = Config::default();
        cfg.servers.push(Server {
            name: "pi".into(),
            url: "http://10.0.0.2:8080".into(),
        });
        let json = serde_json::to_string(&cfg).unwrap();
        let back: Config = serde_json::from_str(&json).unwrap();
        assert_eq!(back.servers.len(), 1);
        assert_eq!(back.servers[0].url, "http://10.0.0.2:8080");
        assert_eq!(back.link, LinkMode::Cable);
    }

    #[test]
    fn config_antigua_sin_theme_carga_con_oscuro() {
        // config.json generado por v0.1.0: no tiene el campo `theme`.
        let json = r#"{
            "dht22_pin": 2, "mq_a0_pin": 34, "mq_do_pin": 25,
            "sample_interval_ms": 5000, "link": "Cable", "baud": 115200,
            "serial_port": "", "wifi_ssid": "", "servers": []
        }"#;
        let cfg: Config = serde_json::from_str(json).unwrap();
        assert_eq!(cfg.theme, Theme::Dark);
        assert_eq!(cfg.dht22_pin, 2);
    }
}
