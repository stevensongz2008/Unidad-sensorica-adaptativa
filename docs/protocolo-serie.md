# Protocolo serie ESP32 ⇄ App

Enlace: USB serie (o UART) a **115200 8N1**, una línea por mensaje, terminadas en `\n`.
Formato: **una línea JSON por mensaje**. Nada de binario ni de tramas con longitud.

## 1. Muestra (ESP32 → App)

```json
{"t":24.7,"h":58.2,"mq_a0":1380,"mq_do":1}
```

| Campo   | Tipo   | Unidad | Obligatorio |
| ------- | ------ | ------ | ----------- |
| `t`     | float  | °C     | no          |
| `h`     | float  | %HR    | no          |
| `mq_a0` | entero | ADC 0–4095 | no      |
| `mq_do` | 0 / 1  | umbral | no          |

Campos ausentes se ignoran. Las líneas que no son JSON válido se muestran en el
registro de la app como texto plano (útil para mensajes de arranque del firmware).

## 2. Configuración (App → ESP32)

```json
{"cmd":"config","dht22_pin":2,"mq_a0_pin":34,"mq_do_pin":25,"interval_ms":5000}
```

El firmware debe aplicar los pines y el intervalo y responder con una línea JSON:

```json
{"ok":true,"cmd":"config"}
```

## 3. Reglas

- El ESP32 no envía datos hasta recibir `{"cmd":"start"}` (pendiente, v0.2).
- Un `interval_ms` menor a 2000 no es recomendable: el DHT22 no refresca más rápido
  que ~2 s y el calentamiento del MQ distorsiona la medida.
- La app no escribe configuración en flash del ESP32; eso corresponde al firmware.
