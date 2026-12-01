# Diseño: firmware multi-sensor real (v0.3)

> Estado: **propuesta aprobada para implementación**. Autor: elite-architect (Elite-X 2.0).
> Fecha: 2026-12-01. Fuente de verdad del contrato: este documento + `docs/protocolo-serie.md`.

## 1. Problema

La app permite declarar 16 tipos de sensor (`app/src/sensors.rs:83-100`) y editar GPIO,
pero el firmware solo lee **un canal de clima** (DHT11/DHT22) y **uno de gas** (MQ-x):
`sensors.h:7-15`, `sensornode.ino:4-7`. Todo lo demás aparece como «Requiere firmware»
(`sensors.rs:168-190`) y en la card Firmware como «Sin compilar». La función de
«agregar sensores» no tiene efecto real en el dispositivo.

Además los pines son globales (`config.rs:65-67`, espejo en `settings.h:27-29`), así que
no se puede cablear un segundo sensor en otro GPIO.

## 2. Objetivo y criterios de aceptación

Objetivo: que el inventario de la app **se compile de verdad** en el ESP32 hasta 8
sensores simultáneos, con su pin por sensor, y que una lectura los entregue todos sin
inventar ceros.

Criterios de aceptación (verificables):

1. `cargo test -p sensornode-rs` verde con ≥5 tests nuevos:
   `config_v0_2_sin_wiring_migra_los_pines_globales`,
   `wiring_pisa_los_globales_al_guardar`, `pin_repetido_es_error`,
   `adc_fuera_de_32_39_es_error`, `tabla_generada_con_dos_sensores`,
   `cero_sensores_genera_tabla_vacia_valida`.
2. `firmware::validate` rechaza pin repetido, ADC fuera de 32–39, GPIO 6–11 y GPIO 12;
   **avisa** (no bloquea) en 0/2/15.
3. `generated_config.h` contiene siempre `GEN_SENSOR_TABLE` y `GEN_SENSOR_COUNT`; con
   inventario vacío: `GEN_SENSOR_COUNT 0` y `GEN_CLIMATE_ENABLED 0`.
4. `arduino-cli compile` con el FQBN de `firmware.rs:18` sigue compilando tras **cada**
   fase de firmware (evidencia = log pegado; no hay hardware).
5. Con BMP280+LDR añadidos, la cabecera los incluye y dejan de mostrarse como
   «Requiere firmware» **en el mismo commit que el driver compila**.
6. Una línea de muestra con 4 drivers parsea en `serde_json` con `serial.rs` sin error y
   conserva `t`/`h`/`mq_a0`.
7. Sin hardware ⇒ ninguna afirmación de funcionamiento en el ESP32 (`/dev/ttyUSB*` vacío).

## 3. Modelo de datos (app)

```rust
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SensorWiring {
    pub kind: SensorKind,
    pub data: Option<u8>,    // DATA del DHT, A0 del MQ, entrada analógica/digital
    pub digital: Option<u8>, // DO del MQ, salida del PIR
    pub sda: Option<u8>,     // I2C
    pub scl: Option<u8>,     // I2C
}
```

- `Config.wiring: Vec<SensorWiring>` con `#[serde(default)]`.
- Los tres campos globales (`dht22_pin`, `mq_a0_pin`, `mq_do_pin`) **se conservan
  serializados como espejo derivado** del `pin_owner` de cada canal. Motivo: un `Config`
  v0.2 no tiene `#[serde(default)]` en esas líneas (`config.rs:65-67`) y fallaría al
  deserializar si desaparecen ⇒ rompe el *downgrade*.
- Migración en `sanitize()`: si `wiring` viene vacío se siembra desde los globales
  (DHT→`data`, MQ→`data`+`digital`, BMP280→21/22) y se completa para todo el inventario.
- `sensor_pins()` (`config.rs:210-219`) pasa a leer `wiring` en vez de los globales.

**Validación de pines** (`firmware::validate` + `settings::validate`):

| Regla | Motivo |
| --- | --- |
| Pin repetido entre sensores | cortocircuito lógico de canales |
| ADC fuera de GPIO32–39 | ADC1 es el único usable con Wi-Fi (`settings.h:55-56`) |
| GPIO 6–11 | flash SPI interna |
| GPIO 12 | strapping de tensión de flash |
| GPIO 0/2/15 | strapping: **aviso**, no bloqueo |

**Límite `MAX_SENSORS = 8`**: son los 8 canales de ADC1 y además el presupuesto de línea
lo permite (8 × ~45–60 B + ~150 B legacy ≈ 510–630 B < 768 B de `protocol.cpp:12`).

## 4. `generated_config.h`

```cpp
#define GEN_PIN_NONE 0xFF
#define GEN_SENSOR_COUNT 3

struct GenSensorCfg { const char *type; uint8_t a, b, c; };
static const GenSensorCfg GEN_SENSOR_TABLE[GEN_SENSOR_COUNT] = {
  {"dht22",  4, 0xFF, 0xFF},
  {"mq2",   34,   25, 0xFF},
  {"bmp280",21,   22, 0xFF},
};
```

- `a`/`b`/`c` según el driver: DHT→`a`=DATA; MQ→`a`=A0, `b`=DO; BMP280→`a`=SDA,
  `b`=SCL; LDR/suelo→`a`=entrada analógica; PIR→`a`=entrada digital.
- Con 0 sensores el array se declara de longitud 1 (`{{nullptr, 0xFF, 0xFF, 0xFF}}`)
  porque un array vacío no es C++ estándar, y `GEN_SENSOR_COUNT` queda en 0.
- `#if GEN_SENSOR_COUNT > GEN_MAX_SENSORS` → `#error`.
- Las macros `GEN_CLIMATE_*`/`GEN_GAS_*` **se mantienen derivadas** durante v0.3 porque
  las consumen `settings.h:11-13` y `protocol.cpp:56-63`; se retiran en v0.4.

## 5. Contrato JSON (aditivo)

Se mantienen los campos legacy y se añade un objeto `sensors` indexado por
`protocol_type()` (`sensors.rs`): `dht11/dht22`, `mq1..mq135`, `bmp280`, `ldr`, `soil`,
`pir`.

```json
{"t":24.5,"h":60.1,"mq_a0":1234,"mq_do":0,"mq_mv":812,"mq_rs":51234,"dht_ok":true,
 "sensors":{
   "dht22":{"t":24.5,"h":60.1},
   "mq2":{"a0":1234,"do":0,"mv":812,"rs":51234},
   "bmp280":{"t":23.9,"p":1013.2},
   "ldr":{"raw":2048,"percent":50.0},
   "soil":{"raw":1700,"percent":41.5},
   "pir":{"motion":0}
 },
 "seq":42,"up":210}
```

- **Regla de honestidad**: lectura fallida ⇒ `null` explícito, nunca `0`
  (misma regla que `protocol.cpp:85-113`).
- `serializeJson` ya devuelve 0 si no cabe (`protocol.cpp:40-41`): añadir log de error y
  un test de tamaño con 8 sensores.
- Los **4 sitios** del contrato: `firmware/sensornode/protocol.cpp`,
  `app/src/serial.rs`, `container/app.py::normalize`, `web/app.js`. La web ignora el
  objeto nuevo (`app.js:227-231` `continue`), pero hay que verificarlo.

## 6. Firmware: arquitectura

- Tabla estática de drivers (`begin` / `read` / `toJson`) en `sensors.cpp`, sin heap por
  sensor y sin dependencias nuevas.
- **BMP280 sin librería externa**: driver I2C mínimo (~120 líneas) con
  `Wire.begin(sda, scl)`, lectura de `0xFA..0xFC` (presión) y calibración de fábrica.
  Motivo: `sensors.cpp:3` incluye `<DHT.h>`, que **no está vendorizado** en el repo; cada
  dependencia nueva es un punto ciego que la card Firmware no puede resolver
  (`firmware.rs:236-245` solo lanza `arduino-cli compile`).
- Muestreo **no bloqueante**: una máquina de estados que lee un canal por iteración; el
  `readMq` actual bloquea 16 × 2 ms por canal (`sensors.cpp:82-86`) y con 8 sensores
  congelaría el loop.
- I2C compartido: si dos sensores declaran el mismo par SDA/SCL, se inicializa una vez.
- NVS: los **pines** se pueden cambiar en caliente con `config`; los **tipos** exigen
  recompilar (`docs/protocolo-serie.md:95-98`).

## 7. Fases (orden estricto, un archivo por agente)

| # | Fase | Archivos | Lado |
| --- | --- | --- | --- |
| 1 | Modelo + migración + validación | `app/src/config.rs` | backend |
| 2 | Cabecera con tabla (mantiene `GEN_*`) | `app/src/firmware.rs` | backend |
| 3 | Tabla de drivers + BMP280 I2C | `firmware/sensornode/{sensors.h,sensors.cpp}` | backend |
| 4 | Emisión `sensors{}` + `caps` | `firmware/sensornode/{protocol.cpp,sensornode.ino}` | backend |
| 5 | Parseo aditivo | `app/src/serial.rs` | backend |
| 6 | Ingesta tolerante (sin esquema) | `container/app.py` | backend |
| 7 | UI: pines por sensor, estados, «Sin compilar» real | `app/src/main.rs`, `app/src/sensors.rs` | frontend |
| 8 | Doc del contrato | `docs/protocolo-serie.md` | docs |

Las fases 1–6 son backend y solo pueden ir en paralelo **entre archivos distintos**; la 7
espera a 1, 2 y 5. La 8 va al final.

## 8. Riesgos

| Riesgo | Prob. | Impacto | Mitigación |
| --- | --- | --- | --- |
| Romper `config.json` v0.2 | Media | Alta | mantener los 3 globales + tests de ida y vuelta |
| Desbordar `out_buf` (768 B) | Media | Alta | cap de 8 + log cuando `serializeJson` devuelve 0 |
| Bloquear el loop con 8 canales | Alta | Media | máquina de estados, 1 canal por iteración |
| Librería externa no resoluble | Media | Alta | cero dependencias nuevas; I2C propio |
| `Support::Active` adelantado = promesa falsa | Media | Alta | cambiar el enum en el commit que compila |
| NVS con claves nuevas | Baja | Media | solo pines en caliente |

**Reversión**: `wiring` con `#[serde(default)]` lo ignora v0.2 y los globales siguen
siendo la fuente. Retirar `GEN_CLIMATE_*`/`GEN_GAS_*` será un commit aparte. No hay
cambio de esquema SQLite ⇒ no hay migración que deshacer.

## 9. Fuera de alcance

- Persistir el objeto `sensors` en SQLite y graficarlo en la web: exige migración de
  `init_db` (`app.py:71-98`) y el esquema no tiene migraciones.
- ADC2, alimentar el suelo por GPIO, más de un sensor del mismo tipo.
- Cualquier afirmación de funcionamiento en hardware: el firmware sigue sin flashearse.
