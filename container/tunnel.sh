#!/usr/bin/env bash
# URL pública temporal para SensorNode RS con Cloudflare Quick Tunnel.
#
# Uso:
#   ./tunnel.sh            inicia el túnel y muestra la URL
#   ./tunnel.sh --stop     detiene y elimina el contenedor del túnel
#
# Requiere que sensornode-web esté corriendo y que el puerto 8080 esté
# publicado en el host. El túnel usa la red del host para llegar a
# http://127.0.0.1:8080.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

NAME="${SENSORNODE_TUNNEL_NAME:-sensornode-tunnel}"
SERVER="${SENSORNODE_CONTAINER:-sensornode-web}"
LOCAL_URL="${SENSORNODE_LOCAL_URL:-http://127.0.0.1:8080}"
IMAGE="${SENSORNODE_TUNNEL_IMAGE:-docker.io/cloudflare/cloudflared:latest}"

STOP=0
case "${1:-}" in
  --stop|stop) STOP=1 ;;
  -h|--help)
    echo "Uso: ./tunnel.sh [--stop]"
    echo "  (sin opciones)  inicia Cloudflare Quick Tunnel y muestra la URL"
    echo "  --stop          detiene y elimina el contenedor del túnel"
    exit 0
    ;;
  "")
    ;;
  *)
    echo "Opción desconocida: $1" >&2
    echo "Uso: ./tunnel.sh [--stop]" >&2
    exit 2
    ;;
esac

ENGINE="${ENGINE:-}"
if [ -z "$ENGINE" ]; then
  if command -v podman >/dev/null 2>&1; then
    ENGINE=podman
  elif command -v docker >/dev/null 2>&1; then
    ENGINE=docker
  else
    echo "No se encontró Podman ni Docker. Instala uno de los dos." >&2
    exit 1
  fi
fi

stop_tunnel() {
  "$ENGINE" rm -f "$NAME" >/dev/null 2>&1 || true
  echo "==> Túnel detenido ($NAME)."
}

if [ "$STOP" = 1 ]; then
  stop_tunnel
  exit 0
fi

if ! "$ENGINE" inspect "$SERVER" >/dev/null 2>&1; then
  echo "==> No existe el contenedor $SERVER." >&2
  echo "    Inicia el servidor primero: ./run.sh" >&2
  exit 1
fi

if [ "$("$ENGINE" inspect -f '{{.State.Running}}' "$SERVER" 2>/dev/null || echo false)" != "true" ]; then
  echo "==> El contenedor $SERVER no está corriendo." >&2
  echo "    Inícialo con: ./run.sh" >&2
  exit 1
fi

if command -v curl >/dev/null 2>&1 && ! curl -fsS --max-time 4 "$LOCAL_URL/health" >/dev/null 2>&1; then
  echo "==> Aviso: $LOCAL_URL/health no responde; el túnel podría devolver 502." >&2
  echo "    Revisa el puerto publicado por $SERVER." >&2
fi

"$ENGINE" rm -f "$NAME" >/dev/null 2>&1 || true
echo "==> Iniciando Cloudflare Quick Tunnel ($IMAGE)..."
"$ENGINE" run -d \
  --name "$NAME" \
  --restart=unless-stopped \
  --network host \
  "$IMAGE" tunnel --no-autoupdate --url "$LOCAL_URL" >/dev/null

url=""
for _ in $(seq 1 40); do
  logs="$("$ENGINE" logs "$NAME" 2>&1 || true)"
  url="$(printf '%s\n' "$logs" | grep -Eo 'https://[A-Za-z0-9.-]+\.trycloudflare\.com' | head -n1 || true)"
  [ -n "$url" ] && break
  sleep 1
done

if [ -z "$url" ]; then
  echo "==> No se pudo obtener la URL del túnel. Últimos registros:" >&2
  "$ENGINE" logs --tail 40 "$NAME" >&2 || true
  exit 1
fi

echo
echo "==> URL pública: $url"
echo "    Dashboard:   $url/"
echo "    Health:      $url/health"
echo "    Detener:     ./tunnel.sh --stop           (desde container/)"
echo "                 ./container/tunnel.sh --stop (desde la raíz)"
echo
echo "AVISO: URL temporal y SIN autenticación. Cualquiera con el enlace puede"
echo "       ver el dashboard y consultar la API. No publiques datos sensibles;"
echo "       para producción usa un túnel con nombre + Cloudflare Access."
