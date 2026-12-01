//! Generación de `generated_config.h` y compilación/flasheo con `arduino-cli`.
//!
//! La app no reescribe el sketch: traduce el inventario de sensores, con su
//! cableado, a una tabla `GEN_SENSOR_TABLE` que el firmware recorre. Después
//! lanza `arduino-cli compile` (y opcionalmente `--upload`) en un hilo aparte
//! para no bloquear la UI.

use crate::config::{
    is_adc_pin, pins_of, required_pins, Config, SensorWiring, WireField, MAX_SENSORS,
};
use crate::sensors::{Family, SensorKind};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

pub const FQBN: &str = "esp32:esp32:esp32:PartitionScheme=huge_app";

/// Límite de la fase de compilación. En frío (descarga del core, primer
/// build) ronda el minuto; 10 min cubre de sobra y evita que un
/// `arduino-cli` colgado deje la card en «Compilando…» para siempre.
pub const COMPILE_TIMEOUT: Duration = Duration::from_secs(600);

/// Límite de la fase de flasheo. Si el ESP32 no entra en el bootloader,
/// esptool reintenta indefinidamente; 3 min ya es un fallo claro.
pub const UPLOAD_TIMEOUT: Duration = Duration::from_secs(180);

/// Cada cuánto se consulta el proceso hijo mientras se espera.
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// Fase en la que está el proceso de `arduino-cli`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Compiling,
    Uploading,
}

impl Phase {
    fn code(self) -> u8 {
        match self {
            Phase::Compiling => 0,
            Phase::Uploading => 1,
        }
    }

    fn from_code(code: u8) -> Self {
        if code == Phase::Uploading.code() {
            Phase::Uploading
        } else {
            Phase::Compiling
        }
    }

    /// Texto para la UI y el registro.
    pub fn label(self) -> &'static str {
        match self {
            Phase::Compiling => "Compilando",
            Phase::Uploading => "Flasheando",
        }
    }
}

#[derive(Debug)]
pub enum BuildEvent {
    Line(String),
    /// Cambio de fase (compilando → flasheando).
    Phase(Phase),
    Finished(Result<PathBuf, String>),
}

/// Compilación en curso: el canal de eventos y el interruptor de cancelación.
pub struct BuildHandle {
    pub rx: Receiver<BuildEvent>,
    cancel: Arc<AtomicBool>,
}

impl BuildHandle {
    /// Pide al hilo de compilación que mate el proceso y termine.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    /// ¿Ya se pidió cancelar? (para reflejarlo en la UI al instante).
    pub fn cancelling(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }
}

/// Raíz del repo. `CARGO_MANIFEST_DIR` apunta a `app/`; si el binario se
/// ejecuta desde la raíz, también se acepta el directorio actual.
pub fn repo_root() -> PathBuf {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if let Some(root) = manifest.parent() {
        if root.join("firmware/sensornode").is_dir() {
            return root.to_path_buf();
        }
    }
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    if cwd.join("firmware/sensornode").is_dir() {
        return cwd;
    }
    manifest
}

pub fn sketch_dir() -> PathBuf {
    repo_root().join("firmware/sensornode")
}

pub fn header_path() -> PathBuf {
    sketch_dir().join("generated_config.h")
}

pub fn output_dir() -> PathBuf {
    repo_root().join("dist/firmware")
}

pub fn arduino_cli_available() -> bool {
    Command::new("arduino-cli")
        .arg("version")
        .output()
        .map(|out| out.status.success())
        .unwrap_or(false)
}

/// Tipos que el firmware v0.3 sabe leer (`firmware/sensornode/sensors.cpp`).
/// Todo lo demás se queda fuera de la tabla y aparece como «Sin compilar».
pub fn has_driver(kind: SensorKind) -> bool {
    matches!(
        kind,
        SensorKind::Dht11
            | SensorKind::Dht22
            | SensorKind::Mq1
            | SensorKind::Mq2
            | SensorKind::Mq3
            | SensorKind::Mq4
            | SensorKind::Mq5
            | SensorKind::Mq6
            | SensorKind::Mq7
            | SensorKind::Mq8
            | SensorKind::Mq9
            | SensorKind::Mq135
            | SensorKind::Bmp280
            | SensorKind::Ldr
            | SensorKind::SoilMoisture
            | SensorKind::Pir
    )
}

/// Una fila de `GEN_SENSOR_TABLE`: el tipo del protocolo y sus tres huecos.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Row {
    kind: SensorKind,
    /// `a`, `b`, `c` del `GenSensorCfg`; `None` se emite como `GEN_PIN_NONE`.
    slots: [Option<u8>; 3],
}

/// Reparte el cableado en los tres huecos según el driver (`config::pins_of`).
fn slots(kind: SensorKind, wiring: SensorWiring) -> [Option<u8>; 3] {
    let mut slots = [None; 3];
    for (index, field) in pins_of(kind).iter().take(3).enumerate() {
        slots[index] = wiring.get(*field);
    }
    slots
}

/// Sensores que entran en la tabla y los que se quedan fuera, con el motivo.
fn selection(cfg: &Config) -> (Vec<Row>, Vec<(SensorKind, String)>) {
    let wiring = cfg.effective_wiring();
    let mut rows = Vec::new();
    let mut skipped = Vec::new();
    for kind in &cfg.sensors {
        if cfg.is_disabled(*kind) {
            skipped.push((*kind, "desactivado en la app".to_string()));
            continue;
        }
        if !has_driver(*kind) {
            skipped.push((*kind, "sin driver en el firmware".to_string()));
            continue;
        }
        if rows.len() >= MAX_SENSORS {
            skipped.push((
                *kind,
                format!("no cabe: el firmware lee hasta {MAX_SENSORS} sensores"),
            ));
            continue;
        }
        let sensor = wiring
            .iter()
            .find(|wiring| wiring.kind == *kind)
            .copied()
            .unwrap_or_else(|| SensorWiring::new(*kind));
        rows.push(Row {
            kind: *kind,
            slots: slots(*kind, sensor),
        });
    }
    (rows, skipped)
}

/// Valida el cableado antes de escribir el firmware.
///
/// Rechaza pines repetidos entre sensores, ADC fuera de GPIO32–39, GPIO 6–11
/// (flash SPI) y GPIO 12 (strapping de tensión). Los pines 0/2/15 solo
/// avisan: están en [`warnings`] para no bloquear la compilación.
pub fn validate(cfg: &Config) -> Result<(), String> {
    let (rows, _) = selection(cfg);
    let activos = cfg
        .sensors
        .iter()
        .filter(|kind| !cfg.is_disabled(**kind) && has_driver(**kind))
        .count();
    if activos > MAX_SENSORS {
        return Err(format!(
            "El firmware lee como máximo {MAX_SENSORS} sensores y hay {activos} activos: desactiva o quita {} del inventario.",
            activos - MAX_SENSORS
        ));
    }

    let mut seen: Vec<(u8, SensorKind)> = Vec::new();
    for row in &rows {
        for (index, field) in pins_of(row.kind).iter().enumerate() {
            let Some(pin) = row.slots[index] else { continue };
            check_pin(pin, *field, row.kind)?;
            if let Some((_, other)) = seen.iter().find(|(usado, _)| *usado == pin) {
                return Err(if *other == row.kind {
                    format!(
                        "{}: GPIO{pin} está asignado a dos funciones; deben ser pines distintos",
                        row.kind.name()
                    )
                } else {
                    format!(
                        "GPIO{pin} está asignado a {} y a {}: cada sensor necesita su propio pin",
                        other.name(),
                        row.kind.name()
                    )
                });
            }
            seen.push((pin, row.kind));
        }
    }
    Ok(())
}

fn check_pin(pin: u8, field: WireField, kind: SensorKind) -> Result<(), String> {
    if pin > 39 {
        return Err(format!(
            "{}: GPIO{pin} no existe en el ESP32 (0–39)",
            kind.name()
        ));
    }
    if (6..=11).contains(&pin) {
        return Err(format!(
            "{}: GPIO{pin} está cableado a la flash SPI interna; usa otro pin",
            kind.name()
        ));
    }
    if pin == 12 {
        return Err(format!(
            "{}: GPIO12 fija la tensión de la flash al arrancar (strapping); usa otro pin",
            kind.name()
        ));
    }
    if is_adc_pin(kind, field) && !(32..=39).contains(&pin) {
        return Err(format!(
            "{}: {} debe ser ADC1 (GPIO32–39); GPIO{pin} no sirve con Wi-Fi activo",
            kind.name(),
            field.label()
        ));
    }
    Ok(())
}

/// Avisos que no bloquean la compilación: pines de strapping y sensores a los
/// que les falta cablear algún pin. `validate` sigue siendo el único veto.
/// La card Firmware (fase 7) los muestra junto a la validación.
#[allow(dead_code)]
pub fn warnings(cfg: &Config) -> Vec<String> {
    let (rows, _) = selection(cfg);
    let mut out = Vec::new();
    let mut avisados: Vec<u8> = Vec::new();
    for row in &rows {
        for pin in row.slots.iter().flatten() {
            if let Some(note) = strapping_note(*pin) {
                if !avisados.contains(pin) {
                    avisados.push(*pin);
                    out.push(format!("GPIO{pin} ({}): {note}", row.kind.name()));
                }
            }
        }
        let faltan: Vec<&str> = cfg
            .wiring_for(row.kind)
            .map(|wiring| {
                required_pins(row.kind)
                    .iter()
                    .filter(|field| wiring.get(**field).is_none())
                    .map(|field| field.label())
                    .collect()
            })
            .unwrap_or_default();
        if !faltan.is_empty() {
            out.push(format!(
                "{}: sin pin para {}. Entra en la tabla con GEN_PIN_NONE y no se podrá leer hasta asignárselo.",
                row.kind.name(),
                faltan.join(" + ")
            ));
        }
    }
    out
}

#[allow(dead_code)] // solo lo llama `warnings`
fn strapping_note(pin: u8) -> Option<&'static str> {
    match pin {
        0 => Some("es un pin de strapping; si algo lo mantiene en bajo al arrancar, el ESP32 no arranca"),
        2 => Some("es un pin de strapping; debe quedar alto al arrancar"),
        15 => Some("es un pin de strapping; debe quedar alto al arrancar"),
        _ => None,
    }
}

/// Cabecera C++ que el firmware incluye desde `settings.h` y `sensors.cpp`.
///
/// La tabla manda; las macros `GEN_CLIMATE_*`/`GEN_GAS_*` se derivan de ella
/// (primer clima y primer gas) solo por compatibilidad con v0.2.
pub fn generate_header(cfg: &Config) -> String {
    let (rows, _) = selection(cfg);
    let count = rows.len();
    let mut out = String::new();
    out.push_str("// Generado por SensorNode RS. No editar a mano.\n");
    out.push_str("#pragma once\n");
    out.push_str("#include <stdint.h>\n\n");
    out.push_str("#define GEN_PIN_NONE 0xFF\n");
    out.push_str(&format!("#define GEN_SENSOR_COUNT {count}\n\n"));
    out.push_str("struct GenSensorCfg { const char *type; uint8_t a, b, c; };\n");
    if rows.is_empty() {
        // Un array de longitud 0 no es C++ estándar: se declara uno inerte y
        // `GEN_SENSOR_COUNT` queda en 0, que es lo que recorren los drivers.
        out.push_str("static const GenSensorCfg GEN_SENSOR_TABLE[1] = {\n");
        out.push_str("  {nullptr, GEN_PIN_NONE, GEN_PIN_NONE, GEN_PIN_NONE},\n");
    } else {
        out.push_str("static const GenSensorCfg GEN_SENSOR_TABLE[GEN_SENSOR_COUNT] = {\n");
        for line in table_lines(&rows) {
            out.push_str(&line);
            out.push('\n');
        }
    }
    out.push_str("};\n\n");

    let climate = rows.iter().find(|row| row.kind.family() == Family::Climate);
    let gas = rows.iter().find(|row| row.kind.family() == Family::Gas);
    out.push_str("// Compatibilidad v0.2 (se retiran en v0.4)\n");
    out.push_str(&format!(
        "#define GEN_CLIMATE_ENABLED {}\n",
        u8::from(climate.is_some())
    ));
    out.push_str(&format!(
        "#define GEN_CLIMATE_TYPE \"{}\"\n",
        climate.map(|row| row.kind.protocol_type()).unwrap_or("")
    ));
    out.push_str(&format!(
        "#define GEN_CLIMATE_PIN {}\n",
        pin_token(climate.and_then(|row| row.slots[0]))
    ));
    out.push_str(&format!(
        "#define GEN_GAS_ENABLED {}\n",
        u8::from(gas.is_some())
    ));
    out.push_str(&format!(
        "#define GEN_GAS_TYPE \"{}\"\n",
        gas.map(|row| row.kind.protocol_type()).unwrap_or("")
    ));
    out.push_str(&format!(
        "#define GEN_GAS_A0 {}\n",
        pin_token(gas.and_then(|row| row.slots[0]))
    ));
    out.push_str(&format!(
        "#define GEN_GAS_DO {}\n",
        pin_token(gas.and_then(|row| row.slots[1]))
    ));
    out
}

/// Filas alineadas en columnas, una por sensor.
fn table_lines(rows: &[Row]) -> Vec<String> {
    let types: Vec<String> = rows
        .iter()
        .map(|row| format!("\"{}\",", row.kind.protocol_type()))
        .collect();
    let cells: Vec<[String; 3]> = rows.iter().map(|row| row.slots.map(pin_token)).collect();
    let type_w = types.iter().map(String::len).max().unwrap_or(0);
    let mut col_w = [0usize; 3];
    for row in &cells {
        for (index, cell) in row.iter().enumerate() {
            col_w[index] = col_w[index].max(cell.len());
        }
    }
    types
        .iter()
        .zip(&cells)
        .map(|(kind, cells)| {
            format!(
                "  {{{kind:<type_w$} {:>aw$}, {:>bw$}, {:>cw$}}},",
                cells[0],
                cells[1],
                cells[2],
                aw = col_w[0],
                bw = col_w[1],
                cw = col_w[2],
            )
        })
        .collect()
}

/// Pin tal como lo espera la cabecera: número decimal o `GEN_PIN_NONE`.
fn pin_token(slot: Option<u8>) -> String {
    match slot {
        Some(pin) => pin.to_string(),
        None => "GEN_PIN_NONE".to_string(),
    }
}

/// Resumen para la UI.
pub fn summary(cfg: &Config) -> Vec<String> {
    let (rows, skipped) = selection(cfg);
    let mut lines = Vec::new();
    if rows.is_empty() {
        lines.push("Compilado: ninguno (la cabecera se genera con 0 sensores)".to_string());
    } else {
        lines.push(format!(
            "Compilado ({}/{}): {}",
            rows.len(),
            MAX_SENSORS,
            rows.iter()
                .map(|row| row.kind.name())
                .collect::<Vec<_>>()
                .join(", ")
        ));
        for row in &rows {
            let completo = cfg
                .wiring_for(row.kind)
                .is_some_and(SensorWiring::is_complete);
            let aviso = if completo { "" } else { " · sin pin" };
            lines.push(format!(
                "· {} · {}{aviso}",
                row.kind.name(),
                cfg.sensor_pins(row.kind)
            ));
        }
    }
    for (kind, motivo) in skipped {
        lines.push(format!("Fuera: {} ({motivo})", kind.name()));
    }
    lines
}

pub fn write_header(cfg: &Config) -> Result<PathBuf, String> {
    validate(cfg)?;
    let path = header_path();
    fs::write(&path, generate_header(cfg))
        .map_err(|e| format!("No se pudo escribir {}: {e}", path.display()))?;
    Ok(path)
}

/// Compila el sketch y, si `upload_port` tiene valor, lo sube al ESP32.
///
/// El proceso corre en un hilo aparte; `BuildHandle::cancel` lo detiene y el
/// canal siempre termina con `BuildEvent::Finished` (éxito, error, timeout o
/// cancelación), nunca con un `Running` eterno.
pub fn compile(cfg: Config, upload_port: Option<String>) -> BuildHandle {
    let (tx, rx) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&cancel);
    thread::spawn(move || run_build(cfg, upload_port, tx, flag));
    BuildHandle { rx, cancel }
}

fn run_build(
    cfg: Config,
    upload_port: Option<String>,
    tx: Sender<BuildEvent>,
    cancel: Arc<AtomicBool>,
) {
    let finish = |result: Result<PathBuf, String>| {
        let _ = tx.send(BuildEvent::Finished(result));
    };

    if let Err(e) = write_header(&cfg) {
        finish(Err(e));
        return;
    }
    let out = output_dir();
    if let Err(e) = fs::create_dir_all(&out) {
        finish(Err(format!("No se pudo crear {}: {e}", out.display())));
        return;
    }
    if cancel.load(Ordering::SeqCst) {
        finish(Err(CANCEL_MSG.into()));
        return;
    }

    let mut cmd = Command::new("arduino-cli");
    cmd.arg("compile")
        .arg("--fqbn")
        .arg(FQBN)
        .arg("--output-dir")
        .arg(&out);
    if let Some(port) = upload_port.as_deref() {
        cmd.arg("--upload").arg("-p").arg(port);
    }
    cmd.arg(sketch_dir());
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    isolate_group(&mut cmd);

    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(e) => {
            finish(Err(format!("No se pudo ejecutar arduino-cli: {e}")));
            return;
        }
    };

    let phase = Arc::new(AtomicU8::new(Phase::Compiling.code()));
    let out_thread = stream_lines(child.stdout.take(), tx.clone(), Arc::clone(&phase));
    let err_thread = stream_lines(child.stderr.take(), tx.clone(), Arc::clone(&phase));

    let waited = wait_for(
        &mut child,
        &cancel,
        &phase,
        Timeouts {
            compile: COMPILE_TIMEOUT,
            upload: UPLOAD_TIMEOUT,
        },
    );
    if waited.killed {
        // El grupo ya se mató, pero un nieto podría seguir con la tubería
        // abierta: no bloqueamos el hilo (ni la UI) esperando a los lectores.
        // Sin `join` el canal se cierra igual al terminar el hilo.
    } else {
        // Salida normal: las tuberías están cerradas y los lectores acaban.
        let _ = out_thread.join();
        let _ = err_thread.join();
    }

    match waited.status {
        Ok(status) if status.success() => {
            if let Some(port) = upload_port.as_deref() {
                match send_config_after_flash(&cfg, port, &cancel) {
                    Ok(()) => {
                        let _ = tx.send(BuildEvent::Line(
                            "Pines e intervalo enviados al ESP32 tras el flasheo.".into(),
                        ));
                    }
                    Err(e) => {
                        let _ = tx.send(BuildEvent::Line(format!(
                            "Aviso: no se pudo enviar la configuración tras flashear: {e}"
                        )));
                    }
                }
            }
            let bin = out.join("sensornode.ino.bin");
            let path = if bin.exists() { bin } else { out.clone() };
            finish(Ok(path));
        }
        Ok(status) => finish(Err(format!("arduino-cli terminó con {status}"))),
        Err(e) => finish(Err(e)),
    }
}

const CANCEL_MSG: &str =
    "Compilación cancelada desde la app. El proceso de arduino-cli se detuvo; puedes volver a intentarlo.";

struct Timeouts {
    compile: Duration,
    upload: Duration,
}

/// Resultado de esperar al proceso hijo.
struct Waited {
    status: Result<ExitStatus, String>,
    /// `true` si lo matamos nosotros (timeout, cancelación o error al esperar).
    killed: bool,
}

/// Espera al hijo consultándolo cada `POLL_INTERVAL` para poder cancelar o
/// cortar por timeout y matarlo (con su grupo) en ambos casos.
fn wait_for(
    child: &mut Child,
    cancel: &AtomicBool,
    phase: &AtomicU8,
    limits: Timeouts,
) -> Waited {
    let started = Instant::now();
    let mut upload_started: Option<Instant> = None;
    let poll = POLL_INTERVAL;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                return Waited {
                    status: Ok(status),
                    killed: false,
                }
            }
            Ok(None) => {}
            Err(e) => {
                terminate(child);
                return Waited {
                    status: Err(format!(
                        "No se pudo consultar el proceso de arduino-cli: {e}"
                    )),
                    killed: true,
                };
            }
        }
        if cancel.load(Ordering::SeqCst) {
            terminate(child);
            return Waited {
                status: Err(CANCEL_MSG.into()),
                killed: true,
            };
        }
        let current = Phase::from_code(phase.load(Ordering::SeqCst));
        let deadline = match current {
            Phase::Compiling => started + limits.compile,
            // El reloj del flasheo arranca cuando el log anuncia esptool.
            Phase::Uploading => *upload_started.get_or_insert_with(Instant::now) + limits.upload,
        };
        if Instant::now() >= deadline {
            terminate(child);
            return Waited {
                status: Err(match current {
                    Phase::Compiling => format!(
                        "La compilación superó el límite de {} y se detuvo. Revisa que arduino-cli no esté esperando una descarga del core, que haya espacio en disco y vuelve a intentarlo.",
                        minutos(limits.compile)
                    ),
                    Phase::Uploading => format!(
                        "El flasheo superó el límite de {} y se detuvo. Revisa el cable USB, el puerto de Enlace y los permisos de uucp/dialout; si el ESP32 no entra en el bootloader, mantén pulsado BOOT al iniciar.",
                        minutos(limits.upload)
                    ),
                }),
                killed: true,
            };
        }
        thread::sleep(poll);
    }
}

fn minutos(d: Duration) -> String {
    let secs = d.as_secs();
    if secs >= 60 {
        format!("{} min", secs / 60)
    } else {
        format!("{secs} s")
    }
}

/// Grupo de procesos propio: `arduino-cli` lanza `esptool` como hijo y si
/// solo muere el padre el flasheador sigue ocupando el puerto serie.
#[cfg(unix)]
fn isolate_group(cmd: &mut Command) {
    use std::os::unix::process::CommandExt;
    cmd.process_group(0);
}

#[cfg(not(unix))]
fn isolate_group(_cmd: &mut Command) {}

/// Mata el proceso y, en Unix, todo su grupo; después lo cosecha.
fn terminate(child: &mut Child) {
    let id = child.id();
    let _ = child.kill();
    #[cfg(unix)]
    {
        let _ = Command::new("kill")
            .arg("-KILL")
            .arg(format!("-{id}"))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.wait();
}

/// ¿La línea de `arduino-cli` anuncia que empieza el flasheo?
fn line_marks_upload(line: &str) -> bool {
    let line = line.to_ascii_lowercase();
    [
        "esptool",
        "uploading stub",
        "writing at",
        "chip is esp",
        "connecting.",
    ]
    .iter()
    .any(|marker| line.contains(marker))
}


/// Conveniencia para el arranque: ¿la cabecera en disco coincide con la config?
/// Se compara el texto completo: la tabla `GEN_SENSOR_TABLE` no son `#define`
/// y un cambio de pines en una fila también deja la cabecera obsoleta.
pub fn is_header_current(cfg: &Config) -> bool {
    let Ok(text) = fs::read_to_string(header_path()) else {
        return false;
    };
    normalize_header(&text) == normalize_header(&generate_header(cfg))
}

fn normalize_header(text: &str) -> String {
    text.lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
}

fn stream_lines<R: std::io::Read + Send + 'static>(
    reader: Option<R>,
    tx: Sender<BuildEvent>,
    phase: Arc<AtomicU8>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let Some(reader) = reader else { return };
        for line in BufReader::new(reader).lines().map_while(Result::ok) {
            let line = line.trim_end().to_string();
            if line.is_empty() {
                continue;
            }
            if line_marks_upload(&line)
                && phase.swap(Phase::Uploading.code(), Ordering::SeqCst) == Phase::Compiling.code()
            {
                let _ = tx.send(BuildEvent::Phase(Phase::Uploading));
            }
            let _ = tx.send(BuildEvent::Line(line));
        }
    })
}

/// Tras flashear, la NVS conserva los pines anteriores. Se abre el puerto con
/// margen para el reinicio y se reenvía el `config` de la app. Aborta en
/// cuanto se pide cancelar, sin esperar los reintentos completos.
fn send_config_after_flash(
    cfg: &Config,
    port: &str,
    cancel: &AtomicBool,
) -> Result<(), String> {
    let payload = format!("{}\n", cfg.to_device_payload());
    let mut last_error = String::new();
    for _ in 0..4 {
        if cancel.load(Ordering::SeqCst) {
            return Err("cancelado".into());
        }
        thread::sleep(Duration::from_millis(900));
        match serialport::new(port, cfg.baud)
            .timeout(Duration::from_millis(700))
            .open()
        {
            Ok(mut serial) => {
                thread::sleep(Duration::from_millis(1500)); // deja arrancar el firmware
                for _ in 0..3 {
                    if cancel.load(Ordering::SeqCst) {
                        return Err("cancelado".into());
                    }
                    serial
                        .write_all(payload.as_bytes())
                        .map_err(|e| format!("no se pudo escribir en {port}: {e}"))?;
                    let _ = serial.flush();
                    thread::sleep(Duration::from_millis(350));
                }
                return Ok(());
            }
            Err(e) => last_error = e.to_string(),
        }
    }
    Err(last_error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::WireField;
    use crate::sensors::SensorKind;

    /// Cabecera exacta del inventario por defecto (DHT22 en GPIO4; MQ-2 en
    /// A0 GPIO34 / DO GPIO25). Es el contrato que consume la fase 3 del
    /// firmware C++.
    const CABECERA_DOS_SENSORES: &str = "\
// Generado por SensorNode RS. No editar a mano.
#pragma once
#include <stdint.h>

#define GEN_PIN_NONE 0xFF
#define GEN_SENSOR_COUNT 2

struct GenSensorCfg { const char *type; uint8_t a, b, c; };
static const GenSensorCfg GEN_SENSOR_TABLE[GEN_SENSOR_COUNT] = {
  {\"dht22\",  4, GEN_PIN_NONE, GEN_PIN_NONE},
  {\"mq2\",   34,           25, GEN_PIN_NONE},
};

// Compatibilidad v0.2 (se retiran en v0.4)
#define GEN_CLIMATE_ENABLED 1
#define GEN_CLIMATE_TYPE \"dht22\"
#define GEN_CLIMATE_PIN 4
#define GEN_GAS_ENABLED 1
#define GEN_GAS_TYPE \"mq2\"
#define GEN_GAS_A0 34
#define GEN_GAS_DO 25
";

    #[test]
    fn tabla_generada_con_dos_sensores() {
        assert_eq!(generate_header(&Config::default()), CABECERA_DOS_SENSORES);
    }

    #[test]
    fn dht11_se_compila_con_su_modelo() {
        let mut cfg = Config::default();
        cfg.sensors = vec![SensorKind::Dht11, SensorKind::Mq2];
        let header = generate_header(&cfg);
        assert!(header.contains("#define GEN_CLIMATE_ENABLED 1"));
        assert!(header.contains("#define GEN_CLIMATE_TYPE \"dht11\""));
        assert!(header.contains("\"dht11\""));
    }

    #[test]
    fn las_macros_legacy_derivan_de_la_tabla() {
        let mut cfg = Config::default();
        cfg.sensors = vec![SensorKind::Dht11, SensorKind::Dht22, SensorKind::Mq2];
        let header = generate_header(&cfg);
        // Los dos DHT entran en la tabla; la macro v0.2 toma el primero.
        assert!(header.contains("{\"dht11\""));
        assert!(header.contains("{\"dht22\""));
        assert!(header.contains("#define GEN_SENSOR_COUNT 3"));
        assert!(header.contains("#define GEN_CLIMATE_TYPE \"dht11\""));
    }

    #[test]
    fn cero_sensores_genera_tabla_vacia_valida() {
        let mut cfg = Config::default();
        cfg.sensors.clear();
        cfg.wiring.clear();
        let header = generate_header(&cfg);
        assert!(header.contains("#define GEN_SENSOR_COUNT 0"));
        assert!(header.contains("static const GenSensorCfg GEN_SENSOR_TABLE[1] = {"));
        assert!(header.contains("  {nullptr, GEN_PIN_NONE, GEN_PIN_NONE, GEN_PIN_NONE},"));
        assert!(header.contains("#define GEN_CLIMATE_ENABLED 0"));
        assert!(header.contains("#define GEN_CLIMATE_TYPE \"\""));
        assert!(header.contains("#define GEN_CLIMATE_PIN GEN_PIN_NONE"));
        assert!(header.contains("#define GEN_GAS_ENABLED 0"));
        assert!(header.contains("#define GEN_GAS_A0 GEN_PIN_NONE"));
        assert!(header.contains("#define GEN_GAS_DO GEN_PIN_NONE"));
        assert!(!header.contains("GEN_SENSOR_TABLE[0]"));
        assert!(validate(&cfg).is_ok());
    }

    #[test]
    fn desactivar_el_unico_sensor_lo_deja_fuera() {
        let mut cfg = Config::default();
        cfg.toggle_sensor(SensorKind::Dht22);
        let header = generate_header(&cfg);
        assert!(header.contains("#define GEN_CLIMATE_ENABLED 0"));
        assert!(header.contains("#define GEN_GAS_ENABLED 1"));
        assert!(header.contains("#define GEN_SENSOR_COUNT 1"));
        assert!(!header.contains("dht22"));
    }

    #[test]
    fn todo_el_catalogo_tiene_driver_y_entra_en_la_tabla() {
        assert!(SensorKind::ALL.iter().all(|kind| has_driver(*kind)));
        let mut cfg = Config::default();
        assert!(cfg.add_sensor(SensorKind::Bmp280));
        assert!(cfg.add_sensor(SensorKind::Ldr));
        cfg.set_pin(SensorKind::Ldr, WireField::Data, Some(32));
        let header = generate_header(&cfg);
        assert!(header.contains("#define GEN_SENSOR_COUNT 4"));
        assert!(header.contains("{\"bmp280\", 21,"));
        assert!(header.contains("\"ldr\""));
        assert!(!header.contains("Fuera"));
        assert!(validate(&cfg).is_ok());
    }

    #[test]
    fn config_por_defecto_es_valida() {
        assert!(validate(&Config::default()).is_ok());
        assert!(warnings(&Config::default()).is_empty());
    }

    #[test]
    fn adc_fuera_de_32_39_es_error() {
        // Un DATA digital puede ir en cualquier GPIO válido…
        let mut cfg = Config::default();
        cfg.set_pin(SensorKind::Dht22, WireField::Data, Some(13));
        assert!(validate(&cfg).is_ok());
        // …pero el A0 del MQ solo en ADC1.
        cfg.set_pin(SensorKind::Mq2, WireField::Data, Some(13));
        let err = validate(&cfg).expect_err("A0 fuera de ADC1");
        assert!(err.contains("ADC1"), "mensaje inesperado: {err}");
    }

    #[test]
    fn pin_repetido_es_error() {
        let mut cfg = Config::default();
        cfg.set_pin(SensorKind::Mq2, WireField::Digital, Some(4));
        let err = validate(&cfg).expect_err("GPIO4 ya es DATA del DHT22");
        assert!(err.contains("GPIO4"), "mensaje inesperado: {err}");
        assert!(err.contains("DHT22") && err.contains("MQ-2"), "{err}");
    }

    #[test]
    fn dos_funciones_en_el_mismo_sensor_es_error() {
        let mut cfg = Config::default();
        cfg.set_pin(SensorKind::Mq2, WireField::Digital, Some(34));
        let err = validate(&cfg).expect_err("A0 y DO no pueden compartir pin");
        assert!(err.contains("MQ-2"), "{err}");
    }

    #[test]
    fn gpio_de_flash_y_gpio12_son_error() {
        for pin in [6u8, 9, 11] {
            let mut cfg = Config::default();
            cfg.set_pin(SensorKind::Mq2, WireField::Digital, Some(pin));
            let err = validate(&cfg).expect_err("GPIO6–11 son la flash SPI");
            assert!(err.contains("flash"), "GPIO{pin}: {err}");
        }
        let mut cfg = Config::default();
        cfg.set_pin(SensorKind::Mq2, WireField::Digital, Some(12));
        let err = validate(&cfg).expect_err("GPIO12 es strapping");
        assert!(err.contains("strapping"), "{err}");
    }

    #[test]
    fn los_pines_de_strapping_solo_avisan() {
        let mut cfg = Config::default();
        cfg.set_pin(SensorKind::Dht22, WireField::Data, Some(15));
        assert!(validate(&cfg).is_ok(), "GPIO15 no debe bloquear");
        let avisos = warnings(&cfg);
        assert!(
            avisos.iter().any(|aviso| aviso.contains("GPIO15")),
            "faltó el aviso de strapping: {avisos:?}"
        );
    }

    #[test]
    fn un_sensor_sin_pin_avisa_pero_no_bloquea() {
        let mut cfg = Config::default();
        assert!(cfg.add_sensor(SensorKind::Ldr));
        assert!(validate(&cfg).is_ok());
        let header = generate_header(&cfg);
        let fila = header
            .lines()
            .find(|line| line.contains("\"ldr\""))
            .expect("el LDR debe tener fila");
        assert_eq!(fila.matches("GEN_PIN_NONE").count(), 3, "{fila}");
        assert!(
            warnings(&cfg)
                .iter()
                .any(|aviso| aviso.contains("LDR") && aviso.contains("sin pin")),
            "faltó el aviso de pin sin asignar"
        );
    }

    #[test]
    fn mas_de_ocho_sensores_es_error_y_la_tabla_no_desborda() {
        let mut cfg = Config::default();
        for kind in SensorKind::ALL {
            cfg.add_sensor(*kind);
        }
        let err = validate(&cfg).expect_err("el firmware lee hasta 8 sensores");
        assert!(err.contains('8'), "mensaje inesperado: {err}");
        assert!(generate_header(&cfg).contains("#define GEN_SENSOR_COUNT 8"));
        assert!(summary(&cfg).iter().any(|line| line.starts_with("Fuera:")));
    }

    #[test]
    fn el_resumen_lista_los_pines_de_cada_sensor() {
        let cfg = Config::default();
        let lineas = summary(&cfg);
        assert_eq!(lineas[0], "Compilado (2/8): DHT22, MQ-2");
        assert_eq!(lineas[1], "· DHT22 · DATA · GPIO4");
        assert_eq!(lineas[2], "· MQ-2 · A0 · GPIO34 · DO · GPIO25");
    }

    /// Prueba de integración real: lanza arduino-cli como lo hace la app.
    /// Requiere `arduino-cli` y el core `esp32:esp32`; tarda ~1–2 min.
    #[test]
    #[ignore]
    fn compila_de_verdad_con_arduino_cli() {
        let build = compile(Config::default(), None);
        let rx = build.rx;
        let mut lines = 0usize;
        let mut result = None;
        while let Ok(event) = rx.recv_timeout(Duration::from_secs(300)) {
            match event {
                BuildEvent::Line(_) => lines += 1,
                BuildEvent::Phase(_) => {}
                BuildEvent::Finished(r) => {
                    result = Some(r);
                    break;
                }
            }
        }
        let result = result.expect("la compilación no terminó: el canal se cerró o expiró");
        assert!(result.is_ok(), "arduino-cli falló: {result:?}");
        // Un build en frío imprime decenas de líneas; con la caché caliente
        // arduino-cli solo resume espacio de flash y RAM (2 líneas).
        assert!(lines >= 1, "no llegaron líneas de log: {lines}");
    }

    /// Lanza un comando que duerme 30 s con la misma configuración de grupo
    /// que `arduino-cli`, para poder matarlo como en producción.
    fn proceso_lento() -> Child {
        let mut cmd = Command::new("sleep");
        cmd.arg("30").stdout(Stdio::null()).stderr(Stdio::null());
        isolate_group(&mut cmd);
        cmd.spawn().expect("no se pudo lanzar `sleep`")
    }

    #[test]
    fn un_proceso_colgado_se_mata_al_vencer_el_timeout() {
        let mut child = proceso_lento();
        let cancel = AtomicBool::new(false);
        let phase = AtomicU8::new(Phase::Compiling.code());
        let inicio = Instant::now();
        let result = wait_for(
            &mut child,
            &cancel,
            &phase,
            Timeouts {
                compile: Duration::from_millis(150),
                upload: Duration::from_millis(150),
            },
        );
        let err = result.status.expect_err("el timeout debía devolver Err");
        assert!(result.killed, "el proceso debía matarse");
        assert!(
            err.contains("límite"),
            "el mensaje debe explicar el límite: {err}"
        );
        assert!(
            inicio.elapsed() < Duration::from_secs(5),
            "el proceso no se mató a tiempo: {:?}",
            inicio.elapsed()
        );
        // Cosechado: `wait` ya corrió dentro de `terminate`, así que el hijo
        // está muerto y no queda zombi.
        assert!(
            matches!(child.try_wait(), Ok(Some(_))),
            "el proceso seguía vivo tras el timeout"
        );
    }

    #[test]
    fn cancelar_mata_el_proceso_sin_esperar_el_timeout() {
        let mut child = proceso_lento();
        let cancel = AtomicBool::new(true);
        let phase = AtomicU8::new(Phase::Compiling.code());
        let inicio = Instant::now();
        let err = wait_for(
            &mut child,
            &cancel,
            &phase,
            Timeouts {
                compile: COMPILE_TIMEOUT,
                upload: UPLOAD_TIMEOUT,
            },
        )
        .status
        .expect_err("cancelar debía devolver Err");
        assert!(err.contains("cancelada"), "mensaje inesperado: {err}");
        assert!(inicio.elapsed() < Duration::from_secs(2), "cancelar tardó");
        assert!(matches!(child.try_wait(), Ok(Some(_))));
    }

    #[test]
    fn el_flasheo_tiene_su_propio_limite_tras_cambiar_de_fase() {
        let mut child = proceso_lento();
        let cancel = AtomicBool::new(false);
        let phase = AtomicU8::new(Phase::Uploading.code());
        let inicio = Instant::now();
        let err = wait_for(
            &mut child,
            &cancel,
            &phase,
            Timeouts {
                compile: Duration::from_secs(30),
                upload: Duration::from_millis(150),
            },
        )
        .status
        .expect_err("el timeout de flasheo debía devolver Err");
        assert!(err.contains("flasheo"), "mensaje inesperado: {err}");
        assert!(inicio.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn el_log_de_esptool_marca_la_fase_de_flasheo() {
        assert!(line_marks_upload("esptool.py v4.6"));
        assert!(line_marks_upload("Connecting...."));
        assert!(line_marks_upload("Writing at 0x00010000... (50 %)"));
        assert!(!line_marks_upload("Sketch uses 1138293 bytes (86%)"));
        assert!(!line_marks_upload("Used library version 2.0.17"));
    }
}
