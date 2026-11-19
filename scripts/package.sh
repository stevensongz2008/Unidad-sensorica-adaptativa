#!/usr/bin/env bash
# Compila la app en modo release y genera un paquete descargable en dist/.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
TARGET="$(rustc -vV | sed -n 's/^host: //p')"
BIN="sensornode-rs"

echo "==> Compilando ${BIN} v${VERSION} (${TARGET})"
cargo build --release -p "$BIN"

STAGE="dist/${BIN}-v${VERSION}-${TARGET}"
rm -rf "$STAGE"
mkdir -p "$STAGE"
cp "target/release/${BIN}" "$STAGE/"
cp README.md "$STAGE/"

ARCHIVE="dist/${BIN}-v${VERSION}-${TARGET}.tar.gz"
tar -czf "$ARCHIVE" -C dist "$(basename "$STAGE")"
rm -rf "$STAGE"

echo "==> Paquete: $ARCHIVE"
sha256sum "$ARCHIVE" | tee "${ARCHIVE}.sha256"
