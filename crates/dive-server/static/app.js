'use strict';
/* global window, document, location, history, Option, confirm, AbortController */
// Dive Planner web UI. Vanilla JS, no build step, works offline on a LAN.
// The engine works in metres, bar and litres; everything here converts at the
// edges with the same constants as dive_core::units.

const BAR_PER_PSI = 0.06894757293;
const LITRES_PER_CUFT = 28.316846592;
const METRES_PER_FOOT = 0.3048;
const AIR_O2 = 0.209;

const $ = (sel, root = document) => root.querySelector(sel);
const $$ = (sel, root = document) => Array.from(root.querySelectorAll(sel));

const state = {
  profile: null,
  cylinders: [],
  ponies: [],
  // [{depth_m, minutes, depth_in?, depth_unit?}]: depth_in keeps exactly what
  // the diver typed (in depth_unit) so a re-render never rounds their entry.
  blocks: [],
  planName: '', // saved plan the blocks came from, for the slate title
  planEdited: false,
  lastResult: null, // {r, req} of the last good calculation
  gasDirty: true, // Gas / MOD tab needs refreshing before it is shown
  customName: { plan: null, prof: null },
  formUnits: null, // units the profile form is currently displayed in
  lastImport: null,
};

// ------------------------------------------------------------------ helpers

function esc(s) {
  return String(s ?? '').replace(
    /[&<>"']/g,
    (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c],
  );
}

function num(el) {
  const v = parseFloat(String(el.value).replace(',', '.'));
  return Number.isFinite(v) ? v : NaN;
}

function round(v, d) {
  const f = Math.pow(10, d);
  return Math.round(v * f) / f;
}

function fmtNum(v, d) {
  if (!Number.isFinite(v)) return '–';
  return v.toLocaleString(undefined, { minimumFractionDigits: d, maximumFractionDigits: d });
}

/** Unit conversions and formatters for a units object {depth, pressure, volume}. */
function U(units) {
  const ft = units.depth === 'ft';
  const psi = units.pressure === 'psi';
  const cuft = units.volume === 'cuft';
  return {
    units,
    depthLabel: ft ? 'ft' : 'm',
    pressureLabel: psi ? 'psi' : 'bar',
    volumeLabel: cuft ? 'cu ft' : 'L',
    sacLabel: cuft ? 'cu ft/min' : 'L/min',
    depthDec: ft ? 0 : 1,
    pressureDec: 0,
    volumeDec: cuft ? 1 : 0,
    sacDec: cuft ? 2 : 1,
    toDepth: (m) => (ft ? m / METRES_PER_FOOT : m),
    fromDepth: (v) => (ft ? v * METRES_PER_FOOT : v),
    toPressure: (bar) => (psi ? bar / BAR_PER_PSI : bar),
    fromPressure: (v) => (psi ? v * BAR_PER_PSI : v),
    toVolume: (l) => (cuft ? l / LITRES_PER_CUFT : l),
    fromVolume: (v) => (cuft ? v * LITRES_PER_CUFT : v),
    depth(m, d) {
      return `${fmtNum(this.toDepth(m), d ?? this.depthDec)} ${this.depthLabel}`;
    },
    pressure(bar) {
      return `${fmtNum(this.toPressure(bar), this.pressureDec)} ${this.pressureLabel}`;
    },
    volume(l) {
      return `${fmtNum(this.toVolume(l), this.volumeDec)} ${this.volumeLabel}`;
    },
    sac(l) {
      return `${fmtNum(this.toVolume(l), this.sacDec)} ${this.sacLabel}`;
    },
    inDepth: (m) => round(ft ? m / METRES_PER_FOOT : m, ft ? 0 : 1),
    inPressure: (bar) => round(psi ? bar / BAR_PER_PSI : bar, psi ? 0 : 1),
    inSac: (l) => round(cuft ? l / LITRES_PER_CUFT : l, cuft ? 2 : 1),
  };
}

const P = () => U(state.profile.units);

function gasName(g) {
  const o2 = Math.round(g.o2 * 100);
  const he = Math.round((g.he || 0) * 100);
  if (he > 0) return `Tx ${o2}/${he}`;
  if (o2 === 21) return 'Air';
  if (o2 === 100) return 'Oxygen';
  return `EAN${o2}`;
}

async function api(method, path, body, { raw = false, signal } = {}) {
  const opts = { method, headers: {}, signal };
  if (body !== undefined) {
    if (raw) {
      opts.body = body;
    } else {
      opts.headers['Content-Type'] = 'application/json';
      opts.body = JSON.stringify(body);
    }
  }
  const res = await fetch(path, opts);
  let data;
  const text = await res.text();
  try {
    data = text ? JSON.parse(text) : null;
  } catch {
    data = null;
  }
  if (!res.ok) {
    const err = new Error((data && data.error) || text || `HTTP ${res.status}`);
    err.status = res.status;
    throw err;
  }
  return data;
}

let toastTimer = null;
function toast(msg, isError) {
  const t = $('#toast');
  t.textContent = msg;
  t.classList.toggle('error', !!isError);
  t.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(
    () => {
      t.hidden = true;
    },
    isError ? 6000 : 3000,
  );
}

function showError(el, msg) {
  el.textContent = msg || '';
  el.classList.toggle('hidden', !msg);
}

// One in-flight request per key: starting a new one aborts the old one, so an
// out-of-order response can never overwrite newer results.
const inflight = {};
function freshSignal(key) {
  if (inflight[key]) inflight[key].abort();
  inflight[key] = new AbortController();
  return inflight[key].signal;
}
function cancel(key) {
  if (inflight[key]) inflight[key].abort();
  inflight[key] = null;
}
const isAbort = (e) => e && e.name === 'AbortError';

function debounce(fn, ms) {
  let t = null;
  return (...args) => {
    clearTimeout(t);
    t = setTimeout(() => fn(...args), ms);
  };
}

function store(key, value) {
  try {
    localStorage.setItem('dive-planner.' + key, JSON.stringify(value));
  } catch {
    /* private mode */
  }
}
function load(key) {
  try {
    const v = localStorage.getItem('dive-planner.' + key);
    return v ? JSON.parse(v) : null;
  } catch {
    return null;
  }
}

function unitLabels() {
  const u = P();
  $$('[data-unit]').forEach((el) => {
    el.textContent = {
      depth: u.depthLabel,
      pressure: u.pressureLabel,
      sac: u.sacLabel,
      volume: u.volumeLabel,
    }[el.dataset.unit];
  });
}

// ------------------------------------------------------------------ tabs

function selectTab(name) {
  $$('.tabs button').forEach((b) =>
    b.setAttribute('aria-selected', String(b.dataset.tab === name)),
  );
  $$('.tab').forEach((s) => {
    s.hidden = s.id !== 'tab-' + name;
  });
  store('tab', name);
  if (name === 'gas') refreshGasTab();
  if (location.hash !== '#' + name) history.replaceState(null, '', '#' + name);
}

// ------------------------------------------------------------------ gas & cylinder controls (shared by plan and profile)

function gasControl(prefix) {
  const mode = $(`#${prefix}-gas-mode`);
  const o2 = $(`#${prefix}-o2`);
  const he = $(`#${prefix}-he`);
  const sync = () => {
    o2.closest('.gas-o2').classList.toggle('hidden', mode.value === 'air');
    he.closest('.gas-he').classList.toggle('hidden', mode.value !== 'trimix');
  };
  mode.addEventListener('change', () => {
    if (mode.value === 'nitrox' && !(num(o2) > 21)) o2.value = 32;
    if (mode.value === 'trimix') {
      if (!(num(he) > 0)) he.value = 35;
      if (!(num(o2) > 0)) o2.value = 21;
    }
    sync();
  });
  return {
    set(g) {
      const o = Math.round(g.o2 * 1000) / 10;
      const h = Math.round((g.he || 0) * 1000) / 10;
      if (h > 0) {
        mode.value = 'trimix';
        o2.value = o;
        he.value = h;
      } else if (Math.round(g.o2 * 100) === 21) {
        mode.value = 'air';
      } else {
        mode.value = 'nitrox';
        o2.value = o;
        he.value = 0;
      }
      sync();
    },
    /** {o2, he} as fractions, or throws with a message. */
    get() {
      o2.removeAttribute('aria-invalid');
      he.removeAttribute('aria-invalid');
      if (mode.value === 'air') return { o2: AIR_O2, he: 0 };
      const o = num(o2);
      const h = mode.value === 'trimix' ? num(he) : 0;
      if (!(o >= 1 && o <= 100)) {
        o2.setAttribute('aria-invalid', 'true');
        throw new Error('O₂ must be 1–100 %');
      }
      if (!(h >= 0 && o + h <= 100)) {
        he.setAttribute('aria-invalid', 'true');
        throw new Error('O₂ + He must be at most 100 %');
      }
      return { o2: o / 100, he: h / 100 };
    },
  };
}

function cylinderControl(prefix, unitsFn) {
  const sel = $(`#${prefix}-cyl`);
  const custom = $(`#${prefix}-cyl-custom`);
  const cap = $(`#${prefix}-cyl-cap`);
  const wp = $(`#${prefix}-cyl-wp`);
  const capLabel = $('.cyl-cap-label', custom);

  function fill() {
    const cur = sel.value;
    sel.innerHTML = '';
    const g1 = document.createElement('optgroup');
    g1.label = 'Cylinders';
    state.cylinders.forEach((c) => g1.append(new Option(c.name, c.id)));
    const g2 = document.createElement('optgroup');
    g2.label = 'Small / pony';
    state.ponies
      .filter((p) => !state.cylinders.some((c) => c.id === p.id))
      .forEach((c) => g2.append(new Option(c.name, c.id)));
    sel.append(g1, g2, new Option('Custom…', 'custom'));
    if (cur) sel.value = cur;
  }
  function labels() {
    const u = unitsFn();
    capLabel.textContent =
      u.units.volume === 'cuft' ? 'Capacity (cu ft, full)' : 'Water volume (L)';
  }
  function showCustom(cyl) {
    const u = unitsFn();
    labels();
    cap.value =
      u.units.volume === 'cuft'
        ? round((cyl.water_volume_l * cyl.working_pressure_bar) / LITRES_PER_CUFT, 1)
        : round(cyl.water_volume_l, 1);
    wp.value = u.inPressure(cyl.working_pressure_bar);
  }
  sel.addEventListener('change', () => {
    const isCustom = sel.value === 'custom';
    custom.classList.toggle('hidden', !isCustom);
    if (isCustom && !cap.value) {
      showCustom({ water_volume_l: 11.1, working_pressure_bar: 206.8 });
    }
  });
  [cap, wp].forEach((el) =>
    el.addEventListener('input', () => {
      state.customName[prefix] = null;
    }),
  );
  return {
    fill,
    /** Show a profile cylinder (preset id or custom). */
    set(cyl, id) {
      if (id && [...state.cylinders, ...state.ponies].some((c) => c.id === id)) {
        sel.value = id;
        custom.classList.add('hidden');
      } else {
        sel.value = 'custom';
        custom.classList.remove('hidden');
        showCustom(cyl);
        state.customName[prefix] = cyl.name;
      }
    },
    /** Re-display custom fields after a unit change. */
    relabel(prevUnits) {
      if (sel.value !== 'custom') return labels();
      const cyl = this.getWith(prevUnits);
      showCustom(cyl);
    },
    getWith(u) {
      cap.removeAttribute('aria-invalid');
      wp.removeAttribute('aria-invalid');
      if (sel.value !== 'custom') {
        const c = [...state.cylinders, ...state.ponies].find((x) => x.id === sel.value);
        return {
          id: c.id,
          name: c.name,
          water_volume_l: c.water_volume_l,
          working_pressure_bar: c.working_pressure_bar,
        };
      }
      const w = u.fromPressure(num(wp));
      if (!(w > 0)) {
        wp.setAttribute('aria-invalid', 'true');
        throw new Error('Enter the cylinder working pressure');
      }
      const c = num(cap);
      if (!(c > 0)) {
        cap.setAttribute('aria-invalid', 'true');
        throw new Error('Enter the cylinder size');
      }
      const water = u.units.volume === 'cuft' ? (c * LITRES_PER_CUFT) / w : c;
      const name = state.customName[prefix] || `Custom ${round(water, 1)} L`;
      return { id: null, name, water_volume_l: water, working_pressure_bar: w };
    },
    get() {
      return this.getWith(unitsFn());
    },
  };
}

// ------------------------------------------------------------------ plan tab

let planGas, planCyl;

function defaultBlocks() {
  return state.profile.units.depth === 'ft'
    ? [
        { depth_m: 100 * METRES_PER_FOOT, minutes: 10 },
        { depth_m: 60 * METRES_PER_FOOT, minutes: 15 },
      ]
    : [
        { depth_m: 30, minutes: 10 },
        { depth_m: 18, minutes: 15 },
      ];
}

/** What to show in a block's depth input: the diver's own entry when it was
 * typed in the current unit, otherwise the converted value rounded sensibly. */
function depthShown(b, u) {
  if (b.depth_in != null && b.depth_unit === u.units.depth) return b.depth_in;
  return Number.isFinite(b.depth_m) ? u.inDepth(b.depth_m) : '';
}

function renderBlocks() {
  const u = P();
  const ol = $('#blocks');
  const n = state.blocks.length;
  ol.innerHTML = state.blocks
    .map(
      (b, i) => `<li class="block" data-index="${i}">
      <span class="num" aria-hidden="true">${i + 1}</span>
      <input type="number" inputmode="decimal" min="0" step="any" aria-label="Block ${i + 1} depth (${u.depthLabel})" value="${esc(depthShown(b, u))}" data-k="depth">
      <input type="number" inputmode="decimal" min="0" step="any" aria-label="Block ${i + 1} minutes" value="${Number.isFinite(b.minutes) ? b.minutes : ''}" data-k="minutes">
      <span class="tools">
        <button type="button" class="icon-btn" data-act="up" aria-label="Move block ${i + 1} up" ${i === 0 ? 'disabled' : ''}>↑</button>
        <button type="button" class="icon-btn" data-act="down" aria-label="Move block ${i + 1} down" ${i === n - 1 ? 'disabled' : ''}>↓</button>
        <button type="button" class="icon-btn remove" data-act="remove" aria-label="Remove block ${i + 1}" ${n === 1 ? 'disabled' : ''}>✕</button>
      </span></li>`,
    )
    .join('');
}

/** Blocks as the API wants them (no UI-only fields). */
const plainBlocks = () => state.blocks.map((b) => ({ depth_m: b.depth_m, minutes: b.minutes }));

function blocksChanged() {
  state.planEdited = true;
  storeDraft();
  schedulePlan();
}

function storeDraft() {
  store('blocks', state.blocks);
  store('plan', { name: state.planName, edited: state.planEdited });
}

function onBlocksInput(e) {
  const input = e.target.closest('input');
  if (!input) return;
  const b = state.blocks[+input.closest('.block').dataset.index];
  const v = num(input);
  input.removeAttribute('aria-invalid');
  if (input.dataset.k === 'depth') {
    b.depth_m = P().fromDepth(v);
    b.depth_in = input.value;
    b.depth_unit = P().units.depth;
  } else {
    b.minutes = v;
  }
  blocksChanged();
}

function onBlocksClick(e) {
  const btn = e.target.closest('button[data-act]');
  if (!btn) return;
  const i = +btn.closest('.block').dataset.index;
  const b = state.blocks;
  const act = btn.dataset.act;
  let focusIdx = i;
  if (act === 'up' && i > 0) [b[i - 1], b[i]] = [b[i], b[i - 1]];
  if (act === 'down' && i < b.length - 1) [b[i + 1], b[i]] = [b[i], b[i + 1]];
  if (act === 'remove' && b.length > 1) b.splice(i, 1);
  if (act === 'up') focusIdx = i - 1;
  if (act === 'down') focusIdx = i + 1;
  renderBlocks();
  // keep keyboard focus on the moved block's button (or the next row after a removal)
  const row = $$('#blocks .block')[Math.min(focusIdx, b.length - 1)];
  const target = row && $(`[data-act="${act}"]`, row);
  if (target && !target.disabled) target.focus();
  else if (row) $('input', row).focus();
  blocksChanged();
}

function addBlock() {
  const last = state.blocks[state.blocks.length - 1];
  const depth = last
    ? Math.max(P().fromDepth(P().units.depth === 'ft' ? 15 : 5), last.depth_m * 0.6)
    : 18;
  state.blocks.push({ depth_m: P().fromDepth(P().inDepth(depth)), minutes: 10 });
  renderBlocks();
  const inputs = $$('#blocks .block:last-child input');
  if (inputs[0]) inputs[0].focus();
  blocksChanged();
}

function setPlanDefaults() {
  const p = state.profile;
  const u = P();
  planGas.set(p.gas);
  planCyl.set(p.cylinder, p.cylinder_id);
  $('#plan-start').value = u.inPressure(p.start_pressure_bar);
  $('#plan-sac').value = u.inSac(p.sac_l_min);
}

function planRequest() {
  const u = P();
  const rows = $$('#blocks .block');
  state.blocks.forEach((b, i) => {
    const [d, m] = rows[i] ? $$('input', rows[i]) : [];
    if (!(b.depth_m > 0)) {
      if (d) d.setAttribute('aria-invalid', 'true');
      throw new Error(`Block ${i + 1} needs a depth greater than zero`);
    }
    if (!(b.minutes >= 0)) {
      if (m) m.setAttribute('aria-invalid', 'true');
      throw new Error(`Block ${i + 1} needs a time in minutes`);
    }
  });
  const gas = planGas.get();
  const cyl = planCyl.get();
  const startEl = $('#plan-start');
  const sacEl = $('#plan-sac');
  const start = u.fromPressure(num(startEl));
  const sac = u.fromVolume(num(sacEl));
  startEl.toggleAttribute('aria-invalid', !(start > 0));
  sacEl.toggleAttribute('aria-invalid', !(sac > 0));
  if (!(start > 0)) throw new Error('Enter a start pressure');
  if (!(sac > 0)) throw new Error('Enter your SAC');
  return {
    blocks: plainBlocks(),
    gas,
    cylinder: {
      name: cyl.name,
      water_volume_l: cyl.water_volume_l,
      working_pressure_bar: cyl.working_pressure_bar,
    },
    start_pressure_bar: start,
    sac_l_min: sac,
  };
}

const schedulePlan = debounce(runPlan, 250);

/** Shows (or clears) the plan error and dims results that no longer match the inputs. */
function planFailed(msg, status) {
  showError($('#plan-error'), msg);
  const stale = !!msg && !!state.lastResult;
  $('#result-body').classList.toggle('stale', stale);
  $('#slate-stale').classList.toggle('hidden', !stale);
  if (msg) {
    $('#plan-status').textContent = state.lastResult
      ? `${status} Results below are for your previous inputs.`
      : status;
  }
}

async function runPlan() {
  let req;
  try {
    req = planRequest();
  } catch (e) {
    cancel('plan');
    planFailed(e.message, 'Fix the highlighted input to recalculate.');
    return;
  }
  const signal = freshSignal('plan');
  $('#plan-status').textContent = 'Calculating…';
  $('#result-body').setAttribute('aria-busy', 'true');
  try {
    const r = await api('POST', '/api/plan', req, { signal });
    if (signal.aborted) return;
    state.lastResult = { r, req };
    planFailed('');
    renderPlan(r, req);
    $('#plan-status').textContent = planSummary(r);
  } catch (e) {
    if (isAbort(e) || signal.aborted) return;
    const why =
      e.status === 422 || e.status === 400
        ? `Can't plan this dive: ${e.message}`
        : e.status
          ? `Server error: ${e.message}`
          : `Cannot reach the dive planner server (${e.message}).`;
    planFailed(why, 'Not calculated.');
  } finally {
    if (!signal.aborted) $('#result-body').removeAttribute('aria-busy');
  }
}

/** One sentence for the live region: the numbers a diver checks first. */
function planSummary(r) {
  const u = P();
  const g = r.gas;
  const parts = [
    `${fmtNum(r.runtime_min, 0)} min to ${u.depth(r.max_depth_m)}`,
    `end ${u.pressure(g.end_bar)}`,
    g.turn_pressure_bar != null ? `turn ${u.pressure(g.turn_pressure_bar)}` : null,
    g.sufficient ? 'enough gas' : 'NOT enough gas',
  ].filter(Boolean);
  const bad = r.warnings.filter((w) => w.severity !== 'info').length;
  if (bad) parts.push(`${bad} warning${bad > 1 ? 's' : ''}`);
  return parts.join(' · ') + '.';
}

const RULE_NAMES = { thirds: 'Rule of thirds', halves: 'Rule of halves', fixed: 'Fixed reserve' };
const PHASES = { descent: 'Descent', ascent: 'Ascent', safety_stop: 'Safety stop' };

function renderPlan(r, req) {
  const u = P();
  const g = r.gas;
  const L = r.limits;
  const b = r.bailout;

  // Warnings
  const ws = [...r.warnings].sort((a, c) => SEV_ORDER[a.severity] - SEV_ORDER[c.severity]);
  $('#warnings').innerHTML = ws
    .map(
      (w) => `
    <li class="${esc(w.severity)}"><span class="sev">${esc(w.severity)}</span><span>${esc(w.message)}</span></li>`,
    )
    .join('');

  const turn =
    g.turn_pressure_bar != null
      ? `<dt>Turn pressure</dt><dd>${u.pressure(g.turn_pressure_bar)}</dd>`
      : '';
  const suitable =
    !g.sufficient && g.suitable_cylinders.length
      ? `<p class="sub">Works full: ${g.suitable_cylinders.slice(0, 4).map(esc).join(', ')}${g.suitable_cylinders.length > 4 ? '…' : ''}</p>`
      : '';
  const best =
    L.best_nitrox_percent >= 21
      ? L.best_nitrox_percent >= 100
        ? 'Oxygen'
        : `EAN${fmtNum(L.best_nitrox_percent, 0)}`
      : 'none (needs trimix)';
  const ponyText = b.recommended_pony
    ? esc(b.recommended_pony)
    : '<span class="text-bad">larger than standard ponies</span>';

  $('#cards').innerHTML = `
    <div class="card">
      <h3>Gas used</h3>
      <div class="big">${u.volume(g.used_l)}</div>
      <div class="sub">${u.pressure(g.used_bar)} from the cylinder</div>
      <dl class="kv">
        <dt>Start</dt><dd>${u.pressure(g.start_bar)}</dd>
        <dt>End pressure</dt><dd class="${g.end_bar < g.reserve_bar ? 'text-bad' : ''}">${u.pressure(g.end_bar)}</dd>
      </dl>
    </div>
    <div class="card ${g.sufficient ? 'good' : 'bad'}">
      <h3>${esc(RULE_NAMES[g.rule.kind] || 'Reserve')}
        <span class="badge ${g.sufficient ? 'ok' : 'bad'}">${g.sufficient ? '✓ Enough gas' : '✗ Not enough'}</span></h3>
      <div class="big">${u.volume(g.required_gas_l)}</div>
      <div class="sub">minimum gas to carry</div>
      <dl class="kv">
        <dt>Required start</dt><dd class="${g.sufficient ? '' : 'text-bad'}">${u.pressure(g.required_start_bar)}</dd>
        <dt>Reserve</dt><dd>${u.pressure(g.reserve_bar)}</dd>
        ${turn}
        <dt>Usable</dt><dd>${u.pressure(g.usable_bar)}</dd>
      </dl>
      ${suitable}
    </div>
    <div class="card">
      <h3>MOD · ${esc(L.gas_name)}</h3>
      <div class="big">${u.depth(L.mod_m)}</div>
      <div class="sub">at ppO₂ ${fmtNum(L.max_ppo2, 2)}</div>
      <dl class="kv">
        <dt>MOD at 1.6</dt><dd>${u.depth(L.mod_contingency_m)}</dd>
        ${L.min_depth_m > 0 ? `<dt>Min depth (hypoxic)</dt><dd class="text-bad">${u.depth(L.min_depth_m)}</dd>` : ''}
        <dt>Best mix for ${u.depth(r.max_depth_m)}</dt><dd>${best}</dd>
      </dl>
    </div>
    <div class="card">
      <h3>Solo bailout</h3>
      <div class="big">${u.volume(b.required_l)}</div>
      <div class="sub">to surface from ${u.depth(b.from_depth_m)} if your main gas fails</div>
      <dl class="kv">
        <dt>Stressed SAC</dt><dd>${u.sac(b.stressed_sac_l_min)}</dd>
        <dt>Pony</dt><dd>${ponyText}</dd>
      </dl>
    </div>
    <div class="card">
      <h3>Dive</h3>
      <div class="big">${fmtNum(r.runtime_min, 0)} <small>min</small></div>
      <div class="sub">total runtime</div>
      <dl class="kv">
        <dt>Max depth</dt><dd>${u.depth(r.max_depth_m)}</dd>
        <dt>Average depth</dt><dd>${u.depth(r.average_depth_m)}</dd>
        <dt>Surfacing GF</dt><dd>${fmtNum(r.surfacing_gf * 100, 0)} %</dd>
      </dl>
    </div>`;

  // Segments table
  const rows = r.segments
    .map((s) => {
      const phase = segPhase(s);
      const depth =
        s.from_m === s.to_m
          ? u.depth(s.from_m)
          : `${fmtNum(u.toDepth(s.from_m), u.depthDec)} → ${u.depth(s.to_m)}`;
      let ndl = '';
      if (s.kind === 'level') {
        if (s.ndl_min == null) ndl = 'no limit';
        else ndl = `<span>${fmtNum(Math.floor(s.ndl_min), 0)} min</span>`;
      }
      const lowNdl = s.kind === 'level' && s.ndl_min != null && s.minutes > s.ndl_min;
      const lowP = s.pressure_after_bar < g.reserve_bar;
      return `<tr class="${s.kind === 'level' ? 'level' : ''}">
      <td>${esc(phase)}</td><td>${depth}</td><td>${fmtNum(s.minutes, 1)}</td><td>${fmtNum(s.runtime_min, 1)}</td>
      <td>${u.volume(s.gas_l)} · ${u.pressure(s.gas_bar)}</td>
      <td class="${lowP ? 'low' : ''}">${u.pressure(s.pressure_after_bar)}</td>
      <td class="${s.ppo2_max > L.max_ppo2 + 1e-9 ? 'low' : ''}">${fmtNum(s.ppo2_max, 2)}</td>
      <td class="${lowNdl ? 'low' : ''}">${ndl}</td></tr>`;
    })
    .join('');
  $('#segments').innerHTML = `
    <thead><tr><th>Phase</th><th>Depth</th><th>Min</th><th>Run</th><th>Gas used</th><th>Pressure after</th><th>ppO₂</th><th>NDL left</th></tr></thead>
    <tbody>${rows}</tbody>
    <tfoot><tr><td>Total</td><td>max ${u.depth(r.max_depth_m)}</td><td>${fmtNum(r.runtime_min, 1)}</td><td></td>
      <td>${u.volume(g.used_l)} · ${u.pressure(g.used_bar)}</td><td>${u.pressure(g.end_bar)}</td><td></td><td></td></tr></tfoot>`;

  renderChart(r);
  renderSlate(r, req);
}

const SEV_ORDER = { danger: 0, warning: 1, info: 2 };
const segPhase = (s) => (s.kind === 'level' ? `Block ${s.block_index + 1}` : PHASES[s.kind]);

/** The printable dive slate: compact, high contrast, only what is needed underwater. */
function renderSlate(r, req) {
  const u = P();
  const g = r.gas;
  const L = r.limits;
  const b = r.bailout;
  const p = state.profile;
  const title = state.planName
    ? `${state.planName}${state.planEdited ? ' (edited)' : ''}`
    : 'Dive plan';
  $('#slate-title').textContent = title;
  $('#slate-date').textContent = new Date().toLocaleDateString();
  const stop = p.safety_stop;
  $('#slate-setup').textContent = [
    L.gas_name,
    req.cylinder.name,
    `start ${u.pressure(req.start_pressure_bar)}`,
    `SAC ${u.sac(req.sac_l_min)}`,
    `ppO₂ ${fmtNum(L.max_ppo2, 1)}`,
    RULE_NAMES[g.rule.kind] || 'Reserve',
    stop ? `stop ${u.depth(stop.depth_m)} × ${fmtNum(stop.minutes, 0)} min` : 'no safety stop',
  ].join(' · ');
  const key = (label, value, cls = '') =>
    `<div class="slate-key ${cls}"><span>${label}</span><strong>${value}</strong></div>`;
  $('#slate-keys').innerHTML = [
    key('Turn', g.turn_pressure_bar != null ? u.pressure(g.turn_pressure_bar) : '—'),
    key('Reserve', u.pressure(g.reserve_bar)),
    key('End', u.pressure(g.end_bar), g.end_bar < g.reserve_bar ? 'bad' : ''),
    key('MOD', u.depth(L.mod_m)),
    key('Max depth', u.depth(r.max_depth_m)),
    key('Runtime', `${fmtNum(r.runtime_min, 0)} min`),
  ].join('');
  const rows = r.segments
    .map((s) => {
      const depth =
        s.from_m === s.to_m
          ? fmtNum(u.toDepth(s.to_m), u.depthDec)
          : `${fmtNum(u.toDepth(s.from_m), u.depthDec)}→${fmtNum(u.toDepth(s.to_m), u.depthDec)}`;
      const ndl =
        s.kind !== 'level' ? '' : s.ndl_min == null ? '∞' : fmtNum(Math.floor(s.ndl_min), 0);
      return `<tr class="${s.kind === 'level' ? 'level' : ''}"><td>${esc(segPhase(s))}</td><td>${depth}</td>
        <td>${fmtNum(s.minutes, 1)}</td><td>${fmtNum(s.runtime_min, 0)}</td>
        <td>${fmtNum(u.toPressure(s.pressure_after_bar), u.pressureDec)}</td><td>${ndl}</td></tr>`;
    })
    .join('');
  $('#slate-table').innerHTML = `<thead><tr><th>Phase</th><th>Depth ${u.depthLabel}</th><th>Min</th>
    <th>Run</th><th>${u.pressureLabel} after</th><th>NDL</th></tr></thead><tbody>${rows}</tbody>`;
  $('#slate-bailout').textContent =
    `Bailout: ${u.volume(b.required_l)} to surface from ${u.depth(b.from_depth_m)} ` +
    `at ${u.sac(b.stressed_sac_l_min)} · pony: ${b.recommended_pony || 'larger than standard ponies'}` +
    (g.sufficient ? '' : ` · NOT ENOUGH GAS: needs ${u.pressure(g.required_start_bar)} to start`);
  const ws = [...r.warnings].sort((a, c) => SEV_ORDER[a.severity] - SEV_ORDER[c.severity]);
  $('#slate-warnings').innerHTML = ws.length
    ? ws
        .map((w) => `<li><strong>${esc(w.severity.toUpperCase())}</strong> ${esc(w.message)}</li>`)
        .join('')
    : '<li>No warnings.</li>';
}

function niceStep(range, target) {
  const raw = range / target;
  const mag = Math.pow(10, Math.floor(Math.log10(raw)));
  const n = raw / mag;
  return (n < 1.5 ? 1 : n < 3 ? 2 : n < 7 ? 5 : 10) * mag;
}

function renderChart(r) {
  const u = P();
  const W = 640,
    H = 260,
    ml = 48,
    mr = 14,
    mt = 14,
    mb = 30;
  const pw = W - ml - mr,
    ph = H - mt - mb;
  const pts = [[0, 0]];
  r.segments.forEach((s) => pts.push([s.runtime_min, s.to_m]));
  const tMax = Math.max(r.runtime_min, 1);
  const dMaxDisp = Math.max(u.toDepth(r.max_depth_m) * 1.12, u.units.depth === 'ft' ? 10 : 3);
  const x = (t) => ml + (t / tMax) * pw;
  const y = (m) => mt + (u.toDepth(m) / dMaxDisp) * ph;

  const xs = niceStep(tMax, 6),
    ys = niceStep(dMaxDisp, 5);
  let grid = '',
    axis = '';
  for (let t = 0; t <= tMax + 1e-9; t += xs) {
    grid += `<line x1="${x(t)}" x2="${x(t)}" y1="${mt}" y2="${mt + ph}"/>`;
    axis += `<text x="${x(t)}" y="${H - 10}" text-anchor="middle">${fmtNum(t, 0)}</text>`;
  }
  for (let d = 0; d <= dMaxDisp + 1e-9; d += ys) {
    const yy = mt + (d / dMaxDisp) * ph;
    grid += `<line x1="${ml}" x2="${ml + pw}" y1="${yy}" y2="${yy}"/>`;
    axis += `<text x="${ml - 6}" y="${yy + 4}" text-anchor="end">${fmtNum(d, 0)}</text>`;
  }
  axis += `<text x="${ml + pw}" y="${H - 10}" text-anchor="end" dx="0" dy="0"></text>`;
  axis += `<text x="12" y="${mt + ph / 2}" transform="rotate(-90 12 ${mt + ph / 2})" text-anchor="middle">Depth (${u.depthLabel})</text>`;
  axis += `<text x="${ml + pw / 2}" y="${H}" text-anchor="middle">minutes</text>`;

  const line = pts
    .map(([t, d], i) => `${i ? 'L' : 'M'}${x(t).toFixed(1)},${y(d).toFixed(1)}`)
    .join('');
  const area = `${line}L${x(tMax).toFixed(1)},${mt}L${ml},${mt}Z`;
  let mod = '';
  const modDisp = u.toDepth(r.limits.mod_m);
  if (modDisp <= dMaxDisp) {
    mod = `<g class="mod"><line x1="${ml}" x2="${ml + pw}" y1="${y(r.limits.mod_m)}" y2="${y(r.limits.mod_m)}"/>
      <text x="${ml + pw - 4}" y="${y(r.limits.mod_m) - 5}" text-anchor="end">MOD ${u.depth(r.limits.mod_m)}</text></g>`;
  }

  $('#chart').innerHTML = `
    <svg viewBox="0 0 ${W} ${H}" role="img" aria-label="Depth profile: max ${u.depth(r.max_depth_m)}, ${fmtNum(r.runtime_min, 0)} minutes">
      <g class="grid">${grid}</g>
      <path class="area" d="${area}"/>
      <path class="line" d="${line}"/>
      ${mod}
      <g class="axis">${axis}</g>
      <g class="hover" visibility="hidden"><line y1="${mt}" y2="${mt + ph}"/><circle r="5"/></g>
      <g class="tip" visibility="hidden"><rect rx="6" height="24"/><text y="16"></text></g>
      <rect class="hit" x="${ml}" y="${mt}" width="${pw}" height="${ph}" fill="transparent"/>
    </svg>`;

  const svg = $('#chart svg');
  const hover = $('.hover', svg),
    tip = $('.tip', svg);
  const depthAt = (t) => {
    for (let i = 1; i < pts.length; i++) {
      const [t0, d0] = pts[i - 1],
        [t1, d1] = pts[i];
      if (t <= t1) return t1 === t0 ? d1 : d0 + ((d1 - d0) * (t - t0)) / (t1 - t0);
    }
    return 0;
  };
  const move = (ev) => {
    const rect = svg.getBoundingClientRect();
    const sx = (ev.clientX - rect.left) * (W / rect.width);
    const t = Math.min(tMax, Math.max(0, ((sx - ml) / pw) * tMax));
    const d = depthAt(t);
    const hx = x(t),
      hy = y(d);
    $('line', hover).setAttribute('x1', hx);
    $('line', hover).setAttribute('x2', hx);
    $('circle', hover).setAttribute('cx', hx);
    $('circle', hover).setAttribute('cy', hy);
    const label = `${fmtNum(t, 1)} min · ${u.depth(d)}`;
    const txt = $('text', tip);
    txt.textContent = label;
    const tw = label.length * (svg.clientWidth < 500 ? 9.5 : 7) + 14;
    const tx = Math.min(Math.max(hx - tw / 2, ml), ml + pw - tw);
    const ty = hy + 34 > mt + ph ? hy - 34 : hy + 10;
    $('rect', tip).setAttribute('width', tw);
    tip.setAttribute('transform', `translate(${tx},${ty})`);
    txt.setAttribute('x', 7);
    hover.setAttribute('visibility', 'visible');
    tip.setAttribute('visibility', 'visible');
  };
  const hit = $('.hit', svg);
  hit.addEventListener('pointermove', move);
  hit.addEventListener('pointerdown', move);
  hit.addEventListener('pointerleave', () => {
    hover.setAttribute('visibility', 'hidden');
    tip.setAttribute('visibility', 'hidden');
  });
}

// saved plans
function renderSavedPlans() {
  const sel = $('#saved-plan');
  const plans = state.profile.plans || [];
  const cur = state.planName;
  sel.innerHTML = plans.length ? '' : '<option value="">None saved yet</option>';
  plans.forEach((p, i) => sel.append(new Option(p.name, String(i))));
  const idx = plans.findIndex((p) => p.name === cur);
  if (idx >= 0) sel.value = String(idx);
  sel.disabled = $('#load-plan').disabled = $('#delete-plan').disabled = !plans.length;
}

async function saveProfile(p, msg) {
  const saved = await api('PUT', '/api/profile', p);
  state.profile = saved;
  if (msg) toast(msg);
  return saved;
}

function savedError(msg) {
  showError($('#saved-error'), msg);
}

async function savePlanAs() {
  const input = $('#plan-name');
  const name = input.value.trim();
  savedError('');
  if (!name) {
    input.setAttribute('aria-invalid', 'true');
    savedError('Type a name for this plan, then save.');
    input.focus();
    return;
  }
  input.removeAttribute('aria-invalid');
  const blocks = plainBlocks();
  if (!blocks.every((b) => b.depth_m > 0 && b.minutes >= 0)) {
    savedError('Fix the depth blocks before saving.');
    return;
  }
  const plans = state.profile.plans || [];
  if (plans.some((x) => x.name === name) && !confirm(`Replace the saved plan “${name}”?`)) return;
  // send the whole profile back, with this plan replacing any of the same name
  const p = structuredClone(state.profile);
  p.plans = plans.filter((x) => x.name !== name).concat([{ name, blocks }]);
  const btn = $('#save-plan');
  btn.disabled = true;
  try {
    await saveProfile(p, `Saved “${name}”`);
    state.planName = name;
    state.planEdited = false;
    storeDraft();
    renderSavedPlans();
    if (state.lastResult) renderSlate(state.lastResult.r, state.lastResult.req);
  } catch (e) {
    savedError(`Could not save: ${e.message}`);
  } finally {
    btn.disabled = false;
  }
}

function loadPlan() {
  const plan = (state.profile.plans || [])[+$('#saved-plan').value];
  if (!plan) return;
  savedError('');
  state.blocks = plan.blocks.map((b) => ({ depth_m: b.depth_m, minutes: b.minutes }));
  state.planName = plan.name;
  state.planEdited = false;
  $('#plan-name').value = plan.name;
  renderBlocks();
  storeDraft();
  schedulePlan();
  toast(`Loaded “${plan.name}”`);
}

async function deletePlan() {
  const i = +$('#saved-plan').value;
  const plan = (state.profile.plans || [])[i];
  if (!plan || !confirm(`Delete the saved plan “${plan.name}”?`)) return;
  const p = structuredClone(state.profile);
  p.plans.splice(i, 1);
  savedError('');
  try {
    await saveProfile(p, `Deleted “${plan.name}”`);
    if (state.planName === plan.name) {
      state.planName = '';
      storeDraft();
    }
    renderSavedPlans();
  } catch (e) {
    savedError(`Could not delete: ${e.message}`);
  }
}

// ------------------------------------------------------------------ gas tab

/** The Gas / MOD tab is only computed when it is shown (fewer requests on a phone). */
function refreshGasTab() {
  if (!state.profile || !state.gasDirty) return;
  state.gasDirty = false;
  renderModTable();
  runMod();
  runBest();
}

const scheduleMod = debounce(runMod, 250);
const scheduleBest = debounce(runBest, 250);

async function runMod() {
  const u = P();
  const out = $('#mod-result');
  const gas = $('#mod-gas').value.trim();
  const ppo2 = num($('#mod-ppo2'));
  if (!gas) {
    cancel('mod');
    out.innerHTML = '';
    return;
  }
  const signal = freshSignal('mod');
  try {
    const r = await api(
      'GET',
      `/api/mod?gas=${encodeURIComponent(gas)}&ppo2=${encodeURIComponent(ppo2)}`,
      undefined,
      { signal },
    );
    if (signal.aborted) return;
    out.innerHTML = `
      <div class="big">${u.depth(r.mod_m)}</div>
      <div class="sub">${esc(r.gas_name)} MOD at ppO₂ ${fmtNum(r.ppo2, 2)}</div>
      <dl class="kv">
        <dt>MOD at 1.6 (contingency)</dt><dd>${u.depth(r.mod_contingency_m)}</dd>
        <dt>END at MOD</dt><dd>${u.depth(r.end_at_mod_m)}</dd>
        ${r.hypoxic ? `<dt>Min depth (hypoxic)</dt><dd class="text-bad">${u.depth(r.min_depth_m)}</dd>` : ''}
      </dl>`;
  } catch (e) {
    if (isAbort(e) || signal.aborted) return;
    out.innerHTML = `<p class="text-bad">${esc(e.message)}</p>`;
  }
}

async function runBest() {
  const u = P();
  const out = $('#bm-result');
  const d = num($('#bm-depth'));
  const ppo2 = num($('#bm-ppo2'));
  if (!Number.isFinite(d)) {
    cancel('best');
    out.innerHTML = '';
    return;
  }
  const signal = freshSignal('best');
  try {
    const r = await api(
      'GET',
      `/api/best-mix?depth_m=${encodeURIComponent(u.fromDepth(d))}&ppo2=${encodeURIComponent(ppo2)}`,
      undefined,
      { signal },
    );
    if (signal.aborted) return;
    out.innerHTML = `
      <div class="big">${r.recommended ? esc(r.recommended) : '—'}</div>
      <div class="sub">richest nitrox for ${u.depth(r.depth_m)} at ppO₂ ${fmtNum(r.ppo2, 2)}</div>
      <dl class="kv">
        ${r.mod_m != null ? `<dt>MOD of that mix</dt><dd>${u.depth(r.mod_m)}</dd>` : ''}
        <dt>Air ppO₂ at that depth</dt><dd>${fmtNum(r.air_ppo2, 2)}</dd>
      </dl>
      ${r.note ? `<p class="sub">${esc(r.note)}</p>` : ''}`;
  } catch (e) {
    if (isAbort(e) || signal.aborted) return;
    out.innerHTML = `<p class="text-bad">${esc(e.message)}</p>`;
  }
}

async function renderModTable() {
  const u = P();
  const mixes = ['air', 'ean28', 'ean32', 'ean36', 'ean40', 'ean50', 'oxygen'];
  try {
    const rows = await Promise.all(
      mixes.map(async (m) => {
        const [a, c] = await Promise.all([
          api('GET', `/api/mod?gas=${m}&ppo2=1.4`),
          api('GET', `/api/mod?gas=${m}&ppo2=1.6`),
        ]);
        return `<tr><td>${esc(a.gas_name)}</td><td>${u.depth(a.mod_m)}</td><td>${u.depth(c.mod_m)}</td></tr>`;
      }),
    );
    $('#mod-table').innerHTML =
      `<thead><tr><th>Mix</th><th>MOD at 1.4</th><th>MOD at 1.6</th></tr></thead><tbody>${rows.join('')}</tbody>`;
  } catch (e) {
    $('#mod-table').innerHTML =
      `<tbody><tr><td class="text-bad">${esc(e.message)}</td></tr></tbody>`;
  }
}

// ------------------------------------------------------------------ profile tab

let profGas, profCyl;
const FU = () => U(state.formUnits);

function formUnitLabels() {
  const u = FU();
  $$('[data-funit]').forEach((el) => {
    el.textContent = { depth: u.depthLabel, pressure: u.pressureLabel, sac: u.sacLabel }[
      el.dataset.funit
    ];
  });
}

function fillProfileForm(p) {
  state.formUnits = { ...p.units };
  const u = FU();
  formUnitLabels();
  $('#u-depth').value = p.units.depth;
  $('#u-pressure').value = p.units.pressure;
  $('#u-volume').value = p.units.volume;
  profGas.set(p.gas);
  profCyl.set(p.cylinder, p.cylinder_id);
  $('#prof-start').value = u.inPressure(p.start_pressure_bar);
  $('#prof-sac').value = u.inSac(p.sac_l_min);
  $('#prof-ppo2').value = p.max_ppo2;
  $('#prof-gf').value = Math.round(p.gf_high * 100);
  $('#prof-reserve').value = p.reserve.kind;
  $('#prof-reserve-fixed').value =
    p.reserve.kind === 'fixed'
      ? u.inPressure(p.reserve.reserve_bar)
      : u.inPressure(500 * BAR_PER_PSI);
  $('#prof-reserve-fixed-field').classList.toggle('hidden', p.reserve.kind !== 'fixed');
  $('#prof-stress').value = p.stressed_sac_factor;
  $('#prof-problem').value = p.problem_solving_min;
  const stop = p.safety_stop;
  $('#prof-stop-on').checked = !!stop;
  $('#prof-stop-depth').value = u.inDepth(stop ? stop.depth_m : 5);
  $('#prof-stop-min').value = stop ? stop.minutes : 3;
  $('#prof-descent').value = u.inDepth(p.descent_rate_m_min);
  $('#prof-ascent').value = u.inDepth(p.ascent_rate_m_min);
  $('#prof-water').value = p.water;
  $('#prof-altitude').value = u.inDepth(p.altitude_m);
  showError($('#profile-error'), '');
}

/** Reads the form (in the units it is displayed in) into a full profile. */
function readProfileForm() {
  const u = FU();
  const req = (id, what) => {
    const v = num($(id));
    if (!Number.isFinite(v)) {
      $(id).setAttribute('aria-invalid', 'true');
      throw new Error(`Enter ${what}`);
    }
    $(id).removeAttribute('aria-invalid');
    return v;
  };
  const cyl = profCyl.getWith(u);
  const kind = $('#prof-reserve').value;
  const reserve =
    kind === 'fixed'
      ? { kind, reserve_bar: u.fromPressure(req('#prof-reserve-fixed', 'a reserve pressure')) }
      : { kind };
  return {
    ...state.profile,
    units: { ...state.formUnits },
    gas: profGas.get(),
    cylinder: {
      name: cyl.name,
      water_volume_l: cyl.water_volume_l,
      working_pressure_bar: cyl.working_pressure_bar,
    },
    cylinder_id: cyl.id,
    start_pressure_bar: u.fromPressure(req('#prof-start', 'a start pressure')),
    sac_l_min: u.fromVolume(req('#prof-sac', 'your SAC')),
    max_ppo2: req('#prof-ppo2', 'a max ppO₂'),
    gf_high: req('#prof-gf', 'GF high') / 100,
    reserve,
    stressed_sac_factor: req('#prof-stress', 'a stressed SAC factor'),
    problem_solving_min: req('#prof-problem', 'a problem-solving time'),
    safety_stop: $('#prof-stop-on').checked
      ? {
          depth_m: u.fromDepth(req('#prof-stop-depth', 'a stop depth')),
          minutes: req('#prof-stop-min', 'stop minutes'),
        }
      : null,
    descent_rate_m_min: u.fromDepth(req('#prof-descent', 'a descent rate')),
    ascent_rate_m_min: u.fromDepth(req('#prof-ascent', 'an ascent rate')),
    water: $('#prof-water').value,
    altitude_m: u.fromDepth(req('#prof-altitude', 'an altitude')),
  };
}

function onFormUnitChange() {
  let p;
  try {
    p = readProfileForm();
  } catch (e) {
    showError($('#profile-error'), e.message);
    return;
  }
  p.units = {
    depth: $('#u-depth').value,
    pressure: $('#u-pressure').value,
    volume: $('#u-volume').value,
  };
  const prevName = state.customName.prof;
  fillProfileForm(p);
  state.customName.prof = prevName || state.customName.prof;
}

/** Everything that depends on the saved profile. */
function applyProfile() {
  unitLabels();
  fillProfileForm(state.profile);
  renderSavedPlans();
  renderBlocks();
  setPlanDefaults();
  $('#mod-ppo2').value = state.profile.max_ppo2;
  $('#bm-ppo2').value = state.profile.max_ppo2;
  state.gasDirty = true;
  if (!$('#tab-gas').hidden) refreshGasTab();
  if (state.lastImport) renderImport(state.lastImport);
  schedulePlan();
}

async function onProfileSubmit(e) {
  e.preventDefault();
  let p;
  try {
    p = readProfileForm();
  } catch (err) {
    showError($('#profile-error'), err.message);
    return;
  }
  const oldDepthUnit = state.profile.units.depth;
  try {
    await saveProfile(p, 'Profile saved');
    showError($('#profile-error'), '');
    if (oldDepthUnit !== state.profile.units.depth) {
      // keep the best-mix depth meaning the same
      const d = num($('#bm-depth'));
      if (Number.isFinite(d))
        $('#bm-depth').value = U(state.profile.units).inDepth(
          U({ depth: oldDepthUnit }).fromDepth(d),
        );
    }
    applyProfile();
  } catch (err) {
    showError($('#profile-error'), err.message);
  }
}

// ------------------------------------------------------------------ import

async function uploadUddf() {
  const file = $('#uddf-file').files[0];
  if (!file) {
    showError($('#import-error'), 'Choose a UDDF file first.');
    return;
  }
  const btn = $('#uddf-upload');
  btn.disabled = true;
  btn.textContent = 'Importing…';
  showError($('#import-error'), '');
  try {
    const fd = new FormData();
    fd.append('file', file, file.name);
    await api('POST', '/api/import/uddf', fd, { raw: true });
    state.lastImport = await api('GET', '/api/import/last');
    renderImport(state.lastImport);
    toast(`Imported ${state.lastImport.report.dives.length} dive(s)`);
  } catch (e) {
    showError($('#import-error'), e.message);
  } finally {
    btn.disabled = false;
    btn.textContent = 'Import';
  }
}

function importedCylLabel(c, u) {
  const wp = c.working_pressure_bar || 3000 * BAR_PER_PSI;
  const assumed = c.working_pressure_bar ? '' : ' (assumed)';
  return `${fmtNum(c.water_volume_l, 1)} L · ${u.volume(c.water_volume_l * wp)} at ${u.pressure(wp)}${assumed}`;
}

function renderImport(last) {
  const out = $('#import-result');
  if (!last || !last.report) {
    out.innerHTML = '';
    return;
  }
  const u = P();
  const r = last.report;
  const when = last.imported_at_unix ? new Date(last.imported_at_unix * 1000).toLocaleString() : '';
  const dives = r.dives
    .map((d) => {
      const date = d.datetime ? esc(d.datetime.replace('T', ' ').slice(0, 16)) : '–';
      const press =
        d.start_pressure_bar != null && d.end_pressure_bar != null
          ? `${fmtNum(u.toPressure(d.start_pressure_bar), 0)} → ${u.pressure(d.end_pressure_bar)}`
          : '–';
      return `<tr><td>${date}</td><td>${u.depth(d.max_depth_m)}</td><td>${u.depth(d.average_depth_m)}</td>
      <td>${fmtNum(d.duration_min, 0)} min</td><td>${d.gas ? esc(gasName(d.gas)) : '–'}</td>
      <td>${d.cylinder ? fmtNum(d.cylinder.water_volume_l, 1) + ' L' : '–'}</td><td>${press}</td>
      <td>${d.sac_l_min != null ? u.sac(d.sac_l_min) : '–'}</td></tr>`;
    })
    .join('');
  const gases = r.gases
    .map(
      (g, i) => `<span class="chip">${esc(gasName(g))}
      <button type="button" class="btn secondary small" data-apply-gas="${i}">Use</button></span>`,
    )
    .join('');
  const cyls = r.cylinders
    .map(
      (c, i) => `<span class="chip">${esc(importedCylLabel(c, u))}
      <button type="button" class="btn secondary small" data-apply-cyl="${i}">Use</button></span>`,
    )
    .join('');
  const notes = r.notes.length
    ? `<details><summary>${r.notes.length} note(s) from the import</summary>
      <ul class="notes">${r.notes.map((n) => `<li>${esc(n)}</li>`).join('')}</ul></details>`
    : '';

  out.innerHTML = `
    <div class="import-summary">
      <div class="card">
        <h3>Average SAC</h3>
        <div class="big">${r.average_sac_l_min != null ? u.sac(r.average_sac_l_min) : '–'}</div>
        <div class="sub">over ${r.dives.filter((d) => d.sac_l_min != null).length} of ${r.dives.length} dives · profile: ${u.sac(state.profile.sac_l_min)}</div>
        ${r.average_sac_l_min != null ? '<button type="button" class="btn primary small" data-apply-sac>Use as my SAC</button>' : ''}
      </div>
      <div class="card">
        <h3>Source</h3>
        <dl class="kv">
          ${last.file_name ? `<dt>File</dt><dd>${esc(last.file_name)}</dd>` : ''}
          ${r.computer ? `<dt>Computer</dt><dd>${esc(r.computer)}</dd>` : ''}
          <dt>Imported</dt><dd>${esc(when)}</dd>
        </dl>
      </div>
    </div>
    ${gases ? `<h3>Gases</h3><div class="chips">${gases}</div>` : ''}
    ${cyls ? `<h3>Cylinders</h3><div class="chips">${cyls}</div>` : ''}
    <div class="table-wrap"><table class="data">
      <thead><tr><th>Date</th><th>Max</th><th>Avg</th><th>Time</th><th>Gas</th><th>Cylinder</th><th>Pressure</th><th>SAC</th></tr></thead>
      <tbody>${dives}</tbody></table></div>
    ${notes}`;
}

async function applyImport(body) {
  try {
    const r = await api('POST', '/api/import/apply', body);
    state.profile = r.profile;
    applyProfile();
    toast(r.applied.join('; ').replace(/^./, (c) => c.toUpperCase()));
  } catch (e) {
    toast(e.message, true);
  }
}

function onImportClick(e) {
  const t = e.target;
  if (t.matches('[data-apply-sac]')) applyImport({ use_sac: true });
  else if (t.matches('[data-apply-gas]')) applyImport({ gas_index: +t.dataset.applyGas });
  else if (t.matches('[data-apply-cyl]')) applyImport({ cylinder_index: +t.dataset.applyCyl });
}

// ------------------------------------------------------------------ boot

/** The unsaved blocks from the last visit (localStorage), or null. */
function restoreBlocks() {
  const saved = load('blocks');
  if (!Array.isArray(saved) || !saved.length || saved.length > 50) return null;
  const n = (v) => (typeof v === 'number' ? v : NaN); // JSON turns NaN into null
  const blocks = saved.filter((b) => b && typeof b === 'object');
  if (blocks.length !== saved.length) return null;
  return blocks.map((b) => ({
    depth_m: n(b.depth_m),
    minutes: n(b.minutes),
    ...(typeof b.depth_in === 'string' && (b.depth_unit === 'ft' || b.depth_unit === 'm')
      ? { depth_in: b.depth_in, depth_unit: b.depth_unit }
      : {}),
  }));
}

async function boot() {
  $$('.tabs button').forEach((b) => b.addEventListener('click', () => selectTab(b.dataset.tab)));
  $$('[data-goto]').forEach((a) =>
    a.addEventListener('click', (e) => {
      e.preventDefault();
      selectTab(a.dataset.goto);
    }),
  );
  const initial = (location.hash || '').slice(1) || load('tab') || 'plan';
  selectTab(['plan', 'gas', 'profile'].includes(initial) ? initial : 'plan');

  planGas = gasControl('plan');
  planCyl = cylinderControl('plan', P);
  profGas = gasControl('prof');
  profCyl = cylinderControl('prof', FU);

  try {
    const [profile, cyl, last] = await Promise.all([
      api('GET', '/api/profile'),
      api('GET', '/api/cylinders'),
      api('GET', '/api/import/last').catch(() => null),
    ]);
    state.profile = profile;
    state.cylinders = cyl.cylinders;
    state.ponies = cyl.ponies;
    state.lastImport = last;
  } catch (e) {
    showError($('#plan-error'), `Cannot reach the server: ${e.message}`);
    return;
  }
  planCyl.fill();
  profCyl.fill();
  state.blocks = restoreBlocks() || defaultBlocks();
  const draft = load('plan');
  if (draft && typeof draft.name === 'string') {
    state.planName = draft.name;
    state.planEdited = !!draft.edited;
    $('#plan-name').value = draft.name;
  }

  applyProfile();

  // plan events
  $('#blocks').addEventListener('input', onBlocksInput);
  $('#blocks').addEventListener('click', onBlocksClick);
  $('#add-block').addEventListener('click', addBlock);
  $('.plan-inputs').addEventListener('input', (e) => {
    if (!e.target.closest('#blocks, .saved')) schedulePlan();
  });
  $('.plan-inputs').addEventListener('change', (e) => {
    if (!e.target.closest('#blocks, .saved')) schedulePlan();
  });
  $('#reset-plan').addEventListener('click', () => {
    setPlanDefaults();
    schedulePlan();
  });
  $('#save-plan').addEventListener('click', savePlanAs);
  $('#load-plan').addEventListener('click', loadPlan);
  $('#delete-plan').addEventListener('click', deletePlan);
  $('#plan-name').addEventListener('keydown', (e) => {
    if (e.key === 'Enter') {
      e.preventDefault();
      savePlanAs();
    }
  });
  $('#print-slate').addEventListener('click', () => window.print());

  // gas tab
  ['#mod-gas', '#mod-ppo2'].forEach((s) => $(s).addEventListener('input', scheduleMod));
  ['#bm-depth', '#bm-ppo2'].forEach((s) => $(s).addEventListener('input', scheduleBest));

  // profile tab
  $('#profile-form').addEventListener('submit', onProfileSubmit);
  $('#profile-revert').addEventListener('click', () => {
    fillProfileForm(state.profile);
    toast('Changes discarded');
  });
  ['#u-depth', '#u-pressure', '#u-volume'].forEach((s) =>
    $(s).addEventListener('change', onFormUnitChange),
  );
  $('#prof-reserve').addEventListener('change', () => {
    $('#prof-reserve-fixed-field').classList.toggle('hidden', $('#prof-reserve').value !== 'fixed');
  });
  $('#uddf-upload').addEventListener('click', uploadUddf);
  $('#import-result').addEventListener('click', onImportClick);
}

document.addEventListener('DOMContentLoaded', boot);
