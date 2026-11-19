/*
 * SensorNode RS — firmware de la unidad sensorial (ESP32)
 *
 * Hardware:
 *   DHT22  DATA -> GPIO2   (3V3, pull-up 4.7 kΩ obligatorio)
 *   MQ  A0      -> GPIO34  (ADC1_CH6, solo entrada)
 *   MQ  DO      -> GPIO25
 *
 * Enlace: USB serie a 115200 8N1, una línea JSON por mensaje.
 * Protocolo completo: docs/protocolo-serie.md
 *
 * Pines configurables en caliente con {"cmd":"config",...}; se guardan en NVS.
 */

#include "protocol.h"
#include "sensors.h"
#include "settings.h"

#include <ArduinoJson.h>

static Settings cfg;
static uint32_t seq = 0;
static uint32_t last_sample_ms = 0;

static uint32_t uptimeSecs() { return millis() / 1000UL; }

static void applyConfigAndReply() {
  settings::save(cfg);
  sensors::reconfigure(cfg);
  last_sample_ms = millis() - cfg.interval_ms;  // fuerza una muestra inmediata
  protocol::sendAck("config");
}

static void handleConfig(JsonDocument &doc) {
  Settings next = cfg;
  next.dht_pin = doc["dht22_pin"] | cfg.dht_pin;
  next.mq_a0_pin = doc["mq_a0_pin"] | cfg.mq_a0_pin;
  next.mq_do_pin = doc["mq_do_pin"] | cfg.mq_do_pin;
  next.interval_ms = doc["interval_ms"] | cfg.interval_ms;
  next.rl_ohm = doc["rl_ohm"] | cfg.rl_ohm;
  next.vcc_mv = doc["vcc_mv"] | cfg.vcc_mv;

  const char *err = settings::validate(next);
  if (err != nullptr) {
    protocol::sendError("config", err);
    return;
  }
  cfg = next;
  applyConfigAndReply();
}

static void handleCommand(char *line) {
  JsonDocument doc;
  DeserializationError err = deserializeJson(doc, line);
  if (err) {
    protocol::sendError("parse", err.c_str());
    return;
  }

  const char *cmd = doc["cmd"] | "";
  if (cmd[0] == '\0') {
    protocol::sendError("unknown", "missing_cmd");
    return;
  }

  if (strcmp(cmd, "config") == 0) {
    handleConfig(doc);
  } else if (strcmp(cmd, "start") == 0) {
    cfg.streaming = true;
    last_sample_ms = millis();
    protocol::sendAck("start");
  } else if (strcmp(cmd, "stop") == 0) {
    cfg.streaming = false;
    protocol::sendAck("stop");
  } else if (strcmp(cmd, "ping") == 0) {
    protocol::sendAck("ping");
  } else if (strcmp(cmd, "status") == 0) {
    protocol::sendStatus(cfg, seq, uptimeSecs());
  } else if (strcmp(cmd, "defaults") == 0) {
    cfg = Settings();
    applyConfigAndReply();
  } else if (strcmp(cmd, "reboot") == 0) {
    protocol::sendAck("reboot");
    Serial.flush();
    delay(120);
    ESP.restart();
  } else {
    protocol::sendError(cmd, "unknown_cmd");
  }
}

static void sampleOnce() {
  SensorSample m = sensors::read(cfg);
  protocol::sendSample(m, ++seq, uptimeSecs());
}

void setup() {
  Serial.begin(115200);

  if (!settings::load(cfg)) {
    cfg = Settings();
    settings::save(cfg);
  }
  cfg.streaming = true;  // tras un reinicio la unidad vuelve a transmitir

  if (settings::validate(cfg) != nullptr) {
    cfg = Settings();
    settings::save(cfg);
  }

  sensors::begin(cfg);
  protocol::sendBoot(cfg);
  last_sample_ms = millis();
}

void loop() {
  char line[protocol::LINE_MAX_BUFFER];
  while (protocol::readLine(line, sizeof(line))) {
    handleCommand(line);
  }

  if (cfg.streaming && (uint32_t)(millis() - last_sample_ms) >= cfg.interval_ms) {
    last_sample_ms = millis();
    sampleOnce();
  }
}
