#!/usr/bin/env python3
"""Genera las ilustraciones PNG del catálogo de sensores.

Las imágenes son originales de este proyecto (formas geométricas, sin
fotografías ni material de terceros) y se publican bajo CC0-1.0.
El SVG es la fuente editable; el PNG es lo que embebe la app.

Uso:
    python3 scripts/generate-sensor-icons.py

Requiere `rsvg-convert` (paquete librsvg2-bin / librsvg).
"""

from __future__ import annotations

import math
import shutil
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "assets" / "sensors"
SRC = OUT / "src"

# id, acento, tipo de dibujo, tinte de fondo
SENSORS = [
    ("dht22", "#3aa66b", "dht", "#edf6f1"),
    ("dht11", "#4a90e2", "dht", "#eef4fb"),
    ("mq2", "#e8a13a", "mq", "#fbf3e6"),
    ("mq1", "#e07b4f", "mq", "#fbeee8"),
    ("mq3", "#d95f6a", "mq", "#fbecee"),
    ("mq4", "#4aa06a", "mq", "#edf6f0"),
    ("mq5", "#4f97c7", "mq", "#ebf3f9"),
    ("mq6", "#8b6fc4", "mq", "#f1eef8"),
    ("mq7", "#c9564f", "mq", "#faebea"),
    ("mq8", "#4f97c7", "mq", "#ebf3f9"),
    ("mq9", "#d18a2e", "mq", "#fbf2e4"),
    ("mq135", "#3f8f7a", "mq", "#ebf5f2"),
    ("bmp280", "#4a7fb5", "bmp", "#edf3fa"),
    ("ldr", "#d9a62e", "ldr", "#fbf5e6"),
    ("soil", "#3f8f5f", "soil", "#edf6f0"),
    ("pir", "#4a8f6a", "pir", "#edf6f0"),
]

SHADOW = '<ellipse cx="128" cy="210" rx="54" ry="10" fill="#23352d" opacity="0.10"/>'


def wrap(body: str, tint: str, accent: str) -> str:
    return f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256">
  <rect x="10" y="10" width="236" height="236" rx="44" fill="{tint}"/>
  <circle cx="128" cy="116" r="88" fill="{accent}" opacity="0.10"/>
  {body}
</svg>
'''


def dht(accent: str) -> str:
    holes = []
    for row in range(4):
        for col in range(4):
            x = 100 + col * 18
            y = 96 + row * 18
            holes.append(f'<circle cx="{x}" cy="{y}" r="3.6" fill="#7f8f88"/>')
    pins = "".join(
        f'<line x1="{x}" y1="176" x2="{x}" y2="214" stroke="#b6c1bb" '
        f'stroke-width="8" stroke-linecap="round"/>'
        for x in (108, 128, 148)
    )
    return f'''{SHADOW}
  <rect x="80" y="54" width="96" height="122" rx="13" fill="#fbfdfc" stroke="#95a49e" stroke-width="3"/>
  <clipPath id="body"><rect x="80" y="54" width="96" height="122" rx="13"/></clipPath>
  <g clip-path="url(#body)"><rect x="80" y="54" width="96" height="24" fill="{accent}"/></g>
  {''.join(holes)}
  {pins}'''


def mq(accent: str) -> str:
    spokes = []
    for i in range(8):
        a = math.tau * i / 8
        x1 = 128 + math.cos(a) * 20
        y1 = 112 + math.sin(a) * 20
        x2 = 128 + math.cos(a) * 38
        y2 = 112 + math.sin(a) * 38
        spokes.append(
            f'<line x1="{x1:.1f}" y1="{y1:.1f}" x2="{x2:.1f}" y2="{y2:.1f}" '
            f'stroke="#7f8f88" stroke-width="2"/>'
        )
    pins = "".join(
        f'<line x1="{x}" y1="186" x2="{x}" y2="216" stroke="#b6c1bb" '
        f'stroke-width="6" stroke-linecap="round"/>'
        for x in range(88, 169, 16)
    )
    return f'''{SHADOW}
  <rect x="74" y="56" width="108" height="130" rx="20" fill="#e3e9e6" stroke="#95a49e" stroke-width="3"/>
  <rect x="80" y="62" width="96" height="118" rx="16" fill="#eef2f0"/>
  <circle cx="128" cy="112" r="40" fill="#d7dfdb" stroke="#95a49e" stroke-width="2.5"/>
  <circle cx="128" cy="112" r="29" fill="none" stroke="#7f8f88" stroke-width="2"/>
  <circle cx="128" cy="112" r="18" fill="none" stroke="#7f8f88" stroke-width="2"/>
  {''.join(spokes)}
  <rect x="84" y="158" width="88" height="14" rx="4" fill="{accent}"/>
  {pins}'''


def bmp() -> str:
    pads = "".join(
        f'<rect x="{x}" y="70" width="10" height="7" rx="2" fill="#e5c56a"/>'
        for x in range(92, 162, 14)
    )
    pins = "".join(
        f'<line x1="{x}" y1="182" x2="{x}" y2="214" stroke="#b6c1bb" '
        f'stroke-width="7" stroke-linecap="round"/>'
        for x in (104, 120, 136, 152)
    )
    return f'''{SHADOW}
  <rect x="82" y="66" width="92" height="116" rx="9" fill="#3f6fa8" stroke="#2d527d" stroke-width="3"/>
  {pads}
  <rect x="106" y="98" width="44" height="44" rx="5" fill="#20262b"/>
  <circle cx="150" cy="88" r="8" fill="#c9d6e8"/>
  <rect x="94" y="150" width="20" height="8" rx="2" fill="#e5c56a"/>
  {pins}'''


def ldr() -> str:
    return f'''{SHADOW}
  <circle cx="128" cy="112" r="50" fill="#f4c94e" stroke="#a98a2f" stroke-width="3"/>
  <path d="M108 96 L124 108 L112 128 L132 118 L148 134"
        fill="none" stroke="#6b5b2a" stroke-width="5" stroke-linecap="round"/>
  <line x1="112" y1="158" x2="112" y2="214" stroke="#b6c1bb" stroke-width="8" stroke-linecap="round"/>
  <line x1="144" y1="158" x2="144" y2="214" stroke="#b6c1bb" stroke-width="8" stroke-linecap="round"/>'''


def soil() -> str:
    holes = "".join(
        f'<circle cx="{x}" cy="86" r="3" fill="#dceee2"/>' for x in (104, 118, 132, 146)
    )
    return f'''{SHADOW}
  <rect x="80" y="60" width="96" height="56" rx="9" fill="#3f8f5f" stroke="#2c6b46" stroke-width="3"/>
  {holes}
  <rect x="94" y="112" width="16" height="104" rx="5" fill="#b6c1bb"/>
  <rect x="146" y="112" width="16" height="104" rx="5" fill="#b6c1bb"/>'''


def pir() -> str:
    return f'''{SHADOW}
  <rect x="82" y="150" width="92" height="50" rx="9" fill="#3f8f5f" stroke="#2c6b46" stroke-width="3"/>
  <circle cx="128" cy="126" r="54" fill="#f7faf8" stroke="#95a49e" stroke-width="3"/>
  <circle cx="128" cy="126" r="26" fill="#c9d3ce"/>
  <circle cx="120" cy="118" r="8" fill="#f2f6f4" opacity="0.9"/>'''


def build(kind: str, accent: str) -> str:
    if kind == "dht":
        return dht(accent)
    if kind == "mq":
        return mq(accent)
    if kind == "bmp":
        return bmp()
    if kind == "ldr":
        return ldr()
    if kind == "soil":
        return soil()
    return pir()


def main() -> None:
    if not shutil.which("rsvg-convert"):
        raise SystemExit("Falta rsvg-convert (instala librsvg2-bin / librsvg).")
    SRC.mkdir(parents=True, exist_ok=True)
    OUT.mkdir(parents=True, exist_ok=True)
    for sensor_id, accent, kind, tint in SENSORS:
        svg = wrap(build(kind, accent), tint, accent)
        svg_path = SRC / f"{sensor_id}.svg"
        png_path = OUT / f"{sensor_id}.png"
        svg_path.write_text(svg, encoding="utf-8")
        subprocess.run(
            ["rsvg-convert", "-w", "256", "-h", "256", "-o", str(png_path), str(svg_path)],
            check=True,
        )
        print(f"{sensor_id}.png")


if __name__ == "__main__":
    main()
