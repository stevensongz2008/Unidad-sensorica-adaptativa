# SensorNode RS — dashboard web

Frontend estático en **HTML + CSS + JavaScript**, sin dependencias ni build. Está centrado
exclusivamente en **monitoreo**: Panel y Datos. La configuración del ESP32, los enlaces
USB/BLE/Wi-Fi, la administración de servidores y el registro técnico pertenecen a la app de
escritorio y no se muestran en esta página.

```text
web/
├── index.html     estructura de Panel y Datos
├── styles.css     tokens claro/oscuro, componentes y diseño adaptable
├── app.js         estado, gráficos SVG, demo, API y persistencia mínima
├── favicon.svg    marca del proyecto
└── README.md
```

## Ejecutar

```bash
cd web
python3 -m http.server 8080
# abrir http://localhost:8080
```

También sirve cualquier servidor estático (Nginx, Caddy, `npx serve`). Evita abrir el
archivo con `file://` si vas a usar la API: el origen sería `null` y el navegador
aplicaría restricciones de CORS distintas.

**Servido por el contenedor**: al abrir `http://<host>:8080` la web consulta
`/health` en el mismo origen; si responde `{"status":"ok"}`, configura la API sola y
empieza a leer. No hace falta escribir la URL. Ver
[`../container/README.md`](../container/README.md).

Si ya hay una URL de API guardada en `localStorage`, la página se reconecta sola al
recargar. El botón **Actualizar** repite la consulta bajo demanda. Si no hay API
disponible, la interfaz mantiene el estado vacío y permite activar la demo; nunca
sustituye lecturas reales por ceros o datos inventados.

## Enlaces profundos

| Parámetro | Efecto |
| --------- | ------ |
| `?tab=panel\|data` | Abre una vista concreta |
| `?theme=light\|dark` | Fija el tema antes del primer pintado |
| `?demo=1` | Carga 180 muestras sintéticas marcadas como **Demo** |
| `?api=http://host:puerto` | Configura la URL base de la API sin mostrar controles de escritorio |
| `?connect=1` | Fuerza la conexión al cargar (útil junto a `?api=`) |
| — | Con una API guardada se reconecta sola; sin ella, si la sirve el contenedor, autodetecta `/health` |

Ejemplo para una Raspberry Pi en la LAN:

```text
http://localhost:8080/?api=http://192.168.1.50:8080&connect=1
```

Si la API está en otro origen, debe permitir CORS desde el origen de la página. Cuando la
misma aplicación de contenedor sirve frontend y API no hay CORS entre ambos.

## Datos y API

La web consulta la API cada `intervalMs` (mínimo 2 s). Contrato mínimo:

```http
GET {base}/health
→ 200 { "status": "ok" }

GET {base}/api/readings?limit=500
→ 200 [ ... ]  ó  { "readings": [ ... ] }
```

Cada muestra admite estos campos (se aceptan alias del firmware):

```json
{
  "ts": 1763590000,
  "temp": 23.8,
  "hum": 62.5,
  "gas": 1236,
  "mq_do": 0,
  "seq": 42,
  "dht_ok": true
}
```

| Campo | Alias aceptados | Notas |
| ----- | --------------- | ----- |
| `ts` | `epoch`, `timestamp`, `time`, `created_at` | Segundos o milisegundos. Si falta se usa la hora de llegada. |
| `temp` | `t`, `temperature` | `null`/ausente = fallo del DHT22 (no se dibuja como cero). |
| `hum` | `h`, `humidity` | Igual que `temp`. |
| `gas` | `mq_a0`, `mqA0`, `adc`, `gas_raw` | Valor ADC crudo. |
| `mq_do` | `mqDo`, `do`, `digital` | Salida digital del sensor MQ. |
| `seq` | — | Recomendado: identifica la muestra y evita duplicados. |

**Deduplicación:** la web identifica una muestra por `ts` + `seq` (o solo `ts` si no
hay `seq`). Si el servidor devuelve una ventana móvil en cada consulta, no se
acumulan duplicados. El backend incluido devuelve `ts` en **milisegundos** y la web muestra
las fechas y horas en UTC.

El backend de referencia está en [`../container/app.py`](../container/app.py).
`POST /api/readings` acepta el JSON del firmware por Wi-Fi; `GET /api/readings` alimenta
este panel.

> La API no tiene autenticación ni TLS y está pensada para LAN. No expongas el puerto 8080
> directamente a Internet.

## Demo y honestidad de los datos

- La demo **no se carga sola**: se activa con **Ver demo** o `?demo=1`.
- Mientras está activa aparecen la píldora **Demo**, la fuente “Datos sintéticos” y el
  resumen “Datos de ejemplo”.
- Al salir de la demo o recargar, sus datos se descartan; no se guardan en `localStorage`,
  no se envían al servidor ni se mezclan con lecturas reales.
- Si se exporta durante la demo, el nombre del archivo incluye `demo` para evitar
  confundirlo con telemetría real.
- Las tarjetas, el gráfico y las tablas usan guiones cuando no hay datos. Los valores
  inválidos nunca se convierten en ceros.
- Si una actualización falla, las lecturas anteriores permanecen visibles y aparece un
  aviso de conexión con la acción **Reintentar**.

## Persistencia

`localStorage["sensornode.web.config.v1"]` conserva solamente preferencias de lectura:

```json
{
  "theme": "dark",
  "apiUrl": "http://192.168.1.50:8080",
  "intervalMs": 5000
}
```

Las configuraciones antiguas pueden contener otras claves; esta versión las ignora y las
elimina del almacenamiento al cargar. `apiUrl` se usa para reconectar automáticamente al
recargar; bórrala del `localStorage` si quieres volver al estado vacío. No se almacenan
credenciales ni lecturas.

## Diseño y accesibilidad

La paleta semántica replica [`app/src/theme.rs`](../app/src/theme.rs): esmeralda como acento,
naranja para temperatura, azul para humedad y violeta para gas. La web usa una cabecera con
navegación segmentada en lugar de la barra lateral de la aplicación.

- Tarjetas con el valor de la última muestra y mínimos/máximos de la misma ventana de datos.
- Gráfico SVG con escala automática, huecos por nulos e interrupciones temporales, y tooltip con valor y hora.
- Alternativa tabular bajo **Ver datos del gráfico** (incluye `—` en los huecos) y en la vista **Datos**.
- Navegación por teclado, foco visible, respeto de `prefers-reduced-motion` y temas claro/oscuro.
- Diseño adaptable para móvil y escritorio; las tablas tienen desplazamiento propio para no
  ensanchar la página.

## Estado

- ✅ Monitor web con Panel y Datos, sin controles exclusivos de la app de escritorio.
- ✅ Modo demo explícito, tema claro/oscuro, persistencia mínima y enlaces profundos.
- ✅ Servidor de ingesta + SQLite en contenedor Podman/Docker (`../container/`).
- ✅ Autodetección de la API cuando se sirve desde el contenedor.
- ⬜ Autenticación y TLS; no forman parte de este frontend estático.
