# Protocolo serie ESP32 ⇄ App

Enlaces soportados por el firmware v0.2:

- **USB serie** a 115200 8N1, una línea JSON por mensaje.
- **Bluetooth LE** (servicio NUS), notificaciones JSON troceadas + comandos por escritura.
- **Wi-Fi STA** (HTTP): cada muestra se publica en `{server_url}/api/readings`.

Formato: **JSON en una línea**, terminada en `\n`. El firmware tolera `\r\n` y descarta
líneas de más de **640 bytes**.

Firmware de referencia: `firmware/sensornode` (v0.2.0, partición `huge_app`).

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

Respuesta (los objetos `wifi` y `ble` son informativos; la contraseña nunca se incluye):

```json
{"ok":true,"cmd":"status","fw":"0.2.0","streaming":true,"interval_ms":5000,"rl_ohm":10000,
 "vcc_mv":5000,"dht22_pin":4,"mq_a0_pin":34,"mq_do_pin":25,
 "wifi":{"enabled":true,"ssid":"SENA","connected":true,"ip":"192.168.1.80","rssi":-61,
         "url":"http://192.168.1.174:8080","posts":120,"fails":0},
 "ble":{"enabled":true,"name":"SensorNode-RS","clients":0},
 "seq":42,"up":210,"heap":190000}
```

### 2.3.1 `wifi`

Configura y persiste la conexión Wi-Fi y la URL del servidor. Se puede enviar por
serie o por BLE. Solo se acepta `http://` (la API va por la LAN; TLS lo pone el túnel).

```json
{"cmd":"wifi","enabled":true,"ssid":"SENA","pass":"••••••••","url":"http://192.168.1.174:8080"}
```

Todos los campos son opcionales: lo omitido se mantiene. `pass` vacío = red abierta.
La respuesta es `{"ok":true,"cmd":"wifi"}`. El ESP32 reconecta sin reiniciar.

### 2.3.2 `ble`

Configura el nombre anunciado y el servicio BLE. Un cambio de nombre reinicia el
stack BLE (el cliente BLE actual se desconecta; el ack sale también por serie).

```json
{"cmd":"ble","enabled":true,"name":"SensorNode-RS"}
```

Respuesta: `{"ok":true,"cmd":"ble"}`. El nombre debe tener 1–20 caracteres.

### 2.4 `ping`, `defaults`, `reboot`

- `{"cmd":"ping"}` → `{"ok":true,"cmd":"ping"}`
- `{"cmd":"defaults"}` → restaura la configuración de fábrica (pines del README,
  5000 ms, RL 10 kΩ, Vcc 5 V) y la guarda.
- `{"cmd":"reboot"}` → confirma y reinicia el ESP32.

### 2.5 Arranque

Al iniciar, el firmware emite:

```json
{"boot":"ok","fw":"0.2.0","interval_ms":5000,"rl_ohm":10000,"vcc_mv":5000,
 "dht22_pin":4,"mq_a0_pin":34,"mq_do_pin":25,
 "wifi":{"enabled":true,"ssid":"SENA","connected":false,"ip":"","rssi":0,
         "url":"http://192.168.1.174:8080","posts":0,"fails":0},
 "ble":{"enabled":true,"name":"SensorNode-RS","clients":0}}
```

---

## 3. Códigos de error

| `error`                    | Causa |
| -------------------------- | ----- |
| `parse`                    | JSON inválido (el valor de `error` incluye el detalle de ArduinoJson) |
| `missing_cmd`              | objeto sin campo `cmd` |
| `unknown_cmd`              | comando no reconocido |
| `wifi_ssid_required`        | Wi-Fi activado sin SSID |
| `wifi_ssid_too_long`        | SSID > 32 caracteres |
| `wifi_pass_too_long`        | contraseña > 64 caracteres |
| `server_url_too_long`       | URL > 120 caracteres |
| `server_url_must_be_http`   | la URL no empieza por `http://` |
| `ble_name_invalid`          | nombre BLE vacío o > 20 caracteres |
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


---

## 5. Bluetooth LE (NUS)

El ESP32 anuncia el **Nordic UART Service**:

| Característica | UUID | Uso |
| -------------- | ---- | --- |
| Servicio | `6e400001-b5a3-f393-e0a9-e50e24dcca9e` | NUS |
| RX (escritura) | `6e400002-b5a3-f393-e0a9-e50e24dcca9e` | Comandos JSON + `\n` |
| TX (notificación) | `6e400003-b5a3-f393-e0a9-e50e24dcca9e` | Muestras/estado |

- El nombre anunciado por defecto es `SensorNode-RS` (configurable con `cmd:"ble"`).
- Cada línea JSON se envía troceada en notificaciones de **20 bytes** y termina con
  una notificación `\n`. El cliente debe concatenar y separar por líneas.
- Los comandos se pueden escribir en trozos de hasta 20 bytes; el firmware los
  acumula en un buffer de 640 bytes y los procesa al recibir `\n`.
- Sin emparejamiento ni cifrado en v0.2: úsalo en un entorno de confianza y no
  expongas el dispositivo a terceros.

## 6. Wi-Fi y API HTTP

Si `wifi_enabled` y hay SSID, el firmware conecta en modo STA y publica cada muestra:

```http
POST {server_url}/api/readings
Content-Type: application/json
X-SensorNode: 1

{"t":24.7,"h":58.2,"mq_a0":1380,"mq_do":1,"mq_mv":1112,"mq_rs":18970,"dht_ok":true,
 "seq":42,"up":210,"src":"wifi","device":"SensorNode-RS"}
```

- La muestra se envía a una **tarea FreeRTOS aparte** (`netTask`): un servidor caído o
  lento no bloquea el muestreo, el BLE ni los comandos.
- Sin marca de tiempo del ESP32 (`ts`): el servidor la asigna al recibir.
- Cola de 8 muestras; si la red está caída se descartan (no se bloquea el loop).
- La URL por defecto es `http://192.168.1.174:8080` (contenedor de la Raspberry Pi 4)
  y se puede cambiar con `cmd:"wifi"`.
- La contraseña Wi-Fi se guarda en NVS y se envía por serie/BLE; nunca se registra en
  la app ni se incluye en `status`.

El contrato completo del servidor (ingesta, consulta, CORS y despliegue) está en
[`web/README.md`](../web/README.md) y [`container/README.md`](../container/README.md).
