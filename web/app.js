/* =========================================================================
   SensorNode RS — panel web
   Sin dependencias. SVG generado en el cliente.
   ========================================================================= */
(() => {
  'use strict';

  const STORAGE_KEY = 'sensornode.web.config.v1';
  const MAX_READINGS = 5000;
  const MAX_TABLE_ROWS = 500;
  const LOG_LIMIT = 300;

  const METRICS = {
    temp: { label: 'Temperatura', unit: '°C', decimals: 1, variable: '--temp' },
    hum: { label: 'Humedad', unit: '%', decimals: 1, variable: '--hum' },
    gas: { label: 'Gas MQ (A0)', unit: 'ADC', decimals: 0, variable: '--gas' },
  };

  const TABS = {
    panel: {
      title: 'Panel de control',
      subtitle: 'Telemetría ambiental y de gas en tiempo real',
    },
    config: {
      title: 'Configuración',
      subtitle: 'Pines, muestreo y envío de configuración al ESP32',
    },
    link: { title: 'Enlace', subtitle: 'Cable, Bluetooth LE o Wi-Fi' },
    servers: {
      title: 'Servidores',
      subtitle: 'Destinos de telemetría y prueba de conectividad',
    },
    data: { title: 'Datos', subtitle: 'Historial de muestras y exportación' },
  };

  const DEFAULT_CONFIG = {
    theme: 'dark',
    apiUrl: '',
    pins: { dht22: 4, mqA0: 34, mqDo: 25 },
    intervalMs: 5000,
    link: 'cable',
    baud: 115200,
    ssid: '',
    servers: [],
  };

  const state = {
    config: loadConfig(),
    tab: 'panel',
    metric: 'temp',
    readings: [],
    startedAt: null,
    demo: false,
    linkState: 'idle', // idle | connecting | live | error
    pollTimer: null,
    pollBusy: false,
    log: [],
    logOpen: true,
    probeResults: new Map(),
  };

  let saveTimer = 0;
  let toastTimer = 0;
  let confirmResolve = null;
  let resizeRaf = 0;

  // ── Utilidades ────────────────────────────────────────────────────────

  const $ = (sel, root = document) => root.querySelector(sel);
  const $$ = (sel, root = document) => Array.from(root.querySelectorAll(sel));
  const el = (id) => document.getElementById(id);
  const clamp = (v, a, b) => Math.min(b, Math.max(a, v));

  function esc(value) {
    return String(value).replace(/[&<>"']/g, (c) => ({
      '&': '&amp;',
      '<': '&lt;',
      '>': '&gt;',
      '"': '&quot;',
      "'": '&#39;',
    }[c]));
  }

  function numOrNull(value) {
    if (value === null || value === undefined || value === '') return null;
    const n = Number(value);
    return Number.isFinite(n) ? n : null;
  }

  function toMs(value) {
    if (value === null || value === undefined || value === '') return null;
    if (typeof value === 'number' && Number.isFinite(value)) {
      return value < 1e12 ? Math.round(value * 1000) : Math.round(value);
    }
    const s = String(value);
    if (/^\d+(\.\d+)?$/.test(s)) {
      const n = Number(s);
      return n < 1e12 ? Math.round(n * 1000) : Math.round(n);
    }
    const parsed = Date.parse(s);
    return Number.isNaN(parsed) ? null : parsed;
  }

  function clock(ts) {
    return new Date(ts).toISOString().slice(11, 19);
  }

  function fmt(value, decimals) {
    return value === null || value === undefined ? '—' : Number(value).toFixed(decimals);
  }

  function structuredDefaults() {
    return {
      ...DEFAULT_CONFIG,
      pins: { ...DEFAULT_CONFIG.pins },
      servers: [],
    };
  }

  // ── Configuración local ───────────────────────────────────────────────

  function loadConfig() {
    try {
      const raw = localStorage.getItem(STORAGE_KEY);
      if (!raw) return structuredDefaults();
      return normalizeConfig(JSON.parse(raw));
    } catch {
      return structuredDefaults();
    }
  }

  function normalizeConfig(input) {
    const base = structuredDefaults();
    const c = input && typeof input === 'object' ? input : {};
    const out = {
      ...base,
      ...c,
      pins: { ...base.pins, ...(c.pins && typeof c.pins === 'object' ? c.pins : {}) },
    };
    out.theme = c.theme === 'light' ? 'light' : 'dark';
    out.apiUrl = String(c.apiUrl || '');
    out.intervalMs = clamp(numOrNull(c.intervalMs) ?? base.intervalMs, 200, 600000);
    out.link = ['cable', 'ble', 'wifi'].includes(c.link) ? c.link : 'cable';
    out.baud = clamp(numOrNull(c.baud) ?? base.baud, 9600, 921600);
    out.ssid = String(c.ssid || '');
    out.pins.dht22 = clamp(numOrNull(out.pins.dht22) ?? 4, 0, 39);
    out.pins.mqA0 = clamp(numOrNull(out.pins.mqA0) ?? 34, 0, 39);
    out.pins.mqDo = clamp(numOrNull(out.pins.mqDo) ?? 25, 0, 39);
    out.servers = Array.isArray(c.servers)
      ? c.servers.slice(0, 20).map((s) => ({
          name: String((s && s.name) || 'Servidor'),
          url: String((s && s.url) || ''),
        }))
      : [];
    return out;
  }

  function saveConfig({ silent = false } = {}) {
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(state.config));
      return true;
    } catch {
      if (!silent) showNotice('No se pudo guardar la configuración local');
      return false;
    }
  }

  function saveDebounced() {
    clearTimeout(saveTimer);
    saveTimer = setTimeout(() => saveConfig({ silent: true }), 450);
  }

  // ── Tema ──────────────────────────────────────────────────────────────

  function applyTheme(theme, { persist = true } = {}) {
    state.config.theme = theme === 'light' ? 'light' : 'dark';
    document.documentElement.dataset.theme = state.config.theme;
    $$('[data-set-theme]').forEach((b) => {
      b.setAttribute('aria-pressed', String(b.dataset.setTheme === state.config.theme));
    });
    if (persist) saveConfig({ silent: true });
  }

  // ── Registro y avisos ─────────────────────────────────────────────────

  function log(message) {
    state.log.push({ ts: Date.now(), message });
    if (state.log.length > LOG_LIMIT) state.log.splice(0, state.log.length - LOG_LIMIT);
    renderLog();
  }

  function renderLog() {
    const box = el('logLines');
    if (!box) return;
    const count = state.log.length;
    el('logCount').textContent = `${count} ${count === 1 ? 'línea' : 'líneas'}`;
    if (!count) {
      box.innerHTML = '<p class="muted">Sin actividad todavía.</p>';
      return;
    }
    const nearBottom = box.scrollHeight - box.scrollTop - box.clientHeight < 32;
    const items = state.log.slice(-120);
    box.innerHTML = items
      .map(
        (l) =>
          `<p class="log-line"><time>${clock(l.ts)}</time>${esc(l.message)}</p>`
      )
      .join('');
    if (nearBottom) box.scrollTop = box.scrollHeight;
  }

  function openModal(id) {
    const dialog = el(id);
    if (dialog && !dialog.open) dialog.showModal();
  }

  function showNotice(message, { toast = true } = {}) {
    el('notice').textContent = message;
    if (!toast) return;
    const box = el('toast');
    box.textContent = message;
    box.classList.add('is-visible');
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => box.classList.remove('is-visible'), 3400);
  }

  // ── Pestañas ──────────────────────────────────────────────────────────

  function setTab(tab) {
    if (!TABS[tab]) return;
    state.tab = tab;

    $$('.nav-item').forEach((b) => {
      const active = b.dataset.tab === tab;
      b.classList.toggle('is-active', active);
      if (active) b.setAttribute('aria-current', 'page');
      else b.removeAttribute('aria-current');
    });

    $$('.view').forEach((v) => v.classList.toggle('is-active', v.id === `view-${tab}`));
    el('pageTitle').textContent = TABS[tab].title;
    el('pageSubtitle').textContent = TABS[tab].subtitle;
    document.title = `SensorNode RS · ${TABS[tab].title}`;
    el('main').scrollTop = 0;

    if (tab === 'panel') renderPanel();
    else if (tab === 'data') renderData();
    else if (tab === 'servers') renderServers();
    else if (tab === 'config') {
      applyConfigToInputs();
      renderIntervalHuman();
    } else if (tab === 'link') renderLink();

    renderTopbar();
  }

  // ── Datos ─────────────────────────────────────────────────────────────

  function normalizeReadings(payload) {
    let arr = [];
    if (Array.isArray(payload)) arr = payload;
    else if (payload && Array.isArray(payload.readings)) arr = payload.readings;
    else if (payload && Array.isArray(payload.data)) arr = payload.data;

    const out = [];
    for (const r of arr) {
      if (!r || typeof r !== 'object') continue;
      const temp = numOrNull(r.temp ?? r.temperature ?? r.t);
      const hum = numOrNull(r.hum ?? r.humidity ?? r.h);
      const gas = numOrNull(r.gas ?? r.mq_a0 ?? r.mqA0 ?? r.adc ?? r.gas_raw);
      const mqDo = numOrNull(r.mq_do ?? r.mqDo ?? r.do ?? r.digital);
      if (temp === null && hum === null && gas === null) continue;
      const ts =
        toMs(r.ts ?? r.epoch ?? r.timestamp ?? r.time ?? r.created_at) ?? Date.now();
      const seq = r.seq ?? null;
      out.push({
        ts,
        temp,
        hum,
        gas,
        mqDo,
        seq,
        // Una misma marca de tiempo (o seq) identifica la misma muestra aunque
        // el servidor devuelva una ventana móvil en cada consulta.
        key: seq !== null ? `${ts}|${seq}` : `${ts}`,
      });
    }
    return out;
  }

  function addReadings(list) {
    if (!list.length) return 0;
    const seen = new Set(state.readings.map((r) => r.key));
    let added = 0;
    for (const r of list) {
      if (seen.has(r.key)) continue;
      state.readings.push(r);
      seen.add(r.key);
      added += 1;
    }
    if (!added) return 0;
    state.readings.sort((a, b) => a.ts - b.ts);
    if (state.readings.length > MAX_READINGS) {
      state.readings.splice(0, state.readings.length - MAX_READINGS);
    }
    if (!state.startedAt) state.startedAt = state.readings[0].ts;
    return added;
  }

  function seriesFor(metric) {
    const field = metric === 'temp' ? 'temp' : metric === 'hum' ? 'hum' : 'gas';
    const out = [];
    for (const r of state.readings) {
      const v = r[field];
      if (v !== null && v !== undefined) out.push({ ts: r.ts, v });
    }
    return out;
  }

  function stats(series) {
    if (!series.length) return null;
    let min = Infinity;
    let max = -Infinity;
    let sum = 0;
    for (const p of series) {
      min = Math.min(min, p.v);
      max = Math.max(max, p.v);
      sum += p.v;
    }
    return { min, avg: sum / series.length, max };
  }

  function lastOf(series) {
    return series.length ? series[series.length - 1].v : null;
  }

  function lastReading() {
    return state.readings.length ? state.readings[state.readings.length - 1] : null;
  }

  function decimate(points, max) {
    if (points.length <= max) return points;
    const step = Math.ceil(points.length / max);
    const out = [];
    for (let i = 0; i < points.length; i += step) out.push(points[i]);
    const last = points[points.length - 1];
    if (out[out.length - 1] !== last) out.push(last);
    return out;
  }

  function activityBuckets(timestamps, buckets = 28) {
    if (timestamps.length < 2) return [];
    const t0 = timestamps[0];
    const t1 = timestamps[timestamps.length - 1];
    const span = Math.max(1, t1 - t0);
    const out = new Array(buckets).fill(0);
    for (const ts of timestamps) {
      const i = Math.min(buckets - 1, Math.floor(((ts - t0) / span) * buckets));
      out[i] += 1;
    }
    return out;
  }

  // ── Estado del enlace ─────────────────────────────────────────────────

  function setLinkState(next, message) {
    const previous = state.linkState;
    state.linkState = next;
    if (previous !== next) {
      if (message) log(message);
      else if (next === 'live' && previous !== 'live') log('Enlace con la API activo');
    }
    syncPills();
    renderTopbar();
  }

  function linkPillInfo() {
    switch (state.linkState) {
      case 'connecting':
        return { text: 'Conectando…', cls: 'is-warn' };
      case 'live':
        return { text: 'Enlace activo', cls: 'is-ok' };
      case 'error':
        return { text: 'Sin conexión', cls: 'is-danger' };
      default:
        return { text: 'Sin enlace', cls: 'is-faint' };
    }
  }

  function paintPill(id, { text, cls }) {
    const node = el(id);
    if (!node) return;
    node.className = `pill ${cls || ''}`.trim();
    node.innerHTML = `<span class="dot"></span>${esc(text)}`;
  }

  function syncPills() {
    const info = linkPillInfo();
    paintPill('pillLink', info);
    paintPill('nowLink', info);
    const apiPill = el('apiPill');
    if (apiPill) {
      apiPill.className = `pill ${info.cls || ''}`.trim();
      apiPill.innerHTML = `<span class="dot"></span>${esc(info.text)}`;
    }
    const text = el('nowLinkText');
    if (text) {
      text.textContent =
        state.linkState === 'live'
          ? 'Conectado'
          : state.linkState === 'connecting'
            ? 'Conectando…'
            : state.linkState === 'error'
              ? 'Sin conexión'
              : 'Desconectado';
      text.className =
        state.linkState === 'live'
          ? 'is-ok'
          : state.linkState === 'error'
            ? 'is-warn'
            : 'is-muted';
    }
  }

  function renderTopbar() {
    syncPills();
    el('pillSamples').textContent = `${state.readings.length} muestras`;
    el('pillDemo').hidden = !state.demo;
    el('btnTopDisconnect').hidden = !state.pollTimer;
  }

  // ── Panel ─────────────────────────────────────────────────────────────

  function renderPanel() {
    renderTopbar();

    const temps = seriesFor('temp');
    const hums = seriesFor('hum');
    const gas = seriesFor('gas');
    const last = lastReading();

    el('kpiTemp').textContent = fmt(lastOf(temps), 1);
    el('kpiHum').textContent = fmt(lastOf(hums), 1);
    el('kpiGas').textContent = fmt(lastOf(gas), 0);
    el('kpiSamples').textContent = String(state.readings.length);

    const tStats = stats(temps);
    const hStats = stats(hums);
    const gStats = stats(gas);

    el('kpiTempFoot').textContent = tStats
      ? `mín ${tStats.min.toFixed(1)} · máx ${tStats.max.toFixed(1)} °C`
      : 'Sin datos válidos del DHT22';
    el('kpiHumFoot').textContent = hStats
      ? `mín ${hStats.min.toFixed(1)} · máx ${hStats.max.toFixed(1)} %`
      : 'Sin datos válidos del DHT22';

    let doText = 'DO —';
    if (last && last.mqDo === 1) doText = 'DO alto';
    else if (last && last.mqDo === 0) doText = 'DO bajo';
    el('kpiGasFoot').textContent = gStats
      ? `${doText} · ${Math.round(gStats.max)} ADC de pico`
      : 'Sin datos del sensor MQ';

    const start = state.startedAt ?? state.readings[0]?.ts ?? null;
    const elapsed = start ? Math.max(1, (Date.now() - start) / 1000) : 1;
    const rate = state.readings.length / elapsed * 60;
    const intervalSeconds = state.config.intervalMs / 1000;
    el('kpiSamplesFoot').textContent = state.readings.length
      ? `${rate.toFixed(0)} muestras/min · intervalo ${intervalSeconds.toFixed(1)} s`
      : `Intervalo configurado ${intervalSeconds.toFixed(1)} s`;

    el('sessionMeta').textContent = `${state.demo ? 'Demo · ' : ''}Inicio ${
      start ? `${clock(start)} UTC` : '—'
    } · ${state.readings.length} lecturas almacenadas`;

    renderSpark(el('sparkTemp'), lastValues(temps, 140), '--temp');
    renderSpark(el('sparkHum'), lastValues(hums, 140), '--hum');
    renderSpark(el('sparkGas'), lastValues(gas, 140), '--gas');
    renderSpark(
      el('sparkSamples'),
      activityBuckets(state.readings.map((r) => r.ts), 28),
      '--accent'
    );

    renderTrend();
    renderTrendStats();
    renderRings(lastOf(temps), lastOf(hums));
    renderNowRows(last);
    renderRecent();
  }

  function lastValues(series, count) {
    return series.slice(-count).map((p) => p.v);
  }

  function renderNowRows(last) {
    const doNode = el('nowDo');
    if (last && last.mqDo === 1) {
      doNode.textContent = 'ALTO · sobre umbral';
      doNode.className = 'is-warn';
    } else if (last && last.mqDo === 0) {
      doNode.textContent = 'BAJO';
      doNode.className = 'is-ok';
    } else {
      doNode.textContent = '—';
      doNode.className = 'is-muted';
    }
    el('nowInterval').textContent = `${(state.config.intervalMs / 1000).toFixed(1)} s`;
    el('nowLast').textContent = last ? `${clock(last.ts)} UTC` : '—';
  }

  function renderRecent() {
    const box = el('recentTable');
    if (!state.readings.length) {
      box.innerHTML =
        '<p class="empty" style="padding:8px 0">Todavía no se ha recibido ninguna muestra.</p>';
      return;
    }
    box.innerHTML = tableHtml(state.readings.slice(-6).reverse(), false);
  }

  // ── Gráficos ──────────────────────────────────────────────────────────

  function renderTrendStats() {
    const series = seriesFor(state.metric);
    const info = metricInfo();
    const st = stats(series);
    el('trendMeta').textContent = `${info.label} · ${series.length} muestras válidas`;
    el('statMin').textContent = st ? `${st.min.toFixed(info.decimals)} ${info.unit}` : '—';
    el('statAvg').textContent = st ? `${st.avg.toFixed(info.decimals)} ${info.unit}` : '—';
    el('statMax').textContent = st ? `${st.max.toFixed(info.decimals)} ${info.unit}` : '—';
  }

  function emptyTrendText() {
    if (state.linkState === 'connecting') return 'Conectando con el servidor…';
    if (state.linkState === 'error')
      return 'Sin conexión con el servidor. Revisa la URL y CORS.';
    if (state.linkState === 'live') return 'Esperando datos del servidor…';
    return 'Sin muestras todavía. Conecta el ESP32 o activa la demo.';
  }

  function metricInfo() {
    return METRICS[state.metric];
  }

  function renderTrend() {
    const host = el('trendChart');
    if (!host || host.offsetParent === null) return;
    const width = Math.round(host.clientWidth);
    if (!width) return;
    const height = 248;
    const info = metricInfo();
    const series = seriesFor(state.metric);
    const color = `var(${info.variable})`;

    if (series.length < 2) {
      const message = emptyTrendText();
      host.innerHTML = `<svg viewBox="0 0 ${width} ${height}" role="img" aria-label="${esc(
        message
      )}"><text class="chart-empty" x="${width / 2}" y="${height / 2}">${esc(
        message
      )}</text></svg>`;
      return;
    }

    const st = stats(series);
    const label = `Tendencia de ${info.label.toLowerCase()}: mínimo ${st.min.toFixed(
      info.decimals
    )}, media ${st.avg.toFixed(info.decimals)}, máximo ${st.max.toFixed(info.decimals)} ${
      info.unit
    }`;
    const title = `Tendencia · ${info.label} (${info.unit})`;

    const m = { l: 46, r: 12, t: 10, b: 20 };
    const pw = Math.max(1, width - m.l - m.r);
    const ph = Math.max(1, height - m.t - m.b);
    const top = m.t;
    const bottom = m.t + ph;
    const left = m.l;
    const right = m.l + pw;

    let lo = st.min;
    let hi = st.max;
    const span = hi - lo;
    const pad = Math.abs(span) < 1e-9 ? 1 : span * 0.12;
    lo -= pad;
    hi += pad;

    const points = decimate(series, 1100);
    const t0 = points[0].ts;
    const t1 = points[points.length - 1].ts;
    const tSpan = Math.max(1, t1 - t0);
    const xOf = (ts) => left + ((ts - t0) / tSpan) * pw;
    const yOf = (v) => bottom - ((v - lo) / (hi - lo)) * ph;

    const gapMs = Math.max(state.config.intervalMs * 3, 15000);
    const segments = [];
    let current = [];
    let prevTs = null;
    for (const p of points) {
      if (prevTs !== null && p.ts - prevTs > gapMs && current.length) {
        segments.push(current);
        current = [];
      }
      current.push({ x: xOf(p.ts), y: yOf(p.v), ts: p.ts, v: p.v });
      prevTs = p.ts;
    }
    if (current.length) segments.push(current);

    const gradId = `trend-grad-${state.metric}`;
    const parts = [];
    parts.push(
      `<svg viewBox="0 0 ${width} ${height}" role="img" aria-labelledby="trendTitle">`,
      `<title id="trendTitle">${esc(label)}</title>`,
      `<defs><linearGradient id="${gradId}" gradientUnits="userSpaceOnUse" x1="0" y1="${top}" x2="0" y2="${bottom}">`,
      `<stop offset="0" style="stop-color:${color};stop-opacity:.18"/>`,
      `<stop offset="1" style="stop-color:${color};stop-opacity:0"/>`,
      `</linearGradient></defs>`
    );

    for (let k = 0; k <= 2; k += 1) {
      const frac = k / 2;
      const y = bottom - frac * ph;
      const value = lo + (hi - lo) * frac;
      parts.push(
        `<line class="grid-line" x1="${left}" y1="${y.toFixed(1)}" x2="${right}" y2="${y.toFixed(
          1
        )}"/>`,
        `<text class="axis" x="${left - 8}" y="${(y + 3.5).toFixed(1)}" text-anchor="end">${value.toFixed(
          info.decimals
        )}</text>`
      );
    }
    for (let k = 1; k <= 3; k += 1) {
      const x = left + (pw * k) / 4;
      parts.push(
        `<line class="grid-line" x1="${x.toFixed(1)}" y1="${top}" x2="${x.toFixed(
          1
        )}" y2="${bottom}"/>`
      );
    }
    parts.push(
      `<text class="axis" x="${left}" y="${height - 4}" text-anchor="start">${clock(t0)}</text>`,
      `<text class="axis" x="${right}" y="${height - 4}" text-anchor="end">${clock(t1)}</text>`
    );

    for (const segment of segments) {
      if (segment.length < 2) continue;
      const line = segment
        .map((p, i) => `${i === 0 ? 'M' : 'L'}${p.x.toFixed(1)},${p.y.toFixed(1)}`)
        .join(' ');
      parts.push(
        `<path d="${line} L${segment[segment.length - 1].x.toFixed(1)},${bottom} L${segment[0].x.toFixed(
          1
        )},${bottom} Z" fill="url(#${gradId})"/>`
      );
    }
    for (const segment of segments) {
      if (segment.length < 2) continue;
      const line = segment
        .map((p, i) => `${i === 0 ? 'M' : 'L'}${p.x.toFixed(1)},${p.y.toFixed(1)}`)
        .join(' ');
      parts.push(
        `<path class="series-line" d="${line}" style="stroke:${color}"/>`
      );
    }

    const lastPoint = points[points.length - 1];
    const lastX = xOf(lastPoint.ts);
    const lastY = yOf(lastPoint.v);
    parts.push(
      `<circle class="last-dot" cx="${lastX.toFixed(1)}" cy="${lastY.toFixed(
        1
      )}" r="3.6" style="fill:${color}"/>`
    );

    const chipText = `${lastPoint.v.toFixed(info.decimals)} ${info.unit}`;
    const chipWidth = Math.max(48, chipText.length * 6.4 + 14);
    const chipX = Math.max(left, right - chipWidth);
    const chipY = top + 2;
    parts.push(
      `<rect class="last-chip" x="${chipX.toFixed(1)}" y="${chipY}" width="${chipWidth.toFixed(
        1
      )}" height="20" rx="7" style="stroke:${color};stroke-opacity:.5"/>`,
      `<text class="last-chip-text" x="${(chipX + 7).toFixed(1)}" y="${
        chipY + 14
      }" style="fill:${color}">${esc(chipText)}</text>`
    );

    parts.push(
      `<line class="hover-line" x1="0" y1="${top}" x2="0" y2="${bottom}" visibility="hidden"/>`,
      `<circle class="last-dot hover-dot" cx="0" cy="0" r="3.4" style="fill:${color}" visibility="hidden"/>`,
      `</svg>`
    );

    host.innerHTML = parts.join('') + '<div class="chart-tip" role="status"></div>';

    const svg = host.querySelector('svg');
    const hoverLine = host.querySelector('.hover-line');
    const hoverDot = host.querySelector('.hover-dot');
    const tip = host.querySelector('.chart-tip');

    const hideHover = () => {
      hoverLine.setAttribute('visibility', 'hidden');
      hoverDot.setAttribute('visibility', 'hidden');
      tip.classList.remove('is-visible');
    };

    svg.addEventListener('pointermove', (event) => {
      const rect = svg.getBoundingClientRect();
      const x = event.clientX - rect.left;
      const y = event.clientY - rect.top;
      if (x < left || x > right || y < top || y > bottom) {
        hideHover();
        return;
      }
      let nearest = points[0];
      let best = Infinity;
      for (const p of points) {
        const px = xOf(p.ts);
        const d = Math.abs(px - x);
        if (d < best) {
          best = d;
          nearest = p;
        }
      }
      const px = xOf(nearest.ts);
      const py = yOf(nearest.v);
      hoverLine.setAttribute('x1', px.toFixed(1));
      hoverLine.setAttribute('x2', px.toFixed(1));
      hoverLine.setAttribute('visibility', 'visible');
      hoverDot.setAttribute('cx', px.toFixed(1));
      hoverDot.setAttribute('cy', py.toFixed(1));
      hoverDot.setAttribute('visibility', 'visible');
      tip.textContent = `${nearest.v.toFixed(info.decimals)} ${info.unit} · ${clock(
        nearest.ts
      )}`;
      tip.style.left = `${clamp(px, 70, width - 70)}px`;
      tip.style.top = `${py}px`;
      tip.classList.add('is-visible');
    });
    svg.addEventListener('pointerleave', hideHover);
  }

  function renderSpark(host, values, colorVar) {
    if (!host) return;
    const width = Math.max(40, Math.round(host.clientWidth));
    const height = 34;
    if (values.length < 2) {
      host.innerHTML = `<svg viewBox="0 0 ${width} ${height}" aria-hidden="true"><line x1="0" y1="${
        height / 2
      }" x2="${width}" y2="${height / 2}" style="stroke:var(--grid)"/></svg>`;
      return;
    }
    let lo = Infinity;
    let hi = -Infinity;
    for (const v of values) {
      lo = Math.min(lo, v);
      hi = Math.max(hi, v);
    }
    const span = hi - lo;
    const pad = Math.abs(span) < 1e-9 ? 1 : span * 0.18;
    lo -= pad;
    hi += pad;

    const count = values.length;
    const stride = Math.max(1, Math.ceil(count / Math.max(2, width / 2)));
    const pts = [];
    for (let i = 0; i < count; i += stride) {
      const x = (i / (count - 1)) * width;
      const y = height - ((values[i] - lo) / (hi - lo)) * height;
      pts.push([x, y]);
    }
    const lastY = height - ((values[count - 1] - lo) / (hi - lo)) * height;
    if (pts[pts.length - 1][0] < width - 1) pts.push([width, lastY]);

    const line = pts
      .map(([x, y], i) => `${i === 0 ? 'M' : 'L'}${x.toFixed(1)},${y.toFixed(1)}`)
      .join(' ');
    const area = `${line} L${width},${height} L0,${height} Z`;
    const gradId = `spark-${host.id || 'x'}-${colorVar.replace(/[^a-z0-9]/gi, '')}`;

    host.innerHTML = `<svg viewBox="0 0 ${width} ${height}" aria-hidden="true">
      <defs><linearGradient id="${gradId}" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="0" y2="${height}">
        <stop offset="0" style="stop-color:var(${colorVar});stop-opacity:.32"/>
        <stop offset="1" style="stop-color:var(${colorVar});stop-opacity:0"/>
      </linearGradient></defs>
      <path d="${area}" fill="url(#${gradId})"/>
      <path d="${line}" fill="none" style="stroke:var(${colorVar})" stroke-width="1.8" stroke-linejoin="round" stroke-linecap="round"/>
      <circle cx="${width}" cy="${lastY.toFixed(1)}" r="2.4" style="fill:var(${colorVar})"/>
    </svg>`;
  }

  function ringSvg({ value, unit, label, fraction, colorVar }) {
    const f = clamp(Number.isFinite(fraction) ? fraction : 0, 0, 1);
    const dash = (f * 75).toFixed(2);
    const valueText = value === null || value === undefined ? '—' : value.toFixed(1);
    const aria =
      value === null || value === undefined
        ? `${label}: sin datos`
        : `${label}: ${valueText} ${unit}`;
    return `<svg viewBox="0 0 124 140" role="img" aria-label="${esc(aria)}">
      <g transform="rotate(135 62 62)">
        <circle cx="62" cy="62" r="52" pathLength="100" fill="none"
                style="stroke:var(--border-strong)" stroke-width="8" stroke-dasharray="75 100"/>
        ${
          f > 0.004
            ? `<circle cx="62" cy="62" r="52" pathLength="100" fill="none"
                       style="stroke:${colorVar}" stroke-width="8"
                       stroke-dasharray="${dash} 100" stroke-linecap="round"/>`
            : ''
        }
      </g>
      <text class="ring-value" x="62" y="58">${esc(valueText)}</text>
      <text class="ring-unit" x="62" y="74">${esc(unit)}</text>
      <text class="ring-label" x="62" y="135">${esc(label)}</text>
    </svg>`;
  }

  function renderRings(temp, hum) {
    el('rings').innerHTML = `<div class="ring">${ringSvg({
      value: temp,
      unit: '°C',
      label: 'Temperatura',
      fraction: temp === null ? 0 : (temp + 10) / 55,
      colorVar: 'var(--temp)',
    })}</div><div class="ring">${ringSvg({
      value: hum,
      unit: '%',
      label: 'Humedad',
      fraction: hum === null ? 0 : hum / 100,
      colorVar: 'var(--hum)',
    })}</div>`;
  }

  // ── Tablas ────────────────────────────────────────────────────────────

  function tableHtml(rows, withCaption = true) {
    const head =
      '<thead><tr><th>Hora UTC</th><th>Temp. °C</th><th>Humedad %</th><th>MQ A0</th><th>MQ DO</th></tr></thead>';
    const body = rows
      .map(
        (r) => `<tr>
          <td class="num time">${clock(r.ts)}</td>
          <td class="num">${fmt(r.temp, 1)}</td>
          <td class="num">${fmt(r.hum, 1)}</td>
          <td class="num">${fmt(r.gas, 0)}</td>
          <td class="num">${r.mqDo === null || r.mqDo === undefined ? '—' : r.mqDo}</td>
        </tr>`
      )
      .join('');
    return `<div class="table-wrap"><table>${
      withCaption ? '<caption class="sr-only">Muestras recibidas</caption>' : ''
    }${head}<tbody>${body}</tbody></table></div>`;
  }

  function renderData() {
    const total = state.readings.length;
    el('dataMeta').textContent = `${total} lecturas · exportación CSV con época UTC${
      state.demo ? ' · datos de ejemplo' : ''
    }`;
    const box = el('dataCard');
    const previousWrap = box.querySelector('.table-wrap');
    const previousScroll = previousWrap ? previousWrap.scrollTop : 0;

    if (!total) {
      box.innerHTML =
        '<div class="empty"><strong>Sin datos</strong>Conecta la API del servidor o activa la demo para ver muestras.</div>';
      return;
    }
    const rows = state.readings.slice(-MAX_TABLE_ROWS).reverse();
    box.innerHTML =
      tableHtml(rows) +
      (total > MAX_TABLE_ROWS
        ? `<p class="table-note">Mostrando ${MAX_TABLE_ROWS} de ${total} muestras. La exportación CSV incluye todas.</p>`
        : '');

    const nextWrap = box.querySelector('.table-wrap');
    if (nextWrap) nextWrap.scrollTop = previousScroll;
  }

  // ── Servidores ────────────────────────────────────────────────────────

  function renderServers() {
    const box = el('serversCard');
    if (!box) return;
    if (!state.config.servers.length) {
      box.innerHTML =
        '<div class="empty"><strong>No hay servidores configurados todavía.</strong>Añade la IP de la Raspberry Pi 4 para probar la conectividad.</div>';
      return;
    }
    box.innerHTML = state.config.servers
      .map((s, i) => {
        const result = state.probeResults.get(i);
        return `<div class="server-row" data-index="${i}">
          <input class="server-name" data-field="name" value="${esc(s.name)}"
                 aria-label="Nombre del servidor ${i + 1}" placeholder="nombre">
          <input class="server-url" data-field="url" value="${esc(s.url)}"
                 aria-label="URL del servidor ${i + 1}" placeholder="http://192.168.1.50:8080"
                 spellcheck="false" inputmode="url">
          <button class="btn" type="button" data-action="test" data-index="${i}">Probar</button>
          <button class="btn btn-danger" type="button" data-action="delete" data-index="${i}">Eliminar</button>
          ${
            result
              ? `<div class="server-result ${result.ok ? 'is-ok' : 'is-error'}">Resultado: ${esc(
                  result.text
                )}</div>`
              : ''
          }
        </div>`;
      })
      .join('');
  }

  async function testServer(index) {
    const server = state.config.servers[index];
    if (!server || !server.url.trim()) {
      state.probeResults.set(index, { ok: false, text: 'URL vacía' });
      renderServers();
      return;
    }
    state.probeResults.set(index, { ok: true, text: 'Probando…' });
    renderServers();
    const started = performance.now();
    try {
      const controller = new AbortController();
      const timer = setTimeout(() => controller.abort(), 4000);
      try {
        await fetch(normalizeApiUrl(server.url), {
          mode: 'no-cors',
          cache: 'no-store',
          signal: controller.signal,
        });
      } finally {
        clearTimeout(timer);
      }
      state.probeResults.set(index, {
        ok: true,
        text: `OK — ${Math.round(performance.now() - started)} ms (alcance, sin CORS)`,
      });
      log(`Servidor "${server.name}" responde`);
    } catch (error) {
      const reason = error.name === 'AbortError' ? 'tiempo de espera agotado' : error.message;
      state.probeResults.set(index, { ok: false, text: `Sin conexión: ${reason}` });
      log(`Servidor "${server.name}" no responde: ${reason}`);
    }
    renderServers();
  }

  // ── API ───────────────────────────────────────────────────────────────

  function normalizeApiUrl(value) {
    let s = String(value || '').trim();
    if (!s) return '';
    if (!/^https?:\/\//i.test(s)) s = `http://${s}`;
    return s.replace(/\/+$/, '');
  }

  function apiBase() {
    return normalizeApiUrl(state.config.apiUrl);
  }

  async function fetchJson(url, timeoutMs = 5000) {
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), timeoutMs);
    try {
      const response = await fetch(url, { cache: 'no-store', signal: controller.signal });
      if (!response.ok) throw new Error(`HTTP ${response.status}`);
      return await response.json();
    } catch (error) {
      if (error.name === 'AbortError') throw new Error('tiempo de espera agotado');
      throw error;
    } finally {
      clearTimeout(timer);
    }
  }

  async function pollReadings() {
    if (state.pollBusy || state.demo) return false;
    const base = apiBase();
    if (!base) return false;
    state.pollBusy = true;
    try {
      const payload = await fetchJson(`${base}/api/readings?limit=500`, 5000);
      const list = normalizeReadings(payload);
      const added = addReadings(list);
      setLinkState('live', added ? `${added} muestras nuevas recibidas` : null);
      if (added) refreshDataUI();
      else renderTopbar();
      return true;
    } catch (error) {
      setLinkState('error', `Sin conexión con la API: ${error.message}`);
      refreshDataUI();
      return false;
    } finally {
      state.pollBusy = false;
    }
  }

  async function autoDetectApi() {
    if (!location.protocol.startsWith('http')) return;
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), 1500);
    try {
      const response = await fetch('/health', {
        cache: 'no-store',
        signal: controller.signal,
      });
      if (!response.ok) return;
      const data = await response.json().catch(() => null);
      if (!data || data.status !== 'ok') return;
      state.config.apiUrl = location.origin;
      saveConfig({ silent: true });
      el('apiUrl').value = state.config.apiUrl;
      log(`API local detectada: ${location.origin}`);
      connectApi();
    } catch {
      // Servidor estático sin API: se queda en modo vacío/demo.
    } finally {
      clearTimeout(timer);
    }
  }

  async function testApi() {
    const base = apiBase();
    if (!base) {
      showNotice('Configura la URL de la API primero');
      return;
    }
    state.config.apiUrl = base;
    el('apiUrl').value = base;
    saveConfig({ silent: true });
    showNotice('Probando la API…');
    const started = performance.now();
    try {
      await fetchJson(`${base}/health`, 4000);
      showNotice(`API accesible — ${Math.round(performance.now() - started)} ms`);
      log('Prueba de API correcta');
    } catch (error) {
      showNotice(`Sin conexión: ${error.message}`);
      log(`Prueba de API fallida: ${error.message}`);
    }
  }

  async function connectApi() {
    if (state.demo) {
      showNotice('Sal de la demo antes de conectar la API');
      return;
    }
    const base = apiBase();
    if (!base) {
      showNotice('Configura la URL de la API en Enlace');
      setTab('link');
      return;
    }
    state.config.apiUrl = base;
    saveConfig({ silent: true });
    stopPolling({ silent: true });
    setLinkState('connecting', 'Conectando con la API…');
    renderLink();
    await pollReadings();
    state.pollTimer = setInterval(pollReadings, Math.max(2000, state.config.intervalMs));
    renderTopbar();
    renderLink();
  }

  function stopPolling({ silent = false } = {}) {
    const wasPolling = Boolean(state.pollTimer);
    clearInterval(state.pollTimer);
    state.pollTimer = null;
    if (state.linkState !== 'idle') setLinkState('idle', silent ? null : 'Enlace detenido');
    if (wasPolling && !silent) showNotice('Enlace detenido');
    renderTopbar();
    renderLink();
  }

  // ── Demo ──────────────────────────────────────────────────────────────

  function generateDemo() {
    const now = Date.now();
    const total = 180;
    const interval = Math.max(1000, state.config.intervalMs);
    const baseKey = `demo-${now}`;
    const out = [];
    for (let i = 0; i < total; i += 1) {
      const phase = i / 18;
      const ts = now - (total - 1 - i) * interval;
      out.push({
        ts,
        temp: 23.4 + Math.sin(phase) * 1.8 + i * 0.0075,
        hum: 58 - Math.sin(phase) * 9,
        gas: Math.round(1180 + Math.cos(phase) * 120 + i * 0.9),
        mqDo: i % 47 === 0 ? 1 : 0,
        seq: i,
        key: `${baseKey}-${i}`,
      });
    }
    return out;
  }

  function seedDemo() {
    if (state.pollTimer) stopPolling({ silent: true });
    state.readings = [];
    state.startedAt = null;
    addReadings(generateDemo());
    state.demo = true;
    state.startedAt = state.readings[0].ts;
    syncDemoButton();
    log('Modo demo: 180 muestras sintéticas (no son datos reales)');
  }

  async function toggleDemo() {
    if (!state.demo && state.readings.length) {
      const ok = await askConfirm({
        title: 'Activar demo',
        body: `Se reemplazarán las ${state.readings.length} muestras actuales por datos de ejemplo. Exporta antes si las necesitas.`,
        okLabel: 'Activar demo',
      });
      if (!ok) return;
    }
    if (state.demo) {
      state.demo = false;
      state.readings = [];
      state.startedAt = null;
      syncDemoButton();
      log('Demo desactivada; se descartaron los datos de ejemplo');
      showNotice('Demo desactivada');
    } else {
      seedDemo();
      showNotice('Demo activa · datos de ejemplo');
    }
    renderAll();
  }

  function syncDemoButton() {
    const button = el('btnDemo');
    button.textContent = state.demo ? 'Salir de demo' : 'Ver demo';
    button.setAttribute('aria-pressed', String(state.demo));
    button.classList.toggle('btn-demo-active', state.demo);
  }

  // ── Configuración / formularios ───────────────────────────────────────

  function syncConfigFromInputs() {
    state.config.pins.dht22 = clamp(numOrNull(el('pinDht').value) ?? 4, 0, 39);
    state.config.pins.mqA0 = clamp(numOrNull(el('pinA0').value) ?? 34, 0, 39);
    state.config.pins.mqDo = clamp(numOrNull(el('pinDo').value) ?? 25, 0, 39);
    state.config.intervalMs = clamp(numOrNull(el('intervalMs').value) ?? 5000, 2000, 600000);
    state.config.apiUrl = normalizeApiUrl(el('apiUrl').value);
    const ssid = document.getElementById('ssid');
    if (ssid) state.config.ssid = ssid.value;
  }

  function applyConfigToInputs() {
    el('pinDht').value = state.config.pins.dht22;
    el('pinA0').value = state.config.pins.mqA0;
    el('pinDo').value = state.config.pins.mqDo;
    el('intervalMs').value = state.config.intervalMs;
    el('apiUrl').value = state.config.apiUrl;
    const ssid = document.getElementById('ssid');
    if (ssid) ssid.value = state.config.ssid;
    renderIntervalHuman();
  }

  function renderIntervalHuman() {
    const ms = clamp(numOrNull(el('intervalMs').value) ?? 5000, 2000, 600000);
    el('intervalHuman').textContent = `${(ms / 1000).toFixed(1)} s · ${Math.round(
      60000 / ms
    )}/min`;
  }

  function configPayload() {
    syncConfigFromInputs();
    return {
      cmd: 'config',
      dht22_pin: state.config.pins.dht22,
      mq_a0_pin: state.config.pins.mqA0,
      mq_do_pin: state.config.pins.mqDo,
      interval_ms: state.config.intervalMs,
    };
  }

  function renderLink() {
    $$('.mode-card').forEach((card) => {
      const active = card.dataset.link === state.config.link;
      card.classList.toggle('is-selected', active);
      card.setAttribute('aria-pressed', String(active));
    });

    const detail = el('linkDetail');
    if (state.config.link === 'cable') {
      detail.innerHTML = `<h2 class="card-title">Enlace serie · Cable (USB)</h2>
        <p class="card-sub">El puerto serie se abre en la app de escritorio.</p>
        <div class="inset mt10">
          El navegador no puede leer <code>/dev/ttyUSB0</code>. Usa la app de escritorio para
          conectar el ESP32 por cable. Esta web consume la API HTTP del servidor.
        </div>`;
    } else if (state.config.link === 'ble') {
      detail.innerHTML = `<h2 class="card-title">Bluetooth LE</h2>
        <p class="card-sub">Pendiente para v0.2.</p>
        <div class="inset mt10">
          El escaneo BLE y las notificaciones GATT se implementarán en la app de escritorio.
          Mientras tanto, usa el enlace Cable o la API del servidor.
        </div>`;
    } else {
      detail.innerHTML = `<h2 class="card-title">Wi-Fi</h2>
        <p class="card-sub">Aprovisionamiento del ESP32.</p>
        <div class="field field-wide">
          <label for="ssid">SSID</label>
          <input id="ssid" type="text" value="${esc(state.config.ssid)}" placeholder="nombre de la red">
        </div>
        <div class="inset mt10">
          Pendiente para v0.2: aprovisionamiento Wi-Fi y envío HTTP/MQTT al servidor.
        </div>`;
    }

    el('apiUrl').value = state.config.apiUrl;
    el('btnApiConnect').textContent = state.pollTimer ? 'Desconectar' : 'Conectar';
    syncPills();
  }

  function refreshDataUI() {
    renderTopbar();
    if (state.tab === 'panel') renderPanel();
    else if (state.tab === 'data') renderData();
  }

  function exportCsv() {
    if (!state.readings.length) {
      showNotice('No hay muestras para exportar');
      return;
    }
    const lines = ['epoch,temperatura_c,humedad_pct,mq_a0,mq_do'];
    for (const r of state.readings) {
      lines.push(
        [
          Math.floor(r.ts / 1000),
          r.temp === null ? '' : r.temp.toFixed(2),
          r.hum === null ? '' : r.hum.toFixed(2),
          r.gas === null ? '' : Math.round(r.gas),
          r.mqDo === null ? '' : r.mqDo,
        ].join(',')
      );
    }
    const blob = new Blob([`${lines.join('\n')}\n`], { type: 'text/csv;charset=utf-8' });
    const url = URL.createObjectURL(blob);
    const link = document.createElement('a');
    link.href = url;
    link.download = 'sensornode-datos.csv';
    document.body.appendChild(link);
    link.click();
    link.remove();
    setTimeout(() => URL.revokeObjectURL(url), 1200);
    log(`${state.readings.length} muestras exportadas a CSV`);
    showNotice('CSV descargado');
  }

  async function clearData() {
    if (!state.readings.length) {
      showNotice('No hay datos que limpiar');
      return;
    }
    const confirmed = await askConfirm({
      title: 'Limpiar datos',
      body: `Se borrarán ${state.readings.length} muestras de esta sesión. La exportación CSV dejará de incluirlas.`,
      okLabel: 'Limpiar',
    });
    if (!confirmed) return;
    const wasDemo = state.demo;
    state.readings = [];
    state.startedAt = null;
    state.demo = false;
    syncDemoButton();
    renderAll();
    log(`Datos borrados de la sesión${wasDemo ? ' (demo)' : ''}`);
    showNotice('Datos borrados');
  }

  function askConfirm({ title, body, okLabel }) {
    el('confirmTitle').textContent = title;
    el('confirmBody').textContent = body;
    el('confirmOk').textContent = okLabel || 'Confirmar';
    openModal('confirmDialog');
    return new Promise((resolve) => {
      confirmResolve = resolve;
    });
  }

  function resolveConfirm(value) {
    if (!confirmResolve) return;
    const resolve = confirmResolve;
    confirmResolve = null;
    if (el('confirmDialog').open) el('confirmDialog').close();
    resolve(value);
  }

  // ── Eventos ───────────────────────────────────────────────────────────

  function bindStaticEvents() {
    $$('.nav-item').forEach((button) => {
      button.addEventListener('click', () => setTab(button.dataset.tab));
    });

    $$('[data-set-theme]').forEach((button) => {
      button.addEventListener('click', () => applyTheme(button.dataset.setTheme));
    });

    $$('[data-metric]').forEach((button) => {
      button.addEventListener('click', () => {
        state.metric = button.dataset.metric;
        $$('[data-metric]').forEach((b) => {
          const active = b.dataset.metric === state.metric;
          b.classList.toggle('is-active', active);
          b.setAttribute('aria-pressed', String(active));
        });
        renderTrend();
        renderTrendStats();
      });
    });

    $$('[data-goto]').forEach((button) => {
      button.addEventListener('click', () => setTab(button.dataset.goto));
    });

    el('btnDemo').addEventListener('click', toggleDemo);
    el('btnExport').addEventListener('click', exportCsv);
    el('btnExport2').addEventListener('click', exportCsv);
    el('btnClear').addEventListener('click', clearData);
    el('btnSave').addEventListener('click', () => {
      syncConfigFromInputs();
      applyConfigToInputs();
      if (saveConfig()) {
        log('Configuración guardada en localStorage');
        showNotice('Configuración guardada');
      }
    });

    el('btnLogToggle').addEventListener('click', () => {
      state.logOpen = !state.logOpen;
      el('logLines').hidden = !state.logOpen;
      el('btnLogToggle').textContent = state.logOpen ? 'Ocultar' : 'Mostrar';
      el('btnLogToggle').setAttribute('aria-expanded', String(state.logOpen));
    });

    el('btnTopDisconnect').addEventListener('click', () => stopPolling());

    // Configuración
    [el('pinDht'), el('pinA0'), el('pinDo')].forEach((input) => {
      input.addEventListener('input', () => {
        syncConfigFromInputs();
        saveDebounced();
      });
      input.addEventListener('change', () => {
        syncConfigFromInputs();
        input.value = input === el('pinDht')
          ? state.config.pins.dht22
          : input === el('pinA0')
            ? state.config.pins.mqA0
            : state.config.pins.mqDo;
        saveConfig({ silent: true });
      });
    });

    el('intervalMs').addEventListener('input', () => {
      renderIntervalHuman();
      syncConfigFromInputs();
      saveDebounced();
    });
    el('intervalMs').addEventListener('change', () => {
      syncConfigFromInputs();
      el('intervalMs').value = state.config.intervalMs;
      renderIntervalHuman();
      saveConfig({ silent: true });
    });

    el('btnSendConfig').addEventListener('click', () => {
      const payload = JSON.stringify(configPayload(), null, 2);
      el('jsonBody').textContent = payload;
      el('jsonDialog').showModal();
      showNotice('El enlace serie solo está disponible en la app de escritorio');
      log('Envío serie no disponible en la web; payload mostrado para copiar');
    });

    el('btnViewJson').addEventListener('click', () => {
      el('jsonBody').textContent = JSON.stringify(configPayload(), null, 2);
      openModal('jsonDialog');
    });

    // API
    el('apiUrl').addEventListener('change', () => {
      state.config.apiUrl = normalizeApiUrl(el('apiUrl').value);
      el('apiUrl').value = state.config.apiUrl;
      saveConfig({ silent: true });
    });
    el('apiUrl').addEventListener('input', () => {
      state.config.apiUrl = el('apiUrl').value;
      saveDebounced();
    });
    el('btnApiTest').addEventListener('click', testApi);
    el('btnApiConnect').addEventListener('click', () => {
      if (state.pollTimer) stopPolling();
      else connectApi();
    });

    // Modo de enlace
    $$('.mode-card').forEach((card) => {
      card.addEventListener('click', () => {
        state.config.link = card.dataset.link;
        saveConfig({ silent: true });
        renderLink();
        log(`Modo de enlace: ${card.querySelector('strong').textContent}`);
      });
    });

    el('linkDetail').addEventListener('input', (event) => {
      if (event.target && event.target.id === 'ssid') {
        state.config.ssid = event.target.value;
        saveDebounced();
      }
    });

    // Servidores
    el('btnAddServer').addEventListener('click', () => {
      state.config.servers.push({
        name: `Servidor ${state.config.servers.length + 1}`,
        url: '',
      });
      saveConfig({ silent: true });
      renderServers();
      log('Servidor añadido');
    });

    el('serversCard').addEventListener('input', (event) => {
      const row = event.target.closest('.server-row');
      if (!row) return;
      const index = Number(row.dataset.index);
      const field = event.target.dataset.field;
      if (!field || !state.config.servers[index]) return;
      state.config.servers[index][field] = event.target.value;
      saveDebounced();
    });

    el('serversCard').addEventListener('click', async (event) => {
      const button = event.target.closest('[data-action]');
      if (!button) return;
      const index = Number(button.dataset.index);
      if (button.dataset.action === 'test') {
        testServer(index);
      } else if (button.dataset.action === 'delete') {
        const server = state.config.servers[index];
        if (!server) return;
        const ok = await askConfirm({
          title: 'Eliminar servidor',
          body: `Se eliminará "${server.name || 'Servidor'}" de la lista local.`,
          okLabel: 'Eliminar',
        });
        if (!ok) return;
        state.config.servers.splice(index, 1);
        state.probeResults.clear();
        saveConfig({ silent: true });
        renderServers();
        log(`Servidor "${server.name}" eliminado`);
      }
    });

    // Diálogos
    $$('[data-close]').forEach((button) => {
      button.addEventListener('click', () => {
        const dialog = el(button.dataset.close);
        if (button.dataset.close === 'confirmDialog') resolveConfirm(false);
        else if (dialog) dialog.close();
      });
    });
    el('confirmOk').addEventListener('click', () => resolveConfirm(true));
    el('confirmCancel').addEventListener('click', () => resolveConfirm(false));
    el('confirmDialog').addEventListener('cancel', (event) => {
      event.preventDefault();
      resolveConfirm(false);
    });

    window.addEventListener('resize', () => {
      cancelAnimationFrame(resizeRaf);
      resizeRaf = requestAnimationFrame(() => {
        if (state.tab === 'panel') renderPanel();
      });
    });

    document.addEventListener('visibilitychange', () => {
      if (!document.hidden && state.pollTimer) pollReadings();
    });
  }

  function renderAll() {
    renderTopbar();
    if (state.tab === 'panel') renderPanel();
    else if (state.tab === 'data') renderData();
    else if (state.tab === 'servers') renderServers();
    else if (state.tab === 'link') renderLink();
    renderLog();
  }

  function init() {
    const params = new URLSearchParams(window.location.search);
    const themeParam = params.get('theme');
    const hasThemeParam = themeParam === 'light' || themeParam === 'dark';
    applyTheme(hasThemeParam ? themeParam : state.config.theme, {
      persist: hasThemeParam,
    });

    bindStaticEvents();

    const apiParam = params.get('api');
    if (apiParam) {
      state.config.apiUrl = normalizeApiUrl(apiParam);
      saveConfig({ silent: true });
    }

    applyConfigToInputs();
    syncDemoButton();

    if (params.get('demo') === '1') seedDemo();

    const tabParam = params.get('tab');
    setTab(TABS[tabParam] ? tabParam : 'panel');

    if (params.get('connect') === '1' && state.config.apiUrl && !state.demo) {
      connectApi();
    } else if (!state.demo && !state.config.apiUrl) {
      autoDetectApi();
    }

    log('SensorNode RS · interfaz web lista');
    if (state.demo) {
      log('Datos de ejemplo activos: no son lecturas reales');
    } else if (!state.config.apiUrl) {
      log('Sin API configurada. Puedes revisar el diseño con «Ver demo».');
    }

    requestAnimationFrame(() => {
      requestAnimationFrame(() => document.documentElement.classList.remove('preload'));
    });
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', init);
  } else {
    init();
  }
})();
