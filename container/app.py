"""SensorNode RS — API de ingesta + dashboard web.

Un solo proceso (uvicorn) sirve:
  - GET  /health            estado del servicio
  - POST /api/readings      ingesta de una muestra o de un lote
  - GET  /api/readings      últimas muestras (ascendentes por ts)
  - GET  /api/stats         conteos y último dato
  - GET  /                   web estática de ../web

SQLite en SENSORNODE_DB (por defecto /data/sensornode.db).
"""

from __future__ import annotations

import json
import os
import sqlite3
import threading
from contextlib import contextmanager
import time
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

from fastapi import FastAPI, HTTPException, Request
from fastapi.middleware.cors import CORSMiddleware
from fastapi.staticfiles import StaticFiles
from fastapi.responses import JSONResponse

VERSION = "0.2.0"
STARTED_AT = time.time()
DB_PATH = Path(os.environ.get("SENSORNODE_DB", "/data/sensornode.db"))
MAX_ROWS = int(os.environ.get("SENSORNODE_MAX_ROWS", "200000"))
WEB_DIR = Path(os.environ.get("SENSORNODE_WEB", "/app/web"))
BATCH_LIMIT = 500

app = FastAPI(title="SensorNode RS", version=VERSION, docs_url=None, redoc_url=None)
app.add_middleware(
    CORSMiddleware,
    allow_origins=["*"],
    allow_methods=["GET", "POST", "OPTIONS"],
    allow_headers=["*"],
)

_cleanup_lock = threading.Lock()
_insert_counter = 0


def now_ms() -> int:
    return int(time.time() * 1000)


def db_connect() -> sqlite3.Connection:
    conn = sqlite3.connect(DB_PATH, timeout=5.0)
    conn.row_factory = sqlite3.Row
    conn.execute("PRAGMA busy_timeout = 5000")
    conn.execute("PRAGMA journal_mode = WAL")
    return conn


@contextmanager
def db():
    conn = db_connect()
    try:
        yield conn
        conn.commit()
    finally:
        conn.close()


def init_db() -> None:
    DB_PATH.parent.mkdir(parents=True, exist_ok=True)
    with db() as conn:
        conn.execute(
            """
            CREATE TABLE IF NOT EXISTS readings (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                ts INTEGER NOT NULL,
                received_ms INTEGER NOT NULL,
                device TEXT NOT NULL,
                source TEXT NOT NULL,
                seq INTEGER,
                temp REAL,
                hum REAL,
                gas INTEGER,
                mq_do INTEGER,
                mq_mv INTEGER,
                mq_rs REAL,
                dht_ok INTEGER,
                uptime INTEGER
            )
            """
        )
        conn.execute("CREATE INDEX IF NOT EXISTS idx_readings_ts ON readings(ts)")
        conn.execute("CREATE INDEX IF NOT EXISTS idx_readings_received ON readings(received_ms)")


init_db()


def as_float(value: Any) -> float | None:
    if value is None or value == "":
        return None
    try:
        number = float(value)
    except (TypeError, ValueError):
        return None
    return number if number == number and abs(number) != float("inf") else None


def as_int(value: Any) -> int | None:
    number = as_float(value)
    return int(number) if number is not None else None


def as_ms(value: Any) -> int | None:
    if value is None or value == "":
        return None
    if isinstance(value, (int, float)):
        number = float(value)
        return int(number * 1000) if number < 1e12 else int(number)
    text = str(value).strip()
    if text.isdigit():
        number = int(text)
        return number * 1000 if number < 1_000_000_000_000 else number
    try:
        dt = datetime.fromisoformat(text.replace("Z", "+00:00"))
        if dt.tzinfo is None:
            dt = dt.replace(tzinfo=timezone.utc)
        return int(dt.timestamp() * 1000)
    except ValueError:
        return None


def pick(item: dict[str, Any], *keys: str) -> Any:
    for key in keys:
        if key in item and item[key] is not None:
            return item[key]
    return None


def has_sensor_data(sensors: Any) -> bool:
    """True si el objeto aditivo `sensors` trae al menos una lectura no nula.

    Tolera valores anidados (`{"bmp280": {"t": 23.9, "p": null}}`): un subobjeto
    vacío o con todo en `null` no cuenta como dato. `0` y `false` sí cuentan
    (un PIR en reposo o un LDR a cero son lecturas reales).
    """
    if not isinstance(sensors, dict):
        return False
    for value in sensors.values():
        if isinstance(value, dict):
            if any(inner is not None for inner in value.values()):
                return True
        elif value is not None:
            return True
    return False


def normalize(item: dict[str, Any]) -> dict[str, Any] | None:
    temp = as_float(pick(item, "temp", "t", "temperature"))
    hum = as_float(pick(item, "hum", "h", "humidity"))
    gas = as_float(pick(item, "gas", "mq_a0", "mqA0", "adc", "gas_raw"))
    # El objeto `sensors` (bmp280, ldr, soil, pir…) solo sirve de señal de
    # validez: el esquema es fijo y no tiene migraciones, así que NO se
    # persiste nada de él. La fila se guarda con temp/hum/gas en NULL y el
    # dato específico del sensor se pierde a propósito (ver
    # docs/diseno-multisensor.md §5). Un `sensors` malformado se ignora.
    if temp is None and hum is None and gas is None and not has_sensor_data(item.get("sensors")):
        return None

    ts = as_ms(pick(item, "ts", "epoch", "timestamp", "time", "created_at")) or now_ms()
    mq_do = as_int(pick(item, "mq_do", "mqDo", "do", "digital"))
    dht_ok = item.get("dht_ok", item.get("dhtOk"))
    if dht_ok is None and (temp is not None or hum is not None):
        # Sin `dht_ok` declarado, un clima con datos cuenta como lectura buena.
        # Si no hay datos de clima no se inventa ni éxito ni fallo: NULL.
        dht_ok = temp is not None and hum is not None

    return {
        "ts": ts,
        "received_ms": now_ms(),
        "device": str(item.get("device") or item.get("device_id") or "unknown")[:64],
        "source": str(item.get("src") or item.get("source") or "api")[:16],
        "seq": as_int(item.get("seq")),
        "temp": temp,
        "hum": hum,
        "gas": int(round(gas)) if gas is not None else None,
        "mq_do": mq_do,
        "mq_mv": as_int(pick(item, "mq_mv", "mv")),
        "mq_rs": as_float(pick(item, "mq_rs", "rs")),
        "dht_ok": None if dht_ok is None else (1 if dht_ok else 0),
        "uptime": as_int(pick(item, "up", "uptime")),
    }


def maybe_cleanup(conn: sqlite3.Connection) -> None:
    global _insert_counter
    with _cleanup_lock:
        _insert_counter += 1
        if _insert_counter % 200 != 0:
            return
        total = conn.execute("SELECT COUNT(*) FROM readings").fetchone()[0]
        if total > MAX_ROWS:
            conn.execute(
                "DELETE FROM readings WHERE id IN (SELECT id FROM readings ORDER BY id ASC LIMIT ?)",
                (total - MAX_ROWS,),
            )


def insert_rows(rows: list[dict[str, Any]]) -> int:
    if not rows:
        return 0
    with db() as conn:
        conn.executemany(
            """
            INSERT INTO readings
              (ts, received_ms, device, source, seq, temp, hum, gas,
               mq_do, mq_mv, mq_rs, dht_ok, uptime)
            VALUES
              (:ts, :received_ms, :device, :source, :seq, :temp, :hum, :gas,
               :mq_do, :mq_mv, :mq_rs, :dht_ok, :uptime)
            """,
            rows,
        )
        maybe_cleanup(conn)
        conn.commit()
    return len(rows)


@app.get("/health")
@app.get("/api/health")
def health() -> dict[str, Any]:
    try:
        with db() as conn:
            total = conn.execute("SELECT COUNT(*) FROM readings").fetchone()[0]
            last = conn.execute("SELECT MAX(ts) FROM readings").fetchone()[0]
        return {
            "status": "ok",
            "service": "sensornode",
            "version": VERSION,
            "readings": total,
            "last_ts": last,
            "uptime_s": int(time.time() - STARTED_AT),
        }
    except sqlite3.Error as exc:
        raise HTTPException(status_code=503, detail=f"base de datos: {exc}") from exc


@app.post("/api/readings")
async def ingest(request: Request) -> JSONResponse:
    try:
        payload = await request.json()
    except (json.JSONDecodeError, UnicodeDecodeError) as exc:
        raise HTTPException(status_code=400, detail="JSON inválido") from exc

    if isinstance(payload, dict):
        items = [payload]
    elif isinstance(payload, list):
        items = payload
    else:
        raise HTTPException(status_code=400, detail="Se esperaba un objeto o un array")

    if len(items) > BATCH_LIMIT:
        raise HTTPException(status_code=413, detail=f"Máximo {BATCH_LIMIT} muestras por lote")

    rows = [row for item in items if isinstance(item, dict) for row in [normalize(item)] if row]
    if not rows:
        raise HTTPException(
            status_code=400,
            detail=(
                "Ninguna muestra válida: se requiere temp/t, hum/h, gas/mq_a0 "
                "o algún valor en sensors"
            ),
        )

    stored = insert_rows(rows)
    return JSONResponse({"ok": True, "stored": stored, "ts": now_ms()})


@app.get("/api/readings")
def readings(limit: int = 500, since: int = 0) -> dict[str, Any]:
    limit = max(1, min(int(limit), 5000))
    since = max(0, int(since))
    with db() as conn:
        rows = conn.execute(
            """
            SELECT * FROM (
                SELECT id, ts, device, source, seq, temp, hum,
                       CAST(gas AS INTEGER) AS gas,
                       mq_do, mq_mv, mq_rs, dht_ok, uptime
                FROM readings
                WHERE ts >= ?
                ORDER BY ts DESC
                LIMIT ?
            )
            ORDER BY ts ASC
            """,
            (since, limit),
        ).fetchall()
    return {
        "readings": [dict(row) for row in rows],
        "count": len(rows),
    }


@app.get("/api/stats")
def stats() -> dict[str, Any]:
    with db() as conn:
        total = conn.execute("SELECT COUNT(*) FROM readings").fetchone()[0]
        last = conn.execute("SELECT MAX(ts) FROM readings").fetchone()[0]
        first = conn.execute("SELECT MIN(ts) FROM readings").fetchone()[0]
        devices = [
            dict(row)
            for row in conn.execute(
                "SELECT device, COUNT(*) AS n FROM readings GROUP BY device ORDER BY n DESC LIMIT 10"
            ).fetchall()
        ]
    return {
        "readings": total,
        "first_ts": first,
        "last_ts": last,
        "devices": devices,
        "version": VERSION,
    }


if WEB_DIR.exists():
    # El mount va al final: /api y /health tienen prioridad.
    app.mount("/", StaticFiles(directory=str(WEB_DIR), html=True), name="web")
