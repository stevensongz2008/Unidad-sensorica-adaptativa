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
| Enlace BLE / Wi-Fi | ⬜ pendiente (v0.2) |
| Firmware ESP32 | ⬜ pendiente |
| Servidor Raspberry Pi (ingesta + DB) | ⬜ pendiente |
| Dashboard web | ⬜ pendiente |
| Cloudflare Tunnel | ⬜ pendiente |

Todo lo marcado ✅ está implementado y compila; lo marcado ⬜ no existe todavía.

---

## App de escritorio

Interfaz mínima (sin estilado), cuatro pestañas:

- **Configuración** — pines GPIO del DHT22, MQ A0 y MQ DO, intervalo de muestreo, envío de la configuración al ESP32.
- **Enlace** — selección de modo (Cable / BLE / Wi-Fi); el modo Cable lista los puertos serie reales, abre el enlace y muestra el estado.
- **Servidores** — alta/baja de servidores (nombre + URL) y prueba de conectividad TCP.
- **Datos** — últimas 500 muestras recibidas, exportación a CSV en `~/Documentos/sensornode-datos.csv`.

La configuración persiste en `~/.config/sensornode-rs/config.json`.
El protocolo serie está descrito en [`docs/protocolo-serie.md`](docs/protocolo-serie.md).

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
