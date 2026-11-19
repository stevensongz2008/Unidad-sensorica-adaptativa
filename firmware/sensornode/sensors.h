// Lectura de los sensores de la unidad: DHT22 + módulo MQ (A0 analógico, DO digital).
#pragma once
#include <Arduino.h>

#include "settings.h"

struct SensorSample {
  float t = NAN;         // °C
  float h = NAN;         // %HR
  uint16_t mq_raw = 0;   // cuentas ADC (0–4095)
  uint16_t mq_mv = 0;    // milivoltios calibrados por el core
  uint8_t mq_do = 0;     // salida digital del comparador
  float mq_rs = NAN;     // Ω, NAN si la lectura no permite calcularlo
  bool dht_ok = false;
};

namespace sensors {

void begin(const Settings &s);
void reconfigure(const Settings &s);
SensorSample read(const Settings &s);

}  // namespace sensors
