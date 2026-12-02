# SensorNode RS — Unidad Sensorial ESP32 + App en Rust + Servidor Raspberry Pi

Sistema modular de telemetría ambiental y de gases basado en **ESP32**, una **aplicación ejecutable de escritorio escrita en Rust** para configuración y enlace local, y un **servidor en Raspberry Pi 4** que puede publicarse en Internet mediante **Cloudflare Tunnel** para visualizar gráficas en tiempo real desde un dashboard web.

---

## Arquitectura General

El sistema separa la **configuración y transporte local** (en tu equipo) del **almacenamiento y visualización web** (en la Raspberry Pi 4):

```text
┌──────────────────────────────────────────────┐
│                    ESP32                     │
│  • DHT22  ──► GPIO 4                         │
│  • MQ (A0) ──► GPIO 34 (ADC1)                │
│  • MQ (DO) ──► GPIO 25                       │
└───────┬───────────────────┬──────────────────┘
        │ USB serie          │ BLE (NUS)         │ Wi-Fi STA
        ▼                    ▼                   ▼  POST /api/readings
┌──────────────────────┐  ┌──────────────────────────────────────┐
│ App escritorio (Rust)│  │        Raspberry Pi 4 (Podman)       │
│ • Cable / BLE / Wi-Fi│  │  • FastAPI + SQLite                  │
│ • Config Wi-Fi y BLE │  │  • Sirve el dashboard web           │
│ • Dashboard + CSV    │◄─┼─ GET /api/readings (modo Wi-Fi)     │
└──────────────────────┘  └──────────────┬───────────────────────┘
                                          │ Cloudflare Tunnel (opcional)
                                          ▼
                              https://<aleatorio>.trycloudflare.com
```

---

## Estado actual

| Componente | Estado |
| ---------- | ------ |
| App de escritorio (Rust + egui) | ✅ v0.2 — enlaces Cable/BLE/Wi-Fi, configuración Wi-Fi/BLE, dashboard, CSV |
| Firmware ESP32 (C++ / arduino-cli) | ✅ v0.2 compilado — DHT22 + MQ, serie + BLE NUS + Wi-Fi HTTP, NVS · **sin probar en hardware** |
| Servidor Raspberry Pi (ingesta + DB) | ✅ v0.2 — FastAPI + SQLite en contenedor Podman; desplegado en la Pi 4 (puerto 8080) |
| Dashboard web | ✅ v0.2 — solo monitoreo (Panel y Datos), diseño propio, demo explícita y API en el mismo origen |
| Cloudflare Tunnel | ✅ v0.2 — Quick Tunnel opcional; URL temporal impresa en la terminal (sin autenticación) |

Todo lo marcado ✅ está implementado y probado en la medida indicada; lo marcado ⬜ no existe todavía.

---

## App de escritorio

Interfaz de escritorio con tema claro/oscuro, cinco secciones:

- **Panel** — dashboard con tarjetas KPI (temperatura, humedad, gas, muestras), gráfico de tendencia con selector de métrica, anillos de estado actual, estado del enlace y últimas muestras.
- **Configuración** — inventario de sensores con imagen, **pines GPIO por sensor**, notas de cableado e intervalo de muestreo. Incluye una card **Firmware** que genera `generated_config.h` desde el inventario y compila/flashea el ESP32 con `arduino-cli`.
- **Enlace** — tres modos reales:
  - **Cable**: puerto serie del ESP32 (lectura y comandos).
  - **Bluetooth LE**: busca el dispositivo por nombre (NUS), reensambla el JSON troceado y permite comandos.
  - **Wi-Fi**: la app lee la API del servidor (`/api/readings`); el ESP32 publica cada muestra.
  - En Wi-Fi/BLE se configuran SSID, contraseña, URL del servidor y nombre BLE; los
    comandos se envían al ESP32 por Cable o BLE (Wi-Fi es de solo lectura en la app).
- **Servidores** — alta/baja de servidores (nombre + URL) y prueba de conectividad TCP.
- **Datos** — historial de muestras recibidas (hasta 5000), exportación a CSV en `~/Documentos/sensornode-datos.csv`.

La paleta y los estilos viven en `app/src/theme.rs`; los gráficos se dibujan con el
painter de egui en `app/src/charts.rs`. Los datos ausentes se muestran como huecos o
guiones, nunca como ceros inventados.

La configuración persiste en `~/.config/sensornode-rs/config.json` (tema, pines,
Wi-Fi, URL y nombre BLE). El archivo puede contener la contraseña Wi-Fi y **la app no
fija permisos `0600`**: se escribe con el umask del usuario. Si te preocupa, restringe
el archivo a mano (`chmod 600 ~/.config/sensornode-rs/config.json`). El protocolo
completo (serie, BLE y Wi-Fi) está en
[`docs/protocolo-serie.md`](docs/protocolo-serie.md).

El cliente BLE usa `btleplug`; en Linux necesita D-Bus/BlueZ y `libdbus-1-dev` para
compilar (ver requisitos). La contraseña Wi-Fi se redacta en el registro de la app.

La card **Firmware** requiere `arduino-cli` y el core `esp32:esp32`
(`arduino-cli core install esp32:esp32`). Flashear usa el puerto serie y necesita
permisos `uucp` (Arch) o `dialout` (Debian/Ubuntu). El firmware compila **todo el
inventario hasta 8 sensores**: DHT11/DHT22, cualquier MQ-x, BMP280, LDR, sensor de suelo
y PIR. Un sensor entra en la tabla solo si tiene driver **y** pin asignado; el resto se
lista con su motivo. Los tipos están fijados en el binario (cambiarlos exige recompilar);
los pines y el intervalo se aplican en caliente con «Enviar al ESP32». El firmware
**compila pero nunca se ha flasheado ni probado en hardware**.

### Compilar y ejecutar

```bash
cargo run --release -p sensornode-rs     # ejecutar
cargo build --release -p sensornode-rs   # binario en target/release/sensornode-rs
./scripts/package.sh                     # paquete descargable en dist/
```

Requisitos en Linux (Arch/CachyOS): `rust`, `pkgconf`, `libudev`, `dbus` y las
librerías de X11/Wayland habituales. En Debian/Ubuntu:
`pkg-config libudev-dev libdbus-1-dev libxkbcommon-dev libwayland-dev libgl1-mesa-dev`.

### Windows 11

La app es un `.exe` **portable**, sin instalador. Para compilarla necesitas Rust con la
toolchain MSVC (`rustup`, `stable-x86_64-pc-windows-msvc`) y **Visual Studio Build Tools**
con la carga «Desarrollo para el escritorio con C++» (MSVC + Windows SDK); no hacen falta
librerías extra. El binario queda en `target\release\sensornode-rs.exe`.

Rutas propias de Windows: la configuración vive en
`%APPDATA%\sensornode-rs\config.json` (puede contener la contraseña Wi-Fi en texto plano,
sin ACL `0600`) y el CSV en la carpeta Documentos del perfil (puede estar redirigida a
OneDrive). Los puertos serie aparecen como `COM3`, `COM4`… y no requieren grupos ni
`sudo`; sí necesitan el driver CH340/CP210x de la placa. La card **Firmware** exige
`arduino-cli` en el `PATH` y que la app se ejecute desde la raíz del repositorio (un
`.exe` descargado no incluye `firmware/`).

Guía paso a paso, con WSL2, Docker/Podman, firewall, `COM`, BLE, `arduino-cli` y
solución de problemas: [`docs/instalacion-windows-11.md`](docs/instalacion-windows-11.md).

### Acceso al puerto serie (Linux)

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
`.tar.gz` / `.zip` con su `sha256` a la release de GitHub. El paquete de Windows es
`sensornode-rs-v<versión>-x86_64-pc-windows-msvc.zip` (exe + README + protocolo).

> **Hoy no hay ninguna release publicada**: el último tag es `v0.1.0` y no tiene
> artefactos; el código está en 0.2.0. Hasta que se cree un tag nuevo, la app en Windows
> se compila desde el código (ver
> [`docs/instalacion-windows-11.md`](docs/instalacion-windows-11.md)).

---

## Servidor y contenedor

`container/` — API de ingesta + dashboard web en un solo contenedor Podman/Docker,
multi-arquitectura (amd64/arm64):

- FastAPI + SQLite (`/data/sensornode.db`) y la web estática servida en el mismo
  origen (sin CORS entre la página y la API).
- Endpoints: `GET /health`, `POST /api/readings`, `GET /api/readings`,
  `GET /api/stats`.
- Persistencia en volumen `sensornode-data`; puerto **8080**.
- Windows 11 y Linux: `compose.yaml`, `run.sh` (Linux) y `run.ps1` (Windows; detecta
  Podman o Docker y reconstruye la imagen).
- En la Raspberry Pi 4 se opera con Podman (rootful) y la unidad
  [`container/systemd/container-sensornode-web.service`](container/systemd/container-sensornode-web.service),
  habilitada con systemd para arrancar en el boot.
- Desplegado en **http://192.168.1.174:8080** (LAN).

```bash
cd container
./run.sh                 # Linux (Podman o Docker)
./run.sh --tunnel        # servidor + URL pública temporal de Cloudflare
```

En Windows 11, con WSL2 y Docker Desktop (o Podman Desktop) ya iniciados, desde
PowerShell en `container\`:

```powershell
.\run.ps1                                  # construye y arranca; abre el navegador
# si la política de ejecución bloquea el script:
powershell -ExecutionPolicy Bypass -File .\run.ps1
# alternativa con Compose:
docker compose up -d --build
curl.exe http://localhost:8080/health
```

`.\run.ps1` no acepta `--tunnel`; en Windows el túnel se lanza a mano con
`host.docker.internal` (§ guía). Para acceder desde el ESP32 u otro equipo hay que
permitir TCP 8080 en el firewall y usar la IP de la LAN del PC, no `localhost`.

Abrir `http://localhost:8080` (o `http://192.168.1.174:8080` en la LAN). La web
detecta la API local y empieza a leer. Detalle de variables, volumen, despliegue en
la Pi y seguridad en [`container/README.md`](container/README.md). Instalación completa
en Windows, con firewall, rutas de datos y túnel:
[`docs/instalacion-windows-11.md`](docs/instalacion-windows-11.md).

### URL pública gratis con Cloudflare Tunnel

Para ver el dashboard fuera de la LAN sin abrir puertos ni contratar un dominio,
`container/tunnel.sh` levanta un **Quick Tunnel** de Cloudflare (TryCloudflare) en un
contenedor auxiliar y extrae la URL de los logs.

```bash
cd container
./run.sh --tunnel        # construye/arranca el servidor y luego el túnel
# o, si el servidor ya está corriendo:
./tunnel.sh
```

Salida esperada:

```text
==> URL pública: https://palabras-aleatorias.trycloudflare.com
    Dashboard:   https://palabras-aleatorias.trycloudflare.com/
    Health:      https://palabras-aleatorias.trycloudflare.com/health
```

Comprueba desde otra red:

```bash
curl https://palabras-aleatorias.trycloudflare.com/health
```

Detén el túnel cuando termines:

```bash
./tunnel.sh --stop
```

Cómo funciona:

- Crea el contenedor `sensornode-tunnel` con la imagen
  `docker.io/cloudflare/cloudflared:latest`.
- Usa `--network host` para llegar a `http://127.0.0.1:8080` en Linux/Raspberry Pi.
- Ejecuta `cloudflared tunnel --no-autoupdate --url ...`, que genera una URL
  `*.trycloudflare.com` sin cuenta ni dominio.
- El script espera hasta 40 s, lee `podman/docker logs` y muestra la primera URL.
- No cambia la URL del ESP32: el firmware sigue publicando a la IP de la LAN.

El túnel se validó con `cloudflared 2026.11.1` contra un servidor dummy local: la
URL pública respondió desde Internet. En esta red el DNS local no resolvió el
subdominio; con DNS `1.1.1.1` sí.

Limitaciones y seguridad:

- La URL es **temporal**: cambia si se reinicia el túnel; vuelve a ejecutar
  `./tunnel.sh` para obtener la nueva.
- **No tiene autenticación**: cualquiera con el enlace puede ver el dashboard y leer
  la API. Úsalo solo para una demo o una revisión puntual.
- No publiques datos reales ni dejes el túnel abierto de forma permanente.
- Para una URL fija y protegida, usa un **túnel con nombre** de Cloudflare, un dominio
  propio y **Cloudflare Access**. Ese flujo requiere una cuenta de Cloudflare.
- El script está pensado para **Linux/Raspberry Pi**. En Windows/macOS con Docker
  Desktop, `--network host` no está disponible: ejecuta el túnel a mano con
  `--url http://host.docker.internal:8080` y sin `--network host`.
- Si la URL no resuelve desde la misma LAN, prueba desde otra red o con DNS
  `1.1.1.1`. Algunos filtros DNS (AdGuard, Pi-hole) bloquean o retrasan
  `trycloudflare.com`, aunque el túnel ya esté conectado.

---

## Dashboard web

`web/` — frontend estático (HTML + CSS + JavaScript, sin dependencias) centrado
exclusivamente en **monitoreo**. La configuración del ESP32, los enlaces USB/BLE/Wi-Fi,
los servidores y el registro técnico pertenecen a la app de escritorio y no aparecen aquí.

- **Panel** — tarjetas de temperatura, humedad y gas con la última muestra y su
  mínimo/máximo de la ventana; tendencia con selector de métrica, estado de la lectura
  y últimas muestras.
- **Datos** — historial de muestras recibidas y exportación a CSV.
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

Si se sirve desde el contenedor, la web detecta `/health` en el mismo origen y se
conecta sola a la API; si ya hay una URL guardada, se reconecta al recargar. El
contrato, CORS y el modo demo están en
[`web/README.md`](web/README.md). El servicio de ingesta y el contenedor se describen
en [`container/README.md`](container/README.md).

---

## Firmware ESP32

`firmware/sensornode/` — C++ con el core `esp32:esp32` 3.3.12 (arduino-cli).
Librerías: `DHT sensor library`, `ArduinoJson` 7, `BLE` y `WiFi` del core.

| Archivo | Contenido |
| ------- | --------- |
| `sensornode.ino` | setup/loop, comandos y encolado de muestras |
| `settings.h/.cpp` | NVS: pines, muestreo, Wi-Fi, URL y BLE + validación |
| `sensors.h/.cpp` | DHT22, MQ analógico con sobremuestreo, Rs, DO |
| `protocol.h/.cpp` | JSON de línea, comandos y salida serie + BLE |
| `net.h/.cpp` | Wi-Fi STA + POST HTTP en tarea FreeRTOS aparte |
| `ble.h/.cpp` | Servicio NUS, notificaciones troceadas y comandos RX |

Comportamiento v0.2:

- Muestrea cada `interval_ms` (5000 por defecto, mínimo 2000) y emite la misma línea
  JSON por serie y por BLE: `{"t":24.7,"h":58.2,"mq_a0":1380,"mq_do":1,...}`.
- Si el DHT22 falla envía `t`/`h` en `null` y `dht_ok:false`; nunca ceros falsos.
- Comandos: `config`, `wifi`, `ble`, `start`, `stop`, `status`, `ping`, `defaults`, `reboot`.
- Wi-Fi: se activa con `cmd:"wifi"`; publica cada muestra en
  `{server_url}/api/readings` sin bloquear el muestreo. URL por defecto:
  `http://192.168.1.174:8080`.
- BLE: servicio NUS (`6e400001-…`), nombre `SensorNode-RS`, JSON troceado en
  notificaciones de 20 bytes y comandos por escritura terminados en `\n`.
- La configuración se guarda en NVS; `start`/`stop` no se persiste.
- La contraseña Wi-Fi no se incluye en `status` ni en los registros.

```bash
./scripts/build-firmware.sh              # compila -> dist/firmware/
./scripts/flash-firmware.sh /dev/ttyUSB0 # compila, flashea y abre monitor serie
```

La compilación usa la partición **`huge_app`** (3 MB APP / 1 MB SPIFFS) porque Wi-Fi +
BLE + HTTP superan la partición por defecto. Los scripts ya la pasan como FQBN:

```text
esp32:esp32:esp32:PartitionScheme=huge_app
```

Estado de verificación: **compila** (1.71 MB de flash, 54 % de 3 MB; 66 KB de RAM,
20 %) pero **no se ha flasheado ni probado con hardware**. El firmware no se considera
funcional hasta verlo en el ESP32 con sensores físicos.

Los binarios compilados (app, bootloader, particiones y `merged.bin` para flashear en
`0x0`) están en [`firmware/releases/v0.2.0/`](firmware/releases/v0.2.0/) con sus
SHA-256 y las instrucciones de configuración Wi-Fi/BLE.

Advertencias de cableado (detalle en [`docs/protocolo-serie.md`](docs/protocolo-serie.md)):

- DHT22 necesita pull-up de 4.7 kΩ a 3V3.
- Si el módulo MQ se alimenta a 5 V, **A0 debe pasar por un divisor** antes de GPIO34.
- Los MQ requieren 24–48 h de burn-in antes de calibrar.
