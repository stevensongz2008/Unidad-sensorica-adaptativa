//! Catálogo de sensores compatibles con el ESP32 y sus ilustraciones PNG.
//!
//! El catálogo es independiente del protocolo: la app lo usa para mostrar
//! fichas con imagen y para llevar un inventario de sensores declarados.
//! Solo los canales que el firmware actual lee de verdad se marcan como
//! [`Support::Active`]; el resto se muestra como «Requiere firmware» para no
//! prometer lecturas que hoy no existen.
//!
//! Las imágenes viven en `assets/sensors/*.png` (originales, CC0) y se
//! embeben en el binario. `scripts/generate-sensor-icons.py` las regenera.

use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Rect, TextureHandle, Ui};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::theme::Palette;

/// Canal físico del firmware. Hoy solo existe uno de clima y uno de gas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel {
    Climate,
    Gas,
}

/// Familia usada para filtrar el catálogo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Climate,
    Gas,
    Other,
}

impl Family {
    pub fn label(self) -> &'static str {
        match self {
            Family::Climate => "Clima",
            Family::Gas => "Gas",
            Family::Other => "Otros",
        }
    }
}

/// Grado de soporte real que hoy tiene el firmware.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Support {
    /// El firmware actual ya entrega estos datos.
    Active,
    /// Se puede cablear, pero requiere cambiar el firmware para leerlo.
    NeedsFirmware,
}

impl Support {
    pub fn label(self) -> &'static str {
        match self {
            Support::Active => "Compatible",
            Support::NeedsFirmware => "Requiere firmware",
        }
    }
}

/// Tipos de sensor que se pueden declarar en el inventario.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SensorKind {
    Dht11,
    Dht22,
    Mq1,
    Mq2,
    Mq3,
    Mq4,
    Mq5,
    Mq6,
    Mq7,
    Mq8,
    Mq9,
    Mq135,
    Bmp280,
    Ldr,
    SoilMoisture,
    Pir,
}

impl SensorKind {
    pub const ALL: &'static [SensorKind] = &[
        SensorKind::Dht22,
        SensorKind::Dht11,
        SensorKind::Mq2,
        SensorKind::Mq1,
        SensorKind::Mq3,
        SensorKind::Mq4,
        SensorKind::Mq5,
        SensorKind::Mq6,
        SensorKind::Mq7,
        SensorKind::Mq8,
        SensorKind::Mq9,
        SensorKind::Mq135,
        SensorKind::Bmp280,
        SensorKind::Ldr,
        SensorKind::SoilMoisture,
        SensorKind::Pir,
    ];

    /// Modelo comercial (DHT22, MQ-2, BMP280…).
    pub fn name(self) -> &'static str {
        match self {
            SensorKind::Dht11 => "DHT11",
            SensorKind::Dht22 => "DHT22",
            SensorKind::Mq1 => "MQ-1",
            SensorKind::Mq2 => "MQ-2",
            SensorKind::Mq3 => "MQ-3",
            SensorKind::Mq4 => "MQ-4",
            SensorKind::Mq5 => "MQ-5",
            SensorKind::Mq6 => "MQ-6",
            SensorKind::Mq7 => "MQ-7",
            SensorKind::Mq8 => "MQ-8",
            SensorKind::Mq9 => "MQ-9",
            SensorKind::Mq135 => "MQ-135",
            SensorKind::Bmp280 => "BMP280",
            SensorKind::Ldr => "LDR",
            SensorKind::SoilMoisture => "YL-69 / capacitivo",
            SensorKind::Pir => "HC-SR501",
        }
    }

    /// Nombre legible de la magnitud que mide.
    pub fn title(self) -> &'static str {
        match self {
            SensorKind::Dht11 | SensorKind::Dht22 => "Temperatura y humedad",
            SensorKind::Mq1 => "GLP y propano",
            SensorKind::Mq2 => "Gas inflamable y humo",
            SensorKind::Mq3 => "Alcohol y etanol",
            SensorKind::Mq4 => "Metano y gas natural",
            SensorKind::Mq5 => "GLP y gas natural",
            SensorKind::Mq6 => "GLP y butano",
            SensorKind::Mq7 => "Monóxido de carbono",
            SensorKind::Mq8 => "Hidrógeno",
            SensorKind::Mq9 => "CO y gases inflamables",
            SensorKind::Mq135 => "Calidad de aire",
            SensorKind::Bmp280 => "Presión y temperatura",
            SensorKind::Ldr => "Luz ambiental",
            SensorKind::SoilMoisture => "Humedad de suelo",
            SensorKind::Pir => "Movimiento",
        }
    }

    pub fn family(self) -> Family {
        match self {
            SensorKind::Dht11 | SensorKind::Dht22 => Family::Climate,
            SensorKind::Mq1
            | SensorKind::Mq2
            | SensorKind::Mq3
            | SensorKind::Mq4
            | SensorKind::Mq5
            | SensorKind::Mq6
            | SensorKind::Mq7
            | SensorKind::Mq8
            | SensorKind::Mq9
            | SensorKind::Mq135 => Family::Gas,
            _ => Family::Other,
        }
    }

    pub fn channel(self) -> Option<Channel> {
        match self.family() {
            Family::Climate => Some(Channel::Climate),
            Family::Gas => Some(Channel::Gas),
            Family::Other => None,
        }
    }

    pub fn support(self) -> Support {
        match self {
            // El firmware instancia DHT22; el DHT11 usa otro modelo de librería.
            SensorKind::Dht11 => Support::NeedsFirmware,
            SensorKind::Dht22 => Support::Active,
            // Todos los MQ comparten el mismo canal analógico A0 + DO.
            SensorKind::Mq1
            | SensorKind::Mq2
            | SensorKind::Mq3
            | SensorKind::Mq4
            | SensorKind::Mq5
            | SensorKind::Mq6
            | SensorKind::Mq7
            | SensorKind::Mq8
            | SensorKind::Mq9
            | SensorKind::Mq135 => Support::Active,
            _ => Support::NeedsFirmware,
        }
    }

    pub fn interface(self) -> &'static str {
        match self {
            SensorKind::Dht11 | SensorKind::Dht22 => "1-Wire",
            SensorKind::Mq1
            | SensorKind::Mq2
            | SensorKind::Mq3
            | SensorKind::Mq4
            | SensorKind::Mq5
            | SensorKind::Mq6
            | SensorKind::Mq7
            | SensorKind::Mq8
            | SensorKind::Mq9
            | SensorKind::Mq135 => "Analógico + digital",
            SensorKind::Bmp280 => "I2C",
            SensorKind::Ldr | SensorKind::SoilMoisture => "Analógico",
            SensorKind::Pir => "Digital",
        }
    }

    pub fn supply(self) -> &'static str {
        match self {
            SensorKind::Dht11 | SensorKind::Dht22 => "3.3–5 V",
            SensorKind::Bmp280 => "3.3 V",
            SensorKind::Pir => "5 V",
            _ => "5 V (A0 con divisor)",
        }
    }

    pub fn measures(self) -> &'static str {
        match self {
            SensorKind::Dht11 => "0–50 °C · 20–90 % HR",
            SensorKind::Dht22 => "−40–80 °C · 0–100 % HR",
            SensorKind::Mq1 => "GLP, propano y butano",
            SensorKind::Mq2 => "Humo, GLP y metano",
            SensorKind::Mq3 => "Alcohol y etanol",
            SensorKind::Mq4 => "Metano y gas natural (CH₄)",
            SensorKind::Mq5 => "GLP y gas natural",
            SensorKind::Mq6 => "GLP y butano",
            SensorKind::Mq7 => "Monóxido de carbono (CO)",
            SensorKind::Mq8 => "Hidrógeno (H₂)",
            SensorKind::Mq9 => "CO y gases inflamables",
            SensorKind::Mq135 => "Calidad de aire, CO₂ y NH₃",
            SensorKind::Bmp280 => "Presión 300–1100 hPa y temperatura",
            SensorKind::Ldr => "Luz relativa (lux)",
            SensorKind::SoilMoisture => "Humedad del suelo",
            SensorKind::Pir => "Movimiento por infrarrojos",
        }
    }

    pub fn note(self) -> &'static str {
        match self {
            SensorKind::Dht11 => {
                "El firmware actual crea un DHT22; para DHT11 hay que cambiar sensors.cpp."
            }
            SensorKind::Dht22 => "Pull-up de 4.7 kΩ en DATA. Mínimo 2 s entre lecturas.",
            SensorKind::Mq1
            | SensorKind::Mq2
            | SensorKind::Mq3
            | SensorKind::Mq4
            | SensorKind::Mq5
            | SensorKind::Mq6
            | SensorKind::Mq7
            | SensorKind::Mq8
            | SensorKind::Mq9
            | SensorKind::Mq135 => {
                "A0 a GPIO32–39 con divisor si el módulo va a 5 V. Burn-in de 24–48 h."
            }
            SensorKind::Bmp280 => "I2C en GPIO21/22. Aún no implementado en el firmware.",
            SensorKind::Ldr => "Divisor resistivo a una entrada analógica ADC1.",
            SensorKind::SoilMoisture => "Dos electrodos; se corroe si se alimenta siempre.",
            SensorKind::Pir => "Salida digital 3.3 V; requiere GPIO de entrada libre.",
        }
    }

    /// Texto para el buscador del catálogo.
    pub fn matches(self, query: &str) -> bool {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return true;
        }
        [
            self.name(),
            self.title(),
            self.family().label(),
            self.interface(),
            self.measures(),
            self.note(),
        ]
        .iter()
        .any(|text| text.to_lowercase().contains(&q))
    }

    /// PNG embebido del sensor.
    pub fn png_bytes(self) -> &'static [u8] {
        match self {
            SensorKind::Dht11 => include_bytes!("../../assets/sensors/dht11.png"),
            SensorKind::Dht22 => include_bytes!("../../assets/sensors/dht22.png"),
            SensorKind::Mq1 => include_bytes!("../../assets/sensors/mq1.png"),
            SensorKind::Mq2 => include_bytes!("../../assets/sensors/mq2.png"),
            SensorKind::Mq3 => include_bytes!("../../assets/sensors/mq3.png"),
            SensorKind::Mq4 => include_bytes!("../../assets/sensors/mq4.png"),
            SensorKind::Mq5 => include_bytes!("../../assets/sensors/mq5.png"),
            SensorKind::Mq6 => include_bytes!("../../assets/sensors/mq6.png"),
            SensorKind::Mq7 => include_bytes!("../../assets/sensors/mq7.png"),
            SensorKind::Mq8 => include_bytes!("../../assets/sensors/mq8.png"),
            SensorKind::Mq9 => include_bytes!("../../assets/sensors/mq9.png"),
            SensorKind::Mq135 => include_bytes!("../../assets/sensors/mq135.png"),
            SensorKind::Bmp280 => include_bytes!("../../assets/sensors/bmp280.png"),
            SensorKind::Ldr => include_bytes!("../../assets/sensors/ldr.png"),
            SensorKind::SoilMoisture => include_bytes!("../../assets/sensors/soil.png"),
            SensorKind::Pir => include_bytes!("../../assets/sensors/pir.png"),
        }
    }
}

/// Carga una textura por sensor al arrancar. Los PNG son pequeños (256×256).
pub fn load_textures(ctx: &egui::Context) -> HashMap<SensorKind, TextureHandle> {
    SensorKind::ALL
        .iter()
        .map(|kind| {
            let image = image::load_from_memory(kind.png_bytes())
                .unwrap_or_else(|e| panic!("PNG ilegible para {}: {e}", kind.name()))
                .to_rgba8();
            let size = [image.width() as usize, image.height() as usize];
            let color = egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw());
            let texture = ctx.load_texture(kind.name(), color, egui::TextureOptions::LINEAR);
            (*kind, texture)
        })
        .collect()
}

/// Pinta la textura del sensor; si falta, dibuja un marcador con el modelo.
pub fn paint_sensor(
    ui: &mut Ui,
    rect: Rect,
    kind: SensorKind,
    texture: Option<&TextureHandle>,
    p: &Palette,
) {
    if let Some(texture) = texture {
        ui.painter().image(
            texture.id(),
            rect,
            Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(14), p.surface_container_low());
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            kind.name(),
            FontId::proportional(11.0),
            p.text_faint,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_catalogo_no_tiene_ids_repetidos() {
        for (i, kind) in SensorKind::ALL.iter().enumerate() {
            assert!(
                !SensorKind::ALL[..i].contains(kind),
                "{} aparece dos veces",
                kind.name()
            );
        }
    }

    #[test]
    fn dht22_y_mq_son_los_unicos_canales_activos() {
        assert_eq!(SensorKind::Dht22.channel(), Some(Channel::Climate));
        assert_eq!(SensorKind::Dht22.support(), Support::Active);
        assert_eq!(SensorKind::Dht11.support(), Support::NeedsFirmware);
        assert_eq!(SensorKind::Mq2.channel(), Some(Channel::Gas));
        assert_eq!(SensorKind::Mq135.support(), Support::Active);
        assert_eq!(SensorKind::Bmp280.channel(), None);
    }

    #[test]
    fn buscador_encuentra_por_gas_o_interfaz() {
        assert!(SensorKind::Mq4.matches("metano"));
        assert!(SensorKind::Bmp280.matches("i2c"));
        assert!(SensorKind::Dht22.matches(""));
        assert!(!SensorKind::Ldr.matches("metano"));
    }

    #[test]
    fn todos_los_png_decodifican() {
        for kind in SensorKind::ALL {
            let image =
                image::load_from_memory(kind.png_bytes()).expect("PNG de sensor embebido");
            assert_eq!(image.width(), 256, "{}", kind.name());
            assert_eq!(image.height(), 256, "{}", kind.name());
        }
    }
}
