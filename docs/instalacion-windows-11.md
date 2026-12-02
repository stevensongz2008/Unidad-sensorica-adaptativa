# Instalación en Windows 11 — contenedor y app de escritorio

Guía para dejar funcionando **SensorNode RS** en un PC con Windows 11 de 64 bits:

1. el **servidor** (FastAPI + SQLite + dashboard web) en un contenedor;
2. la **app de escritorio en Rust** que configura el ESP32 por cable o BLE y lee la API.

Son dos instalaciones independientes. Puedes hacer solo una, pero el sistema completo
necesita ambas (o el contenedor y el dashboard web, sin la app).

> **Alcance de esta guía.** Está escrita contra el código de la versión **0.2.0**
> (`Cargo.toml`, `container/app.py`) y los scripts reales del repositorio
> (`container/run.ps1`, `compose.yaml`, `Dockerfile`, `app/src/config.rs`,
> `app/src/firmware.rs`). Los comandos se derivan de esos archivos, pero **no se han
> ejecutado en un Windows 11 real desde este entorno**: trátala como procedimiento
> verificado contra el código, no como sesión de instalación grabada. El firmware sigue
> **sin probarse en hardware**.

---

## 0. Resumen y requisitos

| Pieza | Qué necesitas | Dónde termina |
| ----- | ------------- | ------------- |
| Contenedor | WSL2 + Docker Desktop (o Podman Desktop) | `http://localhost:8080` |
| App Rust | Rust MSVC + Visual Studio Build Tools | `sensornode-rs.exe` portable |

Requisitos comunes:

- Windows 11 de 64 bits (x86-64) con actualizaciones al día.
- Cuenta con permisos de administrador para instalar WSL2, el motor de contenedores y la
  regla de firewall.
- **Virtualización activada** en la BIOS/UEFI. Compruébalo en el Administrador de tareas →
  Rendimiento → CPU → «Virtualización: habilitada».
- PC y ESP32 en la **misma red local**. El ESP32 usa Wi-Fi de **2,4 GHz**; una red de
  invitados con aislamiento de clientes impide que llegue al PC.
- ~10 GB libres para WSL2, la imagen y la caché de compilación de Rust.

No hay autenticación ni TLS en el servidor: está pensado para LAN. No publiques el puerto
8080 en Internet (ver §1.9 para el túnel temporal).

---

# 1. Contenedor (API + dashboard)

El contenedor sirve la API y la web en el **mismo origen y puerto 8080**, y guarda SQLite
en el volumen `sensornode-data` (`/data/sensornode.db`). La web va **dentro de la imagen**:
editar `web/` no cambia nada hasta reconstruir.

## 1.1 Activar WSL2

En PowerShell **como administrador**:

```powershell
wsl --install
wsl --update
wsl --status
```

Reinicia cuando lo pida. `wsl --install` habilita la Plataforma de máquina virtual e
instala una distribución Ubuntu. Docker Desktop usa WSL2 como backend, pero crea sus
propias distribuciones (no reutiliza la Ubuntu). Si ya tenías WSL1, con
`wsl --set-default-version 2` queda en WSL2.

## 1.2 Instalar el motor

Elige **uno**:

**Opción A — Docker Desktop (recomendada en Windows)**

1. Instala Docker Desktop desde <https://www.docker.com/products/docker-desktop/>.
2. En la primera ejecución acepta el backend **WSL 2** (no Hyper-V).
3. Espera a que el icono de la ballena diga «Engine running».
4. Abre una PowerShell **nueva** y comprueba:

```powershell
docker version
docker compose version
```

**Opción B — Podman Desktop**

1. Instala Podman Desktop desde <https://podman-desktop.io/>.
2. Crea y arranca la máquina si no lo hizo solo:

```powershell
podman machine init
podman machine start
podman version
```

Podman en Windows ejecuta los contenedores dentro de una VM WSL. `podman compose`
requiere el proveedor de Compose (`podman-compose` o Docker Compose); si no lo tienes,
usa `container\run.ps1`, que no depende de Compose.

> Si `docker` o `podman` «no se reconoce como comando», cierra y vuelve a abrir la
> terminal: el instalador añadió el directorio al `PATH`.

## 1.3 Obtener el proyecto

```powershell
git clone git@github.com:stevensongz2008/Unidad-sensorica-adaptativa.git
cd Unidad-sensorica-adaptativa
```

Si no usas SSH, clona por HTTPS o descarga el ZIP del repositorio. El contenedor se
construye con el contexto de la **raíz** (copia `web/`), no solo con `container/`; por eso
los scripts se ejecutan desde el repo y apuntan a `container/Dockerfile`.

> **No necesitas compartir carpetas con Docker.** `web/` y `container/` se copian dentro
> de la imagen; no hay *bind mounts*. Así evitas los problemas de permisos de unidades
> montadas en WSL2.

## 1.4 Arrancar

**Con el script incluido** (detecta Podman primero y luego Docker):

```powershell
cd container
.\run.ps1
```

Si PowerShell bloquea el script:

```powershell
powershell -ExecutionPolicy Bypass -File .\run.ps1
# o, solo para esta sesión:
Set-ExecutionPolicy -Scope Process -ExecutionPolicy Bypass
.\run.ps1
```

El script:

1. construye `sensornode-web:0.2` desde `container/Dockerfile` con contexto `..`;
2. crea el volumen `sensornode-data` si no existe;
3. elimina y recrea el contenedor `sensornode-web` con `--restart=unless-stopped` y
   `-p 8080:8080`;
4. abre el navegador en `http://localhost:8080`.

**Con Compose** (desde `container\`):

```powershell
docker compose up -d --build
docker compose logs -f
```

`compose.yaml` añade `TZ=America/Bogota` y `SENSORNODE_MAX_ROWS=200000`; `run.ps1` no los
pasa y el contenedor usa los valores por defecto del `Dockerfile` (la retención ya es
200 000 filas y la API guarda epoch UTC; la zona horaria solo afecta al contenedor).

## 1.5 Verificar

```powershell
curl.exe -s http://localhost:8080/health
```

Debe responder un JSON con `"status":"ok"`, `"version":"0.2.0"`, el número de lecturas y
`last_ts`. Abre <http://localhost:8080>: la web detecta `/health` en el mismo origen y se
conecta sola. Sin lecturas verás los estados vacíos, nunca ceros inventados.

```powershell
docker ps --filter name=sensornode-web
docker logs --tail 50 sensornode-web
```

## 1.6 Acceso desde la LAN y firewall

`localhost` funciona aunque el firewall bloquee; el ESP32 necesita entrar por la IP del
PC. Pasos:

1. Comprueba que la red está marcada como **privada** (Windows la pone en «pública» en
   redes nuevas y bloquea la entrada):

```powershell
Get-NetConnectionProfile
```

Si `NetworkCategory` es `Public` y confías en la red:

```powershell
Set-NetConnectionProfile -InterfaceAlias "Wi-Fi" -NetworkCategory Private
```

2. Abre el puerto en el firewall (PowerShell **como administrador**):

```powershell
New-NetFirewallRule -DisplayName "SensorNode RS (TCP 8080)" `
  -Direction Inbound -Protocol TCP -LocalPort 8080 -Action Allow -Profile Private
```

Comprueba la regla con:

```powershell
Get-NetFirewallRule -DisplayName "SensorNode RS*"
```

3. Obtén la IPv4 del PC:

```powershell
Get-NetIPAddress -AddressFamily IPv4 |
  Where-Object { $_.IPAddress -notlike '127.*' -and $_.IPAddress -notlike '169.254.*' } |
  Select-Object InterfaceAlias, IPAddress
```

4. Desde el móvil u otro equipo de la LAN abre `http://<IP-del-PC>:8080`. Si no carga,
   el firewall o el perfil de red siguen bloqueando.

Evita exponer el 8080 directamente a Internet. Si cambias de puerto (ver §1.10), cambia
también la regla del firewall y la URL del ESP32.

## 1.7 Conectar el ESP32 y la app

El firmware publica en `{server_url}/api/readings`; la URL por defecto es la de la
Raspberry Pi (`http://192.168.1.174:8080`). Para usar el PC:

1. En la app: **Enlace → Wi-Fi**, escribe `http://<IP-del-PC>:8080` y envía la
   configuración por **Cable** o **BLE** (Wi-Fi es de solo lectura en la app).
2. O por serie, con el comando `wifi` y la URL nueva.
3. Confirma con `status` en la app y con `docker logs -f sensornode-web`: debe aparecer
   la ingesta. En la pestaña **Servidores** puedes probar la conectividad TCP.

La app también puede leer la API directamente (**Enlace → Wi-Fi**), pero no puede enviar
configuración por HTTP.

## 1.8 Datos, respaldo y actualización

El volumen `sensornode-data` vive dentro de la VM del motor, no en una carpeta de
Windows. Para inspeccionarlo:

```powershell
docker exec sensornode-web ls -lh /data
```

Hay dos formas de sacar una copia. **En caliente** (sin parar el servicio), con la API de
respaldo de SQLite del propio Python del contenedor — es la que respeta el WAL:

```powershell
docker exec sensornode-web python -c "import sqlite3; s=sqlite3.connect('/data/sensornode.db'); d=sqlite3.connect('/data/backup.db'); s.backup(d); d.close(); s.close()"
docker cp sensornode-web:/data/backup.db .\sensornode.db.bak
docker exec sensornode-web rm /data/backup.db
```

**En frío**, deteniendo el contenedor:

```powershell
docker stop sensornode-web
docker cp sensornode-web:/data/sensornode.db .\sensornode.db.bak
docker start sensornode-web
```

Una copia con `docker cp` sobre la base abierta y sin `sqlite3 .backup` puede quedar
inconsistente; si dudas, usa la primera forma.

Actualizar tras cambiar código o `web/`:

```powershell
cd container
.\run.ps1          # reconstruye la imagen y recrea el contenedor
```

o `docker compose up -d --build`. El volumen se conserva: **no** pierdes el historial al
reconstruir.

## 1.9 URL pública temporal (opcional)

`container/tunnel.sh` es un script bash y usa `--network host`, que **no funciona en
Windows**. El equivalente manual con Docker Desktop:

```powershell
docker run -d --name sensornode-tunnel `
  docker.io/cloudflare/cloudflared:latest `
  tunnel --no-autoupdate --url http://host.docker.internal:8080

Start-Sleep -Seconds 15
docker logs sensornode-tunnel 2>&1 | Select-String "trycloudflare.com"
```

Si aún no aparece la URL, repite el `docker logs` unos segundos después.

Con Podman en Windows, el host suele ser `host.containers.internal` en lugar de
`host.docker.internal`. Detenerlo:

```powershell
docker rm -f sensornode-tunnel
```

La URL es temporal, **sin autenticación** y sin SLA: úsala para una demo puntual, nunca
con datos reales ni de forma permanente. El ESP32 no cambia: sigue publicando a la IP de
la LAN.

## 1.10 Problemas frecuentes del contenedor

| Síntoma | Revisión |
| ------- | -------- |
| `.\run.ps1` no se puede cargar (política de ejecución) | `powershell -ExecutionPolicy Bypass -File .\run.ps1` |
| `docker`/`podman` no se reconoce | Terminal nueva; motor iniciado (Docker Desktop o `podman machine start`) |
| `WSL 2 installation is incomplete` | `wsl --update`, reinicia, comprueba virtualización |
| `port 8080 is already in use` | `Get-NetTCPConnection -LocalPort 8080 -State Listen` y cierra el proceso, o cambia el puerto |
| `/health` responde en `localhost` pero no en la LAN | Regla de firewall y perfil de red privado |
| El ESP32 no aparece en los logs | URL/IP en la app, `status` del firmware, firewall, aislamiento de clientes |
| La web carga pero no conecta | Abre `http://localhost:8080` (mismo origen), revisa la consola del navegador |
| `podman build` falla por `short-name` | Usa `docker.io/library/...` (el Dockerfile ya lo hace) o configura `unqualified-search-registries` |
| Cambiar `web/` no se refleja | La web está en la imagen: reconstruye con `.\run.ps1` |

Cambiar el puerto: edita `-p 8080:8080` en `container/run.ps1` (y `ports` en
`compose.yaml`) por `-p 8081:8080`; el puerto interno del contenedor sigue siendo 8080.
Añade la regla de firewall para 8081 y actualiza la URL en la app/ESP32.

**Reinicio total (destructivo):** borra el historial.

```powershell
docker rm -f sensornode-web
docker volume rm sensornode-data
```

Hazlo solo si aceptas perder las lecturas y con una copia previa (§1.8).

---

# 2. App de escritorio (Rust)

La app es un `.exe` **portable**: no hay instalador ni servicio. Lee el puerto serie,
escanea BLE y consulta la API HTTP.

## 2.1 Opción A — binario publicado

El workflow `.github/workflows/release.yml` compila en Windows y adjunta
`sensornode-rs-v<versión>-x86_64-pc-windows-msvc.zip` (exe + README + protocolo) a la
release de GitHub. **Hoy no hay ninguna release publicada**: el último tag es `v0.1.0`
(sin artefactos) y el código está en 0.2.0. Mientras el mantenedor no cree un tag nuevo,
esta opción no está disponible y hay que compilar (§2.2).

Cuando exista el ZIP:

1. Descomprímelo en una carpeta estable (no en `Descargas`).
2. Ejecuta `sensornode-rs.exe`. Windows puede mostrar SmartScreen por no estar firmado:
   «Más información → Ejecutar de todas formas» solo si lo obtuviste de la release
   oficial. Si el archivo quedó bloqueado, Propiedades → «Desbloquear».
3. El `.exe` no incluye el sketch: la card **Firmware** necesita el repositorio (§2.7).

## 2.2 Opción B — compilar desde el código

Requisitos:

1. **Rust (toolchain MSVC)** desde <https://rustup.rs/>. En el instalador elige
   `x86_64-pc-windows-msvc`. Verifica:

```powershell
rustc -vV
# host: x86_64-pc-windows-msvc
cargo --version
```

2. **Visual Studio Build Tools** desde
   <https://visualstudio.microsoft.com/visual-cpp-build-tools/> con la carga de trabajo
   **«Desarrollo para el escritorio con C++»** (incluye MSVC v143 y Windows SDK). Sin
   ella, `cargo build` falla con `linker 'link.exe' not found`.

No hacen falta librerías extra: en Windows, `serialport`, `btleplug` (WinRT) y `eframe`
(OpenGL) usan las APIs del sistema y el driver de la GPU.

Compila:

```powershell
cd Unidad-sensorica-adaptativa
cargo build --release -p sensornode-rs
.\target\release\sensornode-rs.exe
```

La primera compilación tarda varios minutos (egui, winit, btleplug). `cargo test -p
sensornode-rs` ejecuta 49 pruebas (2 ignoradas); la de servidor HTTP levanta un
`TcpListener` local y no usa red externa.

## 2.3 Primer arranque

- Se abre una ventana nativa con Panel, Configuración, Firmware, Enlace, Servidores y
  Datos.
- La configuración se guarda sola en:

```text
%APPDATA%\sensornode-rs\config.json
```

```powershell
notepad $env:APPDATA\sensornode-rs\config.json
```

- El CSV de **Datos** se escribe en la carpeta Documentos del perfil:
  `%USERPROFILE%\Documents\sensornode-datos.csv`. Si Documents está redirigida a OneDrive,
  el archivo aparece allí (`dirs::document_dir()` respeta la carpeta conocida).
- **El `config.json` puede contener la contraseña Wi-Fi en texto plano.** En Windows
  hereda los permisos del perfil; la app no aplica un ACL equivalente a `0600`. No lo
  compartas, no lo subas a git y no lo pegues en documentos.

## 2.4 Puerto serie (Cable)

1. Conecta el ESP32 por USB. En el Administrador de dispositivos debe aparecer en
   **Puertos (COM y LPT)** como `USB-SERIAL CH340 (COM5)`, `Silicon Labs CP210x (COM6)`,
   etc. Si no aparece, instala el driver del chip de tu placa (CH340 o CP210x) o prueba
   otro cable USB (algunos solo cargan).
2. En la app: **Enlace → Cable**, elige el `COMx`, deja `115200` (valor por defecto) y
   pulsa conectar.
3. En Windows **no** hay que añadir el usuario a ningún grupo (a diferencia de
   `uucp`/`dialout` en Linux) ni ejecutar como administrador.
4. Si otro programa tiene el puerto abierto (monitor serie, IDE de Arduino, otra consola),
   la app falla al conectar: ciérralo primero. Para flashear ocurre lo mismo.

## 2.5 Bluetooth LE

- Activa Bluetooth en **Configuración → Bluetooth y dispositivos**.
- En la app: **Enlace → Bluetooth LE** y busca `SensorNode-RS` (servicio NUS). No hace
  falta emparejar desde Ajustes, aunque algunos adaptadores lo piden.
- El JSON se reensambla desde notificaciones de 20 bytes; los comandos se envían por
  escritura. Si el dispositivo no aparece, acerca el ESP32, comprueba que no esté
  conectado a otro cliente y que el adaptador soporte BLE 4.0+.

## 2.6 Wi-Fi (solo lectura)

En **Enlace → Wi-Fi** la app consulta `GET /api/readings` del servidor configurado. El
enlace Wi-Fi **no escribe** en el ESP32: la configuración se envía por Cable o BLE. Es el
mismo contrato que la web.

Para apuntar al contenedor de este PC, usa `http://<IP-del-PC>:8080` (§1.6). Si escribes
`localhost`, el ESP32 no lo entenderá: esa URL se envía al dispositivo.

## 2.7 Card Firmware y arduino-cli

La card **Configuración → Firmware** genera `firmware/sensornode/generated_config.h` y
lanza `arduino-cli compile` (y `--upload` si eliges puerto). Requiere:

1. **`arduino-cli` en el `PATH`**. Descárgalo de
   <https://arduino.github.io/arduino-cli/latest/installation/>, descomprímelo en una
   carpeta fija, añádela al `PATH` y abre una terminal nueva:

```powershell
arduino-cli version
arduino-cli core update-index
arduino-cli core install esp32:esp32
```

2. **El repositorio presente.** La app localiza el sketch con
   `env!("CARGO_MANIFEST_DIR")` (ruta de compilación) y, si no existe, con el directorio
   de trabajo actual. Un `.exe` descargado no trae `firmware/`: si lo ejecutas desde una
   carpeta suelta, la card fallará al escribir la cabecera. Lánzalo desde la raíz del
   repo:

```powershell
cd Unidad-sensorica-adaptativa
.\target\release\sensornode-rs.exe
```

3. La FQBN es fija: `esp32:esp32:esp32:PartitionScheme=huge_app` (Wi-Fi + BLE + HTTP no
   caben en la partición por defecto). Los artefactos van a `dist\firmware`.

Notas honestas:

- `generated_config.h` está versionado y la app lo reescribe al cambiar sensores o pines;
  no lo edites a mano.
- Flashear **desconecta** el enlace y reenvía la configuración; requiere el `COMx` libre.
- Hay timeout de 10 min para compilar y 3 min para flashear. **En Windows, Cancelar mata
  `arduino-cli` pero no aísla el grupo de procesos** (el aislamiento es solo Unix): si
  `esptool` queda vivo, ciérralo desde el Administrador de tareas o cierra la app antes
  de reintentar; el puerto puede seguir ocupado.
- El firmware **compila pero nunca se ha flasheado ni probado con hardware**. No lo
  presentes como funcional en el ESP32 hasta verificarlo con sensores físicos.

## 2.8 Problemas frecuentes de la app

| Síntoma | Revisión |
| ------- | -------- |
| `linker 'link.exe' not found` | Instala Build Tools con «Desarrollo para el escritorio con C++» y reabre la terminal |
| `cargo` no se reconoce | Añade `%USERPROFILE%\.cargo\bin` al `PATH` (lo hace rustup) y reabre |
| SmartScreen bloquea el exe | Solo si viene de la release oficial: «Más información → Ejecutar» / Desbloquear |
| La ventana no abre o se ve en blanco | Actualiza el driver de GPU; `eframe` usa OpenGL. Prueba sin RDP |
| No aparecen puertos COM | Driver CH340/CP210x, cable de datos, Administrador de dispositivos |
| El puerto «está en uso» | Cierra monitor serie/IDE/otra instancia de la app |
| BLE no encuentra `SensorNode-RS` | Bluetooth activo, distancia, adaptador BLE, dispositivo no conectado a otro |
| `arduino-cli` no se encuentra | PATH + terminal nueva; `arduino-cli version` |
| La card Firmware no escribe la cabecera | Ejecuta la app desde la raíz del repo o compílala desde el código |
| El CSV no está en Documentos | Documents puede estar redirigida a OneDrive; el aviso de éxito muestra la ruta real |
| Olvidé la contraseña Wi-Fi configurada | Está en `%APPDATA%\sensornode-rs\config.json` (no la compartas) |

---

# 3. Lista de verificación

Contenedor:

- [ ] `wsl --status` muestra WSL2 y el motor está iniciado.
- [ ] `docker ps` (o `podman ps`) muestra `sensornode-web` en `0.0.0.0:8080->8080/tcp`.
- [ ] `curl.exe http://localhost:8080/health` → `"status":"ok"`.
- [ ] `http://localhost:8080` carga el dashboard sin errores en la consola.
- [ ] El firewall permite TCP 8080 en el perfil privado.
- [ ] Otro equipo de la LAN abre `http://<IP-del-PC>:8080`.
- [ ] El ESP32 publica y `docker logs sensornode-web` lo refleja.
- [ ] Sabes dónde está el volumen y cómo sacar una copia (§1.8).

App:

- [ ] `sensornode-rs.exe` abre y persiste cambios en `%APPDATA%\sensornode-rs\config.json`.
- [ ] El puerto `COMx` aparece y conecta a 115200.
- [ ] BLE encuentra el dispositivo (si lo usas).
- [ ] La app lee la API con `http://<IP-del-PC>:8080`.
- [ ] El CSV se escribe en Documentos.
- [ ] Si usas la card Firmware: `arduino-cli version` funciona y la app se lanza desde el
      repo.

---

# 4. Qué está verificado y qué no

Verificado contra el repositorio (código y scripts, no ejecución en Windows):

- Rutas de configuración y CSV (`dirs::config_dir`, `dirs::document_dir`).
- Puerto 8080, volumen `sensornode-data`, variables y healthcheck
  (`Dockerfile`, `compose.yaml`, `app.py`).
- `run.ps1`: motor, contexto de build, volumen, recreación y apertura del navegador.
- Ausencia de releases publicadas (API de GitHub vacía) y tag actual `v0.1.0`.
- Que el repositorio documenta la compilación del firmware con `huge_app` y que el
  flasheo no se ha probado en hardware (no se ejecutó `arduino-cli` en esta sesión).
- Que el aislamiento de procesos al cancelar es solo Unix (`firmware.rs`).

No verificado:

- La ejecución completa de estos pasos en un Windows 11 limpio (drivers, firewall,
  Podman Desktop y rutas de OneDrive pueden variar).
- El comportamiento del ESP32 real, el BLE y el puerto serie con hardware.
- `host.containers.internal` con la versión concreta de Podman Desktop del usuario.
