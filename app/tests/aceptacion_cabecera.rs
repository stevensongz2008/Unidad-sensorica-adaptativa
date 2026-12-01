//! Criterios de aceptación §2 (docs/diseno-multisensor.md) sobre la cabecera
//! generada. El crate solo tiene target `bin`, así que se incluyen los módulos
//! reales por ruta; NO se replica lógica: se llama a `firmware::generate_header`,
//! `firmware::validate` y `firmware::write_header` de verdad.
//!
//! Este archivo vive en `app/tests/` (solo pruebas): no toca código de producción.

// Los módulos de la app se incluyen por ruta; parte de su API no la usa este
// target, así que las advertencias de código muerto son ruido aquí.
#![allow(dead_code)]

#[path = "../src/theme.rs"]
mod theme;
#[path = "../src/sensors.rs"]
mod sensors;
#[path = "../src/config.rs"]
mod config;
#[path = "../src/firmware.rs"]
mod firmware;

use config::{Config, WireField};
use firmware::{generate_header, header_path, summary, validate, warnings, write_header};
use sensors::SensorKind;
use std::fs;

// ── Constructores de inventario ─────────────────────────────────────────────

fn cfg_vacia() -> Config {
    let mut cfg = Config::default();
    cfg.sensors.clear();
    cfg.wiring.clear();
    cfg
}

fn cfg_cuatro() -> Config {
    let mut cfg = Config::default();
    assert!(cfg.add_sensor(SensorKind::Bmp280));
    assert!(cfg.add_sensor(SensorKind::Ldr));
    cfg.set_pin(SensorKind::Ldr, WireField::Data, Some(32));
    assert_eq!(cfg.sensors.len(), 4);
    cfg
}

fn cfg_ocho() -> Config {
    let mut cfg = cfg_cuatro();
    assert!(cfg.add_sensor(SensorKind::SoilMoisture));
    cfg.set_pin(SensorKind::SoilMoisture, WireField::Data, Some(33));
    assert!(cfg.add_sensor(SensorKind::Pir));
    cfg.set_pin(SensorKind::Pir, WireField::Digital, Some(27));
    assert!(cfg.add_sensor(SensorKind::Mq7));
    cfg.set_pin(SensorKind::Mq7, WireField::Data, Some(35));
    cfg.set_pin(SensorKind::Mq7, WireField::Digital, Some(26));
    assert!(cfg.add_sensor(SensorKind::Mq135));
    cfg.set_pin(SensorKind::Mq135, WireField::Data, Some(36));
    cfg.set_pin(SensorKind::Mq135, WireField::Digital, Some(14));
    assert_eq!(cfg.sensors.len(), 8);
    cfg
}

/// Filas reales de `GEN_SENSOR_TABLE` (las que empiezan por `{"tipo"`).
fn filas_tabla(cfg: &Config) -> Vec<String> {
    generate_header(cfg)
        .lines()
        .filter(|line| line.trim_start().starts_with("{\""))
        .map(str::to_string)
        .collect()
}

/// Pin de la primera columna (`a`) de una fila.
fn pin_a(fila: &str, tipo: &str) -> String {
    fila.split(&format!("\"{tipo}\""))
        .nth(1)
        .unwrap_or_else(|| panic!("fila sin tipo {tipo}: {fila}"))
        .split(',')
        .nth(1)
        .unwrap_or_else(|| panic!("fila sin pin: {fila}"))
        .trim()
        .to_string()
}

// ── Criterio 3: cabecera con 0 sensores ─────────────────────────────────────

#[test]
fn cero_sensores_conserva_las_macros_que_usa_settings_h() {
    let cfg = cfg_vacia();
    let header = generate_header(&cfg);
    assert!(header.contains("#define GEN_SENSOR_COUNT 0"), "{header}");
    assert!(
        header.contains("GEN_SENSOR_TABLE[1] = {"),
        "un array de longitud 0 no es C++: {header}"
    );
    assert!(
        header.contains("{nullptr, GEN_PIN_NONE, GEN_PIN_NONE, GEN_PIN_NONE}"),
        "{header}"
    );
    assert!(header.contains("#define GEN_CLIMATE_ENABLED 0"), "{header}");
    assert!(header.contains("#define GEN_GAS_ENABLED 0"), "{header}");
    // settings.h las usa en sus DEF_*: si faltan, el sketch no compila.
    for macro_ in ["GEN_CLIMATE_PIN", "GEN_GAS_A0", "GEN_GAS_DO"] {
        assert!(
            header.contains(&format!("#define {macro_} ")),
            "falta {macro_}: settings.h no compila: {header}"
        );
    }
    assert!(validate(&cfg).is_ok());
}

// ── Criterio 3: 2 y 4 sensores, una fila por sensor con su pin ──────────────

#[test]
fn dos_y_cuatro_sensores_una_fila_por_sensor_con_pin() {
    let casos = [
        (Config::default(), vec![("dht22", "4"), ("mq2", "34")]),
        (
            cfg_cuatro(),
            vec![
                ("dht22", "4"),
                ("mq2", "34"),
                ("bmp280", "21"),
                ("ldr", "32"),
            ],
        ),
    ];
    for (cfg, esperados) in casos {
        assert!(validate(&cfg).is_ok(), "config inválida: {:?}", validate(&cfg));
        let filas = filas_tabla(&cfg);
        assert_eq!(filas.len(), esperados.len(), "{filas:?}");
        let header = generate_header(&cfg);
        assert!(
            header.contains(&format!("#define GEN_SENSOR_COUNT {}", esperados.len())),
            "{header}"
        );
        for (tipo, pin) in esperados {
            let fila = filas
                .iter()
                .find(|fila| fila.contains(&format!("\"{tipo}\"")))
                .unwrap_or_else(|| panic!("falta la fila de {tipo}: {filas:?}"));
            assert_eq!(pin_a(fila, tipo), pin, "pin de {tipo} en {fila}");
        }
    }
}

// ── Criterio 3: 8 sensores ──────────────────────────────────────────────────

#[test]
fn ocho_sensores_caben_y_cada_tipo_tiene_una_fila() {
    let cfg = cfg_ocho();
    assert!(validate(&cfg).is_ok(), "{:?}", validate(&cfg));
    let filas = filas_tabla(&cfg);
    assert_eq!(filas.len(), 8, "{filas:?}");
    assert!(generate_header(&cfg).contains("#define GEN_SENSOR_COUNT 8"));
    for tipo in ["dht22", "mq2", "bmp280", "ldr", "soil", "pir", "mq7", "mq135"] {
        assert_eq!(
            filas
                .iter()
                .filter(|fila| fila.contains(&format!("\"{tipo}\"")))
                .count(),
            1,
            "fila única para {tipo}: {filas:?}"
        );
    }
}

// ── 9 sensores: validate falla y no se reescribe la cabecera ────────────────

#[test]
fn nueve_sensores_validate_falla_y_la_tabla_no_se_genera() {
    let mut cfg = Config::default();
    for kind in SensorKind::ALL {
        cfg.add_sensor(*kind);
    }
    assert!(cfg.sensors.len() >= 9);
    let err = validate(&cfg).expect_err("más de 8 sensores deben fallar");
    assert!(err.contains('8'), "mensaje inesperado: {err}");
    // `generate_header` es puro y topa en 8 (no desborda la tabla)…
    assert!(generate_header(&cfg).contains("#define GEN_SENSOR_COUNT 8"));
    // …pero `write_header` valida antes de escribir: la cabecera no cambia.
    let path = header_path();
    let antes = fs::read(&path).ok();
    let resultado = write_header(&cfg);
    let despues = fs::read(&path).ok();
    if despues != antes {
        if let Some(original) = antes.clone() {
            let _ = fs::write(&path, original); // deja el árbol como estaba
        }
    }
    assert!(resultado.is_err(), "write_header debía rechazar 9 sensores");
    assert_eq!(despues, antes, "la cabecera no debe reescribirse si validate falla");
}

// ── Sensor sin pin: GEN_PIN_NONE y no legible ──────────────────────────────

#[test]
fn sensor_sin_pin_va_con_gen_pin_none_y_queda_marcado() {
    let mut cfg = Config::default();
    assert!(cfg.add_sensor(SensorKind::Ldr));
    let header = generate_header(&cfg);
    assert!(header.contains("#define GEN_SENSOR_COUNT 3"), "{header}");
    let fila = filas_tabla(&cfg)
        .into_iter()
        .find(|fila| fila.contains("\"ldr\""))
        .expect("el LDR debe tener fila");
    assert_eq!(fila.matches("GEN_PIN_NONE").count(), 3, "{fila}");
    // `summary` lo lista como fila de la tabla pero avisa «sin pin» (no se lee).
    let lineas = summary(&cfg);
    assert!(
        lineas.iter().any(|l| l.contains("LDR") && l.contains("sin pin")),
        "{lineas:?}"
    );
    assert!(
        warnings(&cfg)
            .iter()
            .any(|aviso| aviso.contains("LDR") && aviso.contains("sin pin")),
        "falta el aviso de pin sin asignar: {:?}",
        warnings(&cfg)
    );
    // Con pin sí se lee (y el firmware lo cuenta en `accepted`).
    cfg.set_pin(SensorKind::Ldr, WireField::Data, Some(32));
    let fila = filas_tabla(&cfg)
        .into_iter()
        .find(|fila| fila.contains("\"ldr\""))
        .expect("fila del LDR");
    assert_eq!(pin_a(&fila, "ldr"), "32", "{fila}");
}

// ── Criterio 2: strapping 0/2/15 solo avisa ────────────────────────────────

#[test]
fn gpio_0_2_15_avisan_sin_bloquear() {
    for pin in [0u8, 2, 15] {
        let mut cfg = Config::default();
        cfg.set_pin(SensorKind::Dht22, WireField::Data, Some(pin));
        assert!(
            validate(&cfg).is_ok(),
            "GPIO{pin} no debe bloquear: {:?}",
            validate(&cfg)
        );
        assert!(
            warnings(&cfg)
                .iter()
                .any(|aviso| aviso.contains(&format!("GPIO{pin}"))),
            "falta el aviso de GPIO{pin}: {:?}",
            warnings(&cfg)
        );
    }
}

// ── Utilidad para compilar el sketch con cada variante (manual) ────────────

#[test]
#[ignore]
fn escribe_cabeceras_de_las_variantes() {
    let dir = std::path::PathBuf::from("/tmp/opencode/fw-variantes");
    fs::create_dir_all(&dir).expect("crear /tmp/opencode/fw-variantes");
    let variantes = [
        ("0", cfg_vacia()),
        ("2", Config::default()),
        ("4", cfg_cuatro()),
        ("8", cfg_ocho()),
    ];
    for (nombre, cfg) in variantes {
        assert!(validate(&cfg).is_ok(), "{nombre}: {:?}", validate(&cfg));
        let destino = dir.join(format!("header-{nombre}.h"));
        fs::write(&destino, generate_header(&cfg)).expect("escribir cabecera");
        println!("{nombre} -> {}", destino.display());
    }
}
