#include "ble.h"

#include <BLE2902.h>
#include <BLEDevice.h>
#include <BLEServer.h>
#include <BLEUtils.h>

namespace ble {

// Nordic UART Service: compatible con nRF Connect, apps móviles y clientes
// genéricos. RX = escritura (comandos), TX = notificación (JSON).
static const char *SERVICE_UUID = "6e400001-b5a3-f393-e0a9-e50e24dcca9e";
static const char *RX_UUID = "6e400002-b5a3-f393-e0a9-e50e24dcca9e";
static const char *TX_UUID = "6e400003-b5a3-f393-e0a9-e50e24dcca9e";

static BLEServer *server = nullptr;
static BLECharacteristic *tx_char = nullptr;
static BLECharacteristic *rx_char = nullptr;
static bool enabled = false;
static volatile uint8_t clients = 0;
static String current_name;

// Buffer de comandos escritos por el cliente BLE.
static const size_t RX_MAX = 640;
static char rx_buf[RX_MAX];
static size_t rx_len = 0;
static portMUX_TYPE rx_mux = portMUX_INITIALIZER_UNLOCKED;

class ServerCallbacks : public BLEServerCallbacks {
  void onConnect(BLEServer *) override { clients++; }

  void onDisconnect(BLEServer *srv) override {
    if (clients > 0) clients--;
    // Vuelve a anunciarse para permitir reconexiones.
    if (srv != nullptr) srv->startAdvertising();
  }
};

class RxCallbacks : public BLECharacteristicCallbacks {
  void onWrite(BLECharacteristic *ch) override {
    String value = ch->getValue();
    portENTER_CRITICAL(&rx_mux);
    for (size_t i = 0; i < value.length(); i++) {
      char c = value[i];
      if (c == '\r') continue;
      if (rx_len < RX_MAX - 1) {
        rx_buf[rx_len++] = c;
      } else {
        rx_len = 0;  // línea demasiado larga: se descarta
      }
    }
    portEXIT_CRITICAL(&rx_mux);
  }
};

static void start(const String &name) {
  BLEDevice::init(name.c_str());
  server = BLEDevice::createServer();
  server->setCallbacks(new ServerCallbacks());

  BLEService *service = server->createService(SERVICE_UUID);

  tx_char = service->createCharacteristic(TX_UUID, BLECharacteristic::PROPERTY_NOTIFY);
  tx_char->addDescriptor(new BLE2902());

  rx_char = service->createCharacteristic(
      RX_UUID, BLECharacteristic::PROPERTY_WRITE | BLECharacteristic::PROPERTY_WRITE_NR);
  rx_char->setCallbacks(new RxCallbacks());

  service->start();

  BLEAdvertising *adv = BLEDevice::getAdvertising();
  adv->addServiceUUID(SERVICE_UUID);
  adv->setScanResponse(true);
  adv->setMinPreferred(0x06);  // conexión más estable en iOS/macOS
  adv->setMinPreferred(0x12);
  BLEDevice::startAdvertising();

  current_name = name;
  enabled = true;
  clients = 0;
  rx_len = 0;
}

static void stop() {
  if (!enabled) return;
  BLEDevice::deinit(true);
  server = nullptr;
  tx_char = nullptr;
  rx_char = nullptr;
  enabled = false;
  clients = 0;
  rx_len = 0;
}

void begin(const Settings &s) { apply(s); }

void apply(const Settings &s) {
  if (!s.ble_enabled) {
    stop();
    return;
  }
  if (enabled && current_name == s.ble_name) return;
  stop();
  start(s.ble_name);
}

void notifyJson(const char *data, size_t len) {
  if (!enabled || tx_char == nullptr || clients == 0 || len == 0) return;

  // 20 bytes = carga útil mínima de una notificación BLE (MTU 23).
  const size_t chunk = 20;
  for (size_t offset = 0; offset < len; offset += chunk) {
    size_t n = len - offset;
    if (n > chunk) n = chunk;
    tx_char->setValue(reinterpret_cast<const uint8_t *>(data + offset), n);
    tx_char->notify();
    delay(1);
  }
  tx_char->setValue(reinterpret_cast<const uint8_t *>("\n"), 1);
  tx_char->notify();
  delay(1);
}

bool readLine(char *out, size_t len) {
  if (len == 0) return false;
  bool found = false;
  size_t line_len = 0;

  portENTER_CRITICAL(&rx_mux);
  for (size_t i = 0; i < rx_len; i++) {
    if (rx_buf[i] == '\n') {
      line_len = i;
      found = true;
      break;
    }
  }
  if (found) {
    size_t copy = line_len < len - 1 ? line_len : len - 1;
    memcpy(out, rx_buf, copy);
    out[copy] = '\0';
    size_t remaining = rx_len - (line_len + 1);
    memmove(rx_buf, rx_buf + line_len + 1, remaining);
    rx_len = remaining;
  }
  portEXIT_CRITICAL(&rx_mux);

  return found && out[0] != '\0';
}

bool isEnabled() { return enabled; }
uint8_t clientCount() { return clients; }
String name() { return current_name; }

}  // namespace ble
