// Transporte Bluetooth LE: servicio NUS (Nordic UART) para leer y comandar.
//
// El JSON se envía troceado en notificaciones de 20 bytes (MTU mínimo) y se
// termina con '\n'; el cliente debe reensamblar por líneas. Los comandos se
// acumulan hasta '\n' y se drenan desde el loop principal con readLine().
#pragma once
#include <Arduino.h>

#include "settings.h"

namespace ble {

void begin(const Settings &s);
void apply(const Settings &s);

// Envía una línea JSON (sin '\n'; se añade al final) a los clientes suscritos.
void notifyJson(const char *data, size_t len);

// Comando completo recibido por el característico RX (sin '\n').
bool readLine(char *out, size_t len);

bool isEnabled();
uint8_t clientCount();
String name();

}  // namespace ble
