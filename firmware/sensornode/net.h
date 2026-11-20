// Wi-Fi STA + envío HTTP de muestras al servidor, en una tarea aparte.
#pragma once
#include <Arduino.h>

#include "settings.h"
#include "sensors.h"

namespace net {

void begin(const Settings &s);

// Aplica credenciales/URL sin bloquear el loop.
void apply(const Settings &s);

// Encola una muestra para POST /api/readings (no bloquea).
void enqueueSample(const SensorSample &m, uint32_t seq, uint32_t uptime_s, const Settings &s);

bool isConnected();
String ip();
int rssi();
uint32_t posts();
uint32_t fails();

}  // namespace net
