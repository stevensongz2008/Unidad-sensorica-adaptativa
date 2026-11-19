#include "protocol.h"

#include <ArduinoJson.h>

namespace protocol {

static char in_buf[LINE_MAX_BUFFER];
static size_t in_len = 0;

bool readLine(char *out, size_t len) {
  while (Serial.available() > 0) {
    int c = Serial.read();
    if (c < 0) break;
    if (c == '\r') continue;
    if (c == '\n') {
      in_buf[in_len] = '\0';
      if (in_len > 0) {
        strncpy(out, in_buf, len - 1);
        out[len - 1] = '\0';
        in_len = 0;
        return true;
      }
      in_len = 0;
      continue;
    }
    if (in_len < LINE_MAX_BUFFER - 1) {
      in_buf[in_len++] = (char)c;
    } else {
      in_len = 0;  // línea demasiado larga: se descarta y se resincroniza
    }
  }
  return false;
}

static void send(JsonDocument &doc) {
  serializeJson(doc, Serial);
  Serial.write('\n');
}

static void addPins(JsonDocument &doc, const Settings &s) {
  doc["dht22_pin"] = s.dht_pin;
  doc["mq_a0_pin"] = s.mq_a0_pin;
  doc["mq_do_pin"] = s.mq_do_pin;
}

void sendBoot(const Settings &s) {
  JsonDocument doc;
  doc["boot"] = "ok";
  doc["fw"] = FW_VERSION;
  doc["interval_ms"] = s.interval_ms;
  doc["rl_ohm"] = s.rl_ohm;
  doc["vcc_mv"] = s.vcc_mv;
  addPins(doc, s);
  send(doc);
}

void sendSample(const SensorSample &m, uint32_t seq, uint32_t uptime_s) {
  JsonDocument doc;
  // Null explícito cuando el dato no existe: nunca un cero falso.
  if (m.dht_ok) {
    doc["t"] = roundf(m.t * 10.0f) / 10.0f;
    doc["h"] = roundf(m.h * 10.0f) / 10.0f;
  } else {
    doc["t"] = nullptr;
    doc["h"] = nullptr;
  }
  doc["mq_a0"] = m.mq_raw;
  doc["mq_do"] = m.mq_do;
  doc["mq_mv"] = m.mq_mv;
  if (isnan(m.mq_rs)) {
    doc["mq_rs"] = nullptr;
  } else {
    doc["mq_rs"] = (uint32_t)m.mq_rs;
  }
  doc["dht_ok"] = m.dht_ok;
  doc["seq"] = seq;
  doc["up"] = uptime_s;
  send(doc);
}

void sendStatus(const Settings &s, uint32_t seq, uint32_t uptime_s) {
  JsonDocument doc;
  doc["ok"] = true;
  doc["cmd"] = "status";
  doc["fw"] = FW_VERSION;
  doc["streaming"] = s.streaming;
  doc["interval_ms"] = s.interval_ms;
  doc["rl_ohm"] = s.rl_ohm;
  doc["vcc_mv"] = s.vcc_mv;
  addPins(doc, s);
  doc["seq"] = seq;
  doc["up"] = uptime_s;
  doc["heap"] = ESP.getFreeHeap();
  send(doc);
}

void sendAck(const char *cmd) {
  JsonDocument doc;
  doc["ok"] = true;
  doc["cmd"] = cmd;
  send(doc);
}

void sendError(const char *cmd, const char *code) {
  JsonDocument doc;
  doc["ok"] = false;
  doc["cmd"] = cmd;
  doc["error"] = code;
  send(doc);
}

}  // namespace protocol
