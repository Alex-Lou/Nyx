// Réglages de NyxGuard. Toutes les écritures passent par l'arrière-plan.
(function () {
  'use strict';
  const C = globalThis.NyxCommon;
  const $ = (id) => document.getElementById(id);
  const t = C.t;
  C.applyI18n(document);
  const ask = (m) => chrome.runtime.sendMessage(m).then((r) => {
    if (r && r.error) throw new Error(r.error);
    return r;
  });

  const SETS = [
    { id: 'ads', label: 'setAds', desc: 'descAds' },
    { id: 'trackers', label: 'setTrackers', desc: 'descTrackers' },
    { id: 'annoyances', label: 'setAnnoyances', desc: 'descAnnoyances' },
    { id: 'cookies', label: 'setCookies', desc: 'descCookies', sub: true },
    { id: 'nyx', label: 'setNyx', desc: 'descNyx' },
  ];
  let state = null;

  function el(tag, attrs, ...kids) {
    const e = document.createElement(tag);
    for (const [k, v] of Object.entries(attrs || {})) {
      if (k === 'class') e.className = v;
      else if (k.startsWith('on')) e.addEventListener(k.slice(2), v);
      else e.setAttribute(k, v);
    }
    for (const k of kids) if (k !== null && k !== undefined) e.append(k);
    return e;
  }
  function msg(id, text, kind) {
    const m = $(id);
    m.textContent = text;
    m.className = 'msg' + (kind ? ' ' + kind : '');
  }
  function date(iso) {
    const d = new Date(iso);
    if (isNaN(d)) return String(iso || '');
    try { return new Intl.DateTimeFormat(C.lang(), { dateStyle: 'medium', timeStyle: 'short' }).format(d); } catch (e) { return d.toISOString(); }
  }
  function switchEl(id, on, onclick, label) {
    return el('button', { class: 'sw', id, role: 'switch', 'aria-checked': String(!!on), 'aria-label': label, onclick });
  }

  function renderRulesets() {
    const box = $('rulesets');
    box.textContent = '';
    const counts = {};
    for (const r of state.meta.rulesets) counts[r.id] = r.rules;
    for (const s of SETS) {
      const on = state.settings.rulesets[s.id];
      const sw = switchEl('rs-' + s.id, on, async () => {
        const next = !(sw.getAttribute('aria-checked') === 'true');
        sw.setAttribute('aria-checked', String(next));
        await ask({ t: 'opt', key: s.id, on: next });
        await load();
      }, t(s.label));
      box.append(el('div', { class: 'row' + (s.sub ? ' sub' : '') },
        el('div', { class: 'row-text' },
          el('div', { class: 'row-label' }, t(s.label), el('span', { class: 'count' }, t('nRules', [C.num(counts[s.id] || 0)]))),
          el('div', { class: 'row-desc' }, t(s.desc))),
        sw));
    }
    $('popups').setAttribute('aria-checked', String(state.settings.popups));
    $('autoUpdate').setAttribute('aria-checked', String(state.settings.autoUpdate));
  }

  function renderPaused() {
    const ul = $('paused');
    ul.textContent = '';
    if (!state.settings.paused.length) ul.append(el('li', { class: 'empty' }, t('noPaused')));
    for (const d of state.settings.paused) {
      ul.append(el('li', {}, d, el('button', {
        class: 'btn small', 'aria-label': t('removeSite', [d]),
        onclick: async () => { await ask({ t: 'pause', domain: d, on: false }); await load(); msg('pauseMsg', t('pauseRemoved', [d]), 'ok'); },
      }, t('remove'))));
    }
  }

  function renderReports() {
    const ul = $('reports');
    ul.textContent = '';
    if (!state.reports.length) ul.append(el('li', { class: 'empty' }, t('noReports')));
    for (const r of state.reports) ul.append(el('li', {}, r.domain, el('small', {}, date(r.at))));
    $('copyReports').disabled = $('clearReports').disabled = !state.reports.length;
  }

  function renderStats() {
    const s = state.stats || { total: 0, ads: 0, trackers: 0, popups: 0, since: Date.now() };
    const box = $('stats');
    box.textContent = '';
    for (const [k, label] of [['total', 'statTotal'], ['ads', 'rowAds'], ['trackers', 'rowTrackers'], ['popups', 'rowPopups']]) {
      box.append(el('div', { class: 'stat' }, el('b', {}, C.num(s[k] || 0)), el('span', {}, t(label))));
    }
    msg('statsMsg', t('statsSince', [date(s.since)]));
  }

  function renderAbout() {
    const m = state.meta;
    const rules = m.rulesets.reduce((n, r) => n + r.rules, 0);
    const about = $('about');
    about.textContent = '';
    about.append(el('b', {}, 'NyxGuard ' + state.version), ' · ', t('aboutBuilt', [date(m.built)]), ' · ',
      t('aboutRules', [C.num(rules), C.num(state.dynamic)]));
    const tb = $('lists');
    tb.textContent = '';
    const setName = { ads: 'setAds', trackers: 'setTrackers', annoyances: 'setAnnoyances', cookies: 'setCookies', nyx: 'setNyx' };
    for (const l of m.lists) {
      const u = state.updates[l.id];
      const when = u ? date(u.at) : (l.modified || '—');
      let st;
      if (!l.present) st = el('span', { class: 'off' }, t('listMissing'));
      else if (u) st = el('span', {}, t('listUpdated', [C.num(u.added), C.num(u.removed)]));
      else st = el('span', {}, t('listBuiltIn'));
      tb.append(el('tr', {},
        el('td', {}, l.title, el('small', {}, l.license || '')),
        el('td', {}, t(setName[l.category] || 'setNyx')),
        el('td', {}, when),
        el('td', {}, st)));
    }
    const lu = state.lastUpdate;
    if (lu) {
      const errs = Object.entries(lu.results || {}).filter(([, r]) => r && r.error);
      msg('updateMsg', t('lastUpdate', [date(lu.at)]) + (errs.length ? '\n' + errs.map(([id, r]) => id + ' : ' + r.error).join('\n') : ''), errs.length ? 'bad' : '');
    }
  }

  async function load() {
    state = await ask({ t: 'all' });
    renderRulesets();
    renderPaused();
    renderReports();
    renderStats();
    renderAbout();
    if (document.activeElement !== $('custom')) $('custom').value = state.settings.custom;
  }

  $('popups').addEventListener('click', async () => {
    const on = $('popups').getAttribute('aria-checked') !== 'true';
    $('popups').setAttribute('aria-checked', String(on));
    await ask({ t: 'opt', key: 'popups', on });
    await load();
  });
  $('autoUpdate').addEventListener('click', async () => {
    const on = $('autoUpdate').getAttribute('aria-checked') !== 'true';
    $('autoUpdate').setAttribute('aria-checked', String(on));
    await ask({ t: 'opt', key: 'autoUpdate', on });
    await load();
  });
  $('pauseForm').addEventListener('submit', async (e) => {
    e.preventDefault();
    const d = C.normalizeDomain($('pauseInput').value);
    if (!d) { msg('pauseMsg', t('badDomain'), 'bad'); return; }
    await ask({ t: 'pause', domain: d, on: true });
    $('pauseInput').value = '';
    await load();
    msg('pauseMsg', t('pauseAdded', [d]), 'ok');
  });

  function showCheck(r, saved) {
    if (!r.errors.length) {
      msg('customMsg', t(saved ? 'customSaved' : 'customOk', [C.num(r.rules), C.num(r.cosmetic)]), 'ok');
      return;
    }
    const lines = r.errors.slice(0, 20).map((e) => (e.n ? t('lineN', [String(e.n)]) + ' ' : '') + e.line + ' — ' + e.reason);
    msg('customMsg', (saved ? t('customSavedErrors', [C.num(r.rules)]) : t('customErrors')) + '\n' + lines.join('\n'), 'bad');
  }
  $('check').addEventListener('click', async () => showCheck(await ask({ t: 'validate', text: $('custom').value }), false));
  $('saveCustom').addEventListener('click', async () => {
    showCheck(await ask({ t: 'custom', text: $('custom').value }), true);
    await load();
  });

  function reportsText() {
    return state.reports.map((r) => `${r.domain}\t${r.at}\tNyxGuard ${r.version}\t${r.rulesets.join(',')}${r.paused ? '\t(pause)' : ''}`).join('\n');
  }
  async function copy(text) {
    try { await navigator.clipboard.writeText(text); return true; } catch (e) { }
    const ta = el('textarea', { class: 'sr' });
    ta.value = text;
    document.body.append(ta);
    ta.select();
    let ok = false;
    try { ok = document.execCommand('copy'); } catch (e) { }
    ta.remove();
    return ok;
  }
  $('copyReports').addEventListener('click', async () => {
    msg('reportsMsg', (await copy(reportsText())) ? t('copied') : t('copyFailed'), 'ok');
  });
  $('clearReports').addEventListener('click', async () => {
    await ask({ t: 'clearReports' });
    await load();
    msg('reportsMsg', t('cleared'), 'ok');
  });
  $('resetStats').addEventListener('click', async () => {
    if (!confirm(t('confirmReset'))) return;
    await ask({ t: 'resetStats' });
    await load();
  });
  $('export').addEventListener('click', async () => {
    const { text } = await ask({ t: 'export' });
    const a = el('a', { href: URL.createObjectURL(new Blob([text], { type: 'application/json' })), download: 'nyxguard-reglages.json' });
    document.body.append(a);
    a.click();
    a.remove();
    msg('backupMsg', t('exported'), 'ok');
  });
  $('importFile').addEventListener('change', async (e) => {
    const f = e.target.files && e.target.files[0];
    if (!f) return;
    try {
      if (f.size > 256 * 1024) throw new Error('size');
      await ask({ t: 'import', text: await f.text() });
      await load();
      msg('backupMsg', t('imported'), 'ok');
    } catch (err) {
      msg('backupMsg', t('importFailed'), 'bad');
    }
    e.target.value = '';
  });
  $('updateNow').addEventListener('click', async () => {
    $('updateNow').disabled = true;
    msg('updateMsg', t('updating'));
    try { await ask({ t: 'updateNow' }); } catch (e) { msg('updateMsg', e.message, 'bad'); }
    $('updateNow').disabled = false;
    await load();
  });

  load().catch((e) => msg('updateMsg', e.message, 'bad'));
})();
