/* SensorNode RS — monitor web. Sin dependencias; SVG generado en el cliente. */
(() => {
  'use strict';

  const STORAGE_KEY = 'sensornode.web.config.v1';
  const MAX_READINGS = 5000;
  const MAX_TABLE_ROWS = 500;
  const DEMO_TOTAL = 180;

  const METRICS = {
    temp: { label: 'Temperatura', unit: '°C', decimals: 1, variable: '--temp', icon: 'thermometer' },
    hum: { label: 'Humedad', unit: '%', decimals: 1, variable: '--hum', icon: 'droplet' },
    gas: { label: 'Gas MQ (A0)', unit: 'ADC', decimals: 0, variable: '--gas', icon: 'gas' },
  };

  const TABS = {
    panel: { title: 'Panel ambiental' },
    data: { title: 'Historial de lecturas' },
  };

  const DEFAULT_CONFIG = {
    theme: 'dark',
    apiUrl: '',
    intervalMs: 5000,
  };

  const state = {
    config: loadConfig(),
    tab: 'panel',
    metric: 'temp',
    readings: [],
    startedAt: null,
    demo: false,
    linkState: 'idle', // idle | connecting | live | error
    lastError: '',
    pollTimer: null,
    pollBusy: false,
    pollVersion: 0,
    pollController: null,
  };

  let toastTimer = 0;
  let confirmResolve = null;
  let resizeRaf = 0;
  let trendAnimatedMetric = null;
  const numberRafs = new WeakMap();

  // ── Utilidades ────────────────────────────────────────────────────────

  const $ = (sel, root = document) => root.querySelector(sel);
  const $$ = (sel, root = document) => Array.from(root.querySelectorAll(sel));
  const el = (id) => document.getElementById(id);
  const clamp = (value, min, max) => Math.min(max, Math.max(min, value));

  function esc(value) {
    return String(value).replace(/[&<>"']/g, (char) => ({
      '&': '&amp;',
      '<': '&lt;',
      '>': '&gt;',
      '"': '&quot;',
      "'": '&#39;',
    }[char]));
  }

  function numOrNull(value) {
    if (value === null || value === undefined || value === '') return null;
    const number = Number(value);
    return Number.isFinite(number) ? number : null;
  }

  function toMs(value) {
    if (value === null || value === undefined || value === '') return null;
    if (typeof value === 'number' && Number.isFinite(value)) {
      return value < 1e12 ? Math.round(value * 1000) : Math.round(value);
    }
    const text = String(value);
    if (/^\d+(\.\d+)?$/.test(text)) {
      const number = Number(text);
      return number < 1e12 ? Math.round(number * 1000) : Math.round(number);
    }
    const parsed = Date.parse(text);
    return Number.isNaN(parsed) ? null : parsed;
  }

  function clock(ts) {
    return new Date(ts).toISOString().slice(11, 19);
  }

  function dateClock(ts) {
    const date = new Date(ts).toISOString();
    return `${date.slice(0, 10)} ${date.slice(11, 19)}`;
  }

  function fmt(value, decimals = 0) {
    if (value === null || value === undefined || !Number.isFinite(Number(value))) return '—';
    return Number(value).toLocaleString('es-CO', {
      minimumFractionDigits: decimals,
      maximumFractionDigits: decimals,
    });
  }

  const reduceMotion = () => window.matchMedia('(prefers-reduced-motion: reduce)').matches;

  /** Interpola una cifra KPI en ~520 ms en lugar de saltar al nuevo valor. */
  function tweenNumber(node, target, decimals = 0) {
    if (!node) return;
    const pending = numberRafs.get(node);
    if (pending) cancelAnimationFrame(pending);

    if (target === null || target === undefined || !Number.isFinite(Number(target))) {
      numberRafs.delete(node);
      node.dataset.value = '';
      node.textContent = '—';
      return;
    }

    const to = Number(target);
    const stored = node.dataset.value;
    const from = stored === '' || stored === undefined ? 0 : Number(stored);
    if (reduceMotion() || !Number.isFinite(from) || Math.abs(to - from) < 1e-9) {
      node.textContent = fmt(to, decimals);
      node.dataset.value = String(to);
      return;
    }

    const started = performance.now();
    const duration = 520;
    const tick = (now) => {
      const t = clamp((now - started) / duration, 0, 1);
      const eased = 1 - Math.pow(1 - t, 3);
      node.textContent = fmt(from + (to - from) * eased, decimals);
      if (t < 1) {
        numberRafs.set(node, requestAnimationFrame(tick));
      } else {
        node.textContent = fmt(to, decimals);
        node.dataset.value = String(to);
        numberRafs.delete(node);
      }
    };
    numberRafs.set(node, requestAnimationFrame(tick));
  }

  function icon(name) {
    return `<svg class="icon" aria-hidden="true"><use href="#i-${name}"/></svg>`;
  }

  // ── Configuración local mínima ────────────────────────────────────────

  function loadConfig() {
    try {
      const raw = localStorage.getItem(STORAGE_KEY);
      return raw ? normalizeConfig(JSON.parse(raw)) : { ...DEFAULT_CONFIG };
    } catch {
      return { ...DEFAULT_CONFIG };
    }
  }

  function normalizeConfig(input) {
    const config = input && typeof input === 'object' ? input : {};
    return {
      theme: config.theme === 'light' ? 'light' : 'dark',
      apiUrl: String(config.apiUrl || ''),
      intervalMs: clamp(numOrNull(config.intervalMs) ?? DEFAULT_CONFIG.intervalMs, 2000, 600000),
    };
  }

  function saveConfig({ silent = false } = {}) {
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(state.config));
      return true;
    } catch {
      if (!silent) showNotice('No se pudo guardar la preferencia local');
      return false;
    }
  }

  function applyTheme(theme, { persist = true } = {}) {
    state.config.theme = theme === 'light' ? 'light' : 'dark';
    document.documentElement.dataset.theme = state.config.theme;
    $$('[data-set-theme]').forEach((button) => {
      button.setAttribute('aria-pressed', String(button.dataset.setTheme === state.config.theme));
    });
    if (persist) saveConfig({ silent: true });
  }

  // ── Avisos y navegación ───────────────────────────────────────────────

  function showNotice(message) {
    const toast = el('toast');
    toast.textContent = message;
    toast.classList.add('is-visible');
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => toast.classList.remove('is-visible'), 3400);
  }

  function setTab(tab) {
    if (!TABS[tab]) return;
    state.tab = tab;

    $$('.nav-item').forEach((button) => {
      const active = button.dataset.tab === tab;
      button.classList.toggle('is-active', active);
      if (active) button.setAttribute('aria-current', 'page');
      else button.removeAttribute('aria-current');
    });

    $$('.view').forEach((view) => view.classList.toggle('is-active', view.id === `view-${tab}`));
    document.title = `SensorNode RS · ${TABS[tab].title}`;
    window.scrollTo(0, 0);

    if (tab === 'panel') renderPanel();
    else renderData();
    renderStatus();
  }

  // ── Datos y contrato de la API ────────────────────────────────────────

  function normalizeReadings(payload) {
    let list = [];
    if (Array.isArray(payload)) list = payload;
    else if (payload && Array.isArray(payload.readings)) list = payload.readings;
    else if (payload && Array.isArray(payload.data)) list = payload.data;

    const normalized = [];
    for (const reading of list) {
      if (!reading || typeof reading !== 'object') continue;
      const temp = numOrNull(reading.temp ?? reading.temperature ?? reading.t);
      const hum = numOrNull(reading.hum ?? reading.humidity ?? reading.h);
      const gas = numOrNull(reading.gas ?? reading.mq_a0 ?? reading.mqA0 ?? reading.adc ?? reading.gas_raw);
      const mqDo = numOrNull(reading.mq_do ?? reading.mqDo ?? reading.do ?? reading.digital);
      if (temp === null && hum === null && gas === null) continue;

      const parsedTs = toMs(reading.ts ?? reading.epoch ?? reading.timestamp ?? reading.time ?? reading.created_at);
      const ts = parsedTs ?? Date.now();
      const seq = reading.seq ?? null;
      normalized.push({
        ts,
        temp,
        hum,
        gas,
        mqDo,
        seq,
        // Contrato normal: ts + seq, o solo ts. Si falta ts, seq evita duplicar
        // la misma muestra en cada respuesta; sin ts ni seq no hay clave estable.
        key: seq !== null ? (parsedTs === null ? `seq|${seq}` : `${ts}|${seq}`) : `${ts}`,
      });
    }
    return normalized;
  }

  function addReadings(list) {
    if (!list.length) return 0;
    const seen = new Set(state.readings.map((reading) => reading.key));
    let added = 0;
    for (const reading of list) {
      if (seen.has(reading.key)) continue;
      state.readings.push(reading);
      seen.add(reading.key);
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

  function seriesFor(metric, { gaps = false } = {}) {
    const field = metric === 'temp' ? 'temp' : metric === 'hum' ? 'hum' : 'gas';
    const series = [];
    for (const reading of state.readings) {
      const value = reading[field];
      if (gaps || (value !== null && value !== undefined)) {
        series.push({ ts: reading.ts, v: value ?? null });
      }
    }
    return series;
  }

  function stats(series) {
    if (!series.length) return null;
    let min = Infinity;
    let max = -Infinity;
    let sum = 0;
    for (const point of series) {
      min = Math.min(min, point.v);
      max = Math.max(max, point.v);
      sum += point.v;
    }
    return { min, avg: sum / series.length, max };
  }

  function lastReading() {
    return state.readings.length ? state.readings[state.readings.length - 1] : null;
  }

  /* Muestrea por bloques conservando primer, último, mínimo y máximo valor. */
  function decimate(points, maxPoints) {
    if (points.length <= maxPoints) return points;
    const bucketCount = Math.max(1, Math.floor(maxPoints / 4));
    const bucketSize = Math.ceil(points.length / bucketCount);
    const result = [];

    for (let start = 0; start < points.length; start += bucketSize) {
      const bucket = points.slice(start, start + bucketSize);
      let min = bucket[0];
      let max = bucket[0];
      for (const point of bucket) {
        if (point.v < min.v) min = point;
        if (point.v > max.v) max = point;
      }
      const selected = [...new Set([bucket[0], min, max, bucket[bucket.length - 1]])];
      selected.sort((a, b) => a.ts - b.ts);
      result.push(...selected);
    }
    return result;
  }

  /* Conserva huecos por valores nulos y por interrupciones temporales. */
  function segmentedPoints(timeline, maxPoints) {
    const gapMs = Math.max(state.config.intervalMs * 3, 15000);
    const rawSegments = [];
    let current = [];
    let previousTs = null;

    for (const point of timeline) {
      if (point.v === null || point.v === undefined) {
        if (current.length) rawSegments.push(current);
        current = [];
        previousTs = null;
        continue;
      }
      if (previousTs !== null && point.ts - previousTs > gapMs && current.length) {
        rawSegments.push(current);
        current = [];
      }
      current.push(point);
      previousTs = point.ts;
    }
    if (current.length) rawSegments.push(current);

    const budget = Math.max(1, Math.floor(maxPoints / Math.max(1, rawSegments.length)));
    return rawSegments.map((segment) => decimate(segment, budget));
  }

  function telemetryIsFresh() {
    const last = lastReading();
    if (!last) return false;
    return Date.now() - last.ts <= Math.max(state.config.intervalMs * 3, 15000);
  }

  // ── Estado visible de la conexión ─────────────────────────────────────

  function linkPillInfo() {
    switch (state.linkState) {
      case 'connecting': return { text: 'Actualizando…', cls: 'is-warn', kind: 'loading' };
      case 'live':
        if (!state.readings.length) return { text: 'API conectada', cls: 'is-ok', kind: 'empty' };
        if (!telemetryIsFresh()) return { text: 'Datos antiguos', cls: 'is-warn', kind: 'stale' };
        return { text: 'En vivo', cls: 'is-ok', kind: 'fresh' };
      case 'error': return { text: 'Error de conexión', cls: 'is-danger', kind: 'error' };
      default: return { text: 'Sin conexión', cls: 'is-faint', kind: 'idle' };
    }
  }

  function renderStatus() {
    const info = linkPillInfo();
    const last = lastReading();
    const demo = state.demo;

    el('pillDemo').hidden = !demo;
    el('pillLink').hidden = demo;
    el('pillLink').className = `pill ${info.cls}`;
    el('pillLink').innerHTML = `<span class="dot"></span>${esc(info.text)}`;

    el('nowStatus').textContent = demo
      ? 'Demo activa'
      : state.linkState === 'live'
        ? info.kind === 'fresh'
          ? 'Recibiendo datos'
          : info.kind === 'stale'
            ? 'Sin telemetría reciente'
            : 'API conectada'
        : state.linkState === 'connecting'
          ? 'Actualizando…'
          : state.linkState === 'error'
            ? 'Conexión interrumpida'
            : 'Sin conexión';
    el('nowLast').textContent = `Última lectura ${last ? `${clock(last.ts)} UTC` : '—'}`;
    el('nowSource').textContent = demo ? 'Datos sintéticos' : apiBase() ? 'API HTTP' : 'Sin configurar';
    el('nowSamples').textContent = fmt(state.readings.length);
    el('nowInterval').textContent = `cada ${fmt(state.config.intervalMs / 1000, 1)} s`;

    const symbolClass = demo ? 'is-demo' : info.cls;
    const symbolIcon = demo
      ? 'demo'
      : state.linkState === 'live' && info.kind !== 'stale'
        ? 'check'
        : state.linkState === 'connecting'
          ? 'refresh'
          : 'alert';
    el('statusSymbol').className = `status-symbol ${symbolClass}`;
    el('statusSymbol').innerHTML = icon(symbolIcon);

    el('statusNote').textContent = demo
      ? `${DEMO_TOTAL} muestras de ejemplo. No se envían al servidor ni se mezclan con lecturas reales.`
      : state.linkState === 'live'
        ? info.kind === 'fresh'
          ? `Actualización automática cada ${fmt(state.config.intervalMs / 1000, 1)} s.`
          : info.kind === 'stale'
            ? 'La API responde, pero la última lectura supera el intervalo esperado.'
            : 'La API responde; todavía no ha devuelto lecturas.'
        : state.linkState === 'connecting'
          ? 'Consultando la API y esperando lecturas…'
          : state.linkState === 'error'
            ? 'Las lecturas disponibles se conservan en pantalla.'
            : 'Activa la demo o sirve esta página desde la API del contenedor.';

    const banner = el('connectionBanner');
    banner.hidden = state.linkState !== 'error' || demo;
    if (!banner.hidden) {
      const detail = state.lastError || 'la API no respondió';
      el('connectionMessage').textContent = `No se pudo actualizar: ${detail}.`;
    }

    const disabled = state.pollBusy || demo || !apiBase();
    for (const button of [el('btnRefresh'), el('btnRetry')]) {
      button.disabled = disabled;
      button.setAttribute('aria-busy', String(state.pollBusy));
    }
  }

  // ── Panel ─────────────────────────────────────────────────────────────

  function renderPanel() {
    const temps = seriesFor('temp');
    const hums = seriesFor('hum');
    const gas = seriesFor('gas');
    const tempStats = stats(temps);
    const humStats = stats(hums);
    const gasStats = stats(gas);
    const last = lastReading();
    const currentTemp = last ? last.temp : null;
    const currentHum = last ? last.hum : null;
    const currentGas = last ? last.gas : null;

    el('kpiTemp').closest('.metric-card').classList.toggle('is-empty', currentTemp === null);
    el('kpiHum').closest('.metric-card').classList.toggle('is-empty', currentHum === null);
    el('kpiGas').closest('.metric-card').classList.toggle('is-empty', currentGas === null);

    // “Ahora” refleja la última muestra, no un valor válido antiguo.
    tweenNumber(el('kpiTemp'), currentTemp, 1);
    tweenNumber(el('kpiHum'), currentHum, 1);
    tweenNumber(el('kpiGas'), currentGas, 0);

    el('kpiTempMin').textContent = tempStats ? `${fmt(tempStats.min, 1)} °C` : '—';
    el('kpiTempMax').textContent = tempStats ? `${fmt(tempStats.max, 1)} °C` : '—';
    el('kpiHumMin').textContent = humStats ? `${fmt(humStats.min, 1)} %` : '—';
    el('kpiHumMax').textContent = humStats ? `${fmt(humStats.max, 1)} %` : '—';
    el('kpiGasMin').textContent = gasStats ? `${fmt(gasStats.min, 0)} ADC` : '—';
    el('kpiGasMax').textContent = gasStats ? `${fmt(gasStats.max, 0)} ADC` : '—';

    const count = state.readings.length;
    const start = state.startedAt ?? state.readings[0]?.ts ?? null;
    el('sessionMeta').textContent = count
      ? `${state.demo ? 'Datos de ejemplo · ' : ''}${fmt(count)} ${count === 1 ? 'lectura' : 'lecturas'} · inicio ${clock(start)} UTC`
      : 'Sin lecturas almacenadas';

    renderSpark(el('sparkTemp'), seriesFor('temp', { gaps: true }), '--temp');
    renderSpark(el('sparkHum'), seriesFor('hum', { gaps: true }), '--hum');
    renderSpark(el('sparkGas'), seriesFor('gas', { gaps: true }), '--gas');
    renderTrend();
    renderTrendStats();
    renderNowDo(last);
    renderRecent();
    renderTrendData();
    renderStatus();
  }

  function renderNowDo(last) {
    const node = el('nowDo');
    if (last && last.mqDo === 1) {
      node.textContent = 'ALTO · sobre umbral';
      node.className = 'is-warn';
    } else if (last && last.mqDo === 0) {
      node.textContent = 'BAJO';
      node.className = 'is-ok';
    } else {
      node.textContent = '—';
      node.className = 'is-muted';
    }
  }

  function renderRecent() {
    const host = el('recentTable');
    if (!state.readings.length) {
      host.innerHTML = '<div class="empty"><strong>Sin muestras</strong><span>Las últimas lecturas aparecerán aquí.</span></div>';
      return;
    }
    host.innerHTML = readingsTableHtml(state.readings.slice(-6).reverse(), { fullDate: false });
  }

  // ── Gráficos ──────────────────────────────────────────────────────────

  function renderTrendStats() {
    const series = seriesFor(state.metric);
    const info = METRICS[state.metric];
    const summary = stats(series);
    el('trendMeta').textContent = `${info.label} · ${fmt(series.length)} ${series.length === 1 ? 'muestra válida' : 'muestras válidas'}`;
    el('statMin').textContent = summary ? `${fmt(summary.min, info.decimals)} ${info.unit}` : '—';
    el('statAvg').textContent = summary ? `${fmt(summary.avg, info.decimals)} ${info.unit}` : '—';
    el('statMax').textContent = summary ? `${fmt(summary.max, info.decimals)} ${info.unit}` : '—';
  }

  function emptyTrendContent() {
    if (state.linkState === 'connecting') {
      return { title: 'Actualizando lecturas', detail: 'Consultando la API del servidor…' };
    }
    if (state.linkState === 'error') {
      return { title: 'Tendencia no disponible', detail: 'Reintenta la conexión para recibir nuevas muestras.' };
    }
    if (state.linkState === 'live') {
      return { title: 'Esperando datos', detail: 'La tendencia aparecerá al recibir al menos dos valores válidos.' };
    }
    return { title: 'Sin muestras todavía', detail: 'Sirve la página desde la API o activa la demo para explorar el panel.' };
  }

  function niceStep(range) {
    const magnitude = 10 ** Math.floor(Math.log10(range));
    const normalized = range / magnitude;
    const nice = normalized <= 1 ? 1 : normalized <= 2 ? 2 : normalized <= 2.5 ? 2.5 : normalized <= 5 ? 5 : 10;
    return nice * magnitude;
  }

  function trendScale(summary) {
    const rawSpan = summary.max - summary.min;
    const padding = Math.abs(rawSpan) < 1e-9 ? Math.max(1, Math.abs(summary.max) * 0.05) : rawSpan * 0.12;
    const step = niceStep(Math.max(1e-9, (rawSpan + padding * 2) / 3));
    let low = Math.floor((summary.min - padding) / step) * step;
    let high = Math.ceil((summary.max + padding) / step) * step;
    if (Math.abs(high - low) < 1e-9) high = low + step;

    const ticks = [];
    const count = Math.round((high - low) / step);
    for (let index = 0; index <= count; index += 1) ticks.push(low + step * index);
    return { low, high, ticks, step };
  }

  function renderTrend() {
    const host = el('trendChart');
    if (!host || host.offsetParent === null) return;
    const width = Math.round(host.clientWidth);
    const height = Math.round(host.clientHeight);
    if (!width || !height) return;

    const info = METRICS[state.metric];
    const series = seriesFor(state.metric);
    const timeline = seriesFor(state.metric, { gaps: true });
    const color = `var(${info.variable})`;

    if (series.length < 2) {
      const message = emptyTrendContent();
      host.innerHTML = `<div class="chart-placeholder" role="status">${icon(info.icon)}<strong>${esc(message.title)}</strong><span>${esc(message.detail)}</span></div>`;
      return;
    }

    const summary = stats(series);
    const scale = trendScale(summary);
    const label = `Tendencia de ${info.label.toLowerCase()}: mínimo ${fmt(summary.min, info.decimals)}, media ${fmt(summary.avg, info.decimals)}, máximo ${fmt(summary.max, info.decimals)} ${info.unit}; los valores ausentes quedan como interrupciones`;
    const margin = { left: width < 420 ? 42 : 52, right: 16, top: 18, bottom: 30 };
    const plotWidth = Math.max(1, width - margin.left - margin.right);
    const plotHeight = Math.max(1, height - margin.top - margin.bottom);
    const top = margin.top;
    const bottom = margin.top + plotHeight;
    const left = margin.left;
    const right = margin.left + plotWidth;

    const t0 = timeline[0].ts;
    const t1 = timeline[timeline.length - 1].ts;
    const timeSpan = Math.max(1, t1 - t0);
    const xOf = (ts) => left + ((ts - t0) / timeSpan) * plotWidth;
    const yOf = (value) => bottom - ((value - scale.low) / (scale.high - scale.low)) * plotHeight;
    const segments = segmentedPoints(timeline, 1100).map((segment) => segment.map((point) => ({
      ...point,
      x: xOf(point.ts),
      y: yOf(point.v),
    })));
    const points = segments.flat();

    const gradientId = `trend-grad-${state.metric}`;
    const parts = [
      `<svg viewBox="0 0 ${width} ${height}" role="img" aria-labelledby="trendTitle" aria-describedby="trendData">`,
      `<title id="trendTitle">${esc(label)}</title>`,
      `<defs><linearGradient id="${gradientId}" gradientUnits="userSpaceOnUse" x1="0" y1="${top}" x2="0" y2="${bottom}">`,
      `<stop offset="0" style="stop-color:${color};stop-opacity:.2"/>`,
      `<stop offset="1" style="stop-color:${color};stop-opacity:0"/>`,
      '</linearGradient></defs>',
    ];

    const axisDecimals = scale.step < 0.1 ? 2 : scale.step < 1 ? 1 : 0;
    for (const tick of scale.ticks) {
      const y = yOf(tick);
      parts.push(
        `<line class="grid-line" x1="${left}" y1="${y.toFixed(1)}" x2="${right}" y2="${y.toFixed(1)}"/>`,
        `<text class="axis" x="${left - 9}" y="${(y + 3.5).toFixed(1)}" text-anchor="end">${fmt(tick, axisDecimals)}</text>`,
      );
    }

    const timeTicks = width > 500 ? [t0, t0 + timeSpan / 2, t1] : [t0, t1];
    timeTicks.forEach((ts, index) => {
      const anchor = index === 0 ? 'start' : index === timeTicks.length - 1 ? 'end' : 'middle';
      parts.push(`<text class="axis" x="${xOf(ts).toFixed(1)}" y="${height - 6}" text-anchor="${anchor}">${clock(ts)}</text>`);
    });

    for (const segment of segments) {
      if (segment.length < 2) continue;
      const line = segment.map((point, index) => `${index === 0 ? 'M' : 'L'}${point.x.toFixed(1)},${point.y.toFixed(1)}`).join(' ');
      const first = segment[0];
      const last = segment[segment.length - 1];
      parts.push(`<path d="${line} L${last.x.toFixed(1)},${bottom} L${first.x.toFixed(1)},${bottom} Z" fill="url(#${gradientId})"/>`);
    }
    for (const segment of segments) {
      if (segment.length === 1) {
        const point = segment[0];
        parts.push(`<circle class="last-dot data-point" cx="${point.x.toFixed(1)}" cy="${point.y.toFixed(1)}" r="2.8" style="fill:${color}"/>`);
        continue;
      }
      const line = segment.map((point, index) => `${index === 0 ? 'M' : 'L'}${point.x.toFixed(1)},${point.y.toFixed(1)}`).join(' ');
      parts.push(`<path class="series-line" d="${line}" style="stroke:${color}"/>`);
    }

    const lastPoint = points[points.length - 1];
    const lastX = xOf(lastPoint.ts);
    const lastY = yOf(lastPoint.v);
    parts.push(`<circle class="last-dot" cx="${lastX.toFixed(1)}" cy="${lastY.toFixed(1)}" r="4" style="fill:${color}"/>`);

    const chipText = `${fmt(lastPoint.v, info.decimals)} ${info.unit}`;
    const chipWidth = Math.max(58, chipText.length * 7 + 16);
    const chipX = Math.max(left, right - chipWidth);
    const chipY = top;
    parts.push(
      `<rect class="last-chip" x="${chipX.toFixed(1)}" y="${chipY}" width="${chipWidth}" height="24" rx="8" style="stroke:${color};stroke-opacity:.5"/>`,
      `<text class="last-chip-text" x="${chipX + 8}" y="${chipY + 16}" style="fill:${color}">${esc(chipText)}</text>`,
      `<line class="hover-line" x1="0" y1="${top}" x2="0" y2="${bottom}" visibility="hidden"/>`,
      `<circle class="last-dot hover-dot" cx="0" cy="0" r="4" style="fill:${color}" visibility="hidden"/>`,
      '</svg>',
    );

    host.innerHTML = parts.join('') + '<div class="chart-tip" aria-hidden="true"></div>';

    // Dibujo progresivo de la línea al entrar o cambiar de métrica.
    const seriesLines = host.querySelectorAll('.series-line');
    if (trendAnimatedMetric !== state.metric && !reduceMotion()) {
      trendAnimatedMetric = state.metric;
      seriesLines.forEach((path) => {
        const length = path.getTotalLength();
        path.style.strokeDasharray = String(length);
        path.style.strokeDashoffset = String(length);
        path.style.transition = 'stroke-dashoffset 720ms cubic-bezier(0.2, 0, 0, 1)';
        path.getBoundingClientRect(); // fija el estado inicial antes de animar
        path.style.strokeDashoffset = '0';
      });
    } else {
      trendAnimatedMetric = state.metric;
      seriesLines.forEach((path) => {
        path.style.transition = '';
        path.style.strokeDasharray = '';
        path.style.strokeDashoffset = '';
      });
    }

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
      for (const point of points) {
        const distance = Math.abs(xOf(point.ts) - x);
        if (distance < best) {
          best = distance;
          nearest = point;
        }
      }

      const pointX = xOf(nearest.ts);
      const pointY = yOf(nearest.v);
      hoverLine.setAttribute('x1', pointX.toFixed(1));
      hoverLine.setAttribute('x2', pointX.toFixed(1));
      hoverLine.setAttribute('visibility', 'visible');
      hoverDot.setAttribute('cx', pointX.toFixed(1));
      hoverDot.setAttribute('cy', pointY.toFixed(1));
      hoverDot.setAttribute('visibility', 'visible');
      tip.textContent = `${fmt(nearest.v, info.decimals)} ${info.unit} · ${clock(nearest.ts)} UTC`;
      tip.style.insetInlineStart = `${clamp(pointX, 82, width - 82)}px`;
      tip.style.insetBlockStart = `${pointY}px`;
      tip.classList.add('is-visible');
    });
    svg.addEventListener('pointerleave', hideHover);
  }

  function renderSpark(host, series, colorVar) {
    if (!host) return;
    const width = Math.max(40, Math.round(host.clientWidth));
    const height = Math.max(30, Math.round(host.clientHeight));
    const segments = segmentedPoints(series, 140);
    const valid = segments.flat();

    if (!valid.length) {
      host.innerHTML = `<svg viewBox="0 0 ${width} ${height}" aria-hidden="true"><line x1="0" y1="${height / 2}" x2="${width}" y2="${height / 2}" style="stroke:var(--grid)"/></svg>`;
      return;
    }

    const values = valid.map((point) => point.v);
    let low = Math.min(...values);
    let high = Math.max(...values);
    const span = high - low;
    const padding = Math.abs(span) < 1e-9 ? 1 : span * 0.18;
    low -= padding;
    high += padding;

    // El eje X usa tiempo real: los huecos por nulos o por cortes se ven como huecos.
    const times = series.map((point) => point.ts);
    const t0 = Math.min(...times);
    const t1 = Math.max(...times);
    const timeSpan = t1 - t0;
    const xOf = (ts) => (timeSpan <= 0 ? width / 2 : ((ts - t0) / timeSpan) * width);
    const yOf = (value) => height - 3 - ((value - low) / (high - low)) * (height - 6);

    const gradientId = `spark-${host.id}`;
    const parts = [`<defs><linearGradient id="${gradientId}" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="0" y2="${height}">
        <stop offset="0" style="stop-color:var(${colorVar});stop-opacity:.28"/>
        <stop offset="1" style="stop-color:var(${colorVar});stop-opacity:0"/>
      </linearGradient></defs>`];

    for (const segment of segments) {
      const plotted = segment.map((point) => ({ x: xOf(point.ts), y: yOf(point.v) }));
      if (plotted.length === 1) {
        parts.push(`<circle cx="${plotted[0].x.toFixed(1)}" cy="${plotted[0].y.toFixed(1)}" r="1.8" style="fill:var(${colorVar})"/>`);
        continue;
      }
      const line = plotted.map((point, index) => `${index === 0 ? 'M' : 'L'}${point.x.toFixed(1)},${point.y.toFixed(1)}`).join(' ');
      const area = `${line} L${plotted[plotted.length - 1].x.toFixed(1)},${height} L${plotted[0].x.toFixed(1)},${height} Z`;
      parts.push(
        `<path d="${area}" fill="url(#${gradientId})"/>`,
        `<path d="${line}" fill="none" style="stroke:var(${colorVar})" stroke-width="1.8" stroke-linejoin="round" stroke-linecap="round"/>`,
      );
    }

    const lastPoint = valid[valid.length - 1];
    parts.push(`<circle cx="${xOf(lastPoint.ts).toFixed(1)}" cy="${yOf(lastPoint.v).toFixed(1)}" r="2.6" style="fill:var(${colorVar})"/>`);

    host.innerHTML = `<svg viewBox="0 0 ${width} ${height}" aria-hidden="true">${parts.join('')}</svg>`;
  }

  // ── Tablas accesibles ─────────────────────────────────────────────────

  function readingsTableHtml(rows, { fullDate = true } = {}) {
    const head = `<thead><tr><th>${fullDate ? 'Fecha y hora UTC' : 'Hora UTC'}</th><th class="num">Temp. °C</th><th class="num">Humedad %</th><th class="num">MQ A0</th><th class="num">MQ DO</th></tr></thead>`;
    const body = rows.map((reading) => `<tr>
      <td class="num time"><time datetime="${new Date(reading.ts).toISOString()}">${fullDate ? dateClock(reading.ts) : clock(reading.ts)}</time></td>
      <td class="num">${fmt(reading.temp, 1)}</td>
      <td class="num">${fmt(reading.hum, 1)}</td>
      <td class="num">${fmt(reading.gas, 0)}</td>
      <td class="num">${reading.mqDo === null || reading.mqDo === undefined ? '—' : reading.mqDo}</td>
    </tr>`).join('');
    return `<div class="table-wrap"><table><caption class="sr-only">Muestras recibidas</caption>${head}<tbody>${body}</tbody></table></div>`;
  }

  function renderTrendData() {
    const details = el('trendData');
    if (!details.open) return;
    const info = METRICS[state.metric];
    const rows = seriesFor(state.metric, { gaps: true }).reverse();
    if (!rows.length) {
      el('trendDataTable').innerHTML = '<div class="empty"><strong>Sin datos</strong><span>No hay muestras para esta métrica.</span></div>';
      return;
    }
    const body = rows.map((point) => {
      const missing = point.v === null || point.v === undefined;
      return `<tr${missing ? ' class="is-gap"' : ''}>
      <td class="num time"><time datetime="${new Date(point.ts).toISOString()}">${dateClock(point.ts)}</time></td>
      <td class="num">${missing ? '—' : fmt(point.v, info.decimals)}</td>
    </tr>`;
    }).join('');
    el('trendDataTable').innerHTML = `<div class="table-wrap"><table><caption class="sr-only">Datos de ${esc(info.label)}</caption><thead><tr><th>Fecha y hora UTC</th><th class="num">${esc(info.label)} · ${esc(info.unit)}</th></tr></thead><tbody>${body}</tbody></table></div>`;
  }

  function renderData() {
    const total = state.readings.length;
    el('dataMeta').textContent = `${fmt(total)} ${total === 1 ? 'lectura almacenada' : 'lecturas almacenadas'}${state.demo ? ' · datos de ejemplo' : ''}`;
    const host = el('dataCard');
    const previousWrap = host.querySelector('.table-wrap');
    const previousScroll = previousWrap ? previousWrap.scrollTop : 0;

    if (!total) {
      host.innerHTML = '<div class="empty"><strong>Sin datos</strong><span>Recibe lecturas desde la API o activa la demo en el panel.</span></div>';
      renderStatus();
      return;
    }

    host.innerHTML = readingsTableHtml(state.readings.slice(-MAX_TABLE_ROWS).reverse())
      + (total > MAX_TABLE_ROWS
        ? `<p class="table-note">Mostrando ${fmt(MAX_TABLE_ROWS)} de ${fmt(total)} muestras. El CSV incluye todas.</p>`
        : '');
    const nextWrap = host.querySelector('.table-wrap');
    if (nextWrap) nextWrap.scrollTop = previousScroll;
    renderStatus();
  }

  // ── API ───────────────────────────────────────────────────────────────

  function normalizeApiUrl(value) {
    let url = String(value || '').trim();
    if (!url) return '';
    if (!/^https?:\/\//i.test(url)) url = `http://${url}`;
    return url.replace(/\/+$/, '');
  }

  function apiBase() {
    return normalizeApiUrl(state.config.apiUrl);
  }

  async function fetchJson(url, timeoutMs = 5000) {
    const controller = new AbortController();
    state.pollController = controller;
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
      if (state.pollController === controller) state.pollController = null;
    }
  }

  async function pollReadings() {
    if (state.pollBusy || state.demo || !apiBase()) return false;
    const version = ++state.pollVersion;
    state.pollBusy = true;
    renderStatus();
    try {
      const payload = await fetchJson(`${apiBase()}/api/readings?limit=500`, 5000);
      if (version !== state.pollVersion || state.demo) return false;
      const added = addReadings(normalizeReadings(payload));
      state.linkState = 'live';
      state.lastError = '';
      if (added) refreshDataUI();
      else renderStatus();
      return true;
    } catch (error) {
      // Una respuesta de una conexión ya cancelada no debe pisar el estado actual.
      if (version !== state.pollVersion || state.demo) return false;
      state.linkState = 'error';
      state.lastError = error.message;
      refreshDataUI();
      return false;
    } finally {
      if (version === state.pollVersion) {
        state.pollBusy = false;
        renderStatus();
      }
    }
  }

  async function connectApi() {
    if (state.demo) {
      showNotice('Sal de la demo antes de conectar la API');
      return false;
    }
    if (!apiBase()) {
      showNotice('No hay una API configurada');
      return false;
    }

    stopPolling({ silent: true });
    state.linkState = 'connecting';
    state.lastError = '';
    renderStatus();
    const ok = await pollReadings();
    if (!state.demo && apiBase()) {
      clearInterval(state.pollTimer);
      state.pollTimer = setInterval(pollReadings, Math.max(2000, state.config.intervalMs));
    }
    renderStatus();
    return ok;
  }

  function stopPolling({ silent = false } = {}) {
    const wasPolling = Boolean(state.pollTimer);
    clearInterval(state.pollTimer);
    state.pollTimer = null;
    // Invalida respuestas en vuelo para que no contaminen demo o una nueva conexión.
    state.pollVersion += 1;
    if (state.pollController) {
      state.pollController.abort();
      state.pollController = null;
    }
    state.pollBusy = false;
    if (state.linkState !== 'idle') state.linkState = 'idle';
    if (wasPolling && !silent) showNotice('Actualización automática detenida');
    renderStatus();
  }

  async function autoDetectApi() {
    if (!location.protocol.startsWith('http')) return;
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), 1500);
    try {
      const response = await fetch('/health', { cache: 'no-store', signal: controller.signal });
      if (!response.ok) return;
      const data = await response.json().catch(() => null);
      if (!data || data.status !== 'ok') return;
      if (state.demo) return;
      state.config.apiUrl = location.origin;
      saveConfig({ silent: true });
      await connectApi();
    } catch {
      // Un servidor estático sin API permanece en modo vacío/demo.
    } finally {
      clearTimeout(timer);
    }
  }

  async function refreshNow() {
    if (state.demo || state.pollBusy) return;
    if (!apiBase()) {
      showNotice('No hay una API configurada');
      return;
    }
    const ok = state.pollTimer ? await pollReadings() : await connectApi();
    if (ok) showNotice('Lecturas actualizadas');
  }

  // ── Demo explícita y volátil ──────────────────────────────────────────

  function generateDemo() {
    const now = Date.now();
    const interval = Math.max(1000, state.config.intervalMs);
    const baseKey = `demo-${now}`;
    const readings = [];
    for (let index = 0; index < DEMO_TOTAL; index += 1) {
      const phase = index / 18;
      const ts = now - (DEMO_TOTAL - 1 - index) * interval;
      readings.push({
        ts,
        temp: 23.4 + Math.sin(phase) * 1.8 + index * 0.0075,
        hum: 58 - Math.sin(phase) * 9,
        gas: Math.round(1180 + Math.cos(phase) * 120 + index * 0.9),
        mqDo: index % 47 === 0 ? 1 : 0,
        seq: index,
        key: `${baseKey}-${index}`,
      });
    }
    return readings;
  }

  function seedDemo() {
    stopPolling({ silent: true });
    state.readings = [];
    state.startedAt = null;
    state.lastError = '';
    addReadings(generateDemo());
    state.demo = true;
    state.startedAt = state.readings[0].ts;
    syncDemoButton();
  }

  async function toggleDemo() {
    if (!state.demo && state.readings.length) {
      const accepted = await askConfirm({
        title: 'Activar demo',
        body: `Se reemplazarán las ${state.readings.length} muestras actuales por datos de ejemplo. Exporta antes si las necesitas.`,
        okLabel: 'Activar demo',
      });
      if (!accepted) return;
    }

    if (state.demo) {
      state.demo = false;
      state.readings = [];
      state.startedAt = null;
      syncDemoButton();
      showNotice('Demo desactivada');
      renderAll();
      if (apiBase()) await connectApi();
    } else {
      seedDemo();
      showNotice('Demo activa · datos de ejemplo');
      renderAll();
    }
  }

  function syncDemoButton() {
    const button = el('btnDemo');
    button.innerHTML = `${icon('demo')}${state.demo ? 'Salir de demo' : 'Ver demo'}`;
    button.setAttribute('aria-pressed', String(state.demo));
    button.classList.toggle('button-demo-active', state.demo);
  }

  // ── Exportación y limpieza de la sesión ───────────────────────────────

  function exportCsv() {
    if (!state.readings.length) {
      showNotice('No hay muestras para exportar');
      return;
    }
    const lines = ['epoch,temperatura_c,humedad_pct,mq_a0,mq_do'];
    for (const reading of state.readings) {
      lines.push([
        Math.floor(reading.ts / 1000),
        reading.temp === null ? '' : reading.temp.toFixed(2),
        reading.hum === null ? '' : reading.hum.toFixed(2),
        reading.gas === null ? '' : Math.round(reading.gas),
        reading.mqDo === null || reading.mqDo === undefined ? '' : reading.mqDo,
      ].join(','));
    }

    const blob = new Blob([`${lines.join('\n')}\n`], { type: 'text/csv;charset=utf-8' });
    const url = URL.createObjectURL(blob);
    const link = document.createElement('a');
    const date = new Date().toISOString().slice(0, 10);
    link.href = url;
    link.download = `sensornode-${state.demo ? 'demo-' : ''}${date}.csv`;
    document.body.appendChild(link);
    link.click();
    link.remove();
    setTimeout(() => URL.revokeObjectURL(url), 1200);
    showNotice(state.demo ? 'CSV de demo descargado' : 'CSV descargado');
  }

  async function clearData() {
    if (!state.readings.length) {
      showNotice('No hay datos que limpiar');
      return;
    }
    const confirmed = await askConfirm({
      title: 'Limpiar sesión',
      body: `Se borrarán ${state.readings.length} muestras de esta sesión. El servidor no se modifica; las lecturas que siga devolviendo la API pueden volver a aparecer.`,
      okLabel: 'Limpiar sesión',
    });
    if (!confirmed) return;

    state.readings = [];
    state.startedAt = null;
    state.demo = false;
    syncDemoButton();
    renderAll();
    showNotice('Datos borrados de la sesión');
  }

  function askConfirm({ title, body, okLabel }) {
    el('confirmTitle').textContent = title;
    el('confirmBody').textContent = body;
    el('confirmOk').textContent = okLabel || 'Confirmar';
    const dialog = el('confirmDialog');
    if (!dialog.open) dialog.showModal();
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

  // ── Eventos e inicio ──────────────────────────────────────────────────

  function refreshDataUI() {
    if (state.tab === 'panel') renderPanel();
    else renderData();
    renderStatus();
  }

  function renderAll() {
    if (state.tab === 'panel') renderPanel();
    else renderData();
    renderStatus();
  }

  function bindStaticEvents() {
    $$('.nav-item').forEach((button) => button.addEventListener('click', () => setTab(button.dataset.tab)));
    $$('[data-goto]').forEach((button) => button.addEventListener('click', () => setTab(button.dataset.goto)));
    $$('[data-set-theme]').forEach((button) => button.addEventListener('click', () => applyTheme(button.dataset.setTheme)));

    $$('[data-metric]').forEach((button) => {
      button.addEventListener('click', () => {
        state.metric = button.dataset.metric;
        $$('[data-metric]').forEach((candidate) => {
          const active = candidate.dataset.metric === state.metric;
          candidate.classList.toggle('is-active', active);
          candidate.setAttribute('aria-pressed', String(active));
        });
        renderTrend();
        renderTrendStats();
        renderTrendData();
      });
    });

    el('btnDemo').addEventListener('click', toggleDemo);
    el('btnExport').addEventListener('click', exportCsv);
    el('btnExport2').addEventListener('click', exportCsv);
    el('btnClear').addEventListener('click', clearData);
    el('btnRefresh').addEventListener('click', refreshNow);
    el('btnRetry').addEventListener('click', refreshNow);
    el('trendData').addEventListener('toggle', renderTrendData);

    $$('[data-close]').forEach((button) => {
      button.addEventListener('click', () => {
        if (button.dataset.close === 'confirmDialog') resolveConfirm(false);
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

  function init() {
    const params = new URLSearchParams(window.location.search);
    const themeParam = params.get('theme');
    const hasThemeParam = themeParam === 'light' || themeParam === 'dark';
    applyTheme(hasThemeParam ? themeParam : state.config.theme, { persist: hasThemeParam });

    bindStaticEvents();
    const apiParam = params.get('api');
    if (apiParam) state.config.apiUrl = normalizeApiUrl(apiParam);
    // Limpia claves de versiones anteriores y conserva solo las preferencias de lectura.
    saveConfig({ silent: true });

    syncDemoButton();
    if (params.get('demo') === '1') seedDemo();

    const tabParam = params.get('tab');
    setTab(TABS[tabParam] ? tabParam : 'panel');

    if (params.get('connect') === '1' && apiBase() && !state.demo) connectApi();
    else if (!state.demo) {
      // Con una API guardada se reconecta sola al recargar; sin ella se autodetecta.
      if (apiBase()) connectApi();
      else autoDetectApi();
    }

    requestAnimationFrame(() => {
      requestAnimationFrame(() => document.documentElement.classList.remove('preload'));
    });
  }

  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', init);
  else init();
})();
