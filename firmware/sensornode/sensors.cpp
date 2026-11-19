#include "sensors.h"

#include <DHT.h>

namespace sensors {

// El DHT22 exige al menos 2 s entre lecturas. El margen se deja por debajo de
// 2000 ms a propósito: con interval_ms = 2000 el jitter del loop ya supera el
// mínimo y así no se pierde una muestra de cada dos (la librería devuelve el
// último valor cacheado si se lee antes de 2 s).
static const uint32_t DHT_MIN_GAP_MS = 1950;
// Promedio de lecturas del ADC para reducir ruido del MQ (sin bloquear el loop).
static const uint8_t MQ_OVERSAMPLE = 16;

static DHT *dht = nullptr;
static uint8_t dht_pin = 0xFF;
static uint8_t mq_a0_pin = 0xFF;
static uint8_t mq_do_pin = 0xFF;
static uint32_t last_dht_ms = 0;

static void buildDht(uint8_t pin) {
  delete dht;
  dht = new DHT(pin, DHT22);
  dht->begin();
  dht_pin = pin;
  last_dht_ms = 0;
}

void begin(const Settings &s) {
  buildDht(s.dht_pin);
  pinMode(s.mq_do_pin, INPUT);
  mq_a0_pin = s.mq_a0_pin;
  mq_do_pin = s.mq_do_pin;
  // Atenuación por defecto (11 dB) cubre 0–3,3 V, que es el rango útil del MQ
  // tras el divisor de tensión obligatorio si el módulo se alimenta a 5 V.
}

void reconfigure(const Settings &s) {
  if (s.dht_pin != dht_pin) buildDht(s.dht_pin);
  if (s.mq_do_pin != mq_do_pin) {
    pinMode(s.mq_do_pin, INPUT);
    mq_do_pin = s.mq_do_pin;
  }
  mq_a0_pin = s.mq_a0_pin;
}

static void readMq(const Settings &s, SensorSample &out) {
  uint32_t raw_sum = 0;
  uint32_t mv_sum = 0;
  analogRead(s.mq_a0_pin);  // descarta la primera conversión tras cambiar de canal
  for (uint8_t i = 0; i < MQ_OVERSAMPLE; i++) {
    raw_sum += analogRead(s.mq_a0_pin);
    mv_sum += analogReadMilliVolts(s.mq_a0_pin);
    delay(2);
  }
  out.mq_raw = raw_sum / MQ_OVERSAMPLE;
  out.mq_mv = mv_sum / MQ_OVERSAMPLE;
  out.mq_do = digitalRead(s.mq_do_pin) ? 1 : 0;

  // Rs = (Vcc - Vout) / Vout * RL  — válido solo con Vout > 0 y < Vcc.
  if (out.mq_mv > 10 && out.mq_mv < s.vcc_mv) {
    out.mq_rs = ((float)s.vcc_mv - (float)out.mq_mv) / (float)out.mq_mv * (float)s.rl_ohm;
  }
}

SensorSample read(const Settings &s) {
  SensorSample out;

  uint32_t now = millis();
  if (dht != nullptr && (uint32_t)(now - last_dht_ms) >= DHT_MIN_GAP_MS) {
    last_dht_ms = now;
    bool ok = dht->read(true);
    if (ok) {
      float t = dht->readTemperature(false);
      float h = dht->readHumidity(false);
      if (!isnan(t) && !isnan(h) && h >= 0.0f && h <= 100.0f && t > -60.0f && t < 90.0f) {
        out.t = t;
        out.h = h;
        out.dht_ok = true;
      }
    }
  }

  readMq(s, out);
  return out;
}

}  // namespace sensors
