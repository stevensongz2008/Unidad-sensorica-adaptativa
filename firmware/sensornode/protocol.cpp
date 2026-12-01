#include "protocol.h"

#include <ArduinoJson.h>

#include "ble.h"
#include "net.h"

namespace protocol {

static char in_buf[LINE_MAX_BUFFER];
static size_t in_len = 0;
static char out_buf[768];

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
  size_t n = serializeJson(doc, out_buf, sizeof(out_buf));
  if (n == 0) {
    // No cupo en out_buf: la línea se pierde entera (nunca se recorta a medias,
    // el cliente vería JSON inválido). Aviso solo por serie, para no mezclar
    // basura con las notificaciones BLE.
    Serial.println("# error: linea JSON no cupo en out_buf (768 B)");
    return;
  }
  Serial.write(out_buf, n);
  Serial.write('\n');
  // Los clientes BLE reciben el JSON troceado y lo reensamblan por líneas.
  ble::notifyJson(out_buf, n);
}

static void addPins(JsonDocument &doc, const Settings &s) {
  doc["dht22_pin"] = s.dht_pin;
  doc["mq_a0_pin"] = s.mq_a0_pin;
  doc["mq_do_pin"] = s.mq_do_pin;
}

static void addCaps(JsonDocument &doc) {
  // Derivado de la tabla generada, no de las macros legacy: lo que la tabla
  // declara es exactamente lo que este binario sabe leer.
  JsonArray caps = doc["caps"].to<JsonArray>();
  const uint8_t n = sensors::acceptedCount();
  for (uint8_t i = 0; i < n; i++) {
    const char *type = sensors::acceptedType(i);
    if (type != nullptr) caps.add(type);
  }
  doc["max_sensors"] = n;
}

static void addNetwork(JsonDocument &doc, const Settings &s) {
  JsonObject wifi = doc["wifi"].to<JsonObject>();
  wifi["enabled"] = s.wifi_enabled;
  wifi["ssid"] = s.wifi_ssid;
  wifi["connected"] = net::isConnected();
  wifi["ip"] = net::ip();
  wifi["rssi"] = net::rssi();
  wifi["url"] = s.server_url;
  wifi["posts"] = net::posts();
  wifi["fails"] = net::fails();

  JsonObject ble = doc["ble"].to<JsonObject>();
  ble["enabled"] = ble::isEnabled();
  ble["name"] = ble::name();
  ble["clients"] = ble::clientCount();
}

void buildSample(JsonDocument &doc, const SensorSample &m, uint32_t seq,
                 uint32_t uptime_s) {
  // Null explícito cuando el dato no existe: nunca un cero falso.
  if (m.dht_ok) {
    doc["t"] = roundf(m.t * 10.0f) / 10.0f;
    doc["h"] = roundf(m.h * 10.0f) / 10.0f;
  } else {
    doc["t"] = nullptr;
    doc["h"] = nullptr;
  }
  if (m.has_gas) {
    doc["mq_a0"] = m.mq_raw;
    // Sin DO cableado no hay comparador que leer: `null`, nunca un 0 falso.
    if (m.mq_do_valid) {
      doc["mq_do"] = m.mq_do;
    } else {
      doc["mq_do"] = nullptr;
    }
    doc["mq_mv"] = m.mq_mv;
    if (isnan(m.mq_rs)) {
      doc["mq_rs"] = nullptr;
    } else {
      doc["mq_rs"] = (uint32_t)m.mq_rs;
    }
  } else {
    doc["mq_a0"] = nullptr;
    doc["mq_do"] = nullptr;
    doc["mq_mv"] = nullptr;
    doc["mq_rs"] = nullptr;
  }
  if (m.has_climate) {
    doc["dht_ok"] = m.dht_ok;
  } else {
    // Sin canal de clima no hubo lectura: ni éxito ni fallo inventados.
    doc["dht_ok"] = nullptr;
  }

  // Aditivo v0.3: un objeto por sensor declarado, indexado por su tipo. Los
  // campos legacy de arriba se mantienen intactos (contrato de la API y web).
  JsonObject list = doc["sensors"].to<JsonObject>();
  for (uint8_t i = 0; i < m.count; i++) {
    const SensorReading &r = m.readings[i];
    if (r.type == nullptr) continue;
    JsonObject o = list[r.type].to<JsonObject>();
    sensors::writeJson(r, o);
  }

  doc["seq"] = seq;
  doc["up"] = uptime_s;
}

void sendBoot(const Settings &s) {
  JsonDocument doc;
  doc["boot"] = "ok";
  doc["fw"] = FW_VERSION;
  doc["interval_ms"] = s.interval_ms;
  doc["rl_ohm"] = s.rl_ohm;
  doc["vcc_mv"] = s.vcc_mv;
  addPins(doc, s);
  addCaps(doc);
  addNetwork(doc, s);
  send(doc);
}

void sendSample(const SensorSample &m, uint32_t seq, uint32_t uptime_s) {
  JsonDocument doc;
  buildSample(doc, m, seq, uptime_s);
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
  addCaps(doc);
  addNetwork(doc, s);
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
