#!/usr/bin/env bash
# Compila y flashea el firmware en el ESP32 conectado por USB.
# Uso: ./scripts/flash-firmware.sh [/dev/ttyUSB0]
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

PORT="${1:-}"
FQBN="${FQBN:-esp32:esp32:esp32:PartitionScheme=huge_app}"

if [ -z "$PORT" ]; then
  echo "Puertos detectados:"
  arduino-cli board list
  echo
  read -rp "Puerto a usar: " PORT
fi

echo "==> Compilando y subiendo a $PORT"
arduino-cli compile --fqbn "$FQBN" --upload -p "$PORT" firmware/sensornode

echo "==> Monitor serie (Ctrl+C para salir)"
arduino-cli monitor -p "$PORT" -c baudrate=115200
