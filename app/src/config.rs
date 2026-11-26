//! Configuración persistente de la unidad sensorial.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

use crate::sensors::{Channel, SensorKind, Support};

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

/// Inventario inicial: lo que el firmware actual ya lee.
fn default_sensors() -> Vec<SensorKind> {
    vec![SensorKind::Dht22, SensorKind::Mq2]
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
    /// Inventario de sensores declarados (el firmware actual lee un canal de
    /// clima y uno de gas; el resto queda como declaración explícita).
    #[serde(default = "default_sensors")]
    pub sensors: Vec<SensorKind>,
    /// Sensores del inventario que el usuario desactivó explícitamente.
    #[serde(default)]
    pub disabled_sensors: Vec<SensorKind>,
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
            sensors: default_sensors(),
            disabled_sensors: Vec::new(),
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
        let mut seen = Vec::with_capacity(self.sensors.len());
        self.sensors.retain(|kind| {
            if seen.contains(kind) {
                false
            } else {
                seen.push(*kind);
                true
            }
        });
        self.disabled_sensors.retain(|kind| self.sensors.contains(kind));
        let mut seen_disabled = Vec::with_capacity(self.disabled_sensors.len());
        self.disabled_sensors.retain(|kind| {
            if seen_disabled.contains(kind) {
                false
            } else {
                seen_disabled.push(*kind);
                true
            }
        });
    }

    pub fn has_sensor(&self, kind: SensorKind) -> bool {
        self.sensors.contains(&kind)
    }

    pub fn is_disabled(&self, kind: SensorKind) -> bool {
        self.disabled_sensors.contains(&kind)
    }

    /// Agrega un sensor al inventario. Devuelve `false` si ya estaba.
    pub fn add_sensor(&mut self, kind: SensorKind) -> bool {
        if self.has_sensor(kind) {
            return false;
        }
        self.sensors.push(kind);
        true
    }

    pub fn remove_sensor(&mut self, kind: SensorKind) {
        self.sensors.retain(|k| *k != kind);
        self.disabled_sensors.retain(|k| *k != kind);
    }

    /// Activa o desactiva un sensor del inventario.
    pub fn toggle_sensor(&mut self, kind: SensorKind) {
        if let Some(pos) = self.disabled_sensors.iter().position(|k| *k == kind) {
            self.disabled_sensors.remove(pos);
        } else if self.has_sensor(kind) {
            self.disabled_sensors.push(kind);
        }
    }

    /// Pines que el firmware usa para el canal del sensor.
    pub fn sensor_pins(&self, kind: SensorKind) -> String {
        match kind.channel() {
            Some(Channel::Climate) => format!("DATA · GPIO{}", self.dht22_pin),
            Some(Channel::Gas) => format!(
                "A0 · GPIO{} · DO · GPIO{}",
                self.mq_a0_pin, self.mq_do_pin
            ),
            None => "Sin pin asignado".to_string(),
        }
    }

    /// Primer sensor del canal que el firmware puede leer de verdad y que no
    /// está desactivado.
    pub fn active_channel(&self, channel: Channel) -> Option<SensorKind> {
        self.sensors.iter().copied().find(|kind| {
            kind.channel() == Some(channel)
                && kind.support() == Support::Active
                && !self.is_disabled(*kind)
        })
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
        assert_eq!(cfg.sensors, vec![SensorKind::Dht22, SensorKind::Mq2]);
        assert!(cfg.disabled_sensors.is_empty());
    }

    #[test]
    fn inventario_por_defecto_y_sin_duplicados() {
        let mut cfg = Config::default();
        assert!(cfg.has_sensor(SensorKind::Dht22));
        assert!(cfg.has_sensor(SensorKind::Mq2));

        assert!(!cfg.add_sensor(SensorKind::Mq2), "no debe duplicar MQ-2");
        assert!(cfg.add_sensor(SensorKind::Mq7));
        cfg.sensors.push(SensorKind::Mq7);
        cfg.sanitize();
        assert_eq!(
            cfg.sensors.iter().filter(|k| **k == SensorKind::Mq7).count(),
            1
        );
    }

    #[test]
    fn agregar_y_quitar_sensores() {
        let mut cfg = Config::default();
        cfg.remove_sensor(SensorKind::Mq2);
        assert!(!cfg.has_sensor(SensorKind::Mq2));
        assert!(cfg.add_sensor(SensorKind::Bmp280));
        assert!(cfg.has_sensor(SensorKind::Bmp280));
        cfg.remove_sensor(SensorKind::Bmp280);
        assert!(!cfg.has_sensor(SensorKind::Bmp280));
    }

    #[test]
    fn canal_activo_ignora_los_que_requieren_firmware() {
        let mut cfg = Config::default();
        cfg.sensors = vec![SensorKind::Dht11, SensorKind::Dht22];
        assert_eq!(cfg.active_channel(Channel::Climate), Some(SensorKind::Dht22));
        cfg.sensors = vec![SensorKind::Dht11];
        assert_eq!(cfg.active_channel(Channel::Climate), None);
    }

    #[test]
    fn desactivar_un_sensor_lo_saca_del_canal_activo() {
        let mut cfg = Config::default();
        cfg.toggle_sensor(SensorKind::Dht22);
        assert!(cfg.is_disabled(SensorKind::Dht22));
        assert_eq!(cfg.active_channel(Channel::Climate), None);
        cfg.toggle_sensor(SensorKind::Dht22);
        assert!(!cfg.is_disabled(SensorKind::Dht22));
        assert_eq!(cfg.active_channel(Channel::Climate), Some(SensorKind::Dht22));
    }

    #[test]
    fn los_pines_reflejan_la_configuracion() {
        let cfg = Config::default();
        assert_eq!(cfg.sensor_pins(SensorKind::Dht22), "DATA · GPIO4");
        assert_eq!(
            cfg.sensor_pins(SensorKind::Mq2),
            "A0 · GPIO34 · DO · GPIO25"
        );
        assert_eq!(cfg.sensor_pins(SensorKind::Bmp280), "Sin pin asignado");
    }
}
