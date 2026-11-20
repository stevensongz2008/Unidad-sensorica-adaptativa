# SensorNode RS — Unidad Sensorial ESP32 + App en Rust + Servidor Raspberry Pi

Sistema modular de telemetría ambiental y de gases basado en **ESP32**, una **aplicación ejecutable de escritorio escrita en Rust** para configuración y enlace local, y un **servidor en Raspberry Pi 4** expuesto de forma segura a Internet mediante **Cloudflare Tunnel** para visualizar gráficas en tiempo real desde un dashboard web.

---

## Arquitectura General

El sistema separa la **configuración y transporte local** (en tu equipo) del **almacenamiento y visualización web** (en la Raspberry Pi 4):

```text
┌─────────────────────────────┐
│           ESP32             │
│  • DHT22  ──► GPIO 2        │
│  • MQ (A0) ──► GPIO 34      │
│  • MQ (DO) ──► GPIO 25      │
└───────┬──────────┬──────────┘
        │  Serial  │  BLE / Wi-Fi
        ▼          ▼
┌─────────────────────────────┐
│   App Escritorio (Rust)     │
│  • Configura sensores/muestreo│
│  • Modo enlace: Cable/BT/Wi-Fi│
│  • Indicador estado ESP32   │
│  • Menú de Servidores (IP/URL)│
└──────────────┬──────────────┘
               │  HTTP / WebSocket / MQTT
               ▼
┌─────────────────────────────┐
│    Raspberry Pi 4 Server    │
│  • Ingesta de datos + DB    │
│  • Dashboard Web con gráficas │
└──────────────┬──────────────┘
               │  cloudflared (Tunnel)
               ▼
┌─────────────────────────────┐
│   Acceso Web vía Cloudflare │
│  https://<tu-subdominio>.com│
└─────────────────────────────┘
```

---

## Estado actual

| Componente | Estado |
| ---------- | ------ |
| App de escritorio (Rust + egui) | ✅ v0.1 — configurar sensores, enlace serie real, registro de muestras, exportar CSV |
| Firmware ESP32 (C++ / arduino-cli) | ✅ v0.1 compilado — muestreo DHT22 + MQ, protocolo JSON serie, configuración en NVS · **sin probar en hardware** |
| Enlace BLE / Wi-Fi | ⬜ pendiente (v0.2) |
| Servidor Raspberry Pi (ingesta + DB) | ⬜ pendiente |
| Dashboard web (frontend) | ✅ v0.1 — HTML/CSS/JS con la misma estética que la app, demo explícita y cliente API · **sin servidor todavía** |
| Cloudflare Tunnel | ⬜ pendiente |

Todo lo marcado ✅ está implementado y probado en la medida indicada; lo marcado ⬜ no existe todavía.

---

## App de escritorio

Interfaz de escritorio con tema claro/oscuro, cinco secciones:

- **Panel** — dashboard con tarjetas KPI (temperatura, humedad, gas, muestras), gráfico de tendencia con selector de métrica, anillos de estado actual, estado del enlace y últimas muestras.
- **Configuración** — pines GPIO del DHT22, MQ A0 y MQ DO, intervalo de muestreo, envío de la configuración al ESP32.
- **Enlace** — selección de modo (Cable / BLE / Wi-Fi); el modo Cable lista los puertos serie reales, abre el enlace y muestra el estado.
- **Servidores** — alta/baja de servidores (nombre + URL) y prueba de conectividad TCP.
- **Datos** — historial de muestras recibidas (hasta 5000), exportación a CSV en `~/Documentos/sensornode-datos.csv`.

La paleta y los estilos viven en `app/src/theme.rs`; los gráficos se dibujan con el
painter de egui en `app/src/charts.rs`. Los datos ausentes se muestran como huecos o
guiones, nunca como ceros inventados.

La configuración persiste en `~/.config/sensornode-rs/config.json` (incluye el tema
elegido). El protocolo serie está descrito en [`docs/protocolo-serie.md`](docs/protocolo-serie.md).

### Compilar y ejecutar

```bash
cargo run --release -p sensornode-rs     # ejecutar
cargo build --release -p sensornode-rs   # binario en target/release/sensornode-rs
./scripts/package.sh                     # paquete descargable en dist/
```

Requisitos en Linux (Arch/CachyOS): `rust`, `pkgconf`, `libudev` y las librerías de
X11/Wayland habituales. En Debian/Ubuntu: `pkg-config libudev-dev libxkbcommon-dev libwayland-dev libgl1-mesa-dev`.

### Acceso al puerto serie

Para leer `/dev/ttyUSB0` sin `sudo`, el usuario debe pertenecer al grupo `uucp`
(Arch) o `dialout` (Debian/Ubuntu):

```bash
sudo usermod -aG uucp "$USER"   # cerrar y volver a iniciar sesión
```

### Descarga

Los binarios de Linux, Windows y macOS se publican automáticamente al crear un tag:

```bash
git tag v0.1.0 && git push origin v0.1.0
```

El workflow `.github/workflows/release.yml` compila en los tres sistemas y adjunta
`.tar.gz` / `.zip` con su `sha256` a la release de GitHub.

---

## Dashboard web

`web/` — frontend estático (HTML + CSS + JavaScript, sin dependencias) con la misma
paleta, tipografía y componentes que la app de escritorio.

- **Panel** — KPI de temperatura, humedad, gas y muestras; tendencia con selector de
  métrica, anillos de estado actual y últimas muestras.
- **Configuración**, **Enlace**, **Servidores** y **Datos** con la misma estructura
  que la app.
- Tema claro/oscuro persistido en `localStorage`.
- **Demo explícita** (botón o `?demo=1`): las muestras sintéticas se marcan como DEMO
  y nunca se mezclan con lecturas reales.
- Cliente de la API HTTP del servidor (`/health`, `/api/readings`) con polling,
  deduplicación y estados de error. Si no hay servidor, muestra estados vacíos.
- Enlaces profundos: `?tab=`, `?theme=`, `?demo=1`, `?api=`, `?connect=1`.

```bash
cd web
python3 -m http.server 8080
# http://localhost:8080
```

El contrato de la API, CORS, los campos aceptados y el modo demo están documentados
en [`web/README.md`](web/README.md). El servidor de ingesta en la Raspberry Pi 4
sigue pendiente.

---

## Firmware ESP32

`firmware/sensornode/` — C++ con el core `esp32:esp32` 3.3.12 (arduino-cli).
Librerías: `DHT sensor library`, `ArduinoJson` 7.

| Archivo | Contenido |
| ------- | --------- |
| `sensornode.ino` | setup/loop, despacho de comandos |
| `settings.h/.cpp` | configuración persistente en NVS + validación |
| `sensors.h/.cpp` | DHT22, MQ analógico con sobremuestreo, Rs, DO |
| `protocol.h/.cpp` | lectura no bloqueante de líneas y emisión JSON |

Comportamiento:

- Muestrea cada `interval_ms` (por defecto 5000, mínimo 2000) y emite una línea JSON
  por muestra: `{"t":24.7,"h":58.2,"mq_a0":1380,"mq_do":1,...}`.
- Si el DHT22 falla envía `t`/`h` en `null` y `dht_ok:false`; nunca ceros falsos.
- Comandos por serie: `config`, `start`, `stop`, `status`, `ping`, `defaults`, `reboot`.
- La configuración se guarda en NVS y sobrevive al apagado; `start`/`stop` no se persiste.
- Sin Wi-Fi ni BLE todavía: la app v0.1 también usa solo cable.

```bash
./scripts/build-firmware.sh              # compila -> dist/firmware/
./scripts/flash-firmware.sh /dev/ttyUSB0 # compila, flashea y abre monitor serie
```

Estado de verificación: **compila** (304 KB de flash, 23 %; 22 KB de RAM, 6 %) pero
**no se ha flasheado ni probado con sensores físicos**. El firmware no se considera
funcional hasta verlo en hardware.

Advertencias de cableado (detalle en [`docs/protocolo-serie.md`](docs/protocolo-serie.md)):

- DHT22 necesita pull-up de 4.7 kΩ a 3V3.
- Si el módulo MQ se alimenta a 5 V, **A0 debe pasar por un divisor** antes de GPIO34.
- Los MQ requieren 24–48 h de burn-in antes de calibrar.
