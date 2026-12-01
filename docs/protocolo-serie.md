# Protocolo serie ESP32 ⇄ App

Enlaces soportados por el firmware v0.2:

- **USB serie** a 115200 8N1, una línea JSON por mensaje.
- **Bluetooth LE** (servicio NUS), notificaciones JSON troceadas + comandos por escritura.
- **Wi-Fi STA** (HTTP): cada muestra se publica en `{server_url}/api/readings`.

Formato: **JSON en una línea**, terminada en `\n`. El firmware tolera `\r\n`. Hay dos
buffers y no son el mismo:

| Buffer | Tamaño | Efecto al desbordar |
| ------ | ------ | ------------------- |
| Salida (`out_buf` en `protocol.cpp`) | **768 B** | la línea se **descarta entera** (no se trunca) |
| Entrada de comandos (`protocol.h`) | **640 B** | los bytes sobrantes se pierden |

Firmware de referencia: `firmware/sensornode` (`FW_VERSION` = `0.2.0`, partición
`huge_app`). Última revisión de este documento: **2026-12-01**.

---

## 1. Muestra (ESP32 → App)

```json
{"t":24.7,"h":58.2,"mq_a0":1380,"mq_do":1,"mq_mv":1112,"mq_rs":18970,"dht_ok":true,"sensors":{"dht22":{"t":24.7,"h":58.2},"mq2":{"a0":1380,"do":1,"mv":1112,"rs":18970}},"seq":42,"up":210}
```

| Campo    | Tipo            | Unidad        | Notas |
| -------- | --------------- | ------------- | ----- |
| `t`      | float \| null   | °C            | `null` si el DHT22 falló |
| `h`      | float \| null   | %HR           | `null` si el DHT22 falló |
| `dht_ok` | bool            | —             | `false` = lectura inválida (no se inventan ceros) |
| `mq_a0`  | entero          | cuentas ADC   | promedio de 16 lecturas (0–4095) |
| `mq_mv`  | entero          | mV            | `analogReadMilliVolts` (calibración del core) |
| `mq_do`  | 0 / 1 \| null   | —             | salida del comparador; `null` si el MQ no tiene DO cableado |
| `mq_rs`  | entero \| null  | Ω             | `Rs = (Vcc − Vout)/Vout · RL`; `null` si el cálculo no es válido |
| `sensors`| objeto          | —             | lecturas por tipo compilado (ver abajo) |
| `seq`    | entero          | —             | contador de muestras desde el arranque |
| `up`     | entero          | s             | tiempo encendido |

### 1.1 Objeto `sensors` (aditivo)

`sensors` está indexado por **tipo de sensor** y lleva una entrada por cada fila de
`GEN_SENSOR_TABLE` (sección 3). Claves exactas por driver:

| Driver          | Claves        | Unidad                    |
| --------------- | ------------- | ------------------------- |
| `dht11`, `dht22`| `t`, `h`      | °C, %HR                   |
| `mq1` … `mq135` | `a0`, `do`, `mv`, `rs` | cuentas ADC, 0/1, mV, Ω |
| `bmp280`        | `t`, `p`      | °C, hPa                   |
| `ldr`           | `raw`, `percent` | cuentas ADC, % 0–100   |
| `soil`          | `raw`, `percent` | cuentas ADC, % 0–100   |
| `pir`           | `motion`      | 0 / 1                     |

Los campos legacy de la tabla anterior (`t`, `h`, `mq_a0`, `mq_do`, `mq_mv`, `mq_rs`,
`dht_ok`) **siguen emitiéndose** para no romper `container/app.py` ni `web/app.js`; se
retiran en v0.4. La app ignora los campos que no conoce, así que `sensors` se puede
añadir sin romper clientes antiguos.

### 1.2 Regla de honestidad

Un fallo de lectura produce **`null` explícito, nunca `0`**. Un `0` es un dato medido,
no una ausencia:

- DHT22 sin respuesta → `"t":null,"h":null,"dht_ok":false`.
- Sin canal de clima compilado → `"t":null,"h":null,"dht_ok":null` (no hubo lectura, ni
  buena ni mala).
- MQ sin ADC válido → `"a0":null,"rs":null`.
- MQ cableado solo en A0 (sin DO) → `"mq_do":null` y `"do":null` en `sensors`; no se
  inventa un comparador en reposo.
- `"pir":{"motion":0}` significa **reposo medido**; si el PIR no responde, la clave va
  como `null`.

### 1.3 Línea con cuatro sensores

Ejemplo real de una tabla `dht22` + `mq2` + `bmp280` + `ldr` (≈250 B, muy por debajo
del límite de 768 B):

```json
{"t":24.7,"h":58.2,"dht_ok":true,"mq_a0":1380,"mq_do":1,"mq_mv":1112,"mq_rs":18970,"sensors":{"dht22":{"t":24.7,"h":58.2},"mq2":{"a0":1380,"do":1,"mv":1112,"rs":18970},"bmp280":{"t":24.9,"p":1013.2},"ldr":{"raw":2048,"percent":50.0}},"seq":42,"up":210}
```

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
 "caps":["dht22","mq2"],"max_sensors":2,
 "wifi":{"enabled":true,"ssid":"SENA","connected":true,"ip":"192.168.1.80","rssi":-61,
         "url":"http://192.168.1.174:8080","posts":120,"fails":0},
 "ble":{"enabled":true,"name":"SensorNode-RS","clients":0},
 "seq":42,"up":210,"heap":190000}
```

`caps` y `max_sensors` **se derivan de la tabla generada**
(`firmware/sensornode/generated_config.h`), no de macros fijas: `caps` enumera los
`type` presentes en `GEN_SENSOR_TABLE` y `max_sensors` es el número real de entradas
compiladas. Con la tabla del ejemplo de la sección 3 (`dht22` + `mq2`), `caps` es
`["dht22","mq2"]` y `max_sensors` es `2`; si la tabla trae cuatro sensores,
`max_sensors` es `4`. Cambiar de tipo exige recompilar y flashear; los pines y el
intervalo se aplican en caliente con `config` (sección 3.5).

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
 "caps":["dht22","mq2"],"max_sensors":2,
 "wifi":{"enabled":true,"ssid":"SENA","connected":false,"ip":"","rssi":0,
         "url":"http://192.168.1.174:8080","posts":0,"fails":0},
 "ble":{"enabled":true,"name":"SensorNode-RS","clients":0}}
```

`boot` repite el contrato de `status`: `caps` y `max_sensors` salen de la tabla
compilada, de modo que con dos entradas en `GEN_SENSOR_TABLE` el mensaje lleva
`"caps":["dht22","mq2"],"max_sensors":2`. Tras un `reboot` los pines y el intervalo
pueden diferir de los de la sesión anterior: el cliente debe releerlos de `boot`.

---

## 3. `generated_config.h` y límites

La app reescribe `firmware/sensornode/generated_config.h` cuando cambian los sensores o
los pines (con debounce) y al compilar. **Es un artefacto generado: no se edita a mano.**

```cpp
// Generado por SensorNode RS. No editar a mano.
#pragma once
#include <stdint.h>

#define GEN_PIN_NONE 0xFF
#define GEN_SENSOR_COUNT 2

struct GenSensorCfg { const char *type; uint8_t a, b, c; };
static const GenSensorCfg GEN_SENSOR_TABLE[GEN_SENSOR_COUNT] = {
  {"dht22",  4, GEN_PIN_NONE, GEN_PIN_NONE},
  {"mq2",   34,           25, GEN_PIN_NONE},
};

// Compatibilidad v0.2 (se retiran en v0.4)
#define GEN_CLIMATE_ENABLED 1
#define GEN_CLIMATE_TYPE "dht22"
#define GEN_CLIMATE_PIN 4
#define GEN_GAS_ENABLED 1
#define GEN_GAS_TYPE "mq2"
#define GEN_GAS_A0 34
#define GEN_GAS_DO 25
```

### 3.1 Mapeo de `a`, `b`, `c`

| Driver            | `a`                    | `b`   | `c`   |
| ----------------- | ---------------------- | ----- | ----- |
| `dht11`, `dht22`  | DATA                   | —     | —     |
| `mq1` … `mq135`   | A0 (ADC1, GPIO32–39)   | DO    | —     |
| `bmp280`          | SDA                    | SCL   | —     |
| `ldr`, `soil`     | entrada analógica      | —     | —     |
| `pir`             | entrada digital        | —     | —     |

`GEN_PIN_NONE` (`0xFF`) marca un pin que ese sensor no usa.

### 3.2 Tabla vacía

Con 0 sensores, `GEN_SENSOR_COUNT` vale `0` y la tabla se emite igualmente con **un
elemento nulo** para que la inicialización sea válida en C++. Nadie lo recorre: los
bucles de muestreo y de `caps` usan `GEN_SENSOR_COUNT`.

### 3.3 Macros de compatibilidad

`GEN_CLIMATE_*` y `GEN_GAS_*` existen **siempre**, incluso con 0 sensores, porque
`settings.h` las usa en sus valores por defecto. Se retiran en v0.4; hasta entonces
reflejan el primer clima y el primer gas de la tabla (o `*_ENABLED 0` si no hay).

### 3.4 Límites

- **8 sensores** como máximo (`GEN_MAX_SENSORS` en `sensors.h`). Si la tabla generada lo
  excede, la compilación **falla con `#error`**. El mismo tope está en `MAX_SENSORS = 8`
  de `app/src/config.rs`.
- **768 B** por línea de salida (`out_buf[768]`). Si la muestra no cabe, se descarta
  entera; no hay truncado ni recorte de campos.
- **640 B** de entrada para el comando acumulado.

### 3.5 Pines en caliente y espejo

`Settings.dht_pin`, `Settings.mq_a0_pin` y `Settings.mq_do_pin` —los que llegan por
`config`— mandan sobre el **primer** clima y el **primer** gas de la tabla; el resto de
entradas usa los pines congelados en `GEN_SENSOR_TABLE`. El override solo se aplica si
la fila tiene pin: una fila con `GEN_PIN_NONE` está sin cablear y no se revive con los
valores por defecto. En la app, `SensorWiring` guarda `kind`, `data`, `digital`, `sda` y
`scl`, y los tres pines globales (`dht22_pin`, `mq_a0_pin`, `mq_do_pin`) son un **espejo
derivado** del primer clima y primer gas (`mirror_globals`), no una fuente independiente.

Como `GEN_PIN_NONE` significa «no cableado», `settings::validate` solo comprueba los
pines de los canales realmente conectados: un nodo sin clima o sin gas **no** rechaza
`wifi` ni `ble` por un `dht22_pin` de `255`.

Consecuencia práctica: **cambiar tipos exige recompilar y flashear**, mientras que los
pines y el intervalo se aplican **en caliente** con `config`. Cambiar un pin del segundo
sensor de la tabla no modifica el espejo global.

### 3.6 Un solo bus I2C

El firmware abre un único bus `Wire`. Dos pares SDA/SCL distintos en la misma tabla
reasignan los pines al inicializar el segundo sensor y el primero deja de responder:
todos los I2C comparten par.

---

## 4. Códigos de error

| `error`                    | Causa |
| -------------------------- | ----- |
| `parse`                    | JSON inválido (el valor de `error` incluye el detalle de ArduinoJson) |
| `missing_cmd`              | objeto sin campo `cmd` |
| `unknown_cmd`              | comando no reconocido |
| `wifi_ssid_required`       | Wi-Fi activado sin SSID |
| `wifi_ssid_too_long`       | SSID > 32 caracteres |
| `wifi_pass_too_long`       | contraseña > 64 caracteres |
| `server_url_too_long`      | URL > 120 caracteres |
| `server_url_must_be_http`   | la URL no empieza por `http://` |
| `ble_name_invalid`          | nombre BLE vacío o > 20 caracteres |
| `interval_ms_out_of_range` | fuera de 2000–600000 |
| `mq_a0_pin_not_adc1`       | pin fuera de GPIO32–39 |
| `pins_overlap`             | DHT22 y MQ A0 en el mismo pin |
| `mq_do_pin_invalid`        | pin repetido o > 39 |
| `dht_pin_invalid`          | pin > 39 || `rl_ohm_out_of_range`      | RL fuera de 100 Ω–1 MΩ |
| `vcc_mv_out_of_range`      | Vcc fuera de 3–12 V |

Un `config` rechazado **no** modifica nada: la configuración anterior sigue activa.

---

## 5. Cableado y advertencias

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

## 6. Bluetooth LE (NUS)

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

## 7. Wi-Fi y API HTTP

Si `wifi_enabled` y hay SSID, el firmware conecta en modo STA y publica cada muestra:

```http
POST {server_url}/api/readings
Content-Type: application/json
X-SensorNode: 1

{"t":24.7,"h":58.2,"mq_a0":1380,"mq_do":1,"mq_mv":1112,"mq_rs":18970,"dht_ok":true,
 "sensors":{"dht22":{"t":24.7,"h":58.2},"mq2":{"a0":1380,"do":1,"mv":1112,"rs":18970}},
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

### 7.1 Alcance real de la ingesta

El objeto `sensors` **no se persiste**. El esquema SQLite de `container/app.py` es fijo
(`temp`, `hum`, `gas`, `ts`) y no tiene tabla ni columna para el inventario:

- Una muestra que **solo** trae `sensors` se acepta (pasa la validación de «al menos un
  campo conocido»), pero la fila se inserta con `temp`/`hum`/`gas` en `NULL`.
- Una muestra que solo trae `sensors` **no alimenta ningún gráfico**: la web sigue
  mostrando únicamente temperatura, humedad y gas.
- Los tipos distintos de DHT y MQ (BMP280, LDR, suelo, PIR) se emiten por el cable y se
  pueden ver en crudo, pero **no hay ingesta, almacenamiento ni visualización** para
  ellos. No prometas lo contrario desde la UI ni desde la documentación.

El contrato completo del servidor (ingesta, consulta, CORS y despliegue) está en
[`web/README.md`](../web/README.md) y [`container/README.md`](../container/README.md).

---

## 8. Estado de verificación

El firmware **compila** con `esp32:esp32:esp32:PartitionScheme=huge_app`, pero **nunca se
ha flasheado ni probado en un ESP32 real**. Todo lo descrito aquí es el contrato
implementado en el código, no un comportamiento observado en hardware: los pines, los
tiempos del DHT, la calibración del ADC y el comportamiento del bus I2C están sin
verificar físicamente.

Los binarios versionados en `firmware/releases/` son un artefacto aparte: editar
`firmware/sensornode/` no los regenera.
