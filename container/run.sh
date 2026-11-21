#!/usr/bin/env bash
# Construye y ejecuta SensorNode RS con Podman (preferido) o Docker.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

TUNNEL=0
for arg in "$@"; do
  case "$arg" in
    --tunnel) TUNNEL=1 ;;
    -h|--help)
      echo "Uso: ./run.sh [--tunnel]"
      echo "  --tunnel  inicia el servidor y publica una URL temporal de Cloudflare"
      exit 0
      ;;
    *)
      echo "Opción desconocida: $arg" >&2
      echo "Uso: ./run.sh [--tunnel]" >&2
      exit 2
      ;;
  esac
done

ENGINE="${ENGINE:-}"
if [ -z "$ENGINE" ]; then
  if command -v podman >/dev/null 2>&1; then ENGINE=podman
  elif command -v docker >/dev/null 2>&1; then ENGINE=docker
  else
    echo "No se encontró Podman ni Docker. Instala uno de los dos." >&2
    exit 1
  fi
fi

echo "==> Motor: $ENGINE"
BUILD_ARGS=()
if [ "$ENGINE" = "podman" ]; then
  BUILD_ARGS+=(--format docker)   # conserva HEALTHCHECK
fi
"$ENGINE" build "${BUILD_ARGS[@]}" -t sensornode-web:0.2 -f container/Dockerfile .

if ! "$ENGINE" volume inspect sensornode-data >/dev/null 2>&1; then
  "$ENGINE" volume create sensornode-data >/dev/null
fi

"$ENGINE" rm -f sensornode-web >/dev/null 2>&1 || true
"$ENGINE" run -d \
  --name sensornode-web \
  --restart=unless-stopped \
  -p 8080:8080 \
  -v sensornode-data:/data \
  -e SENSORNODE_DB=/data/sensornode.db \
  sensornode-web:0.2 >/dev/null

echo "==> Listo: http://localhost:8080"
echo "    Logs: $ENGINE logs -f sensornode-web"

if [ "$TUNNEL" = 1 ]; then
  "$ROOT/container/tunnel.sh"
fi
