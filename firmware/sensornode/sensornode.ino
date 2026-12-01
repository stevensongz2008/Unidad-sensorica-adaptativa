/*
 * SensorNode RS — firmware de la unidad sensorial (ESP32)
 *
 * Hardware: lo declara GEN_SENSOR_TABLE en generated_config.h (la app lo
 * reescribe desde Configuración -> Firmware). Un canal por sensor, hasta
 * GEN_MAX_SENSORS (8). Los pines del primer clima y del primer gas se pueden
 * cambiar en caliente con el comando `config`; los tipos exigen recompilar.
 *   Ejemplo de cableado (dht22 + mq2):
 *     DHT22  DATA -> GPIO4   (3V3, pull-up 4.7 kΩ obligatorio)
 *     MQ  A0      -> GPIO34  (ADC1_CH6, solo entrada)
 *     MQ  DO      -> GPIO25
 *
 * Enlaces:
 *   - USB serie 115200 8N1, una línea JSON por mensaje.
 *   - Bluetooth LE (Nordic UART Service): notificaciones JSON y comandos.
 *   - Wi-Fi STA: POST de cada muestra a {server_url}/api/readings.
 *
 * Protocolo: docs/protocolo-serie.md
 */

#include <ArduinoJson.h>

#include "ble.h"
#include "net.h"
#include "protocol.h"
#include "sensors.h"
#include "settings.h"

static Settings cfg;
static uint32_t seq = 0;
static uint32_t last_sample_ms = 0;
static bool sweeping = false;  // hay una vuelta de muestreo en curso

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

static void handleWifi(JsonDocument &doc) {
  Settings next = cfg;
  if (doc["enabled"].is<bool>()) next.wifi_enabled = doc["enabled"].as<bool>();
  if (doc["ssid"].is<const char *>()) next.wifi_ssid = doc["ssid"].as<String>();
  if (doc["pass"].is<const char *>()) next.wifi_pass = doc["pass"].as<String>();
  if (doc["url"].is<const char *>()) next.server_url = doc["url"].as<String>();

  const char *err = settings::validate(next);
  if (err != nullptr) {
    protocol::sendError("wifi", err);
    return;
  }
  cfg = next;
  settings::save(cfg);
  net::apply(cfg);
  protocol::sendAck("wifi");
}

static void handleBle(JsonDocument &doc) {
  Settings next = cfg;
  if (doc["enabled"].is<bool>()) next.ble_enabled = doc["enabled"].as<bool>();
  if (doc["name"].is<const char *>()) next.ble_name = doc["name"].as<String>();

  const char *err = settings::validate(next);
  if (err != nullptr) {
    protocol::sendError("ble", err);
    return;
  }
  cfg = next;
  settings::save(cfg);
  // El ack sale por serie; si el cambio reinicia BLE, el cliente BLE se
  // desconecta (esperado). Se deja un margen para vaciar la notificación.
  protocol::sendAck("ble");
  delay(80);
  ble::apply(cfg);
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
  } else if (strcmp(cmd, "wifi") == 0) {
    handleWifi(doc);
  } else if (strcmp(cmd, "ble") == 0) {
    handleBle(doc);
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
    settings::save(cfg);
    sensors::reconfigure(cfg);
    net::apply(cfg);
    ble::apply(cfg);
    last_sample_ms = millis() - cfg.interval_ms;
    protocol::sendAck("defaults");
  } else if (strcmp(cmd, "reboot") == 0) {
    protocol::sendAck("reboot");
    Serial.flush();
    delay(120);
    ESP.restart();
  } else {
    protocol::sendError(cmd, "unknown_cmd");
  }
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
  ble::begin(cfg);
  net::begin(cfg);
  protocol::sendBoot(cfg);
  last_sample_ms = millis();
}

void loop() {
  char line[protocol::LINE_MAX_BUFFER];
  while (protocol::readLine(line, sizeof(line))) {
    handleCommand(line);
  }
  while (ble::readLine(line, sizeof(line))) {
    handleCommand(line);
  }

  // Muestreo no bloqueante: la vuelta la avanza sensors::poll() un canal por
  // iteración, así los comandos y las notificaciones BLE se atienden entre
  // medias (el porqué está en sensors.cpp). La línea JSON sale al terminar.
  if (cfg.streaming && !sweeping &&
      (uint32_t)(millis() - last_sample_ms) >= cfg.interval_ms) {
    last_sample_ms = millis();
    sweeping = true;
  }
  if (sweeping) {
    SensorSample m;
    if (sensors::poll(cfg, m)) {
      sweeping = false;
      if (cfg.streaming) {  // un `stop` a media vuelta descarta la muestra
        const uint32_t s = ++seq;
        const uint32_t up = uptimeSecs();
        protocol::sendSample(m, s, up);     // serie + BLE
        net::enqueueSample(m, s, up, cfg);  // Wi-Fi -> API (tarea aparte)
      }
    }
  }
}
