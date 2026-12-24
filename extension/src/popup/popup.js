// Fenêtre de NyxGuard : compteur de la page, total, détail, pause du site,
// options rapides, signalement local. Tout passe par l'arrière-plan.
(async function () {
  'use strict';
  const C = globalThis.NyxCommon;
  const $ = (id) => document.getElementById(id);
  C.applyI18n(document);

  // Onglet visé : celui de la fenêtre (ou ?tab=… pour les tests).
  let tabId = Number(new URLSearchParams(location.search).get('tab'));
  if (!Number.isInteger(tabId) || tabId <= 0) {
    const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
    tabId = tab ? tab.id : -1;
  }
  const ask = (m) => chrome.runtime.sendMessage(Object.assign({ tabId }, m));

  function setSwitch(el, on) { el.setAttribute('aria-checked', String(!!on)); }

  function render(st) {
    if (!st || st.error) return;
    const pop = $('pop');
    pop.classList.toggle('na', !st.supported);
    pop.classList.toggle('paused', st.paused);
    $('host').textContent = st.supported ? st.site : C.t('notWeb');
    const page = st.page;
    const n = page.ads + page.trackers + page.popups;
    $('n').textContent = C.num(st.paused ? 0 : n);
    $('nlabel').textContent = C.t(st.paused ? 'popPausedHere' : 'popBlockedPage');
    $('total').textContent = C.t('popSinceInstall', [C.num(st.total)]);
    const max = Math.max(1, page.ads, page.trackers, page.popups);
    for (const k of ['ads', 'trackers', 'popups']) {
      $('v-' + k).textContent = C.num(page[k]);
      $('b-' + k).style.width = Math.round((page[k] / max) * 100) + '%';
    }
    const site = $('site');
    setSwitch(site, st.supported && !st.paused);
    site.disabled = !st.supported;
    $('pauseTxt').textContent = C.t(!st.supported ? 'notWebText' : st.paused ? 'siteOffText' : 'siteOnText');
    setSwitch($('o-popups'), st.opts.popups);
    setSwitch($('o-cookies'), st.opts.cookies);
    setSwitch($('o-trackers'), st.opts.trackers);
    $('report').disabled = !st.supported;
  }

  $('site').addEventListener('click', async () => {
    const on = $('site').getAttribute('aria-checked') !== 'true';
    setSwitch($('site'), on);
    render(await ask({ t: 'site', on }));
  });
  for (const key of ['popups', 'cookies', 'trackers']) {
    $('o-' + key).addEventListener('click', async () => {
      const el = $('o-' + key);
      const on = el.getAttribute('aria-checked') !== 'true';
      setSwitch(el, on);
      render(await ask({ t: 'opt', key, on }));
    });
  }
  $('report').addEventListener('click', async () => {
    const r = await ask({ t: 'report' });
    if (r && r.report) $('reportNote').hidden = false;
  });
  $('settings').addEventListener('click', () => {
    chrome.runtime.openOptionsPage();
    window.close();
  });

  render(await ask({ t: 'state' }));
})();
