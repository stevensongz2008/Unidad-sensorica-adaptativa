# AGENTS.md

Sistema de telemetría **SensorNode RS**: ESP32 + app de escritorio (Rust/egui) +
API/dashboard en la Raspberry Pi (FastAPI + SQLite en contenedor). Documentación y UI
están en español; mantén ese idioma en docs, mensajes y commits.

## Mapa del repo

| Ruta | Qué es |
| --- | --- |
| `app/` | Único miembro del workspace Cargo; binario `sensornode-rs` (UI egui, enlaces serie/BLE/Wi-Fi, CSV). |
| `firmware/sensornode/` | Sketch Arduino C++ (arduino-cli). `build/` es artefacto ignorado. |
| `firmware/releases/v0.2.0/` | Binarios compilados **versionados en git**; no se regeneran solos. |
| `container/` | `app.py` (FastAPI + SQLite) + Dockerfile/compose/systemd; sirve `web/` en `/`. |
| `web/` | Frontend estático sin build. Se copia dentro de la imagen. |
| `docs/protocolo-serie.md` | Contrato de cable/JSON/comandos. Fuente de verdad del protocolo. |

## Comandos

```bash
cargo test -p sensornode-rs                    # 14 tests, solo la app
cargo test -p sensornode-rs config_antigua     # filtrar por nombre
cargo run --release -p sensornode-rs
./scripts/package.sh                           # dist/*.tar.gz + sha256
./scripts/build-firmware.sh                    # dist/firmware/ (arduino-cli)
./scripts/flash-firmware.sh /dev/ttyUSB0       # compila, flashea, monitor 115200
cd container && ./run.sh                       # Podman (preferido) o Docker, puerto 8080
cd container && ./run.sh --tunnel              # servidor + URL temporal de Cloudflare
cd web && python3 -m http.server 8080          # preview estático
```

`container/`, `web/` y el firmware no tienen tests automatizados: verifícalos a mano.
El test `lee_de_un_servidor_http_real` levanta un `TcpListener` local; no usa red externa.
En Linux, compilar exige `pkg-config libudev-dev libdbus-1-dev libxkbcommon-dev
libwayland-dev libgl1-mesa-dev` (btleplug usa BlueZ/D-Bus).

## Trampas verificadas

- **Puerto 8080 compartido**: el contenedor y el preview de `web/` no pueden correr a la
  vez en el mismo puerto.
- **La web va dentro de la imagen**: editar `web/` no cambia el contenedor hasta
  reconstruirlo. El build usa el contexto de la **raíz** (`-f container/Dockerfile .`)
  porque copia `web/`; `.dockerignore` excluye `app`, `firmware`, `docs` y `scripts`.
- **Rutas de FastAPI**: `app.py` monta `StaticFiles` en `/` al final. Cualquier endpoint
  nuevo debe declararse antes de ese `app.mount`; si no, la web lo eclipsa.
- **Esquema sin migraciones**: `init_db()` corre al importar y solo hace
  `CREATE TABLE IF NOT EXISTS`. Añadir columnas no actualiza la base del volumen
  `sensornode-data`; requiere migración o borrado explícito del volumen.
- **Contrato de ingesta**: `POST /api/readings` acepta un objeto o un array (máx. 500) y
  exige al menos `temp`/`t`, `hum`/`h` o `gas`/`mq_a0`. `GET /api/readings` devuelve
  ascendente por `ts`, `limit` por defecto 500 (máx. 5000) y `since` en ms.
- **Timestamps**: la API devuelve `ts` en **ms**; `app/src/api.rs` lo pasa a segundos si
  supera 1e10 y la web lo muestra UTC. No mezcles unidades al añadir endpoints o campos.
- **Cliente HTTP propio**: `app/src/api.rs` implementa GET/chunked sobre `TcpStream` y
  solo acepta `http://` (sin TLS). No introduzcas `reqwest`/cliente async para una petición.
- **Duplicación deliberada**: pines (DHT 4, MQ A0 34, MQ DO 25), intervalo 5000 ms, URL
  `http://192.168.1.174:8080` y nombre BLE `SensorNode-RS` viven en `app/src/config.rs` y
  `firmware/sensornode/settings.h`. Los colores nacen en `app/src/theme.rs` y se replican
  a mano en `web/styles.css`. Cambiar uno exige tocar el otro. El intervalo válido es
  **2000–600000 ms**; app y web lo acotan y el firmware lo valida.
- **La versión está repartida**: `Cargo.toml`, `container/app.py`, `settings.h`
  (`FW_VERSION`), tag `sensornode-web:0.2` en `run.sh`/`run.ps1`/`compose.yaml`/systemd,
  `web/index.html` (`?v=0.2.0`) y READMEs. `package.sh` y el workflow leen `Cargo.toml`;
  los demás son literales. Al subir versión, búscalos todos.
- **Firmware**: exige FQBN `esp32:esp32:esp32:PartitionScheme=huge_app` (Wi-Fi+BLE+HTTP
  no caben en la partición por defecto). ADC solo en GPIO 32–39 (ADC1) si hay Wi-Fi.
  **Compila pero nunca se ha flasheado/probado con hardware**: no afirmes que funciona en
  el ESP32.
- **`firmware/releases/` es un artefacto versionado**: editar `firmware/sensornode/` no
  actualiza esos binarios ni `SHA256SUMS`; hay que recompilar y reemplazarlos a mano.
- **Honestidad del dato**: un DHT22 fallido produce `null`/hueco, nunca `0`. La demo
  (`?demo=1` o botón) es explícita, nunca se mezcla con lecturas reales ni se persiste.
  Respeta esta regla en gráficos, tablas y API.
- **Deduplicación web**: identifica muestras por `ts` + `seq` (o `ts` solo). Al cambiar
  el contrato, conserva esa clave.
- **Secretos**: `~/.config/sensornode-rs/config.json` puede contener la contraseña Wi-Fi;
  se redacta en logs y en `status` del firmware. Nunca la escribas en docs, commits ni
  memoria. Ojo: el README afirma que se crea `0600`, pero `Config::save` usa `fs::write`
  sin fijar permisos; no repitas esa garantía.
- **Seguridad del servidor**: sin autenticación ni TLS, pensado para LAN; CORS `*` es
  intencional para clientes de desarrollo. No publiques el 8080 a Internet.
- **Cloudflare Quick Tunnel**: `container/tunnel.sh` crea `sensornode-tunnel` con
  `docker.io/cloudflare/cloudflared:latest`, `--network host` e imprime una URL temporal
  `*.trycloudflare.com`. No tiene autenticación; no lo dejes expuesto ni publiques
  datos reales. Se detiene con `./container/tunnel.sh --stop`.

## Flujo de trabajo

- Conventional commits en español, con versión de hito cuando aplica:
  `feat(v0.2): ...`, `fix(app): ...`.
- Rama única `main`. `.github/workflows/release.yml` solo se dispara con tags `v*` (o
  manual) y **solo compila/empaqueta; no ejecuta tests ni lint**. El código ya está en
  `0.2.0` pero el último tag es `v0.1.0`; un release nuevo requiere crear el tag.
- La app se valida con `cargo test`; antes de entregar cambios de UI, ejecútala o levanta
  `web/` y comprueba estados vacíos, demo y tema claro/oscuro.
