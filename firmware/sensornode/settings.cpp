#include "settings.h"

#include <Preferences.h>

namespace settings {

static Preferences prefs;
static const char *NS = "sensornode";

const char *validate(const Settings &s) {
  if (s.interval_ms < MIN_INTERVAL_MS || s.interval_ms > MAX_INTERVAL_MS)
    return "interval_ms_out_of_range";
  // Solo se validan los pines de los canales que el binario conecta de verdad.
  // Un canal deshabilitado, o una fila sin pin, vale GEN_PIN_NONE (0xFF): es
  // «no cableado», no un GPIO inválido, y no debe tumbar `wifi`/`ble`.
#if GEN_CLIMATE_ENABLED && GEN_CLIMATE_PIN != GEN_PIN_NONE
  if (s.dht_pin > 39)
    return "dht_pin_invalid";
#endif
#if GEN_GAS_ENABLED && GEN_GAS_A0 != GEN_PIN_NONE
  if (!adcPinOk(s.mq_a0_pin))
    return "mq_a0_pin_not_adc1";
#endif
#if GEN_GAS_ENABLED && GEN_GAS_DO != GEN_PIN_NONE
  if (s.mq_do_pin > 39 || s.mq_do_pin == s.mq_a0_pin)
    return "mq_do_pin_invalid";
#endif
#if GEN_CLIMATE_ENABLED && GEN_CLIMATE_PIN != GEN_PIN_NONE && \
    GEN_GAS_ENABLED && GEN_GAS_A0 != GEN_PIN_NONE
  if (s.dht_pin == s.mq_a0_pin)
    return "pins_overlap";
#endif
#if GEN_CLIMATE_ENABLED && GEN_CLIMATE_PIN != GEN_PIN_NONE && \
    GEN_GAS_ENABLED && GEN_GAS_DO != GEN_PIN_NONE
  if (s.mq_do_pin == s.dht_pin)
    return "mq_do_pin_invalid";
#endif
  // Valores fuera de rango no son un error permanente: se acotan y se avisa
  // aguas arriba, pero nunca se guardan valores absurdos.
  if (s.rl_ohm < 100 || s.rl_ohm > 1000000)
    return "rl_ohm_out_of_range";
  if (s.vcc_mv < 3000 || s.vcc_mv > 12000)
    return "vcc_mv_out_of_range";

  // Wi-Fi: se puede configurar la URL sin credenciales (enabled=false), pero no
  // activar Wi-Fi sin SSID. La contraseña puede estar vacía (red abierta).
  if (s.wifi_ssid.length() > 32)
    return "wifi_ssid_too_long";
  if (s.wifi_pass.length() > 64)
    return "wifi_pass_too_long";
  if (s.wifi_enabled && s.wifi_ssid.length() == 0)
    return "wifi_ssid_required";
  if (s.server_url.length() > 120)
    return "server_url_too_long";
  if (s.server_url.length() > 0 && !s.server_url.startsWith("http://"))
    return "server_url_must_be_http";

  // BLE: el nombre se anuncia; debe caber en el paquete de advertising.
  if (s.ble_name.length() == 0 || s.ble_name.length() > 20)
    return "ble_name_invalid";

  return nullptr;
}

bool load(Settings &s) {
  if (!prefs.begin(NS, true)) return false;
  bool ok = prefs.getBool("valid", false);
  if (ok) {
    s.dht_pin = prefs.getUChar("dht", s.dht_pin);
    s.mq_a0_pin = prefs.getUChar("mqa0", s.mq_a0_pin);
    s.mq_do_pin = prefs.getUChar("mqdo", s.mq_do_pin);
    s.interval_ms = prefs.getUInt("itv", s.interval_ms);
    s.rl_ohm = prefs.getUInt("rl", s.rl_ohm);
    s.vcc_mv = prefs.getUShort("vcc", s.vcc_mv);

    s.wifi_enabled = prefs.getBool("wifi_en", s.wifi_enabled);
    s.wifi_ssid = prefs.getString("ssid", s.wifi_ssid);
    s.wifi_pass = prefs.getString("pass", s.wifi_pass);
    s.server_url = prefs.getString("url", s.server_url);

    s.ble_enabled = prefs.getBool("ble_en", s.ble_enabled);
    s.ble_name = prefs.getString("ble_name", s.ble_name);
  }
  prefs.end();
  return ok;
}

bool save(const Settings &s) {
  if (!prefs.begin(NS, false)) return false;
  prefs.putBool("valid", true);
  prefs.putUChar("dht", s.dht_pin);
  prefs.putUChar("mqa0", s.mq_a0_pin);
  prefs.putUChar("mqdo", s.mq_do_pin);
  prefs.putUInt("itv", s.interval_ms);
  prefs.putUInt("rl", s.rl_ohm);
  prefs.putUShort("vcc", s.vcc_mv);

  prefs.putBool("wifi_en", s.wifi_enabled);
  prefs.putString("ssid", s.wifi_ssid);
  prefs.putString("pass", s.wifi_pass);
  prefs.putString("url", s.server_url);

  prefs.putBool("ble_en", s.ble_enabled);
  prefs.putString("ble_name", s.ble_name);

  prefs.end();
  return true;
}

}  // namespace settings
