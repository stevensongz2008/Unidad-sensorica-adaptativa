// Protocolo serie: una línea JSON por mensaje, en ambos sentidos.
#pragma once
#include <Arduino.h>

#include "sensors.h"
#include "settings.h"

namespace protocol {

// Tamaño de la línea de entrada (comandos). Suficiente para un "config" completo.
constexpr size_t LINE_MAX_BUFFER = 384;

// Lee una línea completa del puerto serie sin bloquear.
// Devuelve true cuando `out` contiene una línea lista (sin '\n').
bool readLine(char *out, size_t len);

void sendBoot(const Settings &s);
void sendSample(const SensorSample &sample, uint32_t seq, uint32_t uptime_s);
void sendStatus(const Settings &s, uint32_t seq, uint32_t uptime_s);
void sendAck(const char *cmd);
void sendError(const char *cmd, const char *code);

}  // namespace protocol
