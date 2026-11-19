# Protocolo serie ESP32 ⇄ App

Enlace: USB serie a **115200 8N1**. Una línea por mensaje, terminada en `\n`.
Formato: **JSON en una línea**. El firmware tolera `\r\n` y descarta líneas de más
de 384 bytes.

Firmware de referencia: `firmware/sensornode` (v0.1.0).

---

## 1. Muestra (ESP32 → App)

```json
{"t":24.7,"h":58.2,"mq_a0":1380,"mq_do":1,"mq_mv":1112,"mq_rs":18970,"dht_ok":true,"seq":42,"up":210}
```

| Campo    | Tipo            | Unidad        | Notas |
| -------- | --------------- | ------------- | ----- |
| `t`      | float \| null   | °C            | `null` si el DHT22 falló |
| `h`      | float \| null   | %HR           | `null` si el DHT22 falló |
| `dht_ok` | bool            | —             | `false` = lectura inválida (no se inventan ceros) |
| `mq_a0`  | entero          | cuentas ADC   | promedio de 16 lecturas (0–4095) |
| `mq_mv`  | entero          | mV            | `analogReadMilliVolts` (calibración del core) |
| `mq_do`  | 0 / 1           | —             | salida del comparador del módulo |
| `mq_rs`  | entero \| null  | Ω             | `Rs = (Vcc − Vout)/Vout · RL`; `null` si el cálculo no es válido |
| `seq`    | entero          | —             | contador de muestras desde el arranque |
| `up`     | entero          | s             | tiempo encendido |

La app ignora los campos que no conoce, así que se pueden añadir sin romper nada.

**No se envía `ppm`.** La conversión ppm exige curva del modelo concreto de MQ
(MQ-2, MQ-135, MQ-7…) y su R0 calibrado en aire limpio; el modelo aún no está
confirmado. Se entrega Rs, que es la magnitud sin interpretar.

---

## 2. Comandos (App → ESP32)

Todas las respuestas son un objeto JSON de una línea.

### 2.1 `config`

Aplica y **persiste en NVS**. Todos los campos son opcionales: lo que se omite se
mantiene.

```json
{"cmd":"config","dht22_pin":2,"mq_a0_pin":34,"mq_do_pin":25,"interval_ms":5000,"rl_ohm":10000,"vcc_mv":5000}
```

| Campo         | Rango válido        | Regla |
| ------------- | ------------------- | ----- |
| `dht22_pin`   | 0–39                | no puede coincidir con los otros |
| `mq_a0_pin`   | 32–39               | solo ADC1 (ADC2 choca con Wi-Fi) |
| `mq_do_pin`   | 0–39                | distinto de los anteriores |
| `interval_ms` | 2000–600000         | el DHT22 no refresca más rápido de 2 s |
| `rl_ohm`      | 100–1000000         | resistencia de carga del módulo (Ω) |
| `vcc_mv`      | 3000–12000          | alimentación del módulo (mV) |

Respuesta: `{"ok":true,"cmd":"config"}` o `{"ok":false,"cmd":"config","error":"<código>"}`.

### 2.2 `start` / `stop`

```json
{"cmd":"stop"}
```

Detiene o reanuda el envío de muestras sin perder la configuración. El estado no se
persiste: tras un reinicio la unidad vuelve a transmitir.

Respuesta: `{"ok":true,"cmd":"stop"}`.

### 2.3 `status`

```json
{"cmd":"status"}
```

Respuesta:

```json
{"ok":true,"cmd":"status","fw":"0.1.0","streaming":true,"interval_ms":5000,"rl_ohm":10000,
 "vcc_mv":5000,"dht22_pin":2,"mq_a0_pin":34,"mq_do_pin":25,"seq":42,"up":210,"heap":281144}
```

### 2.4 `ping`, `defaults`, `reboot`

- `{"cmd":"ping"}` → `{"ok":true,"cmd":"ping"}`
- `{"cmd":"defaults"}` → restaura la configuración de fábrica (pines del README,
  5000 ms, RL 10 kΩ, Vcc 5 V) y la guarda.
- `{"cmd":"reboot"}` → confirma y reinicia el ESP32.

### 2.5 Arranque

Al iniciar, el firmware emite:

```json
{"boot":"ok","fw":"0.1.0","interval_ms":5000,"rl_ohm":10000,"vcc_mv":5000,
 "dht22_pin":2,"mq_a0_pin":34,"mq_do_pin":25}
```

---

## 3. Códigos de error

| `error`                    | Causa |
| -------------------------- | ----- |
| `parse`                    | JSON inválido (el valor de `error` incluye el detalle de ArduinoJson) |
| `missing_cmd`              | objeto sin campo `cmd` |
| `unknown_cmd`              | comando no reconocido |
| `interval_ms_out_of_range` | fuera de 2000–600000 |
| `mq_a0_pin_not_adc1`       | pin fuera de GPIO32–39 |
| `pins_overlap`             | DHT22 y MQ A0 en el mismo pin |
| `mq_do_pin_invalid`        | pin repetido o > 39 |
| `dht_pin_invalid`          | pin > 39 |
| `rl_ohm_out_of_range`      | RL fuera de 100 Ω–1 MΩ |
| `vcc_mv_out_of_range`      | Vcc fuera de 3–12 V |

Un `config` rechazado **no** modifica nada: la configuración anterior sigue activa.

---

## 4. Cableado y advertencias

- **DHT22**: VCC 3V3, GND, DATA al GPIO configurado, pull-up de **4.7 kΩ a 3V3
  obligatorio**. El GPIO2 del DevKit V1 lleva el LED integrado: funciona, pero si
  hay problemas de lectura, mover a GPIO4 desde la app (Configuración → GPIO).
- **MQ**: el módulo suele pedir **5 V**. La salida A0 llega a ~5 V y el ESP32 no
  admite más de 3,3 V en el ADC: hace falta un **divisor de tensión** (p. ej.
  10 kΩ + 20 kΩ) y ajustar `vcc_mv`. Sin divisor se daña el pin.
- **DO**: el comparador del módulo ya entrega 0–3,3 V cuando el módulo está a 5 V
  en la mayoría de las placas; verificar con multímetro antes de conectar.
- **Burn-in**: los MQ necesitan 24–48 h encendidos antes de que Rs sea estable.
  Las primeras lecturas no sirven para calibrar.
- **GPIO34 es solo entrada** y no tiene pull-up interno: es correcto para A0.
- **Con divisor de tensión**, `mq_rs` deja de ser interpretable tal cual: el
  firmware aplica `Rs = (Vcc − Vout)/Vout · RL` con el Vout que ve el ADC. Mientras
  haya divisor, usar `mq_a0` / `mq_mv` y calibrar en el servidor. `mq_rs` solo es
  correcto si el módulo se alimenta a 3,3 V sin divisor.
