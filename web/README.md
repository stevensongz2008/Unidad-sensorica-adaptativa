# SensorNode RS — dashboard web

Frontend estático en **HTML + CSS + JavaScript**, sin dependencias ni build. Reproduce
la identidad visual de la app de escritorio: misma paleta, tipografía, tarjetas,
navegación lateral, gráficos SVG y registro inferior.

```text
web/
├── index.html     estructura y vistas (Panel, Configuración, Enlace, Servidores, Datos)
├── styles.css     tokens de color claro/oscuro y componentes
├── app.js         estado, gráficos SVG, demo, API y persistencia local
├── favicon.svg    marca de la app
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

## Enlaces profundos

| Parámetro | Efecto |
| --------- | ------ |
| `?tab=panel\|config\|link\|servers\|data` | Abre una vista concreta |
| `?theme=light\|dark` | Fija el tema antes del primer pintado |
| `?demo=1` | Carga 180 muestras sintéticas marcadas como **DEMO** |
| `?api=http://host:puerto` | Configura la URL base de la API |
| `?connect=1` | Conecta y empieza a consultar la API al cargar |
| — | Sin `api=` y servida por el contenedor, autodetecta `/health` en el mismo origen |

Ejemplo para una Raspberry Pi en la LAN:

```text
http://localhost:8080/?api=http://192.168.1.50:8080&connect=1
```

## Datos y API

La web consulta la API cada `intervalo` (mínimo 2 s). Contrato mínimo:

```http
GET {base}/health
→ 200 (cualquier cuerpo JSON)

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
| `temp` | `t`, `temperature` | `null`/ausente = fallo del DHT22 (se dibuja un hueco). |
| `hum` | `h`, `humidity` | Igual que `temp`. |
| `gas` | `mq_a0`, `mqA0`, `adc`, `gas_raw` | Valor ADC crudo. |
| `mq_do` | `mqDo`, `do`, `digital` | Salida digital del sensor MQ. |
| `seq` | — | Recomendado: identifica la muestra y evita duplicados. |

**Deduplicación:** la web identifica una muestra por `ts` + `seq` (o solo `ts` si no
hay `seq`). Si el servidor devuelve una ventana móvil en cada consulta, no se
acumulan duplicados. El backend incluido devuelve `ts` en **milisegundos**; la app de
escritorio lo convierte a segundos y la web lo muestra en UTC.

El backend de referencia está en [`../container/app.py`](../container/app.py) y sirve
la web desde `/`: no hay CORS entre página y API. `POST /api/readings` acepta el JSON
del firmware por Wi-Fi; `GET /api/readings` alimenta este panel.

**CORS:** el servidor debe enviar, por ejemplo:

```http
Access-Control-Allow-Origin: http://localhost:8080
Access-Control-Allow-Methods: GET, OPTIONS
Access-Control-Allow-Headers: Content-Type
```

La prueba de **Servidores** usa `fetch(..., { mode: "no-cors" })`: comprueba alcance
y latencia, pero no puede leer el estado HTTP ni el cuerpo. La prueba de **Enlace**
usa `GET /health` y sí requiere CORS.

> No expongas la API directamente a Internet. El diseño previsto usa Cloudflare
> Tunnel/VPN y autenticación en la Raspberry Pi 4.

## Demo y honestidad de los datos

- La demo **no se carga sola**: se activa con el botón **Ver demo** o `?demo=1`.
- Mientras está activa aparece la píldora **DEMO**, el resumen dice “Demo” y el
  registro aclara que son 180 muestras sintéticas.
- Al salir de la demo (o recargar) los datos de ejemplo se descartan; no se guardan
  en `localStorage` ni se mezclan con lecturas reales.
- Las tarjetas, el gráfico y la tabla usan guiones y huecos cuando no hay datos.
  No se generan ceros falsos.

## Persistencia

`localStorage["sensornode.web.config.v1"]`:

```json
{
  "theme": "dark",
  "apiUrl": "http://192.168.1.50:8080",
  "pins": { "dht22": 4, "mqA0": 34, "mqDo": 25 },
  "intervalMs": 5000,
  "link": "cable",
  "baud": 115200,
  "ssid": "",
  "servers": []
}
```

No se almacenan credenciales. El tema se guarda al instante; los campos se guardan
al confirmar **Guardar configuración** o al modificarse (con un pequeño retardo).

## Diseño

La fuente de verdad de la paleta es [`app/src/theme.rs`](../app/src/theme.rs). Los
tokens CSS replican ambos temas:

| Rol | Oscuro | Claro |
| --- | ------ | ----- |
| Fondo | `#0A100E` | `#F4F6F3` |
| Tarjeta | `#121B18` | `#FFFFFF` |
| Borde | `#1F2B27` | `#E2E7E1` |
| Texto | `#E8F0EC` | `#14201A` |
| Acento | `#4FD1A5` | `#0F7A63` |
| Temperatura | `#F0A46B` | `#B45F2C` |
| Humedad | `#6FB8E8` | `#2A638F` |
| Gas | `#B79BF0` | `#6E5099` |

Los gráficos son SVG generados en el cliente: ejes etiquetados, relleno degradado,
huecos reales y tooltip con el valor exacto. Cada SVG lleva `role="img"` y un
`<title>` con el resumen; la tabla de **Datos** es la alternativa accesible.

## Estado

- ✅ Frontend funcional y probado con una API simulada (CORS, polling, deduplicación).
- ✅ Modo demo explícito, tema claro/oscuro, persistencia local y enlaces profundos.
- ✅ Servidor de ingesta + SQLite en contenedor Podman/Docker (`../container/`).
- ✅ Autodetección de la API cuando se sirve desde el contenedor.
- ✅ Enlaces Cable/BLE/Wi-Fi en la app de escritorio; firmware v0.2.
- ⬜ Autenticación y túnel (Cloudflare Tunnel/VPN).
