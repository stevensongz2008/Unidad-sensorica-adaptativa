# SensorNode RS — Unidad Sensorial ESP32 + App en Rust + Servidor Raspberry Pi

Sistema modular de telemetría ambiental y de gases basado en **ESP32**, una **aplicación ejecutable de escritorio escrita en Rust** para configuración y enlace local, y un **servidor en Raspberry Pi 4** expuesto de forma segura a Internet mediante **Cloudflare Tunnel** para visualizar gráficas en tiempo real desde un dashboard web.

---

## Arquitectura General

El sistema separa la **configuración y transporte local** (en tu equipo) del **almacenamiento y visualización web** (en la Raspberry Pi 4):

```text
┌─────────────────────────────┐
│           ESP32             │
│  • DHT22  ──► GPIO 2        │
│  • MQ (A0) ──► GPIO 34      │
│  • MQ (DO) ──► GPIO 25      │
└───────┬──────────┬──────────┘
        │  Serial  │  BLE / Wi-Fi
        ▼          ▼
┌─────────────────────────────┐
│   App Escritorio (Rust)     │
│  • Configura sensores/muestreo│
│  • Modo enlace: Cable/BT/Wi-Fi│
│  • Indicador estado ESP32   │
│  • Menú de Servidores (IP/URL)│
└──────────────┬──────────────┘
               │  HTTP / WebSocket / MQTT
               ▼
┌─────────────────────────────┐
│    Raspberry Pi 4 Server    │
│  • Ingesta de datos + DB    │
│  • Dashboard Web con gráficas │
└──────────────┬──────────────┘
               │  cloudflared (Tunnel)
               ▼
┌─────────────────────────────┐
│   Acceso Web vía Cloudflare │
│  https://<tu-subdominio>.com│
└─────────────────────────────┘
