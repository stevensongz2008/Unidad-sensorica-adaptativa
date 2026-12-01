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
