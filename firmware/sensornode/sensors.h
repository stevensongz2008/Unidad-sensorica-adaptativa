// Lectura de los sensores declarados en generated_config.h.
//
// La tabla GEN_SENSOR_TABLE la escribe la app (Configuración -> Firmware) y fija
// el tipo y los pines de cada canal; aquí solo viven los drivers. Sin heap por
// sensor: un estado de tamaño fijo por canal y como mucho GEN_MAX_SENSORS.
#pragma once
#include <Arduino.h>
#include <ArduinoJson.h>

#include "generated_config.h"
#include "settings.h"

// Tope de canales: los 8 de ADC1 y el presupuesto de la línea JSON (768 B,
// protocol.cpp). Si la cabecera generada ya lo define, manda el suyo.
#ifndef GEN_MAX_SENSORS
#define GEN_MAX_SENSORS 8
#endif

#if GEN_SENSOR_COUNT > GEN_MAX_SENSORS
#error "generated_config.h declara mas sensores que GEN_MAX_SENSORS"
#endif

// Familia de driver. El id de cada driver es el tipo tal como aparece en la
// tabla y a la vez la clave del objeto `sensors` del JSON.
enum class SensorKind : uint8_t {
  Unknown = 0,
  Dht11,
  Dht22,
  Mq,  // mq1..mq135 comparten driver
  Bmp280,
  Ldr,
  Soil,
  Pir,
};

// Una lectura. Solo están definidos los campos del driver aplicable; `ok` dice
// si el dato es utilizable (false => todos sus valores van a null en el JSON).
struct SensorReading {
  const char *type = nullptr;  // tipo de la tabla, tal cual (clave del JSON)
  SensorKind kind = SensorKind::Unknown;
  bool ok = false;
  float t = NAN;            // °C   dht11/dht22/bmp280
  float h = NAN;            // %HR  dht11/dht22
  float p = NAN;            // hPa  bmp280
  uint16_t raw = 0;         // cuentas ADC (0–4095)  mq/ldr/soil
  uint16_t mv = 0;          // mV   mq
  uint8_t digital = 0;      // 0/1  mq (DO) y pir (movimiento)
  bool digital_valid = false;  // false => `do` / `motion` van a null
  float rs = NAN;           // Ω    mq (NAN si no es calculable)
  float percent = NAN;      // %    ldr/soil
};

// Lienzo de una muestra completa.
struct SensorSample {
  // Contrato legacy v0.2: primer clima y primer gas de la tabla. La API
  // (net.cpp -> POST /api/readings) y la web siguen leyendo solo estos campos.
  float t = NAN;          // °C
  float h = NAN;          // %HR
  uint16_t mq_raw = 0;    // cuentas ADC (0–4095)
  uint16_t mq_mv = 0;     // milivoltios calibrados por el core
  uint8_t mq_do = 0;      // salida digital del comparador
  float mq_rs = NAN;      // Ω, NAN si la lectura no permite calcularlo
  bool dht_ok = false;
  bool has_climate = false;  // la tabla declara algún clima (false => t/h a null)
  bool has_gas = false;   // la tabla declara algún MQ (false => mq_* a null)
  bool mq_do_valid = false;  // el MQ tiene DO cableado (false => mq_do a null)

  // Aditivo v0.3: una lectura por sensor aceptado, en orden de tabla.
  uint8_t count = 0;
  SensorReading readings[(GEN_SENSOR_COUNT) > 0 ? (GEN_SENSOR_COUNT) : 1];
};

namespace sensors {

// Resuelve la tabla, avisa por Serial de los tipos desconocidos y aplica los
// pines efectivos. Nunca aborta: un tipo raro solo se ignora.
void begin(const Settings &s);

// Reaplica los pines en caliente. Solo se reinician los canales cuyo pin
// cambió; los tipos exigen recompilar.
void reconfigure(const Settings &s);

// Avanza como mucho UN canal por llamada (ver la explicación en sensors.cpp).
// Devuelve true cuando la vuelta terminó y `out` lleva la muestra completa.
// Con 0 sensores devuelve true de inmediato con una muestra vacía.
bool poll(const Settings &s, SensorSample &out);

// Nº de canales con driver aceptado (caps y max_sensors del protocolo).
uint8_t acceptedCount();
// Tipo del canal aceptado n (0 <= n < acceptedCount()).
const char *acceptedType(uint8_t n);

// Vuelca una lectura a su objeto JSON (lo usa protocol.cpp). Las claves son
// las del contrato: {t,h} {a0,do,mv,rs} {t,p} {raw,percent} {motion}.
void writeJson(const SensorReading &reading, JsonObject &out);

}  // namespace sensors
