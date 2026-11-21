//! Configuración persistente de la unidad sensorial.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

/// Límites que impone el firmware (`firmware/sensornode/settings.h`).
/// El DHT22 no refresca más rápido de 2 s.
pub const MIN_INTERVAL_MS: u32 = 2_000;
pub const MAX_INTERVAL_MS: u32 = 600_000;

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

fn default_server_url() -> String {
    "http://192.168.1.174:8080".to_string()
}

fn default_ble_name() -> String {
    "SensorNode-RS".to_string()
}

fn default_true() -> bool {
    true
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
    // Wi-Fi y telemetría HTTP del ESP32
    #[serde(default)]
    pub wifi_enabled: bool,
    #[serde(default)]
    pub wifi_ssid: String,
    #[serde(default)]
    pub wifi_pass: String,
    #[serde(default = "default_server_url")]
    pub server_url: String,
    // Bluetooth LE del ESP32
    #[serde(default = "default_true")]
    pub ble_enabled: bool,
    #[serde(default = "default_ble_name")]
    pub ble_name: String,
    // Servidores de destino
    pub servers: Vec<Server>,
    /// Tema visual; `default` mantiene compatibles los config.json antiguos.
    #[serde(default)]
    pub theme: Theme,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            dht22_pin: 4,
            mq_a0_pin: 34,
            mq_do_pin: 25,
            sample_interval_ms: 5000,
            link: LinkMode::Cable,
            baud: 115200,
            serial_port: String::new(),
            wifi_enabled: false,
            wifi_ssid: String::new(),
            wifi_pass: String::new(),
            server_url: default_server_url(),
            ble_enabled: true,
            ble_name: default_ble_name(),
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
                Ok(mut cfg) => {
                    cfg.sanitize();
                    (cfg, None)
                }
                Err(e) => (
                    Config::default(),
                    Some(format!("Config corrupta ({}): se usó la de defecto", e)),
                ),
            },
            Err(_) => (Config::default(), None),
        }
    }

    /// Acota valores que el firmware rechazaría (p. ej. config.json antiguos).
    pub fn sanitize(&mut self) {
        self.sample_interval_ms = self
            .sample_interval_ms
            .clamp(MIN_INTERVAL_MS, MAX_INTERVAL_MS);
    }

    pub fn save(&self) -> Result<PathBuf, String> {
        let path = Self::path();
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)
                .map_err(|e| format!("No se pudo crear {}: {e}", dir.display()))?;
        }
        let mut snapshot = self.clone();
        snapshot.sanitize();
        let json = serde_json::to_string_pretty(&snapshot).map_err(|e| e.to_string())?;
        fs::write(&path, json)
            .map_err(|e| format!("No se pudo escribir {}: {e}", path.display()))?;
        Ok(path)
    }

    /// Comando Wi-Fi para el ESP32 (se envía por cable o BLE).
    pub fn to_wifi_payload(&self) -> String {
        serde_json::json!({
            "cmd": "wifi",
            "enabled": self.wifi_enabled,
            "ssid": self.wifi_ssid,
            "pass": self.wifi_pass,
            "url": self.server_url.trim_end_matches('/'),
        })
        .to_string()
    }

    /// Comando BLE para el ESP32 (se envía por cable o BLE).
    pub fn to_ble_payload(&self) -> String {
        serde_json::json!({
            "cmd": "ble",
            "enabled": self.ble_enabled,
            "name": self.ble_name,
        })
        .to_string()
    }

    /// JSON de configuración que se envía al ESP32 por el enlace activo.
    pub fn to_device_payload(&self) -> String {
        serde_json::json!({
            "cmd": "config",
            "dht22_pin": self.dht22_pin,
            "mq_a0_pin": self.mq_a0_pin,
            "mq_do_pin": self.mq_do_pin,
            "interval_ms": self
                .sample_interval_ms
                .clamp(MIN_INTERVAL_MS, MAX_INTERVAL_MS),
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
        assert_eq!(v["dht22_pin"], 4);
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
    fn payload_wifi_y_ble() {
        let cfg = Config {
            wifi_enabled: true,
            wifi_ssid: "SENA".into(),
            wifi_pass: "secreto".into(),
            server_url: "http://192.168.1.174:8080/".into(),
            ble_name: "SensorNode-RS".into(),
            ..Default::default()
        };

        let wifi: serde_json::Value = serde_json::from_str(&cfg.to_wifi_payload()).unwrap();
        assert_eq!(wifi["cmd"], "wifi");
        assert_eq!(wifi["enabled"], true);
        assert_eq!(wifi["ssid"], "SENA");
        assert_eq!(wifi["url"], "http://192.168.1.174:8080");

        let ble: serde_json::Value = serde_json::from_str(&cfg.to_ble_payload()).unwrap();
        assert_eq!(ble["cmd"], "ble");
        assert_eq!(ble["enabled"], true);
        assert_eq!(ble["name"], "SensorNode-RS");
    }

    #[test]
    fn intervalo_fuera_de_rango_se_acota_al_minimo_del_firmware() {
        let mut cfg = Config::default();
        cfg.sample_interval_ms = 1000;
        cfg.sanitize();
        assert_eq!(cfg.sample_interval_ms, MIN_INTERVAL_MS);
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&cfg.to_device_payload()).unwrap()
                ["interval_ms"],
            MIN_INTERVAL_MS
        );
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
