#include "settings.h"

#include <Preferences.h>

namespace settings {

static Preferences prefs;
static const char *NS = "sensornode";

const char *validate(const Settings &s) {
  if (s.interval_ms < MIN_INTERVAL_MS || s.interval_ms > MAX_INTERVAL_MS)
    return "interval_ms_out_of_range";
  if (s.dht_pin > 39)
    return "dht_pin_invalid";
  if (!adcPinOk(s.mq_a0_pin))
    return "mq_a0_pin_not_adc1";
  if (s.mq_do_pin > 39 || s.mq_do_pin == s.mq_a0_pin || s.mq_do_pin == s.dht_pin)
    return "mq_do_pin_invalid";
  if (s.dht_pin == s.mq_a0_pin)
    return "pins_overlap";
  // Valores fuera de rango no son un error permanente: se acotan y se avisa
  // aguas arriba, pero nunca se guardan valores absurdos.
  if (s.rl_ohm < 100 || s.rl_ohm > 1000000)
    return "rl_ohm_out_of_range";
  if (s.vcc_mv < 3000 || s.vcc_mv > 12000)
    return "vcc_mv_out_of_range";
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
  prefs.end();
  return true;
}

}  // namespace settings
