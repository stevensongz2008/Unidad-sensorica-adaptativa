// Configuración persistente de la unidad sensorial (NVS).
#pragma once
#include <Arduino.h>

#include "generated_config.h"

#define FW_VERSION "0.2.0"

// Valores por defecto — la app los genera en generated_config.h y los envía
// también en caliente con el comando `config`. Si el canal no está compilado o
// la fila no tiene pin, el macro vale GEN_PIN_NONE (0xFF): significa «no
// cableado» y settings::validate lo ignora en vez de rechazar la configuración.
#define DEF_DHT_PIN GEN_CLIMATE_PIN
#define DEF_MQ_A0_PIN GEN_GAS_A0
#define DEF_MQ_DO_PIN GEN_GAS_DO
#define DEF_INTERVAL_MS 5000
#define DEF_RL_OHM 10000
#define DEF_VCC_MV 5000

// Red: la URL apunta al contenedor del servidor (Raspberry Pi 4).
#define DEF_SERVER_URL "http://192.168.1.174:8080"
#define DEF_BLE_NAME "SensorNode-RS"

// Límites del muestreo.
#define MIN_INTERVAL_MS 2000   // el DHT22 no refresca más rápido
#define MAX_INTERVAL_MS 600000

struct Settings {
  uint8_t dht_pin = DEF_DHT_PIN;
  uint8_t mq_a0_pin = DEF_MQ_A0_PIN;
  uint8_t mq_do_pin = DEF_MQ_DO_PIN;
  uint32_t interval_ms = DEF_INTERVAL_MS;
  uint32_t rl_ohm = DEF_RL_OHM;   // resistencia de carga del módulo MQ
  uint16_t vcc_mv = DEF_VCC_MV;   // alimentación del módulo MQ
  bool streaming = true;          // envía muestras por los enlaces activos

  // Wi-Fi (STA) y telemetría HTTP.
  bool wifi_enabled = false;
  String wifi_ssid;
  String wifi_pass;
  String server_url = DEF_SERVER_URL;

  // Bluetooth LE (servicio NUS).
  bool ble_enabled = true;
  String ble_name = DEF_BLE_NAME;
};

namespace settings {

// Devuelve nullptr si la configuración es válida, o el motivo del rechazo.
const char *validate(const Settings &s);

// true si había valores guardados; si no, deja s con los valores por defecto.
bool load(Settings &s);
bool save(const Settings &s);

// El ADC1 (GPIO32–39) es el único utilizable con Wi-Fi activo y el más lineal.
inline bool adcPinOk(uint8_t pin) { return pin >= 32 && pin <= 39; }

}  // namespace settings
