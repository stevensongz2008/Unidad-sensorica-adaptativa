#include "net.h"

#include <ArduinoJson.h>
#include <HTTPClient.h>
#include <WiFi.h>
#include <freertos/FreeRTOS.h>
#include <freertos/queue.h>
#include <freertos/task.h>

#include "protocol.h"

namespace net {

struct NetConfig {
  bool enabled;
  char ssid[33];
  char pass[65];
  char endpoint[160];
  char device[24];
};

struct NetSample {
  char json[768];
};

static QueueHandle_t config_q = nullptr;
static QueueHandle_t sample_q = nullptr;
static TaskHandle_t task_handle = nullptr;

static volatile bool wifi_ready = false;  // Wi-Fi + URL configurados
static volatile uint32_t post_count = 0;
static volatile uint32_t fail_count = 0;
static volatile bool connected = false;

static void copyStr(char *dst, size_t len, const String &src) {
  if (len == 0) return;
  size_t n = src.length();
  if (n > len - 1) n = len - 1;
  memcpy(dst, src.c_str(), n);
  dst[n] = '\0';
}

static void buildEndpoint(const String &base, char *out, size_t len) {
  out[0] = '\0';
  if (base.length() == 0 || len == 0) return;
  String url = base;
  while (url.endsWith("/")) url.remove(url.length() - 1);
  url += "/api/readings";
  copyStr(out, len, url);
}

static bool postJson(const char *endpoint, const char *json) {
  WiFiClient client;
  HTTPClient http;
  http.setConnectTimeout(1500);
  http.setTimeout(2500);
  if (!http.begin(client, String(endpoint))) return false;
  http.addHeader("Content-Type", "application/json");
  http.addHeader("X-SensorNode", "1");
  int code = http.POST(reinterpret_cast<uint8_t *>(const_cast<char *>(json)), strlen(json));
  http.end();
  return code >= 200 && code < 300;
}

static void netTask(void *) {
  NetConfig cfg{};
  bool started = false;
  uint32_t last_attempt = 0;

  for (;;) {
    NetConfig incoming;
    if (config_q != nullptr && xQueueReceive(config_q, &incoming, 0) == pdTRUE) {
      cfg = incoming;
      started = false;
      connected = false;
      if (WiFi.getMode() != WIFI_OFF) WiFi.disconnect(true);
      if (!cfg.enabled) {
        WiFi.mode(WIFI_OFF);
      }
    }

    if (cfg.enabled) {
      if (WiFi.getMode() != WIFI_STA) WiFi.mode(WIFI_STA);
      if (WiFi.status() == WL_CONNECTED) {
        connected = true;
      } else {
        connected = false;
        if (!started || (uint32_t)(millis() - last_attempt) > 10000) {
          WiFi.begin(cfg.ssid, cfg.pass);
          last_attempt = millis();
          started = true;
        }
      }
    } else {
      connected = false;
    }

    NetSample item;
    if (sample_q != nullptr &&
        xQueueReceive(sample_q, &item, pdMS_TO_TICKS(200)) == pdTRUE) {
      if (cfg.enabled && cfg.endpoint[0] != '\0' && WiFi.status() == WL_CONNECTED) {
        if (postJson(cfg.endpoint, item.json)) {
          post_count++;
        } else {
          fail_count++;
        }
      }
    }
  }
}

void begin(const Settings &s) {
  WiFi.persistent(false);
  WiFi.setAutoReconnect(false);
  WiFi.setSleep(false);
  WiFi.setHostname("sensornode-rs");

  config_q = xQueueCreate(1, sizeof(NetConfig));
  sample_q = xQueueCreate(8, sizeof(NetSample));
  xTaskCreatePinnedToCore(netTask, "net", 8192, nullptr, 1, &task_handle, 0);
  apply(s);
}

void apply(const Settings &s) {
  NetConfig cfg{};
  cfg.enabled = s.wifi_enabled && s.wifi_ssid.length() > 0;
  copyStr(cfg.ssid, sizeof(cfg.ssid), s.wifi_ssid);
  copyStr(cfg.pass, sizeof(cfg.pass), s.wifi_pass);
  copyStr(cfg.device, sizeof(cfg.device), s.ble_name);
  buildEndpoint(s.server_url, cfg.endpoint, sizeof(cfg.endpoint));

  // Sin URL no hay a dónde enviar: no se encolan muestras.
  wifi_ready = cfg.enabled && cfg.endpoint[0] != '\0';

  if (config_q != nullptr) {
    xQueueOverwrite(config_q, &cfg);
  }
  if (!cfg.enabled) {
    connected = false;
  }
}

void enqueueSample(const SensorSample &m, uint32_t seq, uint32_t uptime_s,
                   const Settings &s) {
  if (!wifi_ready || sample_q == nullptr) return;

  JsonDocument doc;
  protocol::buildSample(doc, m, seq, uptime_s);
  doc["src"] = "wifi";
  doc["device"] = s.ble_name;

  NetSample item;
  size_t n = serializeJson(doc, item.json, sizeof(item.json));
  if (n == 0 || n >= sizeof(item.json)) return;
  // Si la cola está llena se descarta la muestra más vieja, no se bloquea el loop.
  xQueueSend(sample_q, &item, 0);
}

bool isConnected() { return WiFi.status() == WL_CONNECTED; }
String ip() { return isConnected() ? WiFi.localIP().toString() : String(""); }
int rssi() { return isConnected() ? WiFi.RSSI() : 0; }
uint32_t posts() { return post_count; }
uint32_t fails() { return fail_count; }

}  // namespace net
