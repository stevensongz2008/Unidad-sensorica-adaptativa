# AGENTS.md

Sistema de telemetría **SensorNode RS**: ESP32 + app de escritorio (Rust/egui) +
API/dashboard en la Raspberry Pi (FastAPI + SQLite en contenedor). Documentación y UI
están en español; mantén ese idioma en docs, mensajes y commits.

## Mapa del repo

| Ruta | Qué es |
| --- | --- |
| `app/` | Único miembro del workspace Cargo; binario `sensornode-rs`. Casi toda la UI y el estado están en `main.rs` (~2.9k líneas, seis `Tab`: Dashboard, Config, Firmware, Link, Servers, Data); `theme.rs` = paleta/tokens, `charts.rs` = gráficos con el painter, `serial.rs` = parser del protocolo, `api.rs` = cliente HTTP, `ble.rs` = enlace BLE, `link.rs` = enum que unifica los tres enlaces, `sensors.rs` = catálogo, texturas PNG e inventario, `firmware.rs` = generación de `generated_config.h` y compilación/flasheo con arduino-cli. |
| `assets/sensors/` | PNG 256×256 originales (CC0) y SVG fuente. La app los embebe con `include_bytes!`; se regeneran con `scripts/generate-sensor-icons.py` (necesita `rsvg-convert`). |
| `firmware/sensornode/` | Sketch Arduino C++ (arduino-cli). `generated_config.h` lo reescribe la app; `build/` es artefacto ignorado. |
| `firmware/releases/v0.2.0/` | Binarios compilados **versionados en git**; no se regeneran solos. |
| `container/` | `app.py` (FastAPI + SQLite) + Dockerfile/compose/systemd/tunnel; sirve `web/` en `/`. |
| `web/` | Frontend estático sin build ni bundler. Se copia dentro de la imagen. |
| `docs/protocolo-serie.md` | Contrato de cable/JSON/comandos. Fuente de verdad del protocolo. |

## Comandos

```bash
cargo test -p sensornode-rs                    # 14 tests, solo la app
cargo test -p sensornode-rs config_antigua     # filtrar por nombre
cargo build --release -p sensornode-rs         # binario en target/release/
cargo run --release -p sensornode-rs
./scripts/package.sh                           # dist/*.tar.gz + sha256
./scripts/build-firmware.sh                    # dist/firmware/ (arduino-cli)
./scripts/flash-firmware.sh /dev/ttyUSB0       # compila, flashea, monitor 115200
cd container && ./run.sh                       # Podman (preferido) o Docker, puerto 8080
ENGINE=docker ./container/run.sh               # fuerza el motor
cd container && ./run.sh --tunnel              # servidor + URL temporal de Cloudflare
./container/tunnel.sh --stop                   # detiene el túnel
cd web && python3 -m http.server 8080          # preview estático
```

`container/`, `web/` y el firmware no tienen tests automatizados: verifícalos a mano.
No hay rustfmt/clippy ni CI de tests: `.github/workflows/release.yml` solo compila y
publica con tags `v*`. La única verificación ejecutable es `cargo test`.
La card **Firmware** de la app compila/flashea con `arduino-cli` (requiere el core
`esp32:esp32`); los scripts `build-firmware.sh`/`flash-firmware.sh` son la vía manual.
El test `lee_de_un_servidor_http_real` levanta un `TcpListener` local; no usa red externa.
En Linux, compilar exige `pkg-config libudev-dev libdbus-1-dev libxkbcommon-dev
libwayland-dev libgl1-mesa-dev` (btleplug usa BlueZ/D-Bus).
Para leer el puerto serie sin `sudo`, el usuario debe estar en `uucp` (Arch) o
`dialout` (Debian/Ubuntu); el cambio de grupo requiere volver a iniciar sesión.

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
  exige al menos `temp`/`t`, `hum`/`h`, `gas`/`mq_a0` o algún valor no nulo dentro de
  `sensors`. `GET /api/readings` devuelve ascendente por `ts`, `limit` por defecto 500
  (máx. 5000) y `since` en ms.
- **`sensors` no se persiste**: el objeto aditivo con las lecturas por driver se acepta
  en la ingesta pero el esquema SQLite es fijo (`temp`, `hum`, `gas`, …): BMP280, LDR,
  suelo y PIR se guardan como `NULL` en las columnas legacy. No hay gráfico ni columna
  para ellos. No prometas en la UI ni en la web una lectura histórica que no existe.
- **Timestamps**: la API devuelve `ts` en **ms**; `app/src/api.rs` lo pasa a segundos si
  supera 1e10 y la web lo muestra UTC. No mezcles unidades al añadir endpoints o campos.
- **Cliente HTTP propio**: `app/src/api.rs` implementa GET/chunked sobre `TcpStream` y
  solo acepta `http://` (sin TLS). No introduzcas `reqwest`/cliente async para una petición.
- **Duplicación deliberada**: pines (DHT 4, MQ A0 34, MQ DO 25), intervalo 5000 ms, URL
  `http://192.168.1.174:8080` y nombre BLE `SensorNode-RS` viven en `app/src/config.rs` y
  `firmware/sensornode/settings.h`. Los colores nacen en `app/src/theme.rs` y `web/styles.css`
  mantiene su propia copia: **ya no coinciden exactamente** (p. ej. accent oscuro
  `#B6D0AD` en la app vs `#4fd1a5` en la web) y nadie las sincroniza. Cambiar un valor
  exige tocar ambos lados y actualizar `?v=` si es CSS. El intervalo de muestreo
  válido es **2000–600000 ms** y lo acotan app y firmware; en la web `intervalMs` es solo
  la cadencia de sondeo (mín. 2000 ms), no la del ESP32.
- **La versión está repartida**: `Cargo.toml`, `container/app.py`, `settings.h`
  (`FW_VERSION`), tag `sensornode-web:0.2` en `run.sh`/`run.ps1`/`compose.yaml`/systemd,
  `web/index.html` (footer y `?v=` de `styles.css`/`app.js`) y READMEs. `package.sh` y el
  workflow leen `Cargo.toml`; los demás son literales. Al subir versión, búscalos todos.
  Ya hay deriva: el `?v=` de la web va por su cuenta (hoy **0.3.1**) y el resto en 0.2.0;
  súbelo al tocar CSS/JS o el navegador seguirá sirviendo los assets cacheados.
- **El contrato JSON vive en cuatro sitios**: el firmware lo emite
  (`protocol.cpp`), `app/src/serial.rs` lo parsea con `serde(alias=…)`,
  `container/app.py::normalize` acepta los alias (`temp`/`t`, `hum`/`h`,
  `gas`/`mq_a0`…) y `web/app.js` repite los mismos alias. Añadir o renombrar un campo
  exige tocar los cuatro; `docs/protocolo-serie.md` manda.
- **Respuesta de la API**: `GET /api/readings` devuelve `{"readings": [...], "count": n}`
  (la web acepta también un array pelado) y `since` va en **ms**. La retención borra las
  filas más viejas al superar `SENSORNODE_MAX_ROWS`: 200 000 por defecto, fijado tanto en
  `app.py` como en el `ENV` del `Dockerfile` (y repetido en `compose.yaml`); no asumas
  historial completo. La base vive en el volumen `sensornode-data` (`/data/sensornode.db`).
- **El enlace Wi-Fi es de solo lectura**: `ApiLink::send` devuelve error y
  `Link::writable()` es `false`; la configuración solo se envía por cable o BLE. No
  añadas escritura por HTTP sin cambiar ese contrato.
- **El inventario sí llega al firmware (v0.3)**: `app/src/sensors.rs` declara 16 tipos
  con PNG embebidos y el inventario vive en `config.json` (`sensors` +
  `disabled_sensors` + `wiring`). La card Firmware compila en `GEN_SENSOR_TABLE` hasta
  `MAX_SENSORS = 8` entradas con driver: DHT11/DHT22, MQ-1…MQ-135, BMP280, LDR, suelo y
  PIR. Un sensor entra solo si tiene driver **y** pin asignado (`GEN_PIN_NONE` lo deja
  fuera). El inventario **no** se envía en `to_device_payload` (van los pines). Los
  estados del panel son Activo, Desactivado, Sin compilar, Falla y En espera; no
  presentes «En espera» o «Desactivado» como lecturas reales. `Support` ya no distingue
  por tipo (todos tienen driver) y su nota recuerda que no hay verificación en hardware.
- **PNG de sensores**: `assets/sensors/*.png` son originales (CC0, ver su README) y se
  embeben en el binario. Si editas un SVG o un PNG hay que recompilar; para regenerar
  todo usa `python3 scripts/generate-sensor-icons.py` (requiere `rsvg-convert`).
- **Pines dentro de las tarjetas**: cada sensor edita **sus** pines
  (`Config.wiring` / `SensorWiring`), no los globales. `dht22_pin`, `mq_a0_pin` y
  `mq_do_pin` son un **espejo derivado** del primer clima y primer gas
  (`mirror_globals`): escribirlos directamente ya no cambia el pin efectivo; hay que
  usar `Config::set_pin(kind, WireField::…, valor)`. Los sensores analógicos solo
  aceptan ADC1 (GPIO32–39); GPIO 6–11 y 12 están bloqueados; 0/2/15 solo avisan. Un
  sensor sin pin entra en la tabla con `GEN_PIN_NONE` y no se lee; `settings::validate`
  ignora los canales no cableados, así que un nodo sin clima o sin gas sigue aceptando
  `wifi` y `ble`. Los campos legacy de un canal descartado salen `null`, no `0`: `t/h`,
  `dht_ok`, `mq_a0`, `mq_mv`, `mq_do` y `mq_rs`. Y un MQ cableado solo en A0 publica
  `mq_do: null` aunque el resto del canal funcione.
- **La card Firmware genera `generated_config.h` como tabla**: emite
  `GenSensorCfg { type, a, b, c }` + `GEN_SENSOR_TABLE` + `GEN_SENSOR_COUNT` y, por
  compatibilidad v0.2, las macros `GEN_CLIMATE_*`/`GEN_GAS_*` derivadas del primer clima
  y del primer gas. Esas macros deben existir **incluso con 0 sensores** porque
  `settings.h` las usa en `DEF_*`. Después ejecuta `arduino-cli compile --fqbn
  esp32:esp32:esp32:PartitionScheme=huge_app --output-dir dist/firmware`. Flashear
  (`--upload -p`) desconecta el enlace y reenvía `config`; requiere `uucp`/`dialout`.
  Hay timeout (10 min compilar, 3 min flashear) y botón Cancelar: un `arduino-cli`
  colgado ya no deja la card en «Compilando…». El firmware sigue sin probarse con
  hardware.
- **Un solo bus I2C y tipos duplicados**: el firmware abre un único `Wire`; dos pares
  SDA/SCL distintos reasignan pines al inicializar el segundo sensor y el primero deja
  de responder. Además, dos entradas del mismo tipo en `GEN_SENSOR_TABLE` colapsan en
  una sola clave del objeto `sensors` (ArduinoJson reutiliza el objeto), aunque `caps`
  las cuente dos veces.
- **`generated_config.h` está versionado**: la app lo reescribe al cambiar sensores o
  pines (debounce) y al compilar, así que el árbol se ensucia; no editarlo a mano. El
  sketch debe incluir las macros `GEN_*` desde `settings.h`/`sensors.cpp`.
- **La web no es 100 % offline**: `index.html` carga Roboto Flex desde
  `fonts.googleapis.com`. Sin red cae a la pila del sistema y el diseño cambia; no la
  presentes como "sin dependencias". El CSS usa `@layer` y `color-mix(in oklch, …)`
  (navegadores modernos).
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
  memoria. `Config::save` usa `fs::write` y **no fija `0600`** (queda con el umask); el
  README ya lo dice, no prometas permisos `0600`.
- **Seguridad del servidor**: sin autenticación ni TLS, pensado para LAN; CORS `*` es
  intencional para clientes de desarrollo. No publiques el 8080 a Internet.
- **Cloudflare Quick Tunnel**: `container/tunnel.sh` crea `sensornode-tunnel` con
  `docker.io/cloudflare/cloudflared:latest`, `--network host` e imprime una URL temporal
  `*.trycloudflare.com`. No tiene autenticación; no lo dejes expuesto ni publiques
  datos reales. Se detiene con `./container/tunnel.sh --stop`.

## UI y movimiento

- La app usa tokens y componentes propios en `app/src/theme.rs` (roles MD3:
  `primary()`, `surface_container()`, `outline_variant()`, radios `R_*`, `H_CONTROL`,
  `MOTION_FAST/MOTION/MOTION_SLOW`). No metas hex ni radios sueltos en `main.rs`.
- Anima con `ui.ctx().animate_bool_with_time` / `animate_value_with_time` y `theme::mix`;
  el revelado del gráfico usa `TrendData::reveal`.
- El contenido se centra y limita a 1560 px en `Dashboard` y 1120 px en el resto de
  vistas (en `update`); las vistas nuevas pasan por `view_body`.
- La web anima con `tweenNumber` en `web/app.js` y keyframes/transiciones en el bloque
  final de `web/styles.css`; no hay helper `reveal` en JS. Respeta
  `prefers-reduced-motion` (ya hay guardas); no añadas movimiento sin ese guard.
- Cambiar un color o una forma en `theme.rs` exige replicarlo a mano en `web/styles.css`
  (no comparten código).

## Flujo de trabajo

- Conventional commits en español, con versión de hito cuando aplica:
  `feat(v0.2): ...`, `fix(app): ...`.
- Rama única `main`. `.github/workflows/release.yml` solo se dispara con tags `v*` (o
  manual) y **solo compila/empaqueta; no ejecuta tests ni lint**. El código ya está en
  `0.2.0` pero el último tag es `v0.1.0`; un release nuevo requiere crear el tag.
- La app se valida con `cargo test`; antes de entregar cambios de UI, ejecútala o levanta
  `web/` y comprueba estados vacíos, demo y tema claro/oscuro.
