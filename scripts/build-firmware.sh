#!/usr/bin/env bash
# Compila el firmware del ESP32 y copia el binario a dist/firmware/.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

SKETCH="firmware/sensornode"
FQBN="${FQBN:-esp32:esp32:esp32:PartitionScheme=huge_app}"
OUT="dist/firmware"

mkdir -p "$OUT"
echo "==> Compilando $SKETCH ($FQBN)"
arduino-cli compile --fqbn "$FQBN" --output-dir "$OUT" "$SKETCH"

echo "==> Artefactos en $OUT:"
ls -lh "$OUT"
