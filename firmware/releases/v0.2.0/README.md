# Firmware SensorNode RS v0.2.0

Compilado con:

- `arduino-cli` 1.5.1
- Core `esp32:esp32` **3.3.12**
- FQBN `esp32:esp32:esp32:PartitionScheme=huge_app` (3 MB APP / 1 MB SPIFFS, sin OTA)
- `ArduinoJson` 7.4.3, `DHT sensor library` 1.4.7

Incluye: DHT22 + MQ (A0/DO), protocolo JSON por serie, **BLE NUS** y **Wi-Fi STA +
POST HTTP** al servidor de la Raspberry Pi 4.

## Archivos

| Archivo | Uso |
| ------- | --- |
| `sensornode.ino.merged.bin` | Flasheo completo en `0x0` (bootloader + particiones + app) |
| `sensornode.ino.bin` | Aplicación (para `arduino-cli`/OTA manual) |
| `sensornode.ino.bootloader.bin` | Bootloader (flasheo manual) |
| `sensornode.ino.partitions.bin` | Tabla de particiones `huge_app` |
| `SHA256SUMS` | Verificación de integridad |

## Flashear

Con esptool (recomendado para el binario merged):

```bash
esptool.py --chip esp32 --port /dev/ttyUSB0 --baud 921600 \
  write_flash 0x0 sensornode.ino.merged.bin
```

Con arduino-cli desde el repositorio:

```bash
arduino-cli compile --fqbn esp32:esp32:esp32:PartitionScheme=huge_app \
  --upload -p /dev/ttyUSB0 firmware/sensornode
```

> La partición `huge_app` **no tiene OTA**: flashea por USB. Si usas el IDE de
> Arduino, selecciona *Huge APP (3MB No OTA/1MB SPIFFS)*.

## Configurar enlaces

Abre el monitor serie a **115200** y envía una línea JSON por comando.

Wi-Fi (el ESP32 publica cada muestra en el servidor):

```json
{"cmd":"wifi","enabled":true,"ssid":"TU_RED","pass":"TU_CLAVE","url":"http://192.168.1.174:8080"}
```

BLE (servicio NUS, nombre anunciado):

```json
{"cmd":"ble","enabled":true,"name":"SensorNode-RS"}
```

Estado (incluye IP, RSSI, posts/fails y clientes BLE; nunca la contraseña):

```json
{"cmd":"status"}
```

También se puede configurar desde la app de escritorio, pestaña **Enlace**, con un
enlace Cable o BLE. La URL por defecto es `http://192.168.1.174:8080`.

## BLE

- Servicio NUS: `6e400001-b5a3-f393-e0a9-e50e24dcca9e`
- RX (escritura): `6e400002-b5a3-f393-e0a9-e50e24dcca9e`
- TX (notificación): `6e400003-b5a3-f393-e0a9-e50e24dcca9e`
- JSON troceado en notificaciones de 20 bytes; el cliente reensambla por `\n`.
- Los comandos se escriben en trozos de 20 bytes y terminan en `\n`.

## Estado de verificación

- **Compila** para `esp32:esp32:esp32:PartitionScheme=huge_app`.
- Tamaño: 1,71 MB de 3 MB de app (54 %); 66 KB de RAM global (20 %).
- **No se ha flasheado ni probado con hardware**: la conexión Wi-Fi/BLE real y los
  sensores físicos quedan por validar en el ESP32.
- La API y la web se probaron con el contenedor de la Raspberry Pi 4 y muestras
  inyectadas por HTTP.
