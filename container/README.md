# SensorNode RS — servidor y contenedor

Un solo contenedor sirve la **API de ingesta** y el **dashboard web**:

```text
ESP32 ── POST /api/readings ──►  FastAPI + SQLite  ◄── GET /api/readings ── App / web
                                      │
                                      └── sirve web/ en / (mismo origen)
```

- Imagen multi-arquitectura: `docker.io/library/python:3.12-slim` existe para **amd64** (PC) y **arm64**
  (Raspberry Pi 4).
- Puerto: **8080**.
- Datos: volumen `sensornode-data` → `/data/sensornode.db`.
- El contenedor corre como usuario sin privilegios (`uid 10001`).
- No hay autenticación: está pensado para la **LAN**. No lo expongas a Internet sin
  Cloudflare Tunnel/VPN y autenticación.

## Inicio rápido

### Linux (Podman o Docker)

```bash
cd container
./run.sh
# o:
podman compose up -d --build     # si tienes podman-compose
docker compose up -d --build     # Docker + Compose v2
```

### Windows 11

Requisitos: Windows 11 de 64 bits, virtualización activada y **WSL2**.

1. Activa WSL2 en PowerShell como administrador y reinicia:
   ```powershell
   wsl --install
   wsl --update
   wsl --status
   ```
2. Instala el motor:
   - **Docker Desktop** con backend WSL2 (<https://www.docker.com/products/docker-desktop/>), o
   - **Podman Desktop** (<https://podman-desktop.io/>) con `podman machine init` y
     `podman machine start` si la VM no arranca sola.
3. Abre PowerShell en `container\` y ejecuta:
   ```powershell
   .\run.ps1
   ```
   Si la política de ejecución bloquea el script:
   ```powershell
   powershell -ExecutionPolicy Bypass -File .\run.ps1
   ```
   Alternativa con Compose v2:
   ```powershell
   docker compose up -d --build
   ```
4. Verifica y abre el dashboard:
   ```powershell
   curl.exe -s http://localhost:8080/health
   Start-Process http://localhost:8080
   ```

Para que el ESP32 publique desde la LAN, permite TCP 8080 en el firewall (PowerShell
como administrador) y usa la IPv4 del PC, no `localhost`:

```powershell
New-NetFirewallRule -DisplayName "SensorNode RS (TCP 8080)" `
  -Direction Inbound -Protocol TCP -LocalPort 8080 -Action Allow -Profile Private
Get-NetIPAddress -AddressFamily IPv4 |
  Where-Object { $_.IPAddress -notlike '127.*' -and $_.IPAddress -notlike '169.254.*' } |
  Select-Object InterfaceAlias, IPAddress
```

Si la red aparece como `Public` en `Get-NetConnectionProfile`, cámbiala a privada o la
regla no aplicará.

En Windows los volúmenes con nombre viven dentro de la VM del motor (WSL2), no en una
carpeta del host. Para copiar la base usa `docker cp` con el contenedor detenido
(§ Datos y respaldo). `run.ps1` no acepta `--tunnel`: el Quick Tunnel se lanza a mano
con `--url http://host.docker.internal:8080` y sin `--network host`.

Guía detallada (drivers `COM`, BLE, `arduino-cli`, túnel y problemas):
[`../docs/instalacion-windows-11.md`](../docs/instalacion-windows-11.md).

## URL pública temporal (Cloudflare Quick Tunnel)

Para mostrar el dashboard fuera de la LAN sin abrir el 8080 a Internet:

```bash
cd container
./run.sh --tunnel      # servidor + túnel
# o, con el servidor ya corriendo:
./tunnel.sh
```

El script crea un contenedor auxiliar `sensornode-tunnel` con
`docker.io/cloudflare/cloudflared:latest`, espera la URL y la imprime:

```text
==> URL pública: https://palabras-aleatorias.trycloudflare.com
```

Detenerlo:

```bash
./tunnel.sh --stop
```

- Requiere Podman/Docker con salida a Internet y el puerto 8080 publicado en el host.
- En Linux/Raspberry Pi usa `--network host` para llegar a `http://127.0.0.1:8080`.
- En Windows/macOS el script no aplica tal cual; usa Docker Desktop con
  `--url http://host.docker.internal:8080` y sin `--network host`.
- Si la URL no resuelve en la LAN, prueba desde otra red o con DNS `1.1.1.1`:
  AdGuard/Pi-hole pueden bloquear o retrasar `trycloudflare.com`.
- La URL es temporal, sin autenticación y sin SLA. No expongas datos reales; para
  producción usa un túnel con nombre y Cloudflare Access.
- El ESP32 no cambia: sigue publicando a la URL de la LAN.

## Raspberry Pi 4 con Podman

Requisitos: Debian/Raspberry Pi OS de 64 bits, Podman y acceso a Internet para
construir la imagen (pip).

```bash
sudo apt-get update
sudo apt-get install -y podman

# Copia el proyecto a la Pi (git clone, rsync o scp) y entra en la raíz:
#   ~/sensornode/{container,web}
cd ~/sensornode

sudo podman build --format docker -t localhost/sensornode-web:0.2 -f container/Dockerfile .
sudo podman volume create sensornode-data

sudo podman run -d \
  --name sensornode-web \
  --restart=unless-stopped \
  -p 8080:8080 \
  -v sensornode-data:/data \
  -e SENSORNODE_DB=/data/sensornode.db \
  localhost/sensornode-web:0.2

curl http://127.0.0.1:8080/health
```

Abrir desde la LAN: `http://192.168.1.174:8080` (o la IP que tenga la Pi; conviene
reservarla en el router o usar un nombre mDNS).

### Servicio systemd incluido (probado en Debian 13)

El archivo [`systemd/container-sensornode-web.service`](systemd/container-sensornode-web.service)
es la unidad generada en la Raspberry Pi 4 con `podman generate systemd --new`. Arranca
el contenedor con la imagen local, el volumen y el puerto 8080, y se habilita al boot:

```bash
sudo cp container/systemd/container-sensornode-web.service /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now container-sensornode-web.service
systemctl status container-sensornode-web.service --no-pager
```

La unidad usa `localhost/sensornode-web:0.2`; construye la imagen antes. Si cambias
puerto, volumen o imagen, regenera la unidad:

```bash
sudo podman generate systemd --new --name sensornode-web --restart-policy=always --files
```

En Debian 13, `systemctl enable` puede rechazar una unidad **generada por Quadlet**
(`is transient or generated`). Por eso se incluye la unidad clásica, que sí se puede
habilitar.

### Arranque automático con systemd (Quadlet, Podman 5)

Primero detén el contenedor manual si lo creaste:

```bash
sudo podman rm -f sensornode-web
```

Crea la unidad:

```ini
# /etc/containers/systemd/sensornode-web.container
[Unit]
Description=SensorNode RS (API + dashboard)
After=network-online.target
Wants=network-online.target

[Container]
Image=localhost/sensornode-web:0.2
PublishPort=8080:8080
Volume=sensornode-data:/data
Environment=SENSORNODE_DB=/data/sensornode.db
Environment=SENSORNODE_MAX_ROWS=200000

[Service]
Restart=always

[Install]
WantedBy=multi-user.target
```

```bash
sudo systemctl daemon-reload
sudo systemctl enable --now sensornode-web.service
systemctl status sensornode-web.service
curl http://127.0.0.1:8080/health
```

Con Podman rootful, la imagen y el volumen son los mismos que en los comandos
anteriores. En versiones sin Quadlet puedes usar `podman generate systemd --new`
o un servicio que ejecute `podman start sensornode-web`.

## Variables

| Variable | Por defecto | Uso |
| -------- | ----------- | --- |
| `SENSORNODE_DB` | `/data/sensornode.db` | Ruta de SQLite |
| `SENSORNODE_MAX_ROWS` | `200000` | Retención por número de filas (se limpian las más viejas) |
| `SENSORNODE_WEB` | `/app/web` | Directorio de la web estática |
| `TZ` | `America/Bogota` | Zona horaria del contenedor (la API usa epoch UTC) |

## API

```http
GET  /health
GET  /api/health
POST /api/readings
GET  /api/readings?limit=500&since=0
GET  /api/stats
```

Ejemplo de ingesta (lo que envía el firmware por Wi-Fi):

```bash
curl -X POST http://192.168.1.174:8080/api/readings \
  -H 'Content-Type: application/json' \
  -d '{"t":24.7,"h":58.2,"mq_a0":1380,"mq_do":1,"mq_mv":1112,"mq_rs":18970,
       "dht_ok":true,"seq":42,"up":210,"src":"wifi","device":"SensorNode-RS"}'
```

- Se acepta un objeto o un array (máx. 500).
- Aliases: `temp/t/temperature`, `hum/h/humidity`, `gas/mq_a0/mqA0/adc`.
- Si falta `ts`, se usa la hora del servidor (el ESP32 no tiene RTC).
- La web y la app leen `temp`, `hum`, `gas`, `mq_do` y `ts` (ms).

Contrato detallado y CORS: [`../web/README.md`](../web/README.md).

## Datos y respaldo

```bash
sudo podman exec sensornode-web ls -lh /data
sudo podman cp sensornode-web:/data/sensornode.db ./sensornode.db.bak
```

Para una copia consistente con WAL, detén el contenedor o usa `sqlite3 .backup`
desde una shell del contenedor.

Actualizar la imagen conserva `sensornode-data`:

```bash
sudo podman build --format docker -t localhost/sensornode-web:0.2 -f container/Dockerfile .
sudo systemctl restart sensornode-web.service   # o podman restart
```

## Seguridad

- Sin autenticación ni TLS: úsalo solo en una LAN de confianza.
- La web y la API comparten origen; no se necesita abrir CORS para el navegador.
  La API permite CORS `*` para clientes de desarrollo.
- No publiques el puerto 8080 directamente en Internet. Usa Cloudflare Tunnel/VPN y
  autenticación. El Quick Tunnel de `tunnel.sh` es para demos: es temporal y no tiene
  autenticación.
- La contraseña Wi-Fi del ESP32 se configura desde la app de escritorio; no se
  guarda en este contenedor.

## Problemas frecuentes

| Síntoma | Revisión |
| ------- | -------- |
| `port 8080 is already in use` | Otro servicio usa 8080; cambia `-p 8080:8080` por otro puerto |
| `/health` responde pero la web no conecta | Abre la página en el mismo host/puerto y revisa el registro de la web |
| `podman build` falla en la Pi | Comprueba Internet, `docker.io/library/python:3.12-slim` arm64 y espacio en disco |
| No arranca tras reiniciar | Usa Quadlet/systemd; `--restart` por sí solo no arranca tras un boot |
| La API no recibe del ESP32 | SSID/contraseña/URL en la app, `status` del firmware y `podman logs` |
| La URL `trycloudflare.com` no abre | Prueba desde otra red o con DNS `1.1.1.1`; AdGuard/Pi-hole pueden bloquearla |
| `short-name ... did not resolve` | Podman sin registros de búsqueda. Usa nombres completos (`docker.io/...`); el script ya lo hace. También puedes añadir `unqualified-search-registries = ["docker.io"]` en `/etc/containers/registries.conf` |
