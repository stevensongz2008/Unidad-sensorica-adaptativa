// Drivers de los sensores declarados en GEN_SENSOR_TABLE (generated_config.h).
//
// Reglas de esta unidad:
//   - Sin heap por sensor: el estado es un array fijo (ch_state) y los objetos
//     DHT se construyen in situ sobre almacenamiento estático.
//   - Sin dependencias nuevas: DHT ya venía del sketch; el BMP280 se habla con
//     Wire a pelo (el repositorio no vendoriza librerías y la card Firmware solo
//     ejecuta `arduino-cli compile`, así que cada dependencia es un punto ciego).
//   - Honestidad del dato: si un sensor no responde, su lectura lleva ok=false y
//     el JSON emite null; nunca un 0 inventado.
//
// Muestreo no bloqueante (máquina de estados)
// -------------------------------------------
// poll() lee UN canal por llamada y el gas reparte su promedio de 16 muestras
// entre iteraciones (una cada 2 ms como mucho, sin delay). Motivo: el código
// anterior hacía 16 × delay(2) = 32 ms dentro de read(), así que con 8 canales
// de gas el loop quedaba congelado ~256 ms por vuelta y la serie/BLE perdían
// líneas. Ahora el loop sigue atendiendo comandos y notificaciones entre canal y
// canal; solo bloquea el DHT, que bit-bangea 40 bits (~5 ms) dentro de su
// librería. Coste: una vuelta completa tarda más en tiempo real, nunca bloquea.
#include "sensors.h"

#include <DHT.h>
#include <Wire.h>
#include <math.h>
#include <new>
#include <string.h>

namespace sensors {

// El DHT22 exige al menos 2 s entre lecturas. El margen se deja por debajo de
// 2000 ms a propósito: con interval_ms = 2000 el jitter del loop ya supera el
// mínimo y así no se pierde una muestra de cada dos (la librería devuelve el
// último valor cacheado si se lee antes de 2 s).
static const uint32_t DHT_MIN_GAP_MS = 1950;

// Promedio de lecturas del ADC para reducir ruido del MQ, repartido entre
// iteraciones del loop: una muestra cada MQ_STEP_MS (antes: 16 × delay(2)).
static const uint8_t MQ_OVERSAMPLE = 16;
static const uint32_t MQ_STEP_MS = 2;

// Reintento de sonda del BMP280 si el chip no contestó al arrancar (autocura si
// se conecta después); mientras no responda sus valores van a null.
static const uint32_t BMP_RETRY_MS = 5000;

// BMP280 en I2C: 0x76 con SDO a GND, 0x77 con SDO a VCC.
static const uint8_t BMP_ADDR[2] = {0x76, 0x77};
static const uint8_t BMP_CHIP_ID = 0xD0;
static const uint8_t BMP_CAL_REG = 0x88;      // 0x88..0x9F: dig_T1..dig_P9
static const uint8_t BMP_DATA_REG = 0xF7;     // 0xF7..0xFC: presión + temperatura
static const uint8_t BMP_CFG_REG = 0xF5;
static const uint8_t BMP_CTRL_REG = 0xF4;

static constexpr uint8_t SLOTS = (GEN_SENSOR_COUNT) > 0 ? (GEN_SENSOR_COUNT) : 1;

// Pines efectivos de un canal (a/b/c según el driver).
struct Pins {
  uint8_t a = GEN_PIN_NONE;
  uint8_t b = GEN_PIN_NONE;
  uint8_t c = GEN_PIN_NONE;
};

// Lo mínimo que necesita un driver. Cada driver expone begin/read/toJson y
// nunca reserva memoria: el estado vive en ch_state[idx].
struct Driver {
  const char *id;  // id del driver; para los MQ es solo "mq" (se acepta mq<1..135>)
  SensorKind kind;
  uint8_t needs;  // bit 0: pin `a` obligatorio; bit 1: pin `b` obligatorio
  void (*begin)(uint8_t idx, const Pins &p);
  // Devuelve false si el canal necesita otra iteración (promedio del MQ);
  // true cuando `reading` ya lleva el resultado de esta vuelta.
  bool (*read)(uint8_t idx, const Pins &p, const Settings &s, SensorReading &r);
  void (*toJson)(const SensorReading &r, JsonObject &o);
};

// Calibración de fábrica del BMP280 (registros 0x88..0x9F del datasheet).
struct BmpCalib {
  uint16_t t1 = 0, p1 = 0;
  int16_t t2 = 0, t3 = 0;
  int16_t p2 = 0, p3 = 0, p4 = 0, p5 = 0, p6 = 0, p7 = 0, p8 = 0, p9 = 0;
};

// Estado de un canal. Cada driver usa solo sus campos; el tamaño fijo (unos
// 60 B) se paga a gusto por no reservar nada en tiempo de ejecución.
struct ChannelState {
  uint8_t pin_a = GEN_PIN_NONE;  // pines aplicados (para detectar cambios)
  uint8_t pin_b = GEN_PIN_NONE;
  uint32_t last_ms = 0;   // DHT: última lectura; MQ: último paso; BMP: reintento
  uint32_t sum_raw = 0;   // MQ: Σ cuentas ADC
  uint32_t sum_mv = 0;    // MQ: Σ mV
  uint8_t steps = 0;      // MQ: pasos acumulados del promedio
  uint8_t addr = 0;       // BMP: dirección I2C detectada
  bool bmp_ready = false; // BMP: calibración cargada y chip respondiendo
  BmpCalib cal{};
};

static ChannelState ch_state[SLOTS];
static const Driver *ch_drv[SLOTS] = {nullptr};
static Pins ch_pins[SLOTS];

// DHT no tiene constructor por defecto; se construye con placement new sobre
// almacenamiento estático (sin heap) y se reutiliza el mismo hueco por canal.
struct alignas(DHT) DhtSlot {
  uint8_t raw[sizeof(DHT)];
};
static DhtSlot dht_slots[SLOTS];

static DHT *dhtAt(uint8_t idx) { return reinterpret_cast<DHT *>(dht_slots[idx].raw); }

// Vuelta en curso y resultados ya cerrados.
static SensorSample acc;
static uint8_t cursor = 0;
static int8_t climate_ch = -1;  // primer canal de clima de la tabla
static int8_t gas_ch = -1;      // primer canal de gas de la tabla

static const char *accepted[SLOTS] = {nullptr};
static uint8_t accepted_n = 0;

// ── Utilidades ──────────────────────────────────────────────────────────────

static float round1(float v) { return roundf(v * 10.0f) / 10.0f; }

static bool isClimate(SensorKind k) {
  return k == SensorKind::Dht11 || k == SensorKind::Dht22;
}

// Pines efectivos de un canal.
// Los globales de Settings (dht22_pin / mq_a0_pin / mq_do_pin) siguen mandando
// sobre el PRIMER clima y el PRIMER gas de la tabla: así el comando `config` de
// la app ("Enviar al ESP32") cambia el cableado en caliente sin recompilar. El
// resto de canales usa los pines de la tabla.
static void pinsFor(uint8_t idx, const Settings &s, Pins &p) {
  const GenSensorCfg &cfg = GEN_SENSOR_TABLE[idx];
  p.a = cfg.a;
  p.b = cfg.b;
  p.c = cfg.c;
  // Los pines en caliente mandan sobre el primer clima/gas SOLO si la tabla le
  // asignó pin: una fila con GEN_PIN_NONE significa «sin cablear» y no debe
  // revivir con los valores por defecto de Settings.
  if ((int8_t)idx == climate_ch && cfg.a != GEN_PIN_NONE) p.a = s.dht_pin;
  if ((int8_t)idx == gas_ch && cfg.a != GEN_PIN_NONE) {
    p.a = s.mq_a0_pin;
    // El DO se comprueba por separado: un MQ cableado solo en A0 no debe leer
    // un comparador que no existe (sería un 0/1 fabricado).
    if (cfg.b != GEN_PIN_NONE) p.b = s.mq_do_pin;
  }
}

// ── I2C compartido ──────────────────────────────────────────────────────────

struct I2cBus {
  uint8_t sda = GEN_PIN_NONE;
  uint8_t scl = GEN_PIN_NONE;
};
static I2cBus i2c_buses[SLOTS];
static uint8_t i2c_n = 0;

// Wire es un único controlador en el core de ESP32: el bus se inicializa una
// sola vez por cada par SDA/SCL aunque lo compartan varios sensores. Si la tabla
// declara dos pares distintos, el segundo Wire.begin() reasigna los pines y el
// primer sensor deja de responder (limitación de hardware, no de este código).
static void ensureI2c(uint8_t sda, uint8_t scl) {
  if (sda == GEN_PIN_NONE || scl == GEN_PIN_NONE) return;
  for (uint8_t i = 0; i < i2c_n; i++) {
    if (i2c_buses[i].sda == sda && i2c_buses[i].scl == scl) return;
  }
  Wire.begin(sda, scl);
  if (i2c_n < SLOTS) {
    i2c_buses[i2c_n].sda = sda;
    i2c_buses[i2c_n].scl = scl;
    i2c_n++;
  }
}

static bool i2cRead(uint8_t addr, uint8_t reg, uint8_t *buf, uint8_t n) {
  Wire.beginTransmission(addr);
  Wire.write(reg);
  if (Wire.endTransmission(false) != 0) return false;
  if (Wire.requestFrom((int)addr, (int)n) != (int)n) return false;
  for (uint8_t i = 0; i < n; i++) buf[i] = (uint8_t)Wire.read();
  return true;
}

static bool i2cWrite(uint8_t addr, uint8_t reg, uint8_t val) {
  Wire.beginTransmission(addr);
  Wire.write(reg);
  Wire.write(val);
  return Wire.endTransmission() == 0;
}

// ── Driver: BMP280 (I2C propio, sin librería externa) ───────────────────────

static bool bmpLoadCalib(uint8_t idx, uint8_t addr) {
  uint8_t b[24];  // 0x88..0x9F
  if (!i2cRead(addr, BMP_CAL_REG, b, sizeof(b))) return false;
  BmpCalib &c = ch_state[idx].cal;
  c.t1 = (uint16_t)(b[0] | (b[1] << 8));
  c.t2 = (int16_t)(b[2] | (b[3] << 8));
  c.t3 = (int16_t)(b[4] | (b[5] << 8));
  c.p1 = (uint16_t)(b[6] | (b[7] << 8));
  c.p2 = (int16_t)(b[8] | (b[9] << 8));
  c.p3 = (int16_t)(b[10] | (b[11] << 8));
  c.p4 = (int16_t)(b[12] | (b[13] << 8));
  c.p5 = (int16_t)(b[14] | (b[15] << 8));
  c.p6 = (int16_t)(b[16] | (b[17] << 8));
  c.p7 = (int16_t)(b[18] | (b[19] << 8));
  c.p8 = (int16_t)(b[20] | (b[21] << 8));
  c.p9 = (int16_t)(b[22] | (b[23] << 8));
  return c.p1 != 0 && c.t1 != 0;  // sin estos dos la compensación no tiene sentido
}

static bool bmpProbe(uint8_t idx) {
  ChannelState &cs = ch_state[idx];
  for (uint8_t i = 0; i < 2; i++) {
    const uint8_t addr = BMP_ADDR[i];
    uint8_t id = 0;
    if (!i2cRead(addr, BMP_CHIP_ID, &id, 1)) continue;
    if (id != 0x58 && id != 0x60) continue;  // 0x58 BMP280; 0x60 BME280 (T/P iguales)
    if (!bmpLoadCalib(idx, addr)) continue;
    // osrs_t x1, osrs_p x1, modo normal; standby 1000 ms y filtro IIR apagado.
    i2cWrite(addr, BMP_CFG_REG, 0xA0);
    i2cWrite(addr, BMP_CTRL_REG, 0x27);
    cs.addr = addr;
    cs.bmp_ready = true;
    return true;
  }
  cs.addr = 0;
  cs.bmp_ready = false;
  return false;
}

static void bmpBegin(uint8_t idx, const Pins &p) {
  ensureI2c(p.a, p.b);
  ch_state[idx].bmp_ready = false;
  ch_state[idx].addr = 0;
  ch_state[idx].last_ms = 0;
  bmpProbe(idx);
}

static bool bmpRead(uint8_t idx, const Pins &p, const Settings &s, SensorReading &r) {
  (void)p;
  (void)s;
  ChannelState &cs = ch_state[idx];
  const uint32_t now = millis();
  if (!cs.bmp_ready) {
    if ((uint32_t)(now - cs.last_ms) < BMP_RETRY_MS) return true;  // sin chip: null
    cs.last_ms = now;
    if (!bmpProbe(idx)) return true;
  }

  uint8_t b[6];  // 0xF7..0xFC: press[3] + temp[3]
  if (!i2cRead(cs.addr, BMP_DATA_REG, b, 6)) {
    cs.bmp_ready = false;  // se perdió el bus; se reintenta más tarde
    return true;
  }
  const int32_t adc_p = ((int32_t)b[0] << 12) | ((int32_t)b[1] << 4) | (b[2] >> 4);
  const int32_t adc_t = ((int32_t)b[3] << 12) | ((int32_t)b[4] << 4) | (b[5] >> 4);

  // Compensación del datasheet BMP280 §4.2.3 (doble precisión).
  const BmpCalib &c = cs.cal;
  double var1 = ((double)adc_t / 16384.0 - (double)c.t1 / 1024.0) * (double)c.t2;
  double var2 = (double)adc_t / 131072.0 - (double)c.t1 / 8192.0;
  var2 = var2 * var2 * (double)c.t3;
  const double t_fine = var1 + var2;
  const double temp = t_fine / 5120.0;

  var1 = t_fine / 2.0 - 64000.0;
  var2 = var1 * var1 * (double)c.p6 / 32768.0;
  var2 = var2 + var1 * (double)c.p5 * 2.0;
  var2 = var2 / 4.0 + (double)c.p4 * 65536.0;
  var1 = ((double)c.p3 * var1 * var1 / 524288.0 + (double)c.p2 * var1) / 524288.0;
  var1 = (1.0 + var1 / 32768.0) * (double)c.p1;
  if (var1 == 0.0) return true;
  double press = 1048576.0 - (double)adc_p;
  press = (press - var2 / 4096.0) * 6250.0 / var1;
  var1 = (double)c.p9 * press * press / 2147483648.0;
  var2 = press * (double)c.p8 / 32768.0;
  press = press + (var1 + var2 + (double)c.p7) / 16.0;  // Pa

  // Fuera del rango físico del chip la lectura no es creíble: null, no un cero.
  if (temp < -40.0 || temp > 85.0 || press < 30000.0 || press > 110000.0) return true;

  r.t = (float)temp;
  r.p = (float)(press / 100.0);  // hPa
  r.ok = true;
  return true;
}

static void bmpJson(const SensorReading &r, JsonObject &o) {
  if (r.ok) {
    o["t"] = round1(r.t);
    o["p"] = round1(r.p);
  } else {
    o["t"] = nullptr;
    o["p"] = nullptr;
  }
}

// ── Driver: DHT11/DHT22 (1-Wire propio, libre para todos) ───────────────────

static void dhtBegin(uint8_t idx, const Pins &p) {
  const uint8_t model = ch_drv[idx]->kind == SensorKind::Dht11 ? DHT11 : DHT22;
  new (dht_slots[idx].raw) DHT(p.a, model);  // placement new: sin heap
  dhtAt(idx)->begin();
  ch_state[idx].last_ms = 0;
}

static bool dhtRead(uint8_t idx, const Pins &p, const Settings &s, SensorReading &r) {
  (void)p;
  (void)s;
  const uint32_t now = millis();
  // Sin 1,95 s desde la última lectura el resultado de esta vuelta es null (la
  // librería devolvería el valor cacheado): mismo criterio que v0.2.
  if ((uint32_t)(now - ch_state[idx].last_ms) < DHT_MIN_GAP_MS) return true;
  ch_state[idx].last_ms = now;

  DHT *d = dhtAt(idx);
  if (!d->read(true)) return true;  // bloquea ~5 ms: 40 bits bit-bang
  const float t = d->readTemperature(false);
  const float h = d->readHumidity(false);
  if (isnan(t) || isnan(h) || h < 0.0f || h > 100.0f || t <= -60.0f || t >= 90.0f) {
    return true;
  }
  r.t = t;
  r.h = h;
  r.ok = true;
  return true;
}

static void dhtJson(const SensorReading &r, JsonObject &o) {
  if (r.ok) {
    o["t"] = round1(r.t);
    o["h"] = round1(r.h);
  } else {
    o["t"] = nullptr;
    o["h"] = nullptr;
  }
}

// ── Driver: MQ-1..MQ-135 (A0 analógico + DO del comparador) ─────────────────

static void mqBegin(uint8_t idx, const Pins &p) {
  if (p.b != GEN_PIN_NONE) pinMode(p.b, INPUT);
  ch_state[idx].steps = 0;
  ch_state[idx].sum_raw = 0;
  ch_state[idx].sum_mv = 0;
  ch_state[idx].last_ms = 0;
}

static bool mqRead(uint8_t idx, const Pins &p, const Settings &s, SensorReading &r) {
  ChannelState &cs = ch_state[idx];
  const uint32_t now = millis();
  if (cs.steps > 0 && (uint32_t)(now - cs.last_ms) < MQ_STEP_MS) return false;  // espera

  if (cs.steps == 0) {
    analogRead(p.a);  // descarta la primera conversión tras cambiar de canal
    cs.sum_raw = 0;
    cs.sum_mv = 0;
  }
  cs.sum_raw += analogRead(p.a);
  cs.sum_mv += analogReadMilliVolts(p.a);
  cs.steps++;
  cs.last_ms = now;
  if (cs.steps < MQ_OVERSAMPLE) return false;  // sigue en este canal

  r.raw = (uint16_t)(cs.sum_raw / MQ_OVERSAMPLE);
  r.mv = (uint16_t)(cs.sum_mv / MQ_OVERSAMPLE);
  if (p.b != GEN_PIN_NONE) {
    r.digital = digitalRead(p.b) ? 1 : 0;
    r.digital_valid = true;
  }
  // Rs = (Vcc - Vout) / Vout * RL  — válido solo con Vout > 0 y < Vcc.
  if (r.mv > 10 && r.mv < s.vcc_mv) {
    r.rs = ((float)s.vcc_mv - (float)r.mv) / (float)r.mv * (float)s.rl_ohm;
  }
  r.ok = true;  // el ADC siempre devuelve algo; el fallo se ve en rs = NAN
  cs.steps = 0;
  cs.sum_raw = 0;
  cs.sum_mv = 0;
  return true;
}

static void mqJson(const SensorReading &r, JsonObject &o) {
  if (!r.ok) {
    o["a0"] = nullptr;
    o["do"] = nullptr;
    o["mv"] = nullptr;
    o["rs"] = nullptr;
    return;
  }
  o["a0"] = r.raw;
  if (r.digital_valid) {
    o["do"] = r.digital;
  } else {
    o["do"] = nullptr;  // sin cable en DO no se inventa el comparador
  }
  o["mv"] = r.mv;
  if (isnan(r.rs)) {
    o["rs"] = nullptr;
  } else {
    o["rs"] = (uint32_t)r.rs;  // el core calibra en mV, así que es fiable
  }
}

// ── Driver: LDR y sensor de suelo (una entrada analógica) ───────────────────
// El ADC no tiene forma de fallar de manera detectable: si el pin está al aire
// devuelve una cuenta real (ruido), y eso es lo que se informa.

static void analogBegin(uint8_t idx, const Pins &p) { (void)idx; (void)p; }

static bool analogReadValue(uint8_t idx, const Pins &p, const Settings &s,
                            SensorReading &r) {
  (void)idx;
  (void)s;
  r.raw = (uint16_t)analogRead(p.a);
  r.percent = (float)r.raw * 100.0f / 4095.0f;
  r.ok = true;
  return true;
}

static void analogJson(const SensorReading &r, JsonObject &o) {
  if (r.ok) {
    o["raw"] = r.raw;
    o["percent"] = round1(r.percent);
  } else {
    o["raw"] = nullptr;
    o["percent"] = nullptr;
  }
}

// ── Driver: PIR (una entrada digital) ──────────────────────────────────────

static void pirBegin(uint8_t idx, const Pins &p) {
  (void)idx;
  pinMode(p.a, INPUT);
}

static bool pirRead(uint8_t idx, const Pins &p, const Settings &s, SensorReading &r) {
  (void)idx;
  (void)s;
  r.digital = digitalRead(p.a) ? 1 : 0;
  r.digital_valid = true;
  r.ok = true;
  return true;
}

static void pirJson(const SensorReading &r, JsonObject &o) {
  if (r.ok && r.digital_valid) {
    o["motion"] = r.digital;
  } else {
    o["motion"] = nullptr;
  }
}

// ── Tabla de drivers ───────────────────────────────────────────────────────
// El orden debe coincidir con SensorKind (kDrivers[kind - 1]).

static const uint8_t NEED_A = 0x01;
static const uint8_t NEED_B = 0x02;

static const Driver kDrivers[] = {
    {"dht11", SensorKind::Dht11, NEED_A, dhtBegin, dhtRead, dhtJson},
    {"dht22", SensorKind::Dht22, NEED_A, dhtBegin, dhtRead, dhtJson},
    // b es opcional: sin DO solo se informa A0 (do = null).
    {"mq", SensorKind::Mq, NEED_A, mqBegin, mqRead, mqJson},
    {"bmp280", SensorKind::Bmp280, NEED_A | NEED_B, bmpBegin, bmpRead, bmpJson},
    {"ldr", SensorKind::Ldr, NEED_A, analogBegin, analogReadValue, analogJson},
    {"soil", SensorKind::Soil, NEED_A, analogBegin, analogReadValue, analogJson},
    {"pir", SensorKind::Pir, NEED_A, pirBegin, pirRead, pirJson},
};

static constexpr uint8_t DRIVER_COUNT = sizeof(kDrivers) / sizeof(kDrivers[0]);
static constexpr uint8_t MQ_INDEX = (uint8_t)SensorKind::Mq - 1;

// "mq" + dígitos (1..135) comparten driver; un prefijo con otra forma no cuela.
static bool isMqType(const char *t) {
  if (t == nullptr || t[0] != 'm' || t[1] != 'q') return false;
  const char *d = t + 2;
  if (*d == '\0') return false;
  unsigned v = 0;
  for (; *d != '\0'; d++) {
    if (*d < '0' || *d > '9') return false;
    v = v * 10 + (unsigned)(*d - '0');
    if (v > 135) return false;
  }
  return v >= 1;
}

static const Driver *resolve(const char *type) {
  if (type == nullptr) return nullptr;
  for (uint8_t i = 0; i < DRIVER_COUNT; i++) {
    if (strcmp(kDrivers[i].id, type) == 0) return &kDrivers[i];
  }
  if (isMqType(type)) return &kDrivers[MQ_INDEX];
  return nullptr;
}

static const Driver *byKind(SensorKind kind) {
  const uint8_t n = (uint8_t)kind;
  return (n >= 1 && n <= DRIVER_COUNT) ? &kDrivers[n - 1] : nullptr;
}

// ── Ciclo de vida ──────────────────────────────────────────────────────────

// Aplica pines y reinicia el estado del canal. Si faltan pines obligatorios el
// canal se descarta (no se inventan lecturas) y se avisa una vez por Serial.
static void initChannel(uint8_t idx, const Settings &s) {
  const Driver *d = ch_drv[idx];
  if (d == nullptr) return;
  Pins p;
  pinsFor(idx, s, p);
  if ((d->needs & NEED_A) && p.a == GEN_PIN_NONE) {
    Serial.print("# sensor ");
    Serial.print(GEN_SENSOR_TABLE[idx].type);
    Serial.println(": sin pin en la tabla, se ignora");
    ch_drv[idx] = nullptr;
    return;
  }
  if ((d->needs & NEED_B) && p.b == GEN_PIN_NONE) {
    Serial.print("# sensor ");
    Serial.print(GEN_SENSOR_TABLE[idx].type);
    Serial.println(": le falta el segundo pin (SDA/SCL), se ignora");
    ch_drv[idx] = nullptr;
    return;
  }
  ch_state[idx] = ChannelState();
  ch_pins[idx] = p;
  ch_state[idx].pin_a = p.a;
  ch_state[idx].pin_b = p.b;
  if (d->begin != nullptr) d->begin(idx, p);
}

// Un canal puede estar declarado en la tabla y descartarse por falta de pin:
// `initChannel` deja `ch_drv[idx] = nullptr`. El legacy `has_*` debe seguir al
// canal vivo, no al índice declarado, o se publican ceros que nunca se leyeron.
static bool channelLive(int8_t idx) {
  return idx >= 0 && ch_drv[(uint8_t)idx] != nullptr;
}

void begin(const Settings &s) {
  cursor = 0;
  acc = SensorSample();
  accepted_n = 0;
  climate_ch = -1;
  gas_ch = -1;

  // 1) Resolver drivers y avisar (una sola vez) de los tipos desconocidos. La
  //    unidad arranca igual: un tipo raro solo se ignora.
  for (uint8_t i = 0; i < GEN_SENSOR_COUNT; i++) {
    const char *type = GEN_SENSOR_TABLE[i].type;
    ch_drv[i] = resolve(type);
    if (ch_drv[i] == nullptr) {
      Serial.print("# sensor desconocido, se ignora: ");
      Serial.println(type != nullptr ? type : "(nulo)");
      continue;
    }
    if (isClimate(ch_drv[i]->kind) && climate_ch < 0) climate_ch = (int8_t)i;
    if (ch_drv[i]->kind == SensorKind::Mq && gas_ch < 0) gas_ch = (int8_t)i;
  }

  // 2) Inicializar cada canal con sus pines efectivos.
  for (uint8_t i = 0; i < GEN_SENSOR_COUNT; i++) initChannel(i, s);

  // 3) Tipos aceptados: lo que el protocolo publica en `caps`.
  for (uint8_t i = 0; i < GEN_SENSOR_COUNT; i++) {
    if (ch_drv[i] != nullptr && accepted_n < SLOTS) {
      accepted[accepted_n++] = GEN_SENSOR_TABLE[i].type;
    }
  }
  acc.has_gas = channelLive(gas_ch);
  acc.has_climate = channelLive(climate_ch);
}

void reconfigure(const Settings &s) {
  // Solo los pines cambian en caliente: los tipos exigen recompilar. Se reinicia
  // únicamente el canal cuyo pin cambió (el DHT guarda el pin en el constructor).
  for (uint8_t i = 0; i < GEN_SENSOR_COUNT; i++) {
    if (ch_drv[i] == nullptr) continue;
    Pins p;
    pinsFor(i, s, p);
    if (p.a == ch_state[i].pin_a && p.b == ch_state[i].pin_b) continue;
    initChannel(i, s);
  }
  cursor = 0;
  acc = SensorSample();
  acc.has_gas = channelLive(gas_ch);
  acc.has_climate = channelLive(climate_ch);
}

// ── Muestreo ───────────────────────────────────────────────────────────────

static void storeReading(int8_t idx, const SensorReading &r) {
  if (acc.count < SLOTS) acc.readings[acc.count++] = r;
  // Campos legacy: los alimenta el PRIMER clima y el PRIMER gas de la tabla.
  if ((int8_t)idx == climate_ch) {
    acc.dht_ok = r.ok;
    if (r.ok) {
      acc.t = r.t;
      acc.h = r.h;
    }
  } else if ((int8_t)idx == gas_ch) {
    acc.mq_raw = r.ok ? r.raw : 0;
    acc.mq_mv = r.ok ? r.mv : 0;
    // Sin DO cableado no hay comparador: `mq_do` va a null, no a un 0 inventado.
    acc.mq_do_valid = r.ok && r.digital_valid;
    acc.mq_do = acc.mq_do_valid ? r.digital : 0;
    acc.mq_rs = r.ok ? r.rs : NAN;
  }
}

bool poll(const Settings &s, SensorSample &out) {
#if GEN_SENSOR_COUNT == 0
  // Sin canales la vuelta termina al instante (la muestra sale con todo a null).
  (void)s;
  out = SensorSample();
  return true;
#else
  if (cursor == 0) {
    acc = SensorSample();
    acc.has_gas = channelLive(gas_ch);
    acc.has_climate = channelLive(climate_ch);
  }
  if (cursor >= GEN_SENSOR_COUNT) cursor = 0;

  const uint8_t i = cursor;
  const Driver *d = ch_drv[i];
  if (d == nullptr) {
    cursor++;  // tipo desconocido o pins incompletos: ya se avisó al arrancar
  } else {
    SensorReading r;
    r.type = GEN_SENSOR_TABLE[i].type;
    r.kind = d->kind;
    if (d->read(i, ch_pins[i], s, r)) {  // false => el canal sigue en curso
      storeReading((int8_t)i, r);
      cursor++;
    }
  }

  if (cursor >= GEN_SENSOR_COUNT) {
    cursor = 0;
    out = acc;
    return true;
  }
  return false;
#endif
}

uint8_t acceptedCount() { return accepted_n; }

const char *acceptedType(uint8_t n) {
  return n < accepted_n ? accepted[n] : nullptr;
}

void writeJson(const SensorReading &r, JsonObject &o) {
  const Driver *d = byKind(r.kind);
  if (d != nullptr && d->toJson != nullptr) d->toJson(r, o);
}

}  // namespace sensors
