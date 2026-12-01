//! Configuración persistente de la unidad sensorial.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

use crate::sensors::{Channel, Family, SensorKind, Support};

/// Límites que impone el firmware (`firmware/sensornode/settings.h`).
/// El DHT22 no refresca más rápido de 2 s.
pub const MIN_INTERVAL_MS: u32 = 2_000;
pub const MAX_INTERVAL_MS: u32 = 600_000;

/// Máximo de sensores que el firmware compila a la vez: los ocho canales de
/// ADC1 y el presupuesto de la línea JSON (`firmware/sensornode/protocol.cpp`).
pub const MAX_SENSORS: usize = 8;

/// I2C por defecto del BMP280 en el ESP32 (pines estándar de la placa).
pub const DEFAULT_I2C_SDA: u8 = 21;
pub const DEFAULT_I2C_SCL: u8 = 22;

/// Campo de cableado de un sensor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WireField {
    /// DATA del DHT, A0 del MQ o la entrada analógica de LDR/suelo.
    Data,
    /// DO del MQ o la salida digital del PIR.
    Digital,
    Sda,
    Scl,
}

impl WireField {
    pub fn label(self) -> &'static str {
        match self {
            WireField::Data => "DATA / A0",
            WireField::Digital => "DO / salida digital",
            WireField::Sda => "SDA (I2C)",
            WireField::Scl => "SCL (I2C)",
        }
    }
}

/// Pines de un sensor concreto del inventario.
///
/// Los tres campos globales de [`Config`] siguen existiendo como espejo
/// derivado (un config.json v0.2 no los tiene con `#[serde(default)]`), pero
/// la fuente de verdad del cableado es esta estructura.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SensorWiring {
    pub kind: SensorKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digital: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sda: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scl: Option<u8>,
}

impl SensorWiring {
    pub fn new(kind: SensorKind) -> Self {
        Self {
            kind,
            data: None,
            digital: None,
            sda: None,
            scl: None,
        }
    }

    pub fn get(self, field: WireField) -> Option<u8> {
        match field {
            WireField::Data => self.data,
            WireField::Digital => self.digital,
            WireField::Sda => self.sda,
            WireField::Scl => self.scl,
        }
    }

    /// Asigna un campo. La card de pines escribe por aquí a través de
    /// [`Config::set_pin`].
    pub fn set(&mut self, field: WireField, value: Option<u8>) {
        match field {
            WireField::Data => self.data = value,
            WireField::Digital => self.digital = value,
            WireField::Sda => self.sda = value,
            WireField::Scl => self.scl = value,
        }
    }

    /// ¿Están asignados todos los pines que el driver necesita para leer?
    pub fn is_complete(self) -> bool {
        required_pins(self.kind)
            .iter()
            .all(|field| self.get(*field).is_some())
    }
}

const SLOTS_DATA: &[WireField] = &[WireField::Data];
const SLOTS_DATA_DIGITAL: &[WireField] = &[WireField::Data, WireField::Digital];
const SLOTS_DIGITAL: &[WireField] = &[WireField::Digital];
const SLOTS_I2C: &[WireField] = &[WireField::Sda, WireField::Scl];

/// Campos de cableado que usa el driver, en el orden `a`, `b`, `c` de la tabla
/// `GenSensorCfg` de `generated_config.h`.
pub fn pins_of(kind: SensorKind) -> &'static [WireField] {
    match kind.family() {
        Family::Climate => SLOTS_DATA,
        Family::Gas => SLOTS_DATA_DIGITAL,
        Family::Other => match kind {
            SensorKind::Bmp280 => SLOTS_I2C,
            SensorKind::Pir => SLOTS_DIGITAL,
            // LDR y humedad de suelo: una entrada analógica.
            _ => SLOTS_DATA,
        },
    }
}

/// Pines sin los que el driver puede instanciarse (el DO del MQ es opcional).
pub fn required_pins(kind: SensorKind) -> &'static [WireField] {
    match kind.family() {
        Family::Climate => SLOTS_DATA,
        Family::Gas => SLOTS_DATA,
        Family::Other => match kind {
            SensorKind::Bmp280 => SLOTS_I2C,
            SensorKind::Pir => SLOTS_DIGITAL,
            _ => SLOTS_DATA,
        },
    }
}

/// ¿Este pin se lee con el ADC? Solo ADC1 (GPIO32–39) funciona con Wi-Fi.
pub fn is_adc_pin(kind: SensorKind, field: WireField) -> bool {
    field == WireField::Data
        && (kind.family() == Family::Gas
            || matches!(kind, SensorKind::Ldr | SensorKind::SoilMoisture))
}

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
    /// Cableado por sensor. `default` mantiene compatibles los config.json de
    /// v0.2, que solo tienen los tres pines globales.
    #[serde(default)]
    pub wiring: Vec<SensorWiring>,
    /// Tema visual; `default` mantiene compatibles los config.json antiguos.
    #[serde(default)]
    pub theme: Theme,
}

impl Default for Config {
    fn default() -> Self {
        let mut cfg = Self {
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
            wiring: Vec::new(),
            theme: Theme::Dark,
        };
        // Siembra el cableado por defecto desde los pines globales.
        cfg.sanitize();
        cfg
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
        // Migración: un config.json v0.2 no trae `wiring`; se siembra desde
        // los tres pines globales y se completa una entrada por sensor.
        // Después los globales pasan a ser el espejo derivado del cableado.
        self.wiring = self.effective_wiring();
        self.mirror_globals();
    }

    /// Cableado efectivo del inventario, en el orden de `sensors`: lo guardado
    /// o, si falta, lo que se sembraría desde los pines globales.
    pub fn effective_wiring(&self) -> Vec<SensorWiring> {
        self.sensors
            .iter()
            .map(|kind| {
                self.wiring
                    .iter()
                    .find(|wiring| wiring.kind == *kind)
                    .copied()
                    .unwrap_or_else(|| self.seeded_wiring(*kind))
            })
            .collect()
    }

    /// Cableado de un sensor: el guardado o el que se sembraría por defecto.
    /// Devuelve `None` si el sensor no está en el inventario.
    pub fn wiring_for(&self, kind: SensorKind) -> Option<SensorWiring> {
        if let Some(wiring) = self.wiring.iter().find(|wiring| wiring.kind == kind) {
            return Some(*wiring);
        }
        if self.has_sensor(kind) {
            return Some(self.seeded_wiring(kind));
        }
        None
    }

    /// Pin asignado a un campo concreto de un sensor.
    pub fn pin(&self, kind: SensorKind, field: WireField) -> Option<u8> {
        self.wiring_for(kind).and_then(|wiring| wiring.get(field))
    }

    /// Asigna (o borra, con `None`) un pin. Mantiene al día el espejo de los
    /// pines globales para que el enlace siga enviando el `config` de v0.2.
    /// La UI de pines por sensor es quien lo llama.
    pub fn set_pin(&mut self, kind: SensorKind, field: WireField, value: Option<u8>) {
        match self.wiring.iter().position(|wiring| wiring.kind == kind) {
            Some(pos) => self.wiring[pos].set(field, value),
            None => {
                let mut wiring = self.seeded_wiring(kind);
                wiring.set(field, value);
                self.wiring.push(wiring);
            }
        }
        self.mirror_globals();
    }

    /// Pines que ocupan hoy los sensores activos del inventario, con su dueño.
    /// Un pin repetido en la lista es un conflicto de cableado.
    pub fn pins_in_use(&self) -> Vec<(u8, SensorKind)> {
        let mut used = Vec::new();
        for wiring in self.effective_wiring() {
            if self.is_disabled(wiring.kind) {
                continue;
            }
            for field in pins_of(wiring.kind) {
                if let Some(pin) = wiring.get(*field) {
                    used.push((pin, wiring.kind));
                }
            }
        }
        used
    }

    /// Cableado con el que arranca un sensor recién declarado: hereda los
    /// pines globales si es el dueño del canal y el I2C estándar del BMP280.
    fn seeded_wiring(&self, kind: SensorKind) -> SensorWiring {
        let mut wiring = SensorWiring::new(kind);
        match kind.family() {
            Family::Climate => {
                if self.pin_owner(Channel::Climate) == Some(kind) {
                    wiring.data = Some(self.dht22_pin);
                }
            }
            Family::Gas => {
                if self.pin_owner(Channel::Gas) == Some(kind) {
                    wiring.data = Some(self.mq_a0_pin);
                    wiring.digital = Some(self.mq_do_pin);
                }
            }
            Family::Other => {
                if kind == SensorKind::Bmp280 {
                    wiring.sda = Some(DEFAULT_I2C_SDA);
                    wiring.scl = Some(DEFAULT_I2C_SCL);
                }
            }
        }
        wiring
    }

    /// Escribe los tres campos globales (que siguen serializados por
    /// compatibilidad con v0.2) desde el cableado del dueño de cada canal.
    fn mirror_globals(&mut self) {
        if let Some(kind) = self.pin_owner(Channel::Climate) {
            let pin = self.wiring.iter().find(|w| w.kind == kind).and_then(|w| w.data);
            if let Some(pin) = pin {
                self.dht22_pin = pin;
            }
        }
        if let Some(kind) = self.pin_owner(Channel::Gas) {
            let wiring = self.wiring.iter().find(|w| w.kind == kind).copied();
            if let Some(pin) = wiring.and_then(|w| w.data) {
                self.mq_a0_pin = pin;
            }
            if let Some(pin) = wiring.and_then(|w| w.digital) {
                self.mq_do_pin = pin;
            }
        }
    }

    pub fn has_sensor(&self, kind: SensorKind) -> bool {
        self.sensors.contains(&kind)
    }

    pub fn is_disabled(&self, kind: SensorKind) -> bool {
        self.disabled_sensors.contains(&kind)
    }

    /// Agrega un sensor al inventario con su cableado por defecto.
    /// Devuelve `false` si ya estaba.
    pub fn add_sensor(&mut self, kind: SensorKind) -> bool {
        if self.has_sensor(kind) {
            return false;
        }
        self.sensors.push(kind);
        if !self.wiring.iter().any(|wiring| wiring.kind == kind) {
            let wiring = self.seeded_wiring(kind);
            self.wiring.push(wiring);
        }
        true
    }

    pub fn remove_sensor(&mut self, kind: SensorKind) {
        self.sensors.retain(|k| *k != kind);
        self.disabled_sensors.retain(|k| *k != kind);
        self.wiring.retain(|wiring| wiring.kind != kind);
    }

    /// Activa o desactiva un sensor del inventario.
    pub fn toggle_sensor(&mut self, kind: SensorKind) {
        if let Some(pos) = self.disabled_sensors.iter().position(|k| *k == kind) {
            self.disabled_sensors.remove(pos);
        } else if self.has_sensor(kind) {
            self.disabled_sensors.push(kind);
        }
    }

    /// Pines que el firmware usa para leer el sensor, según su cableado.
    pub fn sensor_pins(&self, kind: SensorKind) -> String {
        let Some(wiring) = self.wiring_for(kind) else {
            return "Sin pin asignado".to_string();
        };
        match kind.family() {
            Family::Climate => match wiring.data {
                Some(pin) => format!("DATA · GPIO{pin}"),
                None => "Sin pin asignado".to_string(),
            },
            Family::Gas => match (wiring.data, wiring.digital) {
                (Some(a0), Some(do_pin)) => format!("A0 · GPIO{a0} · DO · GPIO{do_pin}"),
                (Some(a0), None) => format!("A0 · GPIO{a0} · DO sin asignar"),
                (None, Some(do_pin)) => format!("A0 sin asignar · DO · GPIO{do_pin}"),
                (None, None) => "Sin pin asignado".to_string(),
            },
            Family::Other => match kind {
                SensorKind::Bmp280 => match (wiring.sda, wiring.scl) {
                    (Some(sda), Some(scl)) => format!("SDA · GPIO{sda} · SCL · GPIO{scl}"),
                    (Some(sda), None) => format!("SDA · GPIO{sda} · SCL sin asignar"),
                    (None, Some(scl)) => format!("SDA sin asignar · SCL · GPIO{scl}"),
                    (None, None) => "Sin pin asignado".to_string(),
                },
                SensorKind::Pir => match wiring.digital {
                    Some(pin) => format!("Salida digital · GPIO{pin}"),
                    None => "Sin pin asignado".to_string(),
                },
                _ => match wiring.data {
                    Some(pin) => format!("Entrada analógica · GPIO{pin}"),
                    None => "Sin pin asignado".to_string(),
                },
            },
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

    /// Sensor que controla los pines editables del canal: el activo si lo hay,
    /// o el primero declarado (aunque esté desactivado o requiera firmware).
    pub fn pin_owner(&self, channel: Channel) -> Option<SensorKind> {
        self.active_channel(channel).or_else(|| {
            self.sensors
                .iter()
                .copied()
                .find(|kind| kind.channel() == Some(channel))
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
        // v0.2 solo entiende los tres pines globales: se envían derivados del
        // cableado del dueño de cada canal (con los globales como respaldo).
        let climate = self.pin_owner(Channel::Climate);
        let gas = self.pin_owner(Channel::Gas);
        let dht22_pin = climate
            .and_then(|kind| self.pin(kind, WireField::Data))
            .unwrap_or(self.dht22_pin);
        let mq_a0_pin = gas
            .and_then(|kind| self.pin(kind, WireField::Data))
            .unwrap_or(self.mq_a0_pin);
        let mq_do_pin = gas
            .and_then(|kind| self.pin(kind, WireField::Digital))
            .unwrap_or(self.mq_do_pin);
        serde_json::json!({
            "cmd": "config",
            "dht22_pin": dht22_pin,
            "mq_a0_pin": mq_a0_pin,
            "mq_do_pin": mq_do_pin,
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
    fn el_canal_activo_es_el_primer_sensor_no_desactivado() {
        let mut cfg = Config::default();
        cfg.sensors = vec![SensorKind::Dht11, SensorKind::Dht22];
        assert_eq!(cfg.active_channel(Channel::Climate), Some(SensorKind::Dht11));
        cfg.toggle_sensor(SensorKind::Dht11);
        assert_eq!(cfg.active_channel(Channel::Climate), Some(SensorKind::Dht22));
        cfg.sensors = vec![SensorKind::Dht11];
        cfg.toggle_sensor(SensorKind::Dht11);
        assert_eq!(cfg.active_channel(Channel::Climate), Some(SensorKind::Dht11));
        cfg.toggle_sensor(SensorKind::Dht11);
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

    #[test]
    fn pin_owner_sigue_al_primer_sensor_del_canal() {
        let mut cfg = Config::default();
        assert_eq!(cfg.pin_owner(Channel::Climate), Some(SensorKind::Dht22));
        assert_eq!(cfg.pin_owner(Channel::Gas), Some(SensorKind::Mq2));

        cfg.sensors = vec![SensorKind::Dht11, SensorKind::Dht22];
        assert_eq!(cfg.pin_owner(Channel::Climate), Some(SensorKind::Dht11));

        cfg.sensors = vec![SensorKind::Dht11];
        assert_eq!(cfg.pin_owner(Channel::Climate), Some(SensorKind::Dht11));

        // Desactivar no elimina la tarjeta que edita los pines.
        cfg.sensors = vec![SensorKind::Dht22];
        cfg.toggle_sensor(SensorKind::Dht22);
        assert_eq!(cfg.pin_owner(Channel::Climate), Some(SensorKind::Dht22));

        cfg.sensors.clear();
        assert_eq!(cfg.pin_owner(Channel::Climate), None);
        assert_eq!(cfg.pin_owner(Channel::Gas), None);
    }

    #[test]
    fn config_v0_2_sin_wiring_migra_los_pines_globales() {
        // config.json de v0.2: solo pines globales, sin `wiring`.
        let json = r#"{
            "dht22_pin": 2, "mq_a0_pin": 35, "mq_do_pin": 26,
            "sample_interval_ms": 5000, "link": "Cable", "baud": 115200,
            "serial_port": "", "servers": []
        }"#;
        let mut cfg: Config = serde_json::from_str(json).unwrap();
        assert!(cfg.wiring.is_empty(), "v0.2 no trae cableado por sensor");

        cfg.sanitize();

        // Una entrada por sensor del inventario, sin duplicados.
        assert_eq!(cfg.wiring.len(), 2);
        let dht = cfg.wiring_for(SensorKind::Dht22).unwrap();
        assert_eq!(dht.data, Some(2));
        assert_eq!(dht.digital, None);
        let mq = cfg.wiring_for(SensorKind::Mq2).unwrap();
        assert_eq!((mq.data, mq.digital), (Some(35), Some(26)));
        // El espejo conserva los valores migrados (el downgrade sigue leyéndolos).
        assert_eq!((cfg.dht22_pin, cfg.mq_a0_pin, cfg.mq_do_pin), (2, 35, 26));
        assert_eq!(cfg.sensor_pins(SensorKind::Dht22), "DATA · GPIO2");
    }

    #[test]
    fn wiring_pisa_los_globales_al_guardar() {
        let mut cfg = Config::default();
        cfg.set_pin(SensorKind::Dht22, WireField::Data, Some(16));
        cfg.set_pin(SensorKind::Mq2, WireField::Data, Some(33));
        cfg.set_pin(SensorKind::Mq2, WireField::Digital, Some(27));
        // Asignar un pin refleja el espejo al instante.
        assert_eq!((cfg.dht22_pin, cfg.mq_a0_pin, cfg.mq_do_pin), (16, 33, 27));

        // Aunque alguien escriba los globales a mano, al guardar manda el cableado.
        cfg.dht22_pin = 9;
        cfg.mq_a0_pin = 39;
        cfg.mq_do_pin = 4;
        cfg.sanitize();
        assert_eq!((cfg.dht22_pin, cfg.mq_a0_pin, cfg.mq_do_pin), (16, 33, 27));

        let saved = serde_json::to_value(&cfg).unwrap();
        assert_eq!(saved["dht22_pin"], 16);
        assert_eq!(saved["mq_a0_pin"], 33);
        assert_eq!(saved["mq_do_pin"], 27);
        assert_eq!(saved["wiring"][0]["data"], 16);
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&cfg.to_device_payload()).unwrap()
                ["mq_a0_pin"],
            33
        );
    }

    #[test]
    fn sensor_wiring_ida_y_vuelta_por_serde() {
        let wiring = SensorWiring {
            kind: SensorKind::Bmp280,
            data: None,
            digital: None,
            sda: Some(DEFAULT_I2C_SDA),
            scl: Some(23),
        };
        let json = serde_json::to_string(&wiring).unwrap();
        let back: SensorWiring = serde_json::from_str(&json).unwrap();
        assert_eq!(back, wiring);

        // Los campos ausentes se leen como `None` (config.json a mano o futuro).
        let parcial: SensorWiring = serde_json::from_str(r#"{"kind":"Pir","digital":27}"#).unwrap();
        assert_eq!(
            parcial,
            SensorWiring {
                kind: SensorKind::Pir,
                data: None,
                digital: Some(27),
                sda: None,
                scl: None,
            }
        );

        // Y el cableado sobrevive al viaje completo por Config.
        let cfg = Config {
            wiring: vec![wiring, parcial],
            sensors: vec![SensorKind::Bmp280, SensorKind::Pir],
            ..Default::default()
        };
        let back: Config = serde_json::from_str(&serde_json::to_string(&cfg).unwrap()).unwrap();
        assert_eq!(back.wiring, cfg.wiring);
    }

    #[test]
    fn la_migracion_no_duplica_ni_conserva_cableado_huerfano() {
        let mut cfg = Config::default();
        let dht = cfg.wiring_for(SensorKind::Dht22).unwrap();
        cfg.wiring = vec![dht, dht];
        // Un tipo que no está en el inventario se descarta.
        cfg.wiring.push(SensorWiring {
            kind: SensorKind::Pir,
            data: None,
            digital: Some(27),
            sda: None,
            scl: None,
        });
        cfg.sanitize();
        assert_eq!(
            cfg.wiring.iter().filter(|w| w.kind == SensorKind::Dht22).count(),
            1
        );
        assert!(cfg.wiring_for(SensorKind::Pir).is_none());
        assert_eq!(cfg.wiring.len(), cfg.sensors.len());
    }

    #[test]
    fn los_pines_en_uso_listan_duplicados_y_excluyen_desactivados() {
        let mut cfg = Config::default();
        let usados = cfg.pins_in_use();
        assert_eq!(usados, vec![(4, SensorKind::Dht22), (34, SensorKind::Mq2), (25, SensorKind::Mq2)]);

        cfg.set_pin(SensorKind::Mq2, WireField::Digital, Some(4));
        let repetido = cfg.pins_in_use();
        assert_eq!(repetido.iter().filter(|(pin, _)| *pin == 4).count(), 2);

        // Un sensor desactivado no llega al firmware: no ocupa pin.
        cfg.toggle_sensor(SensorKind::Dht22);
        assert!(cfg.pins_in_use().iter().all(|(_, kind)| *kind != SensorKind::Dht22));
    }

    #[test]
    fn agregar_un_sensor_le_da_cableado_y_quitarlo_lo_borra() {
        let mut cfg = Config::default();
        assert!(cfg.add_sensor(SensorKind::Bmp280));
        let bmp = cfg.wiring_for(SensorKind::Bmp280).unwrap();
        assert_eq!((bmp.sda, bmp.scl), (Some(DEFAULT_I2C_SDA), Some(DEFAULT_I2C_SCL)));
        assert_eq!(
            cfg.sensor_pins(SensorKind::Bmp280),
            "SDA · GPIO21 · SCL · GPIO22"
        );

        cabecera_sin_pines(&mut cfg);
        cfg.remove_sensor(SensorKind::Bmp280);
        assert!(cfg.wiring.iter().all(|w| w.kind != SensorKind::Bmp280));
        assert_eq!(cfg.sensor_pins(SensorKind::Bmp280), "Sin pin asignado");
    }

    /// Un sensor «Otros» recién agregado no hereda pin global: se asigna a mano.
    fn cabecera_sin_pines(cfg: &mut Config) {
        assert!(cfg.add_sensor(SensorKind::Ldr));
        let ldr = cfg.wiring_for(SensorKind::Ldr).unwrap();
        assert_eq!((ldr.data, ldr.digital), (None, None));
        assert!(!ldr.is_complete());
        cfg.set_pin(SensorKind::Ldr, WireField::Data, Some(32));
        assert!(cfg.wiring_for(SensorKind::Ldr).unwrap().is_complete());
        assert_eq!(cfg.sensor_pins(SensorKind::Ldr), "Entrada analógica · GPIO32");
    }
}
