(function () {
  'use strict';

  const invoke = window.__TAURI__?.core?.invoke;
  const listen = window.__TAURI__?.event?.listen;

  const LANES = ['top', 'jungle', 'middle', 'bottom', 'support'];
  const MAX_HISTORY = 30;

  const state = {
    config: null,
    champions: [],
    champByCid: new Map(),
    championLanes: {},
    patch: '',
    cacheInfo: null,
    tier: 'emerald_plus',
    view: 'picks',
    roleFilter: 'top',
    banRoleFilter: 'all',
    poolLaneFilter: 'all',
    poolOnly: false,
    flexOnly: false,
    fearlessEnabled: false,
    fearlessGame: 1,
    sortBy: 'score',
    searchQuery: '',
    poolSearchQuery: '',
    selectedPoolTier: 'signature',
    target: { side: 'blue', lane: 'top', is_ban: false, banIndex: 0 },
    draft: createEmptyDraft(),
    history: [],
    analysis: null,
    fetchingSlots: new Set(),
    failedDetailSlots: new Set(),
    bootstrapped: false,
    mandatoryUpdateActive: false,
    updateInfo: null,
    updateInProgress: false,
    pointerDrag: null,
    suppressClickUntil: 0,
  };

  const POOL_TIER_ORDER = [
    { id: 'signature', letter: 'S' },
    { id: 'core', letter: 'A' },
    { id: 'situational', letter: 'B' },
    { id: 'learning', letter: 'C' },
  ];

  function poolTierLetter(tierId) {
    const found = POOL_TIER_ORDER.find((x) => x.id === tierId);
    return found ? found.letter : 'A';
  }

  function createEmptyDraft(fearlessUsed = []) {
    return {
      blue_picks: LANES.map((lane) => ({ lane, cid: null })),
      red_picks: LANES.map((lane) => ({ lane, cid: null })),
      blue_bans: [null, null, null, null, null],
      red_bans: [null, null, null, null, null],
      fearless_used: [...fearlessUsed],
    };
  }

  function cloneDraft(d) {
    return {
      blue_picks: d.blue_picks.map((s) => ({ ...s })),
      red_picks: d.red_picks.map((s) => ({ ...s })),
      blue_bans: [...d.blue_bans],
      red_bans: [...d.red_bans],
      fearless_used: [...(d.fearless_used || [])],
    };
  }

  function t(key, params) {
    return window.I18nManager ? window.I18nManager.t(key, params) : key;
  }

  function champName(cid) {
    const c = state.champByCid.get(cid);
    if (!c) return String(cid);
    const lang = window.I18nManager?.getLanguage() || 'ru';
    return lang === 'ru' ? c.name_ru : c.name_en;
  }

  function champIconSrc(cid) {
    const c = state.champByCid.get(cid);
    if (!c) return '';
    return c.icon_url ? c.icon_url : `assets/champions/${c.id}.webp`;
  }

  function champSplashSrc(cid) {
    const c = state.champByCid.get(cid);
    if (!c) return '';
    return c.icon_url
      ? `https://ddragon.leagueoflegends.com/cdn/img/champion/centered/${c.id}_0.jpg`
      : `assets/splashes/${c.id}.webp`;
  }

  function rankDisplayLabel(tier) {
    if (tier === 'gold_plus') return 'Gold+';
    if (tier === 'master_plus') return 'Master+';
    return 'Emerald+';
  }

  function scoreBandClass(score) {
    if (score >= 80) return 'score-band-s';
    if (score >= 65) return 'score-band-a';
    if (score >= 50) return 'score-band-b';
    if (score >= 35) return 'score-band-c';
    return 'score-band-d';
  }

  function tierBadgeClass(tierLabel) {
    const ch = String(tierLabel || '').charAt(0).toUpperCase();
    if (ch === 'S') return 'tier-s';
    if (ch === 'A') return 'tier-a';
    if (ch === 'B') return 'tier-b';
    if (ch === 'C') return 'tier-c';
    if (ch === 'D') return 'tier-d';
    return '';
  }

  const TIER_RANK_ORDER = {
    'S+': 1, S: 2, 'S-': 3,
    'A+': 4, A: 5, 'A-': 6,
    'B+': 7, B: 8, 'B-': 9,
    'C+': 10, C: 11, 'C-': 12,
    'D+': 13, D: 14, 'D-': 15,
  };

  function tierRankValue(tierLabel) {
    return TIER_RANK_ORDER[String(tierLabel || '').toUpperCase()] ?? 99;
  }

  const RU_TO_EN_KEY = {
    й: 'q', ц: 'w', у: 'e', к: 'r', е: 't', н: 'y', г: 'u', ш: 'i', щ: 'o', з: 'p',
    х: '[', ъ: ']', ф: 'a', ы: 's', в: 'd', а: 'f', п: 'g', р: 'h', о: 'j', л: 'k',
    д: 'l', ж: ';', э: "'", я: 'z', ч: 'x', с: 'c', м: 'v', и: 'b', т: 'n', ь: 'm',
    б: ',', ю: '.', ё: '`',
  };
  const EN_TO_RU_KEY = Object.fromEntries(Object.entries(RU_TO_EN_KEY).map(([k, v]) => [v, k]));

  const RU_TRANSLIT = {
    а: 'a', б: 'b', в: 'v', г: 'g', д: 'd', е: 'e', ё: 'e', ж: 'zh', з: 'z', и: 'i',
    й: 'y', к: 'k', л: 'l', м: 'm', н: 'n', о: 'o', п: 'p', р: 'r', с: 's', т: 't',
    у: 'u', ф: 'f', х: 'h', ц: 'ts', ч: 'ch', ш: 'sh', щ: 'sh', ъ: '', ы: 'i', ь: '',
    э: 'e', ю: 'yu', я: 'ya',
  };

  const CHAMP_SEARCH_ALIASES = {
    mf: 'missfortune', мф: 'missfortune',
    tf: 'twistedfate', тф: 'twistedfate',
    gp: 'gangplank', гп: 'gangplank',
    lb: 'leblanc', лб: 'leblanc',
    j4: 'jarvaniv', ж4: 'jarvaniv', дж4: 'jarvaniv',
    asol: 'aurelionsol', асол: 'aurelionsol',
    tk: 'tahmkench', тк: 'tahmkench',
    ww: 'warwick', вв: 'warwick',
    yi: 'masteryi', йи: 'masteryi',
    ks: 'ksante', кс: 'ksante',
    ez: 'ezreal', эз: 'ezreal',
    kat: 'katarina', кат: 'katarina',
    cait: 'caitlyn', кейт: 'caitlyn',
    vlad: 'vladimir', влад: 'vladimir',
    morde: 'mordekaiser', морд: 'mordekaiser',
    heca: 'hecarim', гека: 'hecarim',
    sej: 'sejuani', седж: 'sejuani',
    naut: 'nautilus', наут: 'nautilus',
    blitz: 'blitzcrank', блиц: 'blitzcrank',
    morg: 'morgana', морг: 'morgana',
    sera: 'seraphine', сера: 'seraphine',
    ori: 'orianna', ори: 'orianna',
    cass: 'cassiopeia', касс: 'cassiopeia',
    kass: 'kassadin', касса: 'kassadin',
    malz: 'malzahar', мальз: 'malzahar',
    malph: 'malphite', мальф: 'malphite',
    mundo: 'drmundo', мундо: 'drmundo',
    fid: 'fiddlesticks', фид: 'fiddlesticks',
    noc: 'nocturne', нок: 'nocturne',
    xin: 'xinzhao', ксин: 'xinzhao',
    panth: 'pantheon', пант: 'pantheon',
    trist: 'tristana', трист: 'tristana',
    aph: 'aphelios', аф: 'aphelios',
    bel: 'belveth', cho: 'chogath', чо: 'chogath',
    kha: 'khazix', kog: 'kogmaw', ког: 'kogmaw',
    rek: 'reksai', рек: 'reksai',
    vel: 'velkoz', вел: 'velkoz',
    wu: 'monkeyking', wukong: 'monkeyking', вуконг: 'monkeyking', ву: 'monkeyking',
    renata: 'renata', рената: 'renata',
  };

  function stripPunct(str) {
    return String(str || '').toLowerCase().replace(/[^a-zа-яё0-9]/g, '');
  }

  function swapLayout(str, table) {
    let out = '';
    for (const ch of String(str || '').toLowerCase()) {
      out += table[ch] || ch;
    }
    return out;
  }

  function translitRuToEn(str) {
    let out = '';
    for (const ch of String(str || '').toLowerCase()) {
      out += RU_TRANSLIT[ch] !== undefined ? RU_TRANSLIT[ch] : ch;
    }
    return out;
  }

  function phoneticKey(str) {
    return stripPunct(translitRuToEn(str))
      .replace(/ph/g, 'f')
      .replace(/th/g, 't')
      .replace(/kh|ch/g, 'k')
      .replace(/shch|sch/g, 'sh')
      .replace(/ck|q/g, 'k')
      .replace(/c(?=[aouklrt]|$)/g, 'k')
      .replace(/c(?=[eiy])/g, 's')
      .replace(/x/g, 'ks')
      .replace(/w/g, 'v')
      .replace(/zh|dj|dzh/g, 'j')
      .replace(/yu|ju/g, 'u')
      .replace(/ya|ja/g, 'a')
      .replace(/yo|jo/g, 'o')
      .replace(/ee|ea|y/g, 'i')
      .replace(/h/g, '')
      .replace(/(.)\1+/g, '$1');
  }

  function boundedEditDistance(a, b, maxDist) {
    const la = a.length;
    const lb = b.length;
    if (Math.abs(la - lb) > maxDist) return maxDist + 1;
    let prev = new Array(lb + 1);
    let curr = new Array(lb + 1);
    for (let j = 0; j <= lb; j++) prev[j] = j;
    for (let i = 1; i <= la; i++) {
      curr[0] = i;
      let rowMin = curr[0];
      const ca = a.charCodeAt(i - 1);
      for (let j = 1; j <= lb; j++) {
        const cost = ca === b.charCodeAt(j - 1) ? 0 : 1;
        curr[j] = Math.min(prev[j] + 1, curr[j - 1] + 1, prev[j - 1] + cost);
        if (curr[j] < rowMin) rowMin = curr[j];
      }
      if (rowMin > maxDist) return maxDist + 1;
      const tmp = prev;
      prev = curr;
      curr = tmp;
    }
    return prev[lb];
  }

  function buildChampionSearchIndex(c) {
    const enNorm = stripPunct(c.name_en);
    const ruNorm = stripPunct(c.name_ru);
    const idNorm = stripPunct(c.id);
    const slugNorm = stripPunct(c.slug);
    return {
      raw: [enNorm, ruNorm, idNorm, slugNorm].filter(Boolean),
      phon: Array.from(new Set([phoneticKey(enNorm), phoneticKey(ruNorm), phoneticKey(slugNorm)].filter(Boolean))),
    };
  }

  function matchesChampionQuery(c, rawQuery) {
    const qRaw = String(rawQuery || '').trim().toLowerCase();
    if (!qRaw) return true;
    const qNorm = stripPunct(qRaw);
    if (!qNorm) return true;

    const idx = c._search || (c._search = buildChampionSearchIndex(c));

    const swappedEn = stripPunct(swapLayout(qRaw, RU_TO_EN_KEY));
    const swappedRu = stripPunct(swapLayout(qRaw, EN_TO_RU_KEY));
    for (const candidate of [qNorm, swappedEn, swappedRu]) {
      const aliasTarget = CHAMP_SEARCH_ALIASES[candidate];
      if (aliasTarget && idx.raw.includes(aliasTarget)) return true;
    }

    const queryVariants = Array.from(
      new Set([qNorm, swappedEn, swappedRu, stripPunct(translitRuToEn(qRaw))].filter(Boolean))
    );
    for (const qv of queryVariants) {
      if (idx.raw.some((field) => field.includes(qv))) return true;
    }

    const qPhonVariants = Array.from(
      new Set([phoneticKey(qRaw), phoneticKey(swappedEn), phoneticKey(swappedRu)].filter((v) => v.length >= 2))
    );
    for (const qp of qPhonVariants) {
      if (idx.phon.some((pf) => pf.includes(qp))) return true;
    }

    if (qNorm.length >= 3) {
      const maxDist = qNorm.length >= 6 ? 2 : 1;
      for (const qv of queryVariants) {
        if (qv.length < 3) continue;
        for (const field of idx.raw) {
          if (boundedEditDistance(qv, field, maxDist) <= maxDist) return true;
          if (field.length > qv.length) {
            const pref = field.slice(0, qv.length);
            if (boundedEditDistance(qv, pref, maxDist) <= maxDist) return true;
          }
        }
      }
      for (const qp of qPhonVariants) {
        if (qp.length < 3) continue;
        const pMax = qp.length >= 6 ? 2 : 1;
        for (const pf of idx.phon) {
          if (boundedEditDistance(qp, pf, pMax) <= pMax) return true;
          if (pf.length > qp.length) {
            if (boundedEditDistance(qp, pf.slice(0, qp.length), pMax) <= pMax) return true;
          }
        }
      }
    }

    return false;
  }

  function buildSiteDisplayName(site) {
    if (site === 'opgg') return 'OP.GG';
    if (site === 'dpmlol') return 'DPM.LOL';
    return 'LoLalytics';
  }

  function buildChampionGuideUrl(cid, lane) {
    const c = state.champByCid.get(cid);
    if (!c) return null;
    const site = state.config?.build_site || 'lolalytics';
    const tier = state.tier || 'emerald_plus';
    const patch = state.patch || '';
    const lang = window.I18nManager?.getLanguage() || 'ru';
    const langPrefix = lang === 'ru' ? 'ru/' : '';

    if (site === 'opgg') {
      const laneMap = { top: 'top', jungle: 'jungle', middle: 'mid', bottom: 'adc', support: 'support' };
      const opLane = laneMap[lane] || 'mid';
      const opSlug = c.id.toLowerCase();
      const params = new URLSearchParams({
        region: 'global',
        type: 'ranked',
        tier,
      });
      if (patch) params.set('patch', patch);
      return `https://op.gg/${langPrefix}lol/champions/${encodeURIComponent(opSlug)}/build/${opLane}?${params.toString()}`;
    }

    if (site === 'dpmlol') {
      const laneMap = { top: 'top', jungle: 'jungle', middle: 'middle', bottom: 'bottom', support: 'utility' };
      const dpmLane = laneMap[lane] || 'middle';
      const params = new URLSearchParams({
        lane: dpmLane,
        tier,
      });
      if (patch) params.set('timeframe', patch);
      return `https://dpm.lol/champions/${encodeURIComponent(c.id)}/build?${params.toString()}`;
    }

    const primaryLanes = state.championLanes[String(cid)] || state.championLanes[cid] || [];
    const omitMiddleLane = lane === 'middle' && (primaryLanes.length === 0 || primaryLanes[0] === 'middle');
    const query = omitMiddleLane ? `tier=${tier}` : `lane=${lane}&tier=${tier}`;
    return `https://lolalytics.com/${langPrefix}lol/${encodeURIComponent(c.slug)}/build/?${query}`;
  }

  function openChampionBuild(cid, lane) {
    const url = buildChampionGuideUrl(cid, lane);
    if (url) invoke?.('open_external_url', { url });
  }

  function escapeHtml(str) {
    return String(str)
      .replace(/&/g, '&amp;')
      .replace(/</g, '&lt;')
      .replace(/>/g, '&gt;')
      .replace(/"/g, '&quot;');
  }

  function formatSigned(val, suffix = '%') {
    const num = Number(val) || 0;
    const sign = num > 0 ? '+' : '';
    return `${sign}${num.toFixed(1)}${suffix}`;
  }

  function formatReason(r) {
    let valStr = '';
    if (r.value !== null && r.value !== undefined) {
      const num = Number(r.value);
      if (
        r.code === 'flex_ambiguity' ||
        r.code === 'safe_blind_pick' ||
        r.code === 'risky_blind_pick'
      ) {
        valStr = String(Math.round(num));
      } else {
        valStr = num.toFixed(1);
      }
    }
    let code = r.code;
    if (code === 'flex_ambiguity' && Number(r.value) >= 5) {
      code = 'flex_ambiguity_many';
    }
    const params = {
      val: valStr,
      champ: r.champ_cid ? champName(r.champ_cid) : '',
    };
    return t(`reasons.${code}`, params);
  }

  function showToast(message) {
    const shelf = document.getElementById('toast-shelf');
    if (!shelf) return;
    const item = document.createElement('div');
    item.className = 'toast-item';
    item.textContent = message;
    shelf.appendChild(item);
    setTimeout(() => {
      item.style.opacity = '0';
      setTimeout(() => item.remove(), 180);
    }, 2600);
  }

  const tooltipEl = document.getElementById('rich-tooltip');
  const tooltipTextEl = tooltipEl?.querySelector('.tooltip-text');
  const tooltipKbdEl = tooltipEl?.querySelector('.tooltip-kbd');
  let tooltipTimer = null;
  let tooltipOpen = false;
  let tooltipAnchor = null;

  function hideTooltip() {
    clearTimeout(tooltipTimer);
    tooltipTimer = null;
    tooltipOpen = false;
    tooltipAnchor = null;
    if (tooltipEl) {
      tooltipEl.classList.remove('visible');
      tooltipEl.classList.add('hidden');
      tooltipEl.setAttribute('aria-hidden', 'true');
    }
  }

  function positionTooltip(anchor) {
    if (!tooltipEl || !anchor) return;
    const rect = anchor.getBoundingClientRect();
    const tw = tooltipEl.offsetWidth;
    const th = tooltipEl.offsetHeight;
    let left = Math.round(rect.left + rect.width / 2 - tw / 2);
    let top = Math.round(rect.bottom + 8);
    if (top + th > window.innerHeight - 8) {
      top = Math.round(rect.top - th - 8);
    }
    left = Math.max(8, Math.min(left, window.innerWidth - tw - 8));
    top = Math.max(8, Math.min(top, window.innerHeight - th - 8));
    tooltipEl.style.left = `${Math.round(left)}px`;
    tooltipEl.style.top = `${Math.round(top)}px`;
  }

  function showTooltipFor(anchor) {
    if (!tooltipEl || !anchor) return;
    const text = anchor.getAttribute('data-tooltip');
    if (!text) return;
    const hotkey = anchor.getAttribute('data-tooltip-hotkey');
    tooltipTextEl.textContent = text;
    if (hotkey) {
      tooltipKbdEl.textContent = hotkey;
      tooltipKbdEl.classList.remove('hidden');
    } else {
      tooltipKbdEl.textContent = '';
      tooltipKbdEl.classList.add('hidden');
    }
    tooltipEl.classList.remove('visible');
    tooltipEl.classList.remove('hidden');
    tooltipEl.setAttribute('aria-hidden', 'false');
    positionTooltip(anchor);
    void tooltipEl.offsetWidth;
    tooltipEl.classList.add('visible');
    tooltipOpen = true;
  }

  document.addEventListener('pointerover', (e) => {
    const anchor = e.target.closest?.('[data-tooltip]');
    if (!anchor) {
      if (tooltipAnchor) hideTooltip();
      return;
    }
    if (anchor === tooltipAnchor) return;
    tooltipAnchor = anchor;
    clearTimeout(tooltipTimer);
    const delay = tooltipOpen ? 80 : 400;
    tooltipTimer = setTimeout(() => showTooltipFor(anchor), delay);
  });

  document.addEventListener('pointerdown', hideTooltip, true);
  document.addEventListener('wheel', hideTooltip, true);
  window.addEventListener('blur', hideTooltip);

  function openModal(id) {
    const el = document.getElementById(id);
    if (!el) return;
    el.classList.remove('overlay-closing');
    el.classList.remove('hidden');
  }

  function closeModal(id) {
    const el = document.getElementById(id);
    if (!el || el.classList.contains('hidden')) return;
    el.classList.add('overlay-closing');
    setTimeout(() => {
      el.classList.add('hidden');
      el.classList.remove('overlay-closing');
    }, 140);
  }

  let activePortalMenu = null;
  let activePortalOwner = null;

  function closeAllDropdowns() {
    document.querySelectorAll('.custom-dropdown.open').forEach((dd) => dd.classList.remove('open'));
    if (activePortalMenu && activePortalOwner) {
      activePortalMenu.classList.remove('portal-open');
      activePortalOwner.appendChild(activePortalMenu);
      activePortalMenu = null;
      activePortalOwner = null;
    }
  }

  function bindDropdown(containerId, onSelect, keepOpenOnInnerClick = false) {
    const dd = document.getElementById(containerId);
    if (!dd) return;
    const trigger = dd.querySelector('.dropdown-trigger');
    const menu = dd.querySelector('.dropdown-menu');
    const label = trigger?.querySelector('span:not(.filter-count-badge)');
    const portal = document.getElementById('dropdown-portal') || document.body;

    trigger?.addEventListener('click', (e) => {
      e.stopPropagation();
      const wasOpen = dd.classList.contains('open');
      closeAllDropdowns();
      if (!wasOpen && menu) {
        portal.appendChild(menu);
        menu.classList.add('portal-open');
        dd.classList.add('open');
        activePortalMenu = menu;
        activePortalOwner = dd;

        const rect = trigger.getBoundingClientRect();
        const triggerW = Math.round(rect.width);
        const isCompact = trigger.classList.contains('icon-compact-trigger');
        let menuW;
        if (!keepOpenOnInnerClick && !isCompact) {
          menu.style.width = `${triggerW}px`;
          menu.style.minWidth = `${triggerW}px`;
          menuW = triggerW;
        } else {
          menu.style.width = '';
          menu.style.minWidth = isCompact && !keepOpenOnInnerClick ? '196px' : '';
          menuW = Math.max(triggerW, menu.offsetWidth || 196);
        }
        const menuH = menu.offsetHeight || 120;
        let top = Math.round(rect.bottom + 4);
        if (top + menuH > window.innerHeight - 10) {
          top = Math.max(8, Math.round(rect.top - menuH - 4));
        }
        let left = isCompact ? Math.round(rect.right - menuW) : Math.round(rect.left);
        if (left + menuW > window.innerWidth - 10) {
          left = Math.max(8, window.innerWidth - menuW - 10);
        }
        if (left < 8) left = 8;
        menu.style.left = `${left}px`;
        menu.style.top = `${top}px`;
      }
    });

    if (!keepOpenOnInnerClick) {
      menu?.addEventListener('click', (e) => {
        const opt = e.target.closest('.dropdown-option');
        if (!opt) return;
        menu.querySelectorAll('.dropdown-option').forEach((o) => o.classList.remove('active'));
        opt.classList.add('active');
        if (label) label.textContent = opt.textContent;
        closeAllDropdowns();
        onSelect?.(opt.getAttribute('data-value'));
      });
    }
  }

  function updateLoaderProgress(ev) {
    const fill = document.getElementById('loader-bar-fill');
    const txt = document.getElementById('loader-status-text');
    const pct = document.getElementById('loader-percent');
    if (fill) fill.style.width = `${ev.percent}%`;
    if (pct) pct.textContent = `${ev.percent}%`;
    if (txt) {
      if (ev.stage === 'check_cache') txt.textContent = t('app.stageCheckCache');
      else if (ev.stage === 'check_remote') txt.textContent = t('app.stageCheckRemote');
      else if (ev.stage === 'download') {
        txt.textContent = ev.detail
          ? t('app.stageDownloadProgress', { detail: ev.detail })
          : t('app.stageDownload');
      }
      else if (ev.stage === 'unpack') txt.textContent = t('app.stageUnpack');
      else if (ev.stage === 'ready') txt.textContent = t('app.stageReady');
      else txt.textContent = ev.detail;
    }
  }

  async function runBootstrap(force = false) {
    const loader = document.getElementById('startup-loader');
    const workspace = document.getElementById('app-workspace');
    const progWrap = document.getElementById('loader-progress-wrap');
    const errBox = document.getElementById('loader-error-box');
    const errMsg = document.getElementById('loader-error-msg');
    const offlineBtn = document.getElementById('btn-loader-offline');
    const closeBtn = document.getElementById('btn-close-loader');

    loader.classList.remove('hidden');
    if (closeBtn) closeBtn.classList.toggle('hidden', !state.bootstrapped);
    if (!state.bootstrapped) workspace.classList.add('hidden');
    progWrap.classList.remove('hidden');
    errBox.classList.add('hidden');

    if (force) {
      state.failedDetailSlots.clear();
    }
    try {
      const payload = await invoke('bootstrap_data', { force });
      applyBootstrapPayload(payload);
      loader.classList.add('hidden');
      workspace.classList.remove('hidden');
      state.bootstrapped = true;
      await triggerAnalysis();
      if (force) showToast(t('toasts.cacheRefreshed'));
    } catch (err) {
      progWrap.classList.add('hidden');
      errBox.classList.remove('hidden');
      errMsg.textContent = String(err);
      offlineBtn.classList.remove('hidden');
    }
  }

  function applyBootstrapPayload(payload) {
    state.patch = payload.patch;
    state.champions = payload.champions || [];
    state.championLanes = payload.champion_lanes || {};
    state.champByCid.clear();
    for (const c of state.champions) {
      state.champByCid.set(c.cid, c);
    }
    state.cacheInfo = payload.cache_info;
    const badge = document.getElementById('patch-badge');
    if (badge) {
      if (payload.cache_info?.blended_with_previous && payload.cache_info?.previous_patch) {
        badge.textContent = t('app.patchBlended', {
          patch: state.patch,
          prev: payload.cache_info.previous_patch,
        });
      } else {
        badge.textContent = t('app.patch', { patch: state.patch });
      }
    }
    updateSettingsCacheText();
  }

  function updateSettingsCacheText() {
    const el = document.getElementById('settings-cache-meta');
    if (!el || !state.cacheInfo) return;
    let ageStr = t('settings.cacheJustNow');
    const sec = state.cacheInfo.age_seconds;
    if (typeof sec === 'number') {
      if (sec >= 3600) ageStr = t('settings.cacheHoursAgo', { n: Math.floor(sec / 3600) });
      else if (sec >= 60) ageStr = t('settings.cacheMinutesAgo', { n: Math.floor(sec / 60) });
    }
    el.textContent = t('settings.cacheMeta', {
      patch: state.cacheInfo.patch || state.patch,
      age: ageStr,
    });
  }

  function pushHistory() {
    state.history.push({
      draft: cloneDraft(state.draft),
      fearlessGame: state.fearlessGame,
    });
    if (state.history.length > MAX_HISTORY) state.history.shift();
    updateUndoButton();
  }

  function updateUndoButton() {
    const btn = document.getElementById('btn-undo');
    if (btn) btn.disabled = state.history.length === 0;
  }

  async function undoDraft() {
    if (state.history.length === 0) return;
    const prev = state.history.pop();
    state.draft = prev.draft;
    state.fearlessGame = prev.fearlessGame || 1;
    updateUndoButton();
    renderFearlessBar();
    renderTeams();
    await triggerAnalysis();
  }

  async function prefetchPickedDetails() {
    const tasks = [];
    let anyLoaded = false;
    for (const sideKey of ['blue_picks', 'red_picks']) {
      for (const slot of state.draft[sideKey]) {
        if (!slot.cid) continue;
        const key = `${state.tier}:${slot.cid}:${slot.lane}`;
        const alreadyCached = state.analysis?.cached_detail_keys?.includes(`${slot.cid}:${slot.lane}`);
        if (alreadyCached || state.fetchingSlots.has(key) || state.failedDetailSlots.has(key)) {
          continue;
        }

        state.fetchingSlots.add(key);
        renderTeams();
        tasks.push(
          invoke('fetch_champion_detail', {
            tier: state.tier,
            cid: slot.cid,
            lane: slot.lane,
          })
            .then((ok) => {
              if (ok) {
                anyLoaded = true;
              } else {
                state.failedDetailSlots.add(key);
              }
            })
            .catch(() => {
              state.failedDetailSlots.add(key);
              showToast(t('toasts.detailError', { champ: champName(slot.cid) }));
            })
            .finally(() => {
              state.fetchingSlots.delete(key);
            })
        );
      }
    }
    if (tasks.length > 0) {
      await Promise.all(tasks);
      if (anyLoaded) {
        await triggerAnalysis();
      } else {
        renderTeams();
      }
    }
  }

  async function triggerAnalysis() {
    if (!state.bootstrapped) return;
    try {
      const payloadDraft = {
        ...state.draft,
        fearless_used: state.fearlessEnabled ? state.draft.fearless_used || [] : [],
      };
      const result = await invoke('analyze_draft_cmd', {
        draft: payloadDraft,
        tier: state.tier,
        target: {
          side: state.target.side,
          lane: state.target.lane,
          is_ban: state.target.is_ban,
        },
        showOffMeta: Boolean(state.config?.show_off_meta),
        considerPickOrder: Boolean(state.config?.consider_pick_order),
        allLanes: false,
      });
      state.analysis = result;
      renderAll();
      prefetchPickedDetails();
    } catch (err) {
      console.error('Analysis error:', err);
    }
  }

  function selectChampionIntoTarget(cid) {
    pushHistory();

    if (state.target.is_ban) {
      const bans = state.target.side === 'blue' ? state.draft.blue_bans : state.draft.red_bans;
      bans[state.target.banIndex] = cid;
      const nextEmpty = bans.findIndex((b) => b === null);
      if (nextEmpty !== -1) {
        state.target.banIndex = nextEmpty;
      }
    } else {
      const picks = state.target.side === 'blue' ? state.draft.blue_picks : state.draft.red_picks;
      const slot = picks.find((s) => s.lane === state.target.lane);
      if (slot) slot.cid = cid;

      const nextEmpty = picks.find((s) => s.cid === null);
      if (nextEmpty) {
        state.target.lane = nextEmpty.lane;
        if (state.roleFilter !== 'all') {
          state.roleFilter = nextEmpty.lane;
          syncRoleChips();
        }
      }
    }

    state.searchQuery = '';
    const searchEl = document.getElementById('champ-search');
    if (searchEl) searchEl.value = '';
    document.getElementById('btn-clear-search')?.classList.add('hidden');

    renderTeams();
    triggerAnalysis();
  }

  function placeChampionInPickSlot(cid, side, lane) {
    pushHistory();
    for (const key of ['blue_picks', 'red_picks']) {
      for (const s of state.draft[key]) {
        if (s.cid === cid) s.cid = null;
      }
    }
    const picks = side === 'blue' ? state.draft.blue_picks : state.draft.red_picks;
    const slot = picks.find((s) => s.lane === lane);
    if (slot) slot.cid = cid;
    state.target = { side, lane, is_ban: false, banIndex: 0 };
    if (state.roleFilter !== 'all') {
      state.roleFilter = lane;
      syncRoleChips();
    }
    renderTeams();
    triggerAnalysis();
  }

  function placeChampionInBanSlot(cid, side, banIdx) {
    pushHistory();
    const bans = side === 'blue' ? state.draft.blue_bans : state.draft.red_bans;
    bans[banIdx] = cid;
    state.target = { side, lane: state.target.lane, is_ban: true, banIndex: banIdx };
    renderTeams();
    triggerAnalysis();
  }

  function clearPickSlot(side, lane) {
    pushHistory();
    const picks = side === 'blue' ? state.draft.blue_picks : state.draft.red_picks;
    const slot = picks.find((s) => s.lane === lane);
    if (slot) slot.cid = null;
    state.target = { side, lane, is_ban: false, banIndex: 0 };
    if (state.roleFilter !== 'all') {
      state.roleFilter = lane;
      syncRoleChips();
    }
    renderTeams();
    triggerAnalysis();
  }

  function clearBanSlot(side, idx) {
    pushHistory();
    const bans = side === 'blue' ? state.draft.blue_bans : state.draft.red_bans;
    bans[idx] = null;
    state.target = { side, lane: state.target.lane, is_ban: true, banIndex: idx };
    renderTeams();
    triggerAnalysis();
  }

  function renderAll() {
    renderTelemetry();
    renderFearlessBar();
    renderTeams();
    renderActiveTargetPill();
    renderRecommendations();
    renderBanRecommendations();
    renderAnalysisTab();
    renderPoolTab();
    updatePoolTabBadge();
    updateRecFiltersBadge();
    updateSortTriggerTooltip();
    updateSettingsCacheText();
  }

  function updateRecFiltersBadge() {
    const badge = document.getElementById('rec-filters-badge');
    const trigger = document.getElementById('rec-filters-trigger');
    let activeCount = 0;
    if (Boolean(state.config?.consider_pick_order)) activeCount += 1;
    if (state.flexOnly) activeCount += 1;
    if (state.config?.show_off_meta) activeCount += 1;
    if (badge) {
      badge.textContent = String(activeCount);
      badge.classList.remove('hidden');
      badge.classList.toggle('is-zero', activeCount === 0);
    }
    trigger?.classList.toggle('has-active', activeCount > 0);
  }

  function updateSortTriggerTooltip() {
    const sortLabelMap = {
      score: 'controls.sortScore',
      tier: 'controls.sortTier',
      wr: 'controls.sortWr',
      pr: 'controls.sortPr',
      impact: 'controls.sortImpact',
    };
    const trigger = document.getElementById('sort-dropdown-trigger');
    const modeLabel = t(sortLabelMap[state.sortBy] || 'controls.sortScore');
    if (trigger) {
      const tip = t('controls.sortTooltip', { mode: modeLabel });
      trigger.setAttribute('data-tooltip', tip);
      trigger.setAttribute('aria-label', tip);
    }
  }

  function renderFearlessBar() {
    const btnStd = document.getElementById('btn-mode-standard');
    const btnFear = document.getElementById('btn-mode-fearless');
    const pillCount = document.getElementById('fearless-pill-count');
    const bar = document.getElementById('fearless-bar');
    const gameBadge = document.getElementById('fearless-game-badge');
    const usedCount = document.getElementById('fearless-used-count');
    const strip = document.getElementById('fearless-used-strip');
    const used = state.draft.fearless_used || [];

    btnStd?.classList.toggle('active', !state.fearlessEnabled);
    btnFear?.classList.toggle('active', state.fearlessEnabled);
    if (pillCount) {
      pillCount.textContent = String(used.length);
      pillCount.classList.toggle('hidden', used.length === 0);
    }
    bar?.classList.toggle('hidden', !state.fearlessEnabled);
    if (!state.fearlessEnabled) return;

    if (gameBadge) gameBadge.textContent = t('fearless.gameBadge', { n: state.fearlessGame });
    if (usedCount) usedCount.textContent = t('fearless.usedCount', { n: used.length });
    if (strip) {
      if (used.length === 0) {
        strip.innerHTML = `<span class="fearless-empty-text">${escapeHtml(t('fearless.emptyUsed'))}</span>`;
      } else {
        strip.innerHTML = used
          .map(
            (cid) => `
              <button type="button" class="fearless-used-chip" data-fearless-remove-cid="${cid}" data-tooltip="${escapeHtml(t('fearless.removeUsedTip', { champ: champName(cid) }))}">
                <img src="${escapeHtml(champIconSrc(cid))}" alt="" draggable="false">
              </button>
            `
          )
          .join('');
      }
    }
  }

  function updatePoolTabBadge() {
    const badge = document.getElementById('pool-tab-count');
    if (!badge) return;
    const count = Object.keys(state.config?.pool_tiers || {}).length;
    badge.textContent = String(count);
    badge.classList.toggle('hidden', count === 0);
  }

  function swapOrMovePickSlot(srcSide, srcLane, dstSide, dstLane) {
    if (srcSide === dstSide && srcLane === dstLane) return;
    const srcArr = srcSide === 'blue' ? state.draft.blue_picks : state.draft.red_picks;
    const dstArr = dstSide === 'blue' ? state.draft.blue_picks : state.draft.red_picks;
    const srcSlot = srcArr.find((s) => s.lane === srcLane);
    const dstSlot = dstArr.find((s) => s.lane === dstLane);
    if (!srcSlot || !dstSlot || !srcSlot.cid) return;

    pushHistory();
    const tmp = dstSlot.cid;
    dstSlot.cid = srcSlot.cid;
    srcSlot.cid = tmp;

    state.target = { side: dstSide, lane: dstLane, is_ban: false, banIndex: 0 };
    state.roleFilter = dstLane;
    syncRoleChips();
    renderTeams();
    triggerAnalysis();
  }

  function renderTelemetry() {
    const a = state.analysis;
    if (!a) return;

    document.getElementById('blue-win-pct').textContent = `${a.blue_win_prob.toFixed(2)}%`;
    document.getElementById('red-win-pct').textContent = `${a.red_win_prob.toFixed(2)}%`;
    document.getElementById('blue-win-fill').style.width = `${a.blue_win_prob}%`;

    renderDamageBar('blue', a.blue_team);
    renderDamageBar('red', a.red_team);
  }

  function renderDamageBar(prefix, team) {
    const wrap = document.getElementById(`${prefix}-dmg-wrap`);
    const adEl = document.getElementById(`${prefix}-dmg-ad`);
    const apEl = document.getElementById(`${prefix}-dmg-ap`);
    const trueEl = document.getElementById(`${prefix}-dmg-true`);
    const txtEl = document.getElementById(`${prefix}-dmg-text`);
    const warnEl = document.getElementById(`${prefix}-dmg-warn`);

    if (!team || team.picked_count === 0) {
      wrap?.classList.add('dmg-empty');
      if (adEl) adEl.style.width = '0%';
      if (apEl) apEl.style.width = '0%';
      if (trueEl) trueEl.style.width = '0%';
      if (txtEl) txtEl.textContent = '';
      warnEl?.classList.add('hidden');
      return;
    }

    wrap?.classList.remove('dmg-empty');
    if (adEl) adEl.style.width = `${team.damage_ad_pct}%`;
    if (apEl) apEl.style.width = `${team.damage_ap_pct}%`;
    if (trueEl) trueEl.style.width = `${team.damage_true_pct}%`;
    if (txtEl) {
      txtEl.textContent =
        `${t('telemetry.adShort')} ${Math.round(team.damage_ad_pct)}% · ${t('telemetry.apShort')} ${Math.round(team.damage_ap_pct)}% · ${t('telemetry.trueShort')} ${Math.round(team.damage_true_pct)}%`;
    }

    if (team.damage_warning) {
      warnEl.textContent =
        team.damage_warning === 'heavy_ad'
          ? t('telemetry.warnHeavyAd')
          : t('telemetry.warnHeavyAp');
      warnEl.classList.remove('hidden');
    } else {
      warnEl?.classList.add('hidden');
    }
  }

  function renderTeams() {
    renderTeamColumn('blue', state.draft.blue_bans, state.draft.blue_picks, state.analysis?.blue_team);
    renderTeamColumn('red', state.draft.red_bans, state.draft.red_picks, state.analysis?.red_team);
  }

  function renderTeamColumn(side, bans, picks, teamAnalysis) {
    const bansEl = document.getElementById(`${side}-bans`);
    if (bansEl) {
      bansEl.innerHTML = bans
        .map((cid, idx) => {
          const isActive = state.target.is_ban && state.target.side === side && state.target.banIndex === idx;
          const tip = cid ? `${champName(cid)} · ${t('teams.clearSlot')}` : `${t('teams.emptyBan')} #${idx + 1}`;
          return `
            <button type="button" class="ban-slot ${isActive ? 'active-target' : ''}" data-side="${side}" data-ban-idx="${idx}" data-tooltip="${escapeHtml(tip)}">
              ${
                cid
                  ? `<img src="${escapeHtml(champIconSrc(cid))}" alt=""><span class="ban-slash"></span>`
                  : `<span class="ban-slot-empty"><svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><circle cx="12" cy="12" r="9"></circle><line x1="5.6" y1="5.6" x2="18.4" y2="18.4"></line></svg></span>`
              }
            </button>
          `;
        })
        .join('');
    }

    const picksEl = document.getElementById(`${side}-picks`);
    if (picksEl) {
      const siteLabel = buildSiteDisplayName(state.config?.build_site);
      const flexAlerts = state.analysis?.flex_alerts || [];
      picksEl.innerHTML = picks
        .map((slot) => {
          const isActive = !state.target.is_ban && state.target.side === side && state.target.lane === slot.lane;
          const fetching = slot.cid && state.fetchingSlots.has(`${state.tier}:${slot.cid}:${slot.lane}`);
          const rating = slot.cid ? teamAnalysis?.slot_ratings?.[slot.lane] : null;
          const ratingHtml = fetching
            ? `<span class="slot-spinner" data-tooltip="${escapeHtml(t('teams.fetchingDetail'))}"></span>`
            : typeof rating === 'number'
              ? rating <= 0.001
                ? `<span class="pick-rating-badge off-role-zero" data-tooltip="${escapeHtml(t('teams.offRoleRatingTip'))}">0.0</span>`
                : `<span class="pick-rating-badge ${scoreBandClass(rating)}">${rating.toFixed(1)}</span>`
              : '';
          const flexAlert = slot.cid
            ? flexAlerts.find((f) => f.side === side && f.current_lane === slot.lane && f.cid === slot.cid)
            : null;
          const flexHtml = flexAlert
            ? `<span class="pick-flex-pill" data-tooltip="${escapeHtml(
                t('teams.flexBaitTip', {
                  champ: champName(slot.cid),
                  lanes: flexAlert.other_lanes.map((l) => t(`lanes.${l}`)).join(' / '),
                })
              )}">⇄ ${escapeHtml(t('teams.flexBaitBadge'))}</span>`
            : '';
          const buildTip = t('teams.openBuildTip', { site: siteLabel });
          const splashHtml = slot.cid
            ? `<img class="pick-splash-bg" src="${escapeHtml(champSplashSrc(slot.cid))}" alt="" draggable="false" aria-hidden="true">`
            : '';
          return `
            <div class="pick-slot ${side} ${isActive ? 'active-target' : ''} ${slot.cid ? 'has-champ' : ''}" data-side="${side}" data-lane="${slot.lane}" ${slot.cid ? `data-cid="${slot.cid}" data-tooltip="${escapeHtml(t('teams.dragHint'))}"` : ''}>
              ${splashHtml}
              <div class="pick-avatar">
                ${
                  slot.cid
                    ? `<img src="${escapeHtml(champIconSrc(slot.cid))}" alt="" draggable="false">`
                    : `<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><line x1="12" y1="5" x2="12" y2="19"></line><line x1="5" y1="12" x2="19" y2="12"></line></svg>`
                }
              </div>
              <div class="pick-info">
                <div class="pick-role-row">
                  <span class="pick-role-label">${escapeHtml(t(`lanes.${slot.lane}`))}</span>
                  <span style="display:inline-flex;align-items:center;gap:4px;">${flexHtml}${ratingHtml}</span>
                </div>
                <div class="pick-champ-name ${slot.cid ? '' : 'empty'}">
                  ${escapeHtml(slot.cid ? champName(slot.cid) : t('teams.emptyPick'))}
                </div>
              </div>
              ${
                slot.cid
                  ? `<div class="pick-slot-actions">
                      <button type="button" class="pick-build-btn" data-build-cid="${slot.cid}" data-build-lane="${slot.lane}" data-build-side="${side}" data-tooltip="${escapeHtml(buildTip)}">
                        <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"></path><polyline points="15 3 21 3 21 9"></polyline><line x1="10" y1="14" x2="21" y2="3"></line></svg>
                      </button>
                      <button type="button" class="pick-clear-btn" data-clear-side="${side}" data-clear-lane="${slot.lane}" data-tooltip="${escapeHtml(t('teams.clearSlot'))}">
                        <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><line x1="18" y1="6" x2="6" y2="18"></line><line x1="6" y1="6" x2="18" y2="18"></line></svg>
                      </button>
                    </div>`
                  : ''
              }
            </div>
          `;
        })
        .join('');
    }
  }

  function renderActiveTargetPill() {
    const pill = document.getElementById('active-target-pill');
    const txt = document.getElementById('active-target-text');
    if (!pill || !txt) return;
    pill.classList.toggle('blue', state.target.side === 'blue');
    pill.classList.toggle('red', state.target.side === 'red');
    const dot = pill.querySelector('.team-dot');
    if (dot) {
      dot.classList.toggle('blue', state.target.side === 'blue');
      dot.classList.toggle('red', state.target.side === 'red');
    }
    const sideLabel = t(state.target.side === 'blue' ? 'teams.blueTitle' : 'teams.redTitle');
    if (state.target.is_ban) {
      txt.textContent = t('teams.activeTargetBan', {
        side: sideLabel,
        num: state.target.banIndex + 1,
      });
    } else {
      txt.textContent = t('teams.activeTargetPick', {
        side: sideLabel,
        lane: t(`lanes.${state.target.lane}`),
      });
    }
  }

  function syncPickerToolbarControls() {
    const isPicks = state.view === 'picks';
    const isAllGrid = isPicks && state.roleFilter === 'all';
    document.getElementById('rec-filters-dropdown')?.classList.toggle('hidden', !isPicks || isAllGrid);
    document.getElementById('sort-dropdown')?.classList.toggle('hidden', !isPicks || isAllGrid);
  }

  function renderAllChampionsGrid(listEl) {
    const q = state.searchQuery.trim();
    const poolTiers = state.config?.pool_tiers || {};
    const bonusMode = state.config?.pool_bonus_mode || 'tiered';

    const pickedMap = new Map();
    for (const s of state.draft.blue_picks) {
      if (s.cid) pickedMap.set(s.cid, { side: 'blue', lane: s.lane });
    }
    for (const s of state.draft.red_picks) {
      if (s.cid) pickedMap.set(s.cid, { side: 'red', lane: s.lane });
    }
    const bannedMap = new Map();
    for (const cid of state.draft.blue_bans) {
      if (cid) bannedMap.set(cid, 'blue');
    }
    for (const cid of state.draft.red_bans) {
      if (cid) bannedMap.set(cid, 'red');
    }
    const fearlessSet = new Set(
      state.fearlessEnabled ? state.draft.fearless_used || [] : []
    );

    let champs = [...state.champions];
    if (state.poolOnly) {
      champs = champs.filter((c) => Boolean(poolTiers[String(c.cid)] || poolTiers[c.cid]));
    }
    if (q) {
      champs = champs.filter((c) => matchesChampionQuery(c, q));
    }
    const curLang = window.I18nManager?.getLanguage() || 'ru';
    champs.sort((a, b) =>
      champName(a.cid).localeCompare(champName(b.cid), curLang, { sensitivity: 'base' })
    );

    const hintHtml = `
      <div id="all-grid-hint" class="all-grid-hint">
        <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
          <path d="M5 9l-3 3 3 3"></path>
          <path d="M9 5l3-3 3 3"></path>
          <path d="M15 19l-3 3-3-3"></path>
          <path d="M19 9l3 3-3 3"></path>
          <line x1="2" y1="12" x2="22" y2="12"></line>
          <line x1="12" y1="2" x2="12" y2="22"></line>
        </svg>
        <span>${escapeHtml(t('controls.allGridDragHint'))}</span>
      </div>
    `;

    if (champs.length === 0) {
      listEl.innerHTML = `${hintHtml}<div class="empty-state">${escapeHtml(t('controls.noResults'))}</div>`;
      return;
    }

    const tilesHtml = champs
      .map((c) => {
        const picked = pickedMap.get(c.cid);
        const bannedSide = bannedMap.get(c.cid);
        const isFearless = fearlessSet.has(c.cid);
        const isUsed = Boolean(picked || bannedSide || isFearless);
        const curTier = poolTiers[String(c.cid)] || poolTiers[c.cid];

        let stateClasses = '';
        let overlayHtml = '';
        let statusBadgeHtml = '';
        let tip = '';

        if (bannedSide) {
          stateClasses = 'is-used is-banned';
          overlayHtml = '<span class="ban-slash"></span>';
          tip = t('controls.allGridBannedTip', {
            side: t(bannedSide === 'blue' ? 'teams.blueTitle' : 'teams.redTitle'),
          });
        } else if (picked) {
          stateClasses = `is-used is-picked side-${picked.side}`;
          statusBadgeHtml = `<span class="all-tile-side-dot ${picked.side}"></span>`;
          tip = t('controls.allGridPickedTip', {
            side: t(picked.side === 'blue' ? 'teams.blueTitle' : 'teams.redTitle'),
            lane: t(`lanes.${picked.lane}`),
          });
        } else if (isFearless) {
          stateClasses = 'is-used is-fearless';
          statusBadgeHtml = `<span class="all-tile-fearless-badge">F</span>`;
          tip = t('controls.allGridFearlessTip');
        } else if (curTier) {
          statusBadgeHtml = `<span class="pool-add-badge ${bonusMode === 'equal' ? 'equal' : curTier}">${bonusMode === 'equal' ? '★' : poolTierLetter(curTier)}</span>`;
        }

        const dragAttr = isUsed ? '' : `data-all-drag-cid="${c.cid}"`;
        const tipAttr = tip ? `data-tooltip="${escapeHtml(tip)}"` : '';
        return `
          <div class="all-champ-tile ${stateClasses}" ${dragAttr} ${tipAttr}>
            <div class="all-champ-avatar">
              <img src="${escapeHtml(champIconSrc(c.cid))}" alt="" loading="lazy" draggable="false">
              ${overlayHtml}
            </div>
            <span class="all-champ-name">${escapeHtml(champName(c.cid))}</span>
            ${statusBadgeHtml}
          </div>
        `;
      })
      .join('');

    listEl.innerHTML = `${hintHtml}<div class="all-champ-grid">${tilesHtml}</div>`;
  }

  function renderRecommendations() {
    const listEl = document.getElementById('recommendations-list');
    if (!listEl) return;

    syncPickerToolbarControls();
    if (state.roleFilter === 'all') {
      renderAllChampionsGrid(listEl);
      return;
    }
    if (!state.analysis) return;

    const q = state.searchQuery.trim();
    let items = [...state.analysis.recommendations];

    if (state.poolOnly) {
      items = items.filter((r) => r.in_pool);
    }

    if (state.flexOnly) {
      items = items.filter((r) => Array.isArray(r.flex_lanes) && r.flex_lanes.length >= 2);
    }

    if (q) {
      items = items.filter((r) => {
        const c = state.champByCid.get(r.cid);
        return c ? matchesChampionQuery(c, q) : false;
      });
    }

    if (state.sortBy === 'tier') {
      items.sort(
        (a, b) =>
          tierRankValue(a.tier_label) - tierRankValue(b.tier_label) ||
          b.score - a.score ||
          b.wr - a.wr
      );
    } else if (state.sortBy === 'wr') {
      items.sort((a, b) => b.wr - a.wr);
    } else if (state.sortBy === 'pr') {
      items.sort((a, b) => b.pr - a.pr);
    } else if (state.sortBy === 'impact') {
      items.sort((a, b) => b.win_prob_delta - a.win_prob_delta);
    } else {
      items.sort((a, b) => b.score - a.score);
    }

    if (items.length === 0) {
      listEl.innerHTML = `<div class="empty-state">${escapeHtml(t('controls.noResults'))}</div>`;
      return;
    }

    const bonusMode = state.config?.pool_bonus_mode || 'tiered';
    const siteLabel = buildSiteDisplayName(state.config?.build_site);
    const buildTip = t('teams.openBuildTip', { site: siteLabel });
    const showDetails = Boolean(state.config?.show_detailed_stats);
    const rankLabel = rankDisplayLabel(state.tier);
    const lolalyticsTierTip = t('controls.lolalyticsTierTip', { rank: rankLabel });

    listEl.innerHTML = items
      .slice(0, 120)
      .map((item) => {
        const band = scoreBandClass(item.score);
        let reasonsHtml = '';
        if (showDetails) {
          const sortedReasons = [...(item.reasons || [])].sort(
            (ra, rb) => Math.abs(Number(rb.impact) || 0) - Math.abs(Number(ra.impact) || 0)
          );
          reasonsHtml = sortedReasons
            .map((r) => {
              const impTip = t('reasons.reasonImpactTip', {
                val: formatSigned(Number(r.impact) || 0, ''),
              });
              return `<span class="reason-chip ${r.sentiment}" data-tooltip="${escapeHtml(impTip)}">${escapeHtml(formatReason(r))}</span>`;
            })
            .join('');
        }
        const breakdownTip = `${t('telemetry.factorMeta')} ${formatSigned(item.meta_contrib, '')} · ${t('telemetry.factorLane')} ${formatSigned(item.lane_contrib, '')} · ${t('telemetry.factorCross')} ${formatSigned(item.cross_contrib, '')} · ${t('telemetry.factorSynergy')} ${formatSigned(item.synergy_contrib, '')} · ${t('telemetry.factorComp')} ${formatSigned(item.comp_contrib, '')} · ${t('controls.blindSafeTip', { val: Math.round(item.blind_safety || 50) })}`;
        const starTip = item.in_pool ? t('controls.starRemove') : t('controls.starAdd');
        const poolBadgeHtml = item.pool_tier
          ? bonusMode === 'equal'
            ? `<span class="rec-pool-badge equal">★</span>`
            : `<span class="rec-pool-badge ${item.pool_tier}">★ ${poolTierLetter(item.pool_tier)}</span>`
          : '';
        const flexBadgeHtml =
          Array.isArray(item.flex_lanes) && item.flex_lanes.length >= 2
            ? (() => {
                const lanesTxt = item.flex_lanes.map((l) => t(`lanes.${l}`)).join('/');
                return `<span class="rec-flex-tag" data-tooltip="${escapeHtml(t('controls.flexBadgeTip', { lanes: lanesTxt }))}">${escapeHtml(t('controls.flexBadge', { lanes: lanesTxt }))}</span>`;
              })()
            : '';

        const laneTagHtml =
          state.roleFilter === 'all'
            ? `<span class="rec-lane-tag">${escapeHtml(t(`lanes.${item.lane}`))}</span>`
            : '';

        return `
          <div class="rec-row rec-accent-${band}${showDetails ? '' : ' rec-compact'}" data-pick-cid="${item.cid}">
            <div class="rec-avatar-wrap">
              <img src="${escapeHtml(champIconSrc(item.cid))}" alt="" loading="lazy" draggable="false">
            </div>
            <div class="rec-main">
              <div class="rec-top-line">
                <span class="rec-champ-name">${escapeHtml(champName(item.cid))}</span>
                ${laneTagHtml}
                ${item.tier_label && item.tier_label !== '—' ? `<span class="rec-tier-tag ${tierBadgeClass(item.tier_label)}" data-tooltip="${escapeHtml(lolalyticsTierTip)}">${escapeHtml(item.tier_label)}</span>` : ''}
                ${poolBadgeHtml}
                ${flexBadgeHtml}
                ${item.off_meta ? `<span class="rec-offmeta-tag">${escapeHtml(t('controls.offMetaBadge'))}</span>` : ''}
                ${showDetails ? `<span class="rec-meta-stats">${item.wr.toFixed(1)}% WR · ${item.pr.toFixed(1)}% PR · ${item.games.toLocaleString()} ${escapeHtml(t('controls.gamesShort'))}</span>` : ''}
              </div>
              ${showDetails && reasonsHtml ? `<div class="rec-reasons">${reasonsHtml}</div>` : ''}
            </div>
            <div class="rec-right">
              <button type="button" class="rec-build-btn" data-rec-build-cid="${item.cid}" data-rec-build-lane="${item.lane}" data-tooltip="${escapeHtml(buildTip)}">
                <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                  <path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"></path>
                  <polyline points="15 3 21 3 21 9"></polyline>
                  <line x1="10" y1="14" x2="21" y2="3"></line>
                </svg>
              </button>
              <button type="button" class="rec-star-btn ${item.in_pool ? 'active' : ''}" data-star-cid="${item.cid}" data-tooltip="${escapeHtml(starTip)}">
                <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                  <polygon points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2"></polygon>
                </svg>
              </button>
              <div class="score-pill-box ${band}" data-tooltip="${escapeHtml(breakdownTip)}">
                <div class="score-pill-top">
                  <span class="score-number">${item.score.toFixed(2)}</span>
                </div>
                <span class="score-delta-sub">${formatSigned(item.win_prob_delta, '%')}</span>
              </div>
            </div>
          </div>
        `;
      })
      .join('');
  }

  function renderBanRecommendations() {
    const listEl = document.getElementById('bans-rec-list');
    if (!listEl || !state.analysis) return;

    const q = state.searchQuery.trim().toLowerCase();
    let items = [...state.analysis.ban_recommendations];

    if (state.banRoleFilter && state.banRoleFilter !== 'all') {
      items = items.filter((b) => Array.isArray(b.lanes) && b.lanes.includes(state.banRoleFilter));
    }

    if (q) {
      items = items.filter((b) => {
        const c = state.champByCid.get(b.cid);
        return c ? matchesChampionQuery(c, q) : false;
      });
    }

    if (items.length === 0) {
      listEl.innerHTML = `<div class="empty-state">${escapeHtml(t('controls.noResults'))}</div>`;
      return;
    }

    const showDetails = Boolean(state.config?.show_detailed_stats);

    listEl.innerHTML = items
      .map((item) => {
        const band = scoreBandClass(item.score);
        let reasonsHtml = '';
        if (showDetails) {
          const sortedReasons = [...(item.reasons || [])].sort(
            (ra, rb) => Math.abs(Number(rb.impact) || 0) - Math.abs(Number(ra.impact) || 0)
          );
          reasonsHtml = sortedReasons
            .map((r) => {
              const impTip = t('reasons.reasonImpactTip', {
                val: formatSigned(Number(r.impact) || 0, ''),
              });
              return `<span class="reason-chip ${r.sentiment}" data-tooltip="${escapeHtml(impTip)}">${escapeHtml(formatReason(r))}</span>`;
            })
            .join('');
        }
        const roleLabel =
          state.banRoleFilter !== 'all' ? state.banRoleFilter : item.primary_lane;
        return `
          <div class="rec-row rec-accent-${band}${showDetails ? '' : ' rec-compact'}" data-ban-cid="${item.cid}">
            <div class="rec-avatar-wrap">
              <img src="${escapeHtml(champIconSrc(item.cid))}" alt="" loading="lazy">
            </div>
            <div class="rec-main">
              <div class="rec-top-line">
                <span class="rec-champ-name">${escapeHtml(champName(item.cid))}</span>
                <span class="rec-tier-tag">${escapeHtml(t(`lanes.${roleLabel}`))}</span>
                ${showDetails ? `<span class="rec-meta-stats">${item.wr.toFixed(1)}% WR · ${item.br.toFixed(1)}% BR · PBI ${item.pbi.toFixed(0)}</span>` : ''}
              </div>
              ${showDetails && reasonsHtml ? `<div class="rec-reasons">${reasonsHtml}</div>` : ''}
            </div>
            <div class="rec-right">
              <div class="score-pill-box ${band}">
                <div class="score-pill-top">
                  <span class="score-number">${item.score.toFixed(2)}</span>
                </div>
              </div>
            </div>
          </div>
        `;
      })
      .join('');
  }

  function renderAnalysisTab() {
    const el = document.getElementById('analysis-content');
    const a = state.analysis;
    if (!el || !a) return;

    const b = a.blue_team;
    const r = a.red_team;

    const renderWinConCol = (side, wc, team) => {
      const titleKey = side === 'blue' ? 'teams.blueTitle' : 'teams.redTitle';
      const diffBadge =
        team.difficulty && team.difficulty !== 'none'
          ? `<span class="diff-pill ${team.difficulty}" data-tooltip="${escapeHtml(t('analysis.difficultyLabel'))}">${escapeHtml(t(`analysis.diff_${team.difficulty}`))}</span>`
          : '';
      if (!wc) {
        return `
          <div class="wincon-col ${side}">
            <div class="wincon-head">
              <span class="wincon-side-title"><span class="team-dot ${side}"></span>${escapeHtml(t(titleKey))}</span>
              ${diffBadge}
            </div>
            <p class="wincon-empty">${escapeHtml(t('analysis.winConNeedMore'))}</p>
          </div>
        `;
      }
      const tipsHtml = (wc.tips || [])
        .map((code) => `<li>${escapeHtml(t(`analysis.${code}`))}</li>`)
        .join('');
      return `
        <div class="wincon-col ${side}">
          <div class="wincon-head">
            <span class="wincon-side-title"><span class="team-dot ${side}"></span>${escapeHtml(t(titleKey))}</span>
            <span style="display:inline-flex;align-items:center;gap:4px;">
              ${diffBadge}
              <span class="wincon-window-pill">${escapeHtml(t(`analysis.winWindow_${wc.power_window}`))}</span>
            </span>
          </div>
          <div class="wincon-identity">${escapeHtml(t(`analysis.id_${wc.identity}`))}</div>
          <ul class="wincon-tips">${tipsHtml}</ul>
        </div>
      `;
    };

    const winConHtml = `
      <div class="analysis-card">
        <div class="analysis-card-title">
          <span>${escapeHtml(t('analysis.winConTitle'))}</span>
          <span class="beta-tag">${escapeHtml(t('analysis.betaTag'))}</span>
        </div>
        <div class="wincon-grid">
          ${renderWinConCol('blue', a.blue_win_con, b)}
          ${renderWinConCol('red', a.red_win_con, r)}
        </div>
      </div>
    `;

    const stageShare = (bv, rv) => {
      if (b.picked_count === 0 && r.picked_count === 0) {
        return { blueText: '—', redText: '—', bluePct: 50 };
      }
      const bVal = b.picked_count > 0 ? bv : 50.0;
      const rVal = r.picked_count > 0 ? rv : 50.0;
      const diff = bVal - rVal;
      const rawBlue = 100 / (1 + Math.exp(-0.18 * diff));
      const clamped = Math.max(15, Math.min(85, rawBlue));
      const blueRounded = Math.round(clamped * 10) / 10;
      const redRounded = Math.round((100 - blueRounded) * 10) / 10;
      return {
        blueText: `${blueRounded.toFixed(1)}%`,
        redText: `${redRounded.toFixed(1)}%`,
        bluePct: blueRounded,
      };
    };

    const stEarly = stageShare(b.phase_curve.early, r.phase_curve.early);
    const stMid = stageShare(b.phase_curve.mid, r.phase_curve.mid);
    const stLate = stageShare(b.phase_curve.late, r.phase_curve.late);

    const phaseHtml = `
      <div class="analysis-card">
        <div class="analysis-card-title">${escapeHtml(t('analysis.scalingTitle'))}</div>
        <div class="phase-grid">
          <div class="phase-box">
            <span class="phase-label">${escapeHtml(t('analysis.early'))}</span>
            <div class="phase-vals"><span class="blue">${stEarly.blueText}</span><span class="red">${stEarly.redText}</span></div>
            <div class="phase-mini-bar"><div class="phase-mini-fill" style="width:${stEarly.bluePct}%"></div><div class="phase-mini-midline"></div></div>
          </div>
          <div class="phase-box">
            <span class="phase-label">${escapeHtml(t('analysis.mid'))}</span>
            <div class="phase-vals"><span class="blue">${stMid.blueText}</span><span class="red">${stMid.redText}</span></div>
            <div class="phase-mini-bar"><div class="phase-mini-fill" style="width:${stMid.bluePct}%"></div><div class="phase-mini-midline"></div></div>
          </div>
          <div class="phase-box">
            <span class="phase-label">${escapeHtml(t('analysis.late'))}</span>
            <div class="phase-vals"><span class="blue">${stLate.blueText}</span><span class="red">${stLate.redText}</span></div>
            <div class="phase-mini-bar"><div class="phase-mini-fill" style="width:${stLate.bluePct}%"></div><div class="phase-mini-midline"></div></div>
          </div>
        </div>
      </div>
    `;

    const archDefs = [
      ['frontline', t('analysis.frontline')],
      ['hard_cc', t('analysis.hardCc')],
      ['engage', t('analysis.engage')],
      ['peel', t('analysis.peel')],
      ['dps', t('analysis.dps')],
      ['burst', t('analysis.burst')],
      ['poke', t('analysis.poke')],
      ['waveclear', t('analysis.waveclear')],
      ['sustain', t('analysis.sustain')],
      ['splitpush', t('analysis.splitpush')],
    ];
    const archRowsHtml = archDefs
      .map(([key, label]) => {
        const bv = b.archetypes[key] || 0;
        const rv = r.archetypes[key] || 0;
        const max = Math.max(7, bv, rv);
        return `
          <div class="arch-row">
            <span class="arch-num blue">${bv}</span>
            <div class="arch-bar-track blue"><div class="arch-bar-fill blue" style="width:${Math.min(100, (bv / max) * 100)}%"></div></div>
            <span class="arch-label">${escapeHtml(label)}</span>
            <div class="arch-bar-track"><div class="arch-bar-fill red" style="width:${Math.min(100, (rv / max) * 100)}%"></div></div>
            <span class="arch-num red">${rv}</span>
          </div>
        `;
      })
      .join('');

    const needsList = (team) => {
      if (team.picked_count === 0) {
        return `<span class="reason-chip neutral">${escapeHtml(t('analysis.emptyTeam'))}</span>`;
      }
      const chips = [];
      if (team.picked_count < 5) {
        chips.push(
          `<span class="reason-chip neutral">${escapeHtml(t('analysis.draftInProgress', { n: team.picked_count }))}</span>`
        );
      }
      if (Array.isArray(team.off_role_lanes) && team.off_role_lanes.length > 0) {
        const lanesTxt = team.off_role_lanes.map((l) => t(`lanes.${l}`)).join(', ');
        chips.push(
          `<span class="reason-chip negative">${escapeHtml(t('analysis.offRoleWarn', { lanes: lanesTxt }))}</span>`
        );
      }
      for (const n of team.missing_needs) {
        chips.push(`<span class="reason-chip negative">${escapeHtml(t(`analysis.${n}`))}</span>`);
      }
      if (team.picked_count === 5 && team.missing_needs.length === 0 && (!team.off_role_lanes || team.off_role_lanes.length === 0)) {
        chips.push(`<span class="reason-chip positive">${escapeHtml(t('analysis.allBalanced'))}</span>`);
      } else if (team.picked_count >= 2 && team.picked_count < 5 && team.missing_needs.length === 0 && (!team.off_role_lanes || team.off_role_lanes.length === 0)) {
        chips.push(`<span class="reason-chip positive">${escapeHtml(t('analysis.noIssuesYet'))}</span>`);
      }
      return chips.join('');
    };

    const renderHintsCol = (side, team) => {
      const titleKey = side === 'blue' ? 'teams.blueTitle' : 'teams.redTitle';
      const hints = team.item_hints || [];
      const body =
        hints.length === 0
          ? `<p class="wincon-empty">${escapeHtml(t('analysis.itemHintsEmpty'))}</p>`
          : `<ul class="wincon-tips">${hints.map((h) => `<li>${escapeHtml(t(`analysis.${h}`))}</li>`).join('')}</ul>`;
      return `
        <div class="hints-col">
          <span class="wincon-side-title"><span class="team-dot ${side}"></span>${escapeHtml(t(titleKey))}</span>
          ${body}
        </div>
      `;
    };

    const itemHintsHtml = `
      <div class="analysis-card">
        <div class="analysis-card-title">${escapeHtml(t('analysis.itemHintsTitle'))}</div>
        <div class="hints-grid">
          ${renderHintsCol('blue', b)}
          ${renderHintsCol('red', r)}
        </div>
      </div>
    `;

    const factorItems = [
      { label: t('telemetry.factorMeta'), val: a.factor_meta },
      { label: t('telemetry.factorLane'), val: a.factor_lane },
      { label: t('telemetry.factorCross'), val: a.factor_cross },
      { label: t('telemetry.factorSynergy'), val: a.factor_synergy },
      { label: t('telemetry.factorComp'), val: a.factor_comp },
    ];
    const factorsPillsHtml = factorItems
      .map((it) => {
        const v = Number(it.val) || 0;
        const absStr = Math.abs(v).toFixed(1);
        if (v > 0.25) {
          const tip = t('telemetry.factorAdvTip', {
            side: t('telemetry.blueWin'),
            label: it.label,
            val: absStr,
          });
          return `<span class="factor-pill blue-adv" data-tooltip="${escapeHtml(tip)}"><span class="team-dot blue"></span>${escapeHtml(it.label)} +${absStr}</span>`;
        }
        if (v < -0.25) {
          const tip = t('telemetry.factorAdvTip', {
            side: t('telemetry.redWin'),
            label: it.label,
            val: absStr,
          });
          return `<span class="factor-pill red-adv" data-tooltip="${escapeHtml(tip)}"><span class="team-dot red"></span>${escapeHtml(it.label)} +${absStr}</span>`;
        }
        const tip = t('telemetry.factorEvenTip', { label: it.label });
        return `<span class="factor-pill" data-tooltip="${escapeHtml(tip)}">${escapeHtml(it.label)} 0.0</span>`;
      })
      .join('');

    const archHtml = `
      <div class="analysis-card">
        <div class="analysis-card-title">${escapeHtml(t('analysis.archetypesTitle'))}</div>
        <div class="analysis-factors-block">
          <span class="bans-label">${escapeHtml(t('analysis.factorsTitle'))}</span>
          <div class="winprob-factors analysis-factors-row">${factorsPillsHtml}</div>
        </div>
        ${archRowsHtml}
        <div class="needs-grid">
          <div class="needs-col">
            <span class="bans-label">${escapeHtml(t('teams.blueTitle'))} · ${escapeHtml(t('analysis.needsTitle'))}</span>
            <div class="needs-chips">${needsList(b)}</div>
          </div>
          <div class="needs-col">
            <span class="bans-label">${escapeHtml(t('teams.redTitle'))} · ${escapeHtml(t('analysis.needsTitle'))}</span>
            <div class="needs-chips">${needsList(r)}</div>
          </div>
        </div>
      </div>
    `;

    const siteLabel = buildSiteDisplayName(state.config?.build_site);
    const laneRowsHtml = a.lane_matchups
      .map((lm) => {
        const bTip = t('teams.openBuildTip', { site: siteLabel });
        const rTip = t('teams.openBuildTip', { site: siteLabel });
        const bHtml = lm.blue_cid
          ? `<button type="button" class="lm-champ-link" data-lm-build-cid="${lm.blue_cid}" data-lm-build-lane="${lm.lane}" data-tooltip="${escapeHtml(bTip)}"><img class="lm-icon" src="${escapeHtml(champIconSrc(lm.blue_cid))}" alt="" draggable="false"><span class="lm-name">${escapeHtml(champName(lm.blue_cid))}</span></button>`
          : `<span class="lm-name" style="opacity:.45">—</span>`;
        const rHtml = lm.red_cid
          ? `<button type="button" class="lm-champ-link" data-lm-build-cid="${lm.red_cid}" data-lm-build-lane="${lm.lane}" data-tooltip="${escapeHtml(rTip)}"><span class="lm-name">${escapeHtml(champName(lm.red_cid))}</span><img class="lm-icon" src="${escapeHtml(champIconSrc(lm.red_cid))}" alt="" draggable="false"></button>`
          : `<span class="lm-name" style="opacity:.45">—</span>`;
        let deltaHtml = `<span class="lm-delta" style="opacity:.45">—</span>`;
        if (typeof lm.blue_delta === 'number') {
          const color =
            lm.blue_delta > 0.35
              ? 'hsl(var(--team-blue))'
              : lm.blue_delta < -0.35
                ? 'hsl(var(--team-red))'
                : 'hsl(var(--muted-foreground))';
          deltaHtml = `<span class="lm-delta" style="color:${color}">${formatSigned(lm.blue_delta, '%')}</span>`;
        }
        return `
          <div class="lane-matchup-row">
            <div class="lm-side blue">${bHtml}</div>
            <div class="lm-center">
              <span class="lm-lane">${escapeHtml(t(`lanes.${lm.lane}`))}</span>
              ${deltaHtml}
            </div>
            <div class="lm-side red">${rHtml}</div>
          </div>
        `;
      })
      .join('');

    const matchupsHtml = `
      <div class="analysis-card">
        <div class="analysis-card-title">${escapeHtml(t('analysis.matchupsTitle'))}</div>
        ${laneRowsHtml}
      </div>
    `;

    el.innerHTML = archHtml + phaseHtml + winConHtml + itemHintsHtml + matchupsHtml;
  }

  function renderPoolPickerGridOnly() {
    const gridEl = document.getElementById('pool-picker-grid');
    if (!gridEl || !state.config) return;
    const poolTiers = state.config.pool_tiers || {};
    const bonusMode = state.config.pool_bonus_mode || 'tiered';
    const q = state.poolSearchQuery.trim();

    const filteredChamps = state.champions.filter((c) => {
      if (state.poolLaneFilter !== 'all') {
        const lanes = state.championLanes[String(c.cid)] || state.championLanes[c.cid] || [];
        if (!lanes.includes(state.poolLaneFilter)) return false;
      }
      if (!q) return true;
      return matchesChampionQuery(c, q);
    });

    const curLang = window.I18nManager?.getLanguage() || 'ru';
    filteredChamps.sort((a, b) =>
      champName(a.cid).localeCompare(champName(b.cid), curLang, { sensitivity: 'base' })
    );

    if (filteredChamps.length === 0) {
      gridEl.innerHTML = `<div class="empty-state" style="grid-column:1/-1;padding:18px;">${escapeHtml(t('controls.noResults'))}</div>`;
      return;
    }

    gridEl.innerHTML = filteredChamps
      .map((c) => {
        const curTier = poolTiers[String(c.cid)] || poolTiers[c.cid];
        const tip = curTier
          ? bonusMode === 'equal'
            ? t('pool.inPoolSimple')
            : t('pool.alreadyInTier', { tier: poolTierLetter(curTier) })
          : bonusMode === 'equal'
            ? t('pool.equalTitle')
            : t(`pool.tier_${state.selectedPoolTier}`);
        const badgeHtml = curTier
          ? `<span class="pool-add-badge ${bonusMode === 'equal' ? 'equal' : curTier}">${bonusMode === 'equal' ? '★' : poolTierLetter(curTier)}</span>`
          : '';
        return `
          <button type="button" class="pool-add-tile ${curTier ? 'in-pool' : ''}" data-pool-add-cid="${c.cid}" data-pool-drag-cid="${c.cid}" data-tooltip="${escapeHtml(tip)}">
            <div class="pool-add-avatar"><img src="${escapeHtml(champIconSrc(c.cid))}" alt="" loading="lazy" draggable="false"></div>
            <span class="pool-add-name">${escapeHtml(champName(c.cid))}</span>
            ${badgeHtml}
          </button>
        `;
      })
      .join('');
  }

  function renderPoolTab(resetScroll = false) {
    const el = document.getElementById('pool-content');
    if (!el || !state.config) return;

    const viewPane = document.getElementById('view-pool');
    const prevGrid = document.getElementById('pool-picker-grid');
    const savedViewScroll = resetScroll ? 0 : viewPane?.scrollTop || 0;
    const savedGridScroll = resetScroll ? 0 : prevGrid?.scrollTop || 0;

    const poolTiers = state.config.pool_tiers || {};
    const totalPoolCount = Object.keys(poolTiers).length;
    const bonusOn = Boolean(state.config.pool_comfort_bonus);
    const bonusMode = state.config.pool_bonus_mode || 'tiered';

    const renderPoolChip = (cid) => `
      <div class="pool-chip-tile" data-pool-drag-cid="${cid}" data-tooltip="${escapeHtml(champName(cid))}">
        <div class="pool-chip-avatar"><img src="${escapeHtml(champIconSrc(cid))}" alt=""></div>
        <span class="pool-chip-name">${escapeHtml(champName(cid))}</span>
        <button type="button" class="pool-chip-remove" data-pool-remove-cid="${cid}" data-tooltip="${escapeHtml(t('pool.removeFromPool'))}">
          <svg width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round"><line x1="18" y1="6" x2="6" y2="18"></line><line x1="6" y1="6" x2="18" y2="18"></line></svg>
        </button>
      </div>
    `;

    const controlsHtml = `
      <div class="pool-controls-card">
        <div class="pool-toggle-wrap">
          <label class="toggle-switch">
            <input type="checkbox" id="pool-tab-bonus-toggle" ${bonusOn ? 'checked' : ''}>
            <span class="toggle-slider"></span>
          </label>
          <div class="setting-info">
            <div class="setting-label">${escapeHtml(t('pool.bonusToggle'))}</div>
            <div class="setting-subtext">${escapeHtml(t('pool.bonusToggleSub'))}</div>
          </div>
        </div>
        <div class="pool-controls-right">
          <div class="pool-mode-seg" role="group">
            <button type="button" class="pool-mode-btn ${bonusMode === 'tiered' ? 'active' : ''}" data-pool-mode="tiered">${escapeHtml(t('pool.modeTiered'))}</button>
            <button type="button" class="pool-mode-btn ${bonusMode === 'equal' ? 'active' : ''}" data-pool-mode="equal">${escapeHtml(t('pool.modeEqual'))}</button>
          </div>
          ${totalPoolCount > 0 ? `<button type="button" id="btn-clear-pool" class="pool-clear-btn">${escapeHtml(t('pool.clearPool'))}</button>` : ''}
        </div>
      </div>
    `;

    let poolBoardHtml = '';
    if (bonusMode === 'equal') {
      const allPoolCids = Object.keys(poolTiers)
        .map((cidStr) => Number(cidStr))
        .sort((a, b) => champName(a).localeCompare(champName(b)));

      const equalChips =
        allPoolCids.length === 0
          ? `<span class="pool-empty-hint">${escapeHtml(t('pool.equalEmpty'))}</span>`
          : allPoolCids.map(renderPoolChip).join('');

      poolBoardHtml = `
        <div class="pool-equal-box" data-pool-drop-equal="true">
          <div class="pool-equal-header">
            <span>${escapeHtml(t('pool.equalTitle'))}</span>
            <span class="tab-count-badge">${allPoolCids.length}</span>
          </div>
          <div class="pool-equal-items">${equalChips}</div>
        </div>
      `;
    } else {
      const tierRowsHtml = POOL_TIER_ORDER.map(({ id, letter }) => {
        const cids = Object.entries(poolTiers)
          .filter(([, tierVal]) => tierVal === id)
          .map(([cidStr]) => Number(cidStr))
          .sort((a, b) => champName(a).localeCompare(champName(b)));

        const chipsHtml =
          cids.length === 0
            ? `<span class="pool-empty-hint">${escapeHtml(t('pool.emptyTier'))}</span>`
            : cids.map(renderPoolChip).join('');

        const isSelected = state.selectedPoolTier === id;
        return `
          <div class="pool-tier-row pool-tier-${id} ${isSelected ? 'selected-tier' : ''}" data-pool-drop-tier="${id}">
            <div class="pool-tier-label" data-select-pool-tier="${id}">
              <div class="pool-tier-head">
                <span class="pool-tier-letter">${letter}</span>
                <span class="pool-tier-name">${escapeHtml(t(`pool.tier_${id}`))}</span>
              </div>
              <div class="pool-tier-meta">
                <span class="pool-tier-sub">${escapeHtml(t(`pool.tier_${id}_sub`))}</span>
                <span class="pool-tier-count">${cids.length}</span>
              </div>
            </div>
            <div class="pool-tier-items">${chipsHtml}</div>
          </div>
        `;
      }).join('');

      poolBoardHtml = `<div class="pool-tier-rows">${tierRowsHtml}</div>`;
    }

    const pickerHeaderHtml =
      bonusMode === 'equal'
        ? escapeHtml(t('pool.addHeaderEqual'))
        : `${escapeHtml(t('pool.addHeader'))} <strong>${escapeHtml(
            `${poolTierLetter(state.selectedPoolTier)} · ${t(`pool.tier_${state.selectedPoolTier}`)}`
          )}</strong>`;

    const laneChips = ['all', 'top', 'jungle', 'middle', 'bottom', 'support']
      .map(
        (lane) =>
          `<button type="button" class="role-chip ${state.poolLaneFilter === lane ? 'active' : ''}" data-pool-lane="${lane}">${escapeHtml(t(`lanes.${lane}`))}</button>`
      )
      .join('');

    el.innerHTML = `
      ${controlsHtml}
      ${poolBoardHtml}
      <div class="pool-picker-card">
        <div class="pool-picker-head">
          <span class="pool-picker-title">${pickerHeaderHtml}</span>
          <div class="pool-picker-controls">
            <div class="role-filter-group">${laneChips}</div>
            <div class="search-wrap" style="min-width:170px;max-width:210px;" data-tooltip="${escapeHtml(t('controls.quickSearch'))}" data-tooltip-hotkey="Ctrl + F">
              <svg class="search-icon" width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><circle cx="11" cy="11" r="8"></circle><line x1="21" y1="21" x2="16.65" y2="16.65"></line></svg>
              <input id="pool-champ-search" type="text" class="search-input" value="${escapeHtml(state.poolSearchQuery)}" placeholder="${escapeHtml(t('pool.searchPlaceholder'))}" autocomplete="off" spellcheck="false">
              <button id="btn-clear-pool-search" type="button" class="search-clear-btn ${state.poolSearchQuery ? '' : 'hidden'}" data-tooltip="${escapeHtml(t('controls.clearSearch'))}" data-tooltip-hotkey="Esc" aria-label="${escapeHtml(t('controls.clearSearch'))}">
                <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><line x1="18" y1="6" x2="6" y2="18"></line><line x1="6" y1="6" x2="18" y2="18"></line></svg>
              </button>
            </div>
          </div>
        </div>
        <div id="pool-picker-grid" class="pool-picker-grid"></div>
      </div>
    `;

    renderPoolPickerGridOnly();

    const newGrid = document.getElementById('pool-picker-grid');
    if (viewPane) viewPane.scrollTop = savedViewScroll;
    if (newGrid) newGrid.scrollTop = savedGridScroll;

    const searchEl = document.getElementById('pool-champ-search');
    const clearBtn = document.getElementById('btn-clear-pool-search');
    searchEl?.addEventListener('input', (e) => {
      state.poolSearchQuery = e.target.value;
      clearBtn?.classList.toggle('hidden', state.poolSearchQuery.length === 0);
      renderPoolPickerGridOnly();
    });
    clearBtn?.addEventListener('click', () => {
      state.poolSearchQuery = '';
      if (searchEl) searchEl.value = '';
      clearBtn.classList.add('hidden');
      renderPoolPickerGridOnly();
    });
  }

  async function updatePoolChampionTier(cid, tierOrNull) {
    try {
      const updated = await invoke('set_pool_champion_tier', { cid, tier: tierOrNull });
      if (state.config) {
        state.config.pool_tiers = updated;
        state.config.champion_pool = Object.keys(updated).map(Number);
      }
      updatePoolTabBadge();
      renderPoolTab();
      await triggerAnalysis();
    } catch (_) {}
  }

  function syncRoleChips() {
    document.querySelectorAll('#role-filter-group .role-chip').forEach((btn) => {
      btn.classList.toggle('active', btn.getAttribute('data-lane') === state.roleFilter);
    });
  }

  async function syncMaximizeState() {
    const btnMax = document.getElementById('btn-win-max');
    if (!btnMax || !invoke) return;
    try {
      const isMax = await invoke('is_window_maximized');
      const iconMax = btnMax.querySelector('.icon-maximize');
      const iconRestore = btnMax.querySelector('.icon-restore');
      const label = t(isMax ? 'titlebar.restore' : 'titlebar.maximize');
      iconMax?.classList.toggle('hidden', isMax);
      iconRestore?.classList.toggle('hidden', !isMax);
      btnMax.setAttribute('data-tooltip', label);
      btnMax.setAttribute('aria-label', label);
      document.body.classList.toggle('is-maximized', isMax);
    } catch (_) {}
  }

  function bindEvents() {
    document.getElementById('btn-win-min')?.addEventListener('click', () => invoke?.('window_minimize'));
    document.getElementById('btn-win-max')?.addEventListener('click', async () => {
      await invoke?.('window_toggle_maximize');
      await syncMaximizeState();
    });
    document.getElementById('btn-win-close')?.addEventListener('click', () => invoke?.('window_close'));

    const titlebar = document.getElementById('app-titlebar');
    titlebar?.addEventListener('mousedown', (e) => {
      if (e.button !== 0 || e.detail > 1) return;
      if (e.target.closest('.no-drag, button, input, a')) return;
      invoke?.('window_start_dragging');
    });
    titlebar?.addEventListener('dblclick', async (e) => {
      if (e.target.closest('.no-drag, button, input, a')) return;
      await invoke?.('window_toggle_maximize');
      await syncMaximizeState();
    });
    window.addEventListener('resize', () => {
      syncMaximizeState();
    });

    document.querySelectorAll('.rank-seg-btn').forEach((btn) => {
      btn.addEventListener('click', () => {
        const rank = btn.getAttribute('data-rank');
        if (!rank || rank === state.tier) return;
        state.tier = rank;
        document.querySelectorAll('.rank-seg-btn').forEach((b) =>
          b.classList.toggle('active', b.getAttribute('data-rank') === rank)
        );
        triggerAnalysis();
      });
    });

    document.getElementById('btn-undo')?.addEventListener('click', undoDraft);

    document.getElementById('btn-swap-sides')?.addEventListener('click', () => {
      pushHistory();
      const tmpPicks = state.draft.blue_picks;
      state.draft.blue_picks = state.draft.red_picks;
      state.draft.red_picks = tmpPicks;
      const tmpBans = state.draft.blue_bans;
      state.draft.blue_bans = state.draft.red_bans;
      state.draft.red_bans = tmpBans;
      renderTeams();
      triggerAnalysis();
      showToast(t('toasts.sidesSwapped'));
    });

    document.getElementById('btn-reset-draft')?.addEventListener('click', () => {
      pushHistory();
      const preservedFearless = state.fearlessEnabled ? [...(state.draft.fearless_used || [])] : [];
      state.draft = createEmptyDraft(preservedFearless);
      state.target = { side: 'blue', lane: 'top', is_ban: false, banIndex: 0 };
      state.roleFilter = 'top';
      syncRoleChips();
      renderTeams();
      triggerAnalysis();
      showToast(t('toasts.draftReset'));
    });

    document.querySelectorAll('[data-draft-mode]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const mode = btn.getAttribute('data-draft-mode');
        const nextFearless = mode === 'fearless';
        if (nextFearless === state.fearlessEnabled) return;
        state.fearlessEnabled = nextFearless;
        if (state.config) {
          state.config.fearless_mode = nextFearless;
          invoke?.('save_app_config', { config: state.config });
        }
        renderFearlessBar();
        triggerAnalysis();
      });
    });

    document.querySelectorAll('[data-switch-side]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const side = btn.getAttribute('data-switch-side');
        if (!side || side === state.target.side) return;
        state.target.side = side;
        renderTeams();
        renderActiveTargetPill();
        triggerAnalysis();
      });
    });

    document.getElementById('btn-fearless-lock-game')?.addEventListener('click', () => {
      const picked = [
        ...state.draft.blue_picks.map((s) => s.cid),
        ...state.draft.red_picks.map((s) => s.cid),
      ].filter((cid) => typeof cid === 'number');
      if (picked.length === 0) {
        showToast(t('fearless.needPicksToast'));
        return;
      }
      pushHistory();
      const existing = new Set(state.draft.fearless_used || []);
      let added = 0;
      for (const cid of picked) {
        if (!existing.has(cid)) {
          existing.add(cid);
          added += 1;
        }
      }
      const lockedGameNum = state.fearlessGame;
      state.fearlessGame += 1;
      state.draft = createEmptyDraft(Array.from(existing));
      state.target = { side: 'blue', lane: 'top', is_ban: false, banIndex: 0 };
      state.roleFilter = 'top';
      syncRoleChips();
      renderFearlessBar();
      renderTeams();
      triggerAnalysis();
      showToast(t('fearless.lockedToast', { n: lockedGameNum, added }));
    });

    document.getElementById('btn-fearless-reset')?.addEventListener('click', () => {
      if ((state.draft.fearless_used || []).length === 0 && state.fearlessGame === 1) return;
      pushHistory();
      state.draft.fearless_used = [];
      state.fearlessGame = 1;
      renderFearlessBar();
      triggerAnalysis();
      showToast(t('fearless.seriesResetToast'));
    });

    document.getElementById('fearless-used-strip')?.addEventListener('click', (e) => {
      const chip = e.target.closest('[data-fearless-remove-cid]');
      if (!chip) return;
      const cid = Number(chip.getAttribute('data-fearless-remove-cid'));
      pushHistory();
      state.draft.fearless_used = (state.draft.fearless_used || []).filter((id) => id !== cid);
      renderFearlessBar();
      triggerAnalysis();
    });

    document.getElementById('btn-close-loader')?.addEventListener('click', () => {
      if (state.bootstrapped) {
        document.getElementById('startup-loader')?.classList.add('hidden');
      }
    });
    document.getElementById('startup-loader')?.addEventListener('mousedown', (e) => {
      if (e.button === 0 && e.target === e.currentTarget && state.bootstrapped) {
        e.currentTarget.classList.add('hidden');
      }
    });
    document.getElementById('btn-loader-retry')?.addEventListener('click', () => runBootstrap(state.bootstrapped));
    document.getElementById('btn-loader-offline')?.addEventListener('click', async () => {
      try {
        const payload = await invoke('bootstrap_offline_fallback');
        applyBootstrapPayload(payload);
        document.getElementById('startup-loader').classList.add('hidden');
        document.getElementById('app-workspace').classList.remove('hidden');
        state.bootstrapped = true;
        await triggerAnalysis();
      } catch (err) {
        document.getElementById('loader-error-msg').textContent = String(err);
      }
    });

    const ghostEl = document.getElementById('drag-ghost');
    let lastHoverTarget = null;

    function clearDragVisuals() {
      document.body.classList.remove('is-dragging');
      ghostEl?.classList.add('hidden');
      document
        .querySelectorAll('.pick-slot.dragging, .pick-slot.drag-over, .ban-slot.drag-over, .pool-tier-row.drag-over, .pool-equal-box.drag-over')
        .forEach((el) => el.classList.remove('dragging', 'drag-over'));
      lastHoverTarget = null;
    }

    document.addEventListener('dragstart', (e) => e.preventDefault(), true);

    document.addEventListener('pointerdown', (e) => {
      if (e.button !== 0) return;
      if (
        e.target.closest(
          '.pick-clear-btn, .pick-build-btn, .pool-chip-remove, .rec-star-btn, .rec-build-btn, input, .app-titlebar'
        )
      ) {
        return;
      }

      const pickSlot = e.target.closest('.pick-slot.has-champ');
      if (pickSlot) {
        const cid = Number(pickSlot.getAttribute('data-cid'));
        if (cid) {
          e.preventDefault();
          state.pointerDrag = {
            type: 'pick',
            cid,
            side: pickSlot.getAttribute('data-side'),
            lane: pickSlot.getAttribute('data-lane'),
            sourceEl: pickSlot,
            startX: e.clientX,
            startY: e.clientY,
            active: false,
          };
          return;
        }
      }

      const recRow = e.target.closest('.rec-row[data-pick-cid], .rec-row[data-ban-cid], .all-champ-tile[data-all-drag-cid]');
      if (recRow) {
        const cid = Number(
          recRow.getAttribute('data-pick-cid') ||
            recRow.getAttribute('data-ban-cid') ||
            recRow.getAttribute('data-all-drag-cid')
        );
        if (cid) {
          e.preventDefault();
          state.pointerDrag = {
            type: 'rec',
            cid,
            sourceEl: recRow,
            startX: e.clientX,
            startY: e.clientY,
            active: false,
          };
          return;
        }
      }

      const poolItem = e.target.closest('[data-pool-drag-cid]');
      if (poolItem) {
        const cid = Number(poolItem.getAttribute('data-pool-drag-cid'));
        if (cid) {
          e.preventDefault();
          state.pointerDrag = {
            type: 'pool',
            cid,
            sourceEl: poolItem,
            startX: e.clientX,
            startY: e.clientY,
            active: false,
          };
        }
      }
    });

    document.addEventListener('pointermove', (e) => {
      const drag = state.pointerDrag;
      if (!drag) return;

      if (!drag.active) {
        const dist = Math.hypot(e.clientX - drag.startX, e.clientY - drag.startY);
        if (dist < 6) return;
        drag.active = true;
        hideTooltip();
        document.body.classList.add('is-dragging');
        if (drag.type === 'pick') drag.sourceEl?.classList.add('dragging');
        if (ghostEl) {
          ghostEl.innerHTML = `<img src="${escapeHtml(champIconSrc(drag.cid))}" alt=""><span>${escapeHtml(champName(drag.cid))}</span>`;
          ghostEl.classList.remove('hidden');
        }
      }

      if (ghostEl) {
        ghostEl.style.left = `${Math.round(e.clientX)}px`;
        ghostEl.style.top = `${Math.round(e.clientY)}px`;
      }

      const under = document.elementFromPoint(e.clientX, e.clientY);
      let dropTarget = null;
      let isRemoveDrop = false;
      if (drag.type === 'pick') {
        dropTarget = under?.closest?.('.pick-slot') || null;
        if (!dropTarget) {
          const centerPanel = under?.closest?.('.center-panel') || null;
          if (centerPanel) {
            dropTarget = centerPanel;
            isRemoveDrop = true;
          }
        }
      } else if (drag.type === 'rec') {
        dropTarget = under?.closest?.('.pick-slot, .ban-slot') || null;
      } else if (drag.type === 'pool') {
        dropTarget =
          under?.closest?.('[data-pool-drop-tier], [data-pool-drop-equal]') || null;
      }

      if (lastHoverTarget !== dropTarget) {
        lastHoverTarget?.classList.remove('drag-over', 'drag-remove-over');
        if (dropTarget) {
          dropTarget.classList.add(isRemoveDrop ? 'drag-remove-over' : 'drag-over');
        }
        lastHoverTarget = dropTarget;
      }
    });

    document.addEventListener('pointerup', (e) => {
      const drag = state.pointerDrag;
      if (!drag) return;
      state.pointerDrag = null;

      if (!drag.active) return;

      state.suppressClickUntil = Date.now() + 140;
      const under = document.elementFromPoint(e.clientX, e.clientY);
      document.querySelectorAll('.drag-remove-over').forEach((el) => el.classList.remove('drag-remove-over'));
      clearDragVisuals();

      if (drag.type === 'pick') {
        const dst = under?.closest?.('.pick-slot');
        if (dst) {
          swapOrMovePickSlot(
            drag.side,
            drag.lane,
            dst.getAttribute('data-side'),
            dst.getAttribute('data-lane')
          );
        } else if (under?.closest?.('.center-panel')) {
          clearPickSlot(drag.side, drag.lane);
        }
      } else if (drag.type === 'rec') {
        const dstPick = under?.closest?.('.pick-slot');
        if (dstPick) {
          placeChampionInPickSlot(
            drag.cid,
            dstPick.getAttribute('data-side'),
            dstPick.getAttribute('data-lane')
          );
          return;
        }
        const dstBan = under?.closest?.('.ban-slot');
        if (dstBan) {
          placeChampionInBanSlot(
            drag.cid,
            dstBan.getAttribute('data-side'),
            Number(dstBan.getAttribute('data-ban-idx'))
          );
        }
      } else if (drag.type === 'pool') {
        const tierRow = under?.closest?.('[data-pool-drop-tier]');
        if (tierRow) {
          const targetTier = tierRow.getAttribute('data-pool-drop-tier');
          if (targetTier) updatePoolChampionTier(drag.cid, targetTier);
          return;
        }
        const equalBox = under?.closest?.('[data-pool-drop-equal]');
        if (equalBox) {
          updatePoolChampionTier(drag.cid, 'core');
        }
      }
    });

    document.addEventListener('pointercancel', () => {
      if (state.pointerDrag) {
        state.pointerDrag = null;
        document.querySelectorAll('.drag-remove-over').forEach((el) => el.classList.remove('drag-remove-over'));
        clearDragVisuals();
      }
    });

    const draftGrid = document.querySelector('.draft-grid');
    draftGrid?.addEventListener('click', (e) => {
      if (Date.now() < state.suppressClickUntil) return;
      const buildBtn = e.target.closest('.pick-build-btn');
      if (buildBtn) {
        e.stopPropagation();
        const cid = Number(buildBtn.getAttribute('data-build-cid'));
        const lane = buildBtn.getAttribute('data-build-lane');
        openChampionBuild(cid, lane);
        return;
      }

      const clearBtn = e.target.closest('.pick-clear-btn');
      if (clearBtn) {
        e.stopPropagation();
        clearPickSlot(
          clearBtn.getAttribute('data-clear-side'),
          clearBtn.getAttribute('data-clear-lane')
        );
        return;
      }

      const banBtn = e.target.closest('.ban-slot');
      if (banBtn) {
        const side = banBtn.getAttribute('data-side');
        const idx = Number(banBtn.getAttribute('data-ban-idx'));
        const bans = side === 'blue' ? state.draft.blue_bans : state.draft.red_bans;
        if (bans[idx] !== null) {
          clearBanSlot(side, idx);
        } else {
          state.target = { side, lane: state.target.lane, is_ban: true, banIndex: idx };
          switchCenterView('bans');
          renderTeams();
          renderActiveTargetPill();
          triggerAnalysis();
        }
        return;
      }

      const pickSlot = e.target.closest('.pick-slot');
      if (pickSlot) {
        const side = pickSlot.getAttribute('data-side');
        const lane = pickSlot.getAttribute('data-lane');
        state.target = { side, lane, is_ban: false, banIndex: 0 };
        state.roleFilter = lane;
        syncRoleChips();
        if (state.view === 'bans') switchCenterView('picks');
        renderTeams();
        renderActiveTargetPill();
        triggerAnalysis();
      }
    });

    document.querySelectorAll('.view-tab-btn').forEach((btn) => {
      btn.addEventListener('click', () => {
        const v = btn.getAttribute('data-view');
        switchCenterView(v);
        if (v === 'bans') {
          state.target.is_ban = true;
        } else if (v === 'picks') {
          state.target.is_ban = false;
        }
        renderTeams();
        renderActiveTargetPill();
        triggerAnalysis();
      });
    });

    const searchInput = document.getElementById('champ-search');
    const clearSearchBtn = document.getElementById('btn-clear-search');
    searchInput?.addEventListener('input', () => {
      state.searchQuery = searchInput.value;
      clearSearchBtn.classList.toggle('hidden', state.searchQuery.length === 0);
      renderRecommendations();
      renderBanRecommendations();
    });
    searchInput?.addEventListener('keydown', (e) => {
      if ((e.code === 'Enter' || e.code === 'NumpadEnter' || e.key === 'Enter') && state.searchQuery.trim()) {
        const firstRow =
          state.view === 'bans'
            ? document.querySelector('#bans-rec-list .rec-row[data-ban-cid]')
            : document.querySelector('#recommendations-list .rec-row[data-pick-cid]');
        if (firstRow) {
          e.preventDefault();
          const cid = Number(
            firstRow.getAttribute('data-pick-cid') || firstRow.getAttribute('data-ban-cid')
          );
          if (cid) {
            if (state.view === 'bans') state.target.is_ban = true;
            selectChampionIntoTarget(cid);
          }
        }
      }
    });
    clearSearchBtn?.addEventListener('click', () => {
      state.searchQuery = '';
      searchInput.value = '';
      clearSearchBtn.classList.add('hidden');
      renderRecommendations();
      renderBanRecommendations();
    });

    document.querySelectorAll('#role-filter-group .role-chip').forEach((btn) => {
      btn.addEventListener('click', () => {
        const lane = btn.getAttribute('data-lane');
        if (!lane) return;
        state.roleFilter = lane;
        syncRoleChips();
        if (lane === 'all') {
          renderRecommendations();
          return;
        }
        if (!state.target.is_ban) {
          state.target.lane = lane;
          renderTeams();
          renderActiveTargetPill();
        }
        triggerAnalysis();
      });
    });

    document.querySelectorAll('#ban-role-filter-group .role-chip').forEach((btn) => {
      btn.addEventListener('click', () => {
        const lane = btn.getAttribute('data-ban-lane');
        if (!lane) return;
        state.banRoleFilter = lane;
        document.querySelectorAll('#ban-role-filter-group .role-chip').forEach((b) =>
          b.classList.toggle('active', b.getAttribute('data-ban-lane') === lane)
        );
        if (state.config) {
          state.config.ban_role_filter = lane;
          invoke?.('save_app_config', { config: state.config });
        }
        renderBanRecommendations();
      });
    });

    document.getElementById('btn-pool-filter')?.addEventListener('click', (e) => {
      state.poolOnly = !state.poolOnly;
      e.currentTarget.classList.toggle('active', state.poolOnly);
      if (state.config) {
        state.config.pool_only = state.poolOnly;
        invoke?.('save_app_config', { config: state.config });
      }
      renderRecommendations();
    });

    bindDropdown('rec-filters-dropdown', null, true);

    document.getElementById('filter-toggle-pick-order')?.addEventListener('change', async (e) => {
      if (!state.config) return;
      state.config.consider_pick_order = e.target.checked;
      const settingsEl = document.getElementById('toggle-pick-order');
      if (settingsEl) settingsEl.checked = e.target.checked;
      updateRecFiltersBadge();
      await invoke?.('save_app_config', { config: state.config });
      triggerAnalysis();
    });

    document.getElementById('filter-toggle-flex-only')?.addEventListener('change', async (e) => {
      state.flexOnly = e.target.checked;
      if (state.config) {
        state.config.flex_only = state.flexOnly;
        await invoke?.('save_app_config', { config: state.config });
      }
      updateRecFiltersBadge();
      renderRecommendations();
    });

    document.getElementById('filter-toggle-off-meta')?.addEventListener('change', async (e) => {
      if (!state.config) return;
      state.config.show_off_meta = e.target.checked;
      const settingsEl = document.getElementById('toggle-off-meta');
      if (settingsEl) settingsEl.checked = e.target.checked;
      updateRecFiltersBadge();
      await invoke?.('save_app_config', { config: state.config });
      triggerAnalysis();
    });

    document.getElementById('filter-toggle-detailed-stats')?.addEventListener('change', async (e) => {
      if (!state.config) return;
      state.config.show_detailed_stats = e.target.checked;
      const settingsEl = document.getElementById('toggle-detailed-stats');
      if (settingsEl) settingsEl.checked = e.target.checked;
      await invoke?.('save_app_config', { config: state.config });
      renderRecommendations();
      renderBanRecommendations();
    });

    bindDropdown('sort-dropdown', (val) => {
      state.sortBy = val || 'score';
      updateSortTriggerTooltip();
      if (state.config) {
        state.config.sort_by = state.sortBy;
        invoke?.('save_app_config', { config: state.config });
      }
      renderRecommendations();
    });

    const recList = document.getElementById('recommendations-list');
    recList?.addEventListener('click', async (e) => {
      if (Date.now() < state.suppressClickUntil) return;
      const recBuildBtn = e.target.closest('.rec-build-btn');
      if (recBuildBtn) {
        e.stopPropagation();
        const cid = Number(recBuildBtn.getAttribute('data-rec-build-cid'));
        const lane = recBuildBtn.getAttribute('data-rec-build-lane') || state.target.lane;
        openChampionBuild(cid, lane);
        return;
      }
      const starBtn = e.target.closest('.rec-star-btn');
      if (starBtn) {
        e.stopPropagation();
        const cid = Number(starBtn.getAttribute('data-star-cid'));
        try {
          const updatedTiers = await invoke('toggle_pool_champion', { cid });
          if (state.config) {
            state.config.pool_tiers = updatedTiers;
            state.config.champion_pool = Object.keys(updatedTiers).map(Number);
          }
          updatePoolTabBadge();
          await triggerAnalysis();
        } catch (_) {}
        return;
      }
      const allTile = e.target.closest('.all-champ-tile[data-all-drag-cid]');
      if (allTile) {
        const hintEl = document.getElementById('all-grid-hint');
        if (hintEl) {
          hintEl.classList.remove('pulse');
          void hintEl.offsetWidth;
          hintEl.classList.add('pulse');
        }
        return;
      }
      const row = e.target.closest('.rec-row');
      if (row) {
        selectChampionIntoTarget(Number(row.getAttribute('data-pick-cid')));
      }
    });

    document.getElementById('analysis-content')?.addEventListener('click', (e) => {
      const linkBtn = e.target.closest('.lm-champ-link');
      if (!linkBtn) return;
      const cid = Number(linkBtn.getAttribute('data-lm-build-cid'));
      const lane = linkBtn.getAttribute('data-lm-build-lane');
      if (cid && lane) openChampionBuild(cid, lane);
    });

    document.getElementById('bans-rec-list')?.addEventListener('click', (e) => {
      if (Date.now() < state.suppressClickUntil) return;
      const row = e.target.closest('.rec-row');
      if (!row) return;
      state.target.is_ban = true;
      selectChampionIntoTarget(Number(row.getAttribute('data-ban-cid')));
    });

    const poolContainer = document.getElementById('pool-content');
    poolContainer?.addEventListener('change', async (e) => {
      if (e.target.id === 'pool-tab-bonus-toggle' && state.config) {
        state.config.pool_comfort_bonus = e.target.checked;
        const settingsToggle = document.getElementById('toggle-pool-bonus');
        if (settingsToggle) settingsToggle.checked = e.target.checked;
        await invoke?.('save_app_config', { config: state.config });
        triggerAnalysis();
      }
    });

    poolContainer?.addEventListener('click', async (e) => {
      if (Date.now() < state.suppressClickUntil) return;

      const modeBtn = e.target.closest('[data-pool-mode]');
      if (modeBtn && state.config) {
        const mode = modeBtn.getAttribute('data-pool-mode');
        if (mode && mode !== state.config.pool_bonus_mode) {
          state.config.pool_bonus_mode = mode;
          await invoke?.('save_app_config', { config: state.config });
          renderPoolTab();
          triggerAnalysis();
        }
        return;
      }

      if (e.target.closest('#btn-clear-pool') && state.config) {
        state.config.pool_tiers = {};
        state.config.champion_pool = [];
        await invoke?.('save_app_config', { config: state.config });
        updatePoolTabBadge();
        renderPoolTab();
        triggerAnalysis();
        showToast(t('pool.poolCleared'));
        return;
      }

      const poolLaneBtn = e.target.closest('[data-pool-lane]');
      if (poolLaneBtn) {
        state.poolLaneFilter = poolLaneBtn.getAttribute('data-pool-lane') || 'all';
        poolContainer.querySelectorAll('[data-pool-lane]').forEach((b) =>
          b.classList.toggle('active', b.getAttribute('data-pool-lane') === state.poolLaneFilter)
        );
        if (state.config) {
          state.config.pool_lane_filter = state.poolLaneFilter;
          invoke?.('save_app_config', { config: state.config });
        }
        renderPoolPickerGridOnly();
        return;
      }

      const removeBtn = e.target.closest('[data-pool-remove-cid]');
      if (removeBtn) {
        e.stopPropagation();
        updatePoolChampionTier(Number(removeBtn.getAttribute('data-pool-remove-cid')), null);
        return;
      }

      const tierSelect = e.target.closest('[data-select-pool-tier]');
      if (tierSelect) {
        state.selectedPoolTier = tierSelect.getAttribute('data-select-pool-tier');
        renderPoolTab();
        return;
      }

      const addTile = e.target.closest('[data-pool-add-cid]');
      if (addTile) {
        const cid = Number(addTile.getAttribute('data-pool-add-cid'));
        const curTier = state.config?.pool_tiers?.[String(cid)] || state.config?.pool_tiers?.[cid];
        const bonusMode = state.config?.pool_bonus_mode || 'tiered';
        if (bonusMode === 'equal') {
          updatePoolChampionTier(cid, curTier ? null : 'core');
        } else if (curTier === state.selectedPoolTier) {
          updatePoolChampionTier(cid, null);
        } else {
          updatePoolChampionTier(cid, state.selectedPoolTier);
        }
      }
    });

    document.getElementById('btn-settings')?.addEventListener('click', () => {
      updateSettingsCacheText();
      openModal('modal-settings');
    });
    document.getElementById('btn-close-settings')?.addEventListener('click', () => closeModal('modal-settings'));
    document.getElementById('modal-settings')?.addEventListener('mousedown', (e) => {
      if (e.button === 0 && e.target.id === 'modal-settings') closeModal('modal-settings');
    });

    document.querySelectorAll('.settings-tab-btn').forEach((btn) => {
      btn.addEventListener('click', () => {
        const tabId = btn.getAttribute('data-tab');
        document.querySelectorAll('.settings-tab-btn').forEach((b) =>
          b.classList.toggle('active', b === btn)
        );
        document.querySelectorAll('#modal-settings .tab-pane').forEach((p) =>
          p.classList.toggle('active', p.id === tabId)
        );
      });
    });

    document.querySelectorAll('#lang-switcher [data-lang-val]').forEach((btn) => {
      btn.addEventListener('click', async () => {
        const lang = btn.getAttribute('data-lang-val');
        if (!lang || !state.config) return;
        state.config.language = lang;
        window.I18nManager.setLanguage(lang, true);
        applyConfigToSettingsUI(state.config);
        renderAll();
        syncMaximizeState();
        await invoke?.('save_app_config', { config: state.config });
      });
    });

    bindDropdown('theme-preset-dropdown', async (val) => {
      if (!val || !state.config) return;
      state.config.theme = val;
      window.ThemeManager.setTheme(val, true);
      applyConfigToSettingsUI(state.config);
      await invoke?.('save_app_config', { config: state.config });
    });

    document.querySelectorAll('#theme-mode-switcher [data-mode-val]').forEach((btn) => {
      btn.addEventListener('click', async () => {
        const mode = btn.getAttribute('data-mode-val');
        if (!mode || !state.config) return;
        state.config.theme_mode = mode;
        window.ThemeManager.setMode(mode, true);
        applyConfigToSettingsUI(state.config);
        await invoke?.('save_app_config', { config: state.config });
      });
    });

    bindDropdown('default-rank-dropdown', async (val) => {
      if (!state.config || !val) return;
      state.config.default_rank = val;
      await invoke?.('save_app_config', { config: state.config });
    });

    bindDropdown('build-site-dropdown', async (val) => {
      if (!state.config || !val) return;
      state.config.build_site = val;
      await invoke?.('save_app_config', { config: state.config });
      renderTeams();
      renderRecommendations();
      renderAnalysisTab();
    });

    document.getElementById('toggle-pick-order')?.addEventListener('change', async (e) => {
      if (!state.config) return;
      state.config.consider_pick_order = e.target.checked;
      const fEl = document.getElementById('filter-toggle-pick-order');
      if (fEl) fEl.checked = e.target.checked;
      updateRecFiltersBadge();
      await invoke?.('save_app_config', { config: state.config });
      triggerAnalysis();
    });

    document.getElementById('toggle-pool-bonus')?.addEventListener('change', async (e) => {
      if (!state.config) return;
      state.config.pool_comfort_bonus = e.target.checked;
      await invoke?.('save_app_config', { config: state.config });
      renderPoolTab();
      triggerAnalysis();
    });

    document.getElementById('toggle-off-meta')?.addEventListener('change', async (e) => {
      if (!state.config) return;
      state.config.show_off_meta = e.target.checked;
      const fEl = document.getElementById('filter-toggle-off-meta');
      if (fEl) fEl.checked = e.target.checked;
      updateRecFiltersBadge();
      await invoke?.('save_app_config', { config: state.config });
      triggerAnalysis();
    });

    document.getElementById('toggle-detailed-stats')?.addEventListener('change', async (e) => {
      if (!state.config) return;
      state.config.show_detailed_stats = e.target.checked;
      const fEl = document.getElementById('filter-toggle-detailed-stats');
      if (fEl) fEl.checked = e.target.checked;
      await invoke?.('save_app_config', { config: state.config });
      renderRecommendations();
      renderBanRecommendations();
    });

    document.getElementById('btn-force-refresh')?.addEventListener('click', () => {
      closeModal('modal-settings');
      runBootstrap(true);
    });

    document.getElementById('btn-reset-settings')?.addEventListener('click', () => openModal('modal-confirm'));
    document.getElementById('btn-close-confirm')?.addEventListener('click', () => closeModal('modal-confirm'));
    document.getElementById('btn-confirm-cancel')?.addEventListener('click', () => closeModal('modal-confirm'));
    document.getElementById('modal-confirm')?.addEventListener('mousedown', (e) => {
      if (e.button === 0 && e.target.id === 'modal-confirm') closeModal('modal-confirm');
    });
    document.getElementById('btn-confirm-ok')?.addEventListener('click', async () => {
      try {
        const fresh = await invoke('reset_app_config');
        state.config = fresh;
        window.ThemeManager.setTheme(fresh.theme || 'monochrome', true);
        window.ThemeManager.setMode(fresh.theme_mode || 'dark', true);
        window.I18nManager.setLanguage(fresh.language || 'ru', true);
        applyConfigToSettingsUI(fresh);
        state.tier = fresh.default_rank || 'emerald_plus';
        document.querySelectorAll('.rank-seg-btn').forEach((b) =>
          b.classList.toggle('active', b.getAttribute('data-rank') === state.tier)
        );
        closeModal('modal-confirm');
        showToast(t('toasts.settingsReset'));
        triggerAnalysis();
      } catch (_) {}
    });

    document.querySelectorAll('.foidy-link[data-url]').forEach((link) => {
      link.addEventListener('click', (e) => {
        e.preventDefault();
        invoke?.('open_external_url', { url: link.getAttribute('data-url') });
      });
    });

    document.addEventListener('pointerdown', (e) => {
      if (!e.target.closest('.custom-dropdown') && !e.target.closest('.dropdown-menu')) {
        closeAllDropdowns();
      }
    });

    document.addEventListener('contextmenu', (e) => e.preventDefault(), true);
    document.addEventListener(
      'wheel',
      (e) => {
        if (e.ctrlKey) e.preventDefault();
      },
      { passive: false }
    );
    document.addEventListener('keydown', (e) => {
      if (state.mandatoryUpdateActive) {
        if (/^F([1-9]|1[0-2])$/.test(e.code || e.key || '') || e.key === 'Escape' || e.code === 'Escape') {
          e.preventDefault();
        }
        return;
      }
      const code = e.code || '';
      const key = e.key || '';
      if (
        /^F([1-9]|1[0-2])$/.test(code || key) ||
        (e.altKey && (code === 'ArrowLeft' || code === 'ArrowRight' || key === 'ArrowLeft' || key === 'ArrowRight'))
      ) {
        e.preventDefault();
        return;
      }
      if (code === 'Escape' || key === 'Escape') {
        closeAllDropdowns();
        const loaderModal = document.getElementById('startup-loader');
        if (loaderModal && !loaderModal.classList.contains('hidden') && state.bootstrapped) {
          loaderModal.classList.add('hidden');
          return;
        }
        const confirmModal = document.getElementById('modal-confirm');
        if (confirmModal && !confirmModal.classList.contains('hidden')) {
          closeModal('modal-confirm');
          return;
        }
        const settingsModal = document.getElementById('modal-settings');
        if (settingsModal && !settingsModal.classList.contains('hidden')) {
          closeModal('modal-settings');
          return;
        }
        const activeSearch =
          state.view === 'pool'
            ? document.getElementById('pool-champ-search')
            : document.getElementById('champ-search');
        if (activeSearch && (document.activeElement === activeSearch || activeSearch.value)) {
          activeSearch.value = '';
          activeSearch.blur();
          if (state.view === 'pool') {
            state.poolSearchQuery = '';
            document.getElementById('btn-clear-pool-search')?.classList.add('hidden');
            renderPoolPickerGridOnly();
          } else {
            state.searchQuery = '';
            document.getElementById('btn-clear-search')?.classList.add('hidden');
            renderRecommendations();
            renderBanRecommendations();
          }
        }
      }
      if ((e.ctrlKey || e.metaKey) && !e.altKey && (code === 'KeyF' || key.toLowerCase() === 'f')) {
        e.preventDefault();
        const s =
          state.view === 'pool'
            ? document.getElementById('pool-champ-search')
            : document.getElementById('champ-search');
        if (s && state.view !== 'analysis') {
          s.focus();
          s.select();
        }
      }
      if (
        (e.ctrlKey || e.metaKey) &&
        !e.altKey &&
        (code === 'KeyZ' || key.toLowerCase() === 'z') &&
        !e.target.matches('input, textarea')
      ) {
        e.preventDefault();
        undoDraft();
      }
      const anyModalOpen =
        !document.getElementById('modal-settings')?.classList.contains('hidden') ||
        !document.getElementById('modal-confirm')?.classList.contains('hidden');
      if (!anyModalOpen && !e.target.matches('input, textarea') && !e.ctrlKey && !e.altKey && !e.metaKey) {
        if (code === 'Tab' || key === 'Tab') {
          e.preventDefault();
          if (document.activeElement instanceof HTMLElement) {
            document.activeElement.blur();
          }
          state.target.side = state.target.side === 'blue' ? 'red' : 'blue';
          renderTeams();
          renderActiveTargetPill();
          triggerAnalysis();
        } else if (!e.shiftKey && state.view === 'picks') {
          if (code === 'Digit0' || code === 'Numpad0' || key === '0') {
            e.preventDefault();
            state.roleFilter = 'all';
            syncRoleChips();
            triggerAnalysis();
            return;
          }
          const digitMatch = /^(?:Digit|Numpad)([1-5])$/.exec(code);
          const digit = digitMatch ? Number(digitMatch[1]) : key >= '1' && key <= '5' ? Number(key) : 0;
          if (digit >= 1 && digit <= 5) {
            const lane = LANES[digit - 1];
            if (lane) {
              e.preventDefault();
              state.target = { side: state.target.side, lane, is_ban: false, banIndex: 0 };
              state.roleFilter = lane;
              syncRoleChips();
              renderTeams();
              renderActiveTargetPill();
              triggerAnalysis();
            }
          }
        }
      }
    });
  }

  function switchCenterView(view) {
    state.view = view;
    document.querySelectorAll('.view-tab-btn').forEach((b) =>
      b.classList.toggle('active', b.getAttribute('data-view') === view)
    );
    document.getElementById('view-picks')?.classList.toggle('hidden', view !== 'picks');
    document.getElementById('view-bans')?.classList.toggle('hidden', view !== 'bans');
    document.getElementById('view-analysis')?.classList.toggle('hidden', view !== 'analysis');
    document.getElementById('view-pool')?.classList.toggle('hidden', view !== 'pool');
    document.getElementById('picker-toolbar')?.classList.toggle('hidden', view === 'analysis' || view === 'pool');
    document.getElementById('role-filter-group')?.classList.toggle('hidden', view !== 'picks');
    document.getElementById('ban-role-filter-group')?.classList.toggle('hidden', view !== 'bans');
    document.getElementById('btn-pool-filter')?.classList.toggle('hidden', view !== 'picks');
    syncPickerToolbarControls();
    if (view === 'pool') renderPoolTab(true);
  }

  function themeDisplayLabel(themeId) {
    if (themeId === 'purple') return t('settings.themePurple');
    if (themeId === 'oled') return t('settings.themeOled');
    return t('settings.themeMonochrome');
  }

  function applyConfigToSettingsUI(cfg) {
    const lang = cfg.language || 'ru';
    document.querySelectorAll('#lang-switcher [data-lang-val]').forEach((b) =>
      b.classList.toggle('active', b.getAttribute('data-lang-val') === lang)
    );

    const theme = cfg.theme || 'monochrome';
    const themeLabel = document.getElementById('theme-preset-label');
    if (themeLabel) themeLabel.textContent = themeDisplayLabel(theme);
    document.querySelectorAll('#theme-preset-menu .dropdown-option').forEach((o) =>
      o.classList.toggle('active', o.getAttribute('data-value') === theme)
    );

    const mode = cfg.theme_mode || 'dark';
    document.querySelectorAll('#theme-mode-switcher [data-mode-val]').forEach((b) =>
      b.classList.toggle('active', b.getAttribute('data-mode-val') === mode)
    );

    const rankLabel = document.getElementById('default-rank-label');
    if (rankLabel) rankLabel.textContent = rankDisplayLabel(cfg.default_rank);
    document.querySelectorAll('#default-rank-menu .dropdown-option').forEach((o) =>
      o.classList.toggle('active', o.getAttribute('data-value') === cfg.default_rank)
    );
    const site = cfg.build_site || 'lolalytics';
    const siteLabel = document.getElementById('build-site-label');
    if (siteLabel) siteLabel.textContent = buildSiteDisplayName(site);
    document.querySelectorAll('#build-site-menu .dropdown-option').forEach((o) =>
      o.classList.toggle('active', o.getAttribute('data-value') === site)
    );
    const pickOrderOn = Boolean(cfg.consider_pick_order);
    const pickOrderToggle = document.getElementById('toggle-pick-order');
    if (pickOrderToggle) pickOrderToggle.checked = pickOrderOn;
    const filterPickOrder = document.getElementById('filter-toggle-pick-order');
    if (filterPickOrder) filterPickOrder.checked = pickOrderOn;

    state.flexOnly = Boolean(cfg.flex_only);
    const filterFlexOnly = document.getElementById('filter-toggle-flex-only');
    if (filterFlexOnly) filterFlexOnly.checked = state.flexOnly;

    state.poolOnly = Boolean(cfg.pool_only);
    document.getElementById('btn-pool-filter')?.classList.toggle('active', state.poolOnly);

    state.sortBy = cfg.sort_by || 'score';
    updateSortTriggerTooltip();
    document.querySelectorAll('#sort-dropdown-menu .dropdown-option').forEach((o) =>
      o.classList.toggle('active', o.getAttribute('data-value') === state.sortBy)
    );

    state.fearlessEnabled = Boolean(cfg.fearless_mode);
    renderFearlessBar();

    state.banRoleFilter = cfg.ban_role_filter || 'all';
    document.querySelectorAll('#ban-role-filter-group .role-chip').forEach((b) =>
      b.classList.toggle('active', b.getAttribute('data-ban-lane') === state.banRoleFilter)
    );

    state.poolLaneFilter = cfg.pool_lane_filter || 'all';

    const poolToggle = document.getElementById('toggle-pool-bonus');
    if (poolToggle) poolToggle.checked = cfg.pool_comfort_bonus !== false;
    const offMetaToggle = document.getElementById('toggle-off-meta');
    if (offMetaToggle) offMetaToggle.checked = Boolean(cfg.show_off_meta);
    const filterOffMeta = document.getElementById('filter-toggle-off-meta');
    if (filterOffMeta) filterOffMeta.checked = Boolean(cfg.show_off_meta);
    const detailedStatsToggle = document.getElementById('toggle-detailed-stats');
    if (detailedStatsToggle) detailedStatsToggle.checked = Boolean(cfg.show_detailed_stats);
    const filterDetailedStats = document.getElementById('filter-toggle-detailed-stats');
    if (filterDetailedStats) filterDetailedStats.checked = Boolean(cfg.show_detailed_stats);
    updateRecFiltersBadge();
  }

  function showMandatoryUpdateGate(info) {
    state.mandatoryUpdateActive = true;
    state.updateInfo = info;

    const overlay = document.getElementById('mandatory-update-overlay');
    const badgeEl = overlay?.querySelector('.update-gate-badge');
    const titleEl = document.getElementById('update-gate-title');
    const descEl = overlay?.querySelector('.update-gate-desc');
    const btnTextEl = document.getElementById('btn-start-update-text');
    const curVerEl = document.getElementById('update-cur-ver');
    const newVerEl = document.getElementById('update-new-ver');
    const notesBox = document.getElementById('update-notes-box');
    const notesContent = document.getElementById('update-notes-content');
    const ghLink = document.getElementById('update-github-link');

    const isDowngrade = Boolean(info.is_downgrade);
    const badgeKey = isDowngrade ? 'update.rollbackBadge' : 'update.badge';
    const titleKey = isDowngrade ? 'update.rollbackTitle' : 'update.title';
    const descKey = isDowngrade ? 'update.rollbackDesc' : 'update.desc';
    const btnKey = isDowngrade ? 'update.rollbackBtn' : 'update.updateBtn';
    if (badgeEl) {
      badgeEl.setAttribute('data-i18n', badgeKey);
      badgeEl.textContent = t(badgeKey);
    }
    if (titleEl) {
      titleEl.setAttribute('data-i18n', titleKey);
      titleEl.textContent = t(titleKey);
    }
    if (descEl) {
      descEl.setAttribute('data-i18n', descKey);
      descEl.textContent = t(descKey);
    }
    if (btnTextEl) {
      btnTextEl.setAttribute('data-i18n', btnKey);
      btnTextEl.textContent = t(btnKey);
    }

    if (curVerEl) curVerEl.textContent = `v${String(info.current_version || '1.0.0').replace(/^v/i, '')}`;
    if (newVerEl) newVerEl.textContent = `v${String(info.latest_version || '').replace(/^v/i, '')}`;

    const notes = String(info.release_notes || '').trim();
    if (notes && notesBox && notesContent) {
      notesContent.textContent = notes;
      notesBox.classList.remove('hidden');
    } else if (notesBox) {
      notesBox.classList.add('hidden');
    }

    if (ghLink && info.release_page_url) {
      ghLink.setAttribute('data-url', info.release_page_url);
    }

    document.getElementById('startup-loader')?.classList.add('hidden');
    overlay?.classList.remove('hidden');
  }

  function updateMandatoryProgressUI(ev) {
    const wrap = document.getElementById('update-progress-wrap');
    const stageEl = document.getElementById('update-progress-stage');
    const statsEl = document.getElementById('update-progress-stats');
    const fillEl = document.getElementById('update-progress-fill');
    if (!wrap) return;
    wrap.classList.remove('hidden');

    const pct = Math.max(0, Math.min(100, Number(ev?.percent) || 0));
    if (fillEl) fillEl.style.width = `${pct}%`;

    const stage = ev?.stage || 'downloading';
    if (stageEl) {
      if (stage === 'installing') stageEl.textContent = t('update.stageInstalling');
      else if (stage === 'restarting') stageEl.textContent = t('update.stageRestarting');
      else stageEl.textContent = t('update.stageDownloading');
    }
    if (statsEl) {
      statsEl.textContent = ev?.speed ? `${pct}% · ${ev.speed}` : `${pct}%`;
    }
  }

  function bindMandatoryUpdateControls() {
    document.getElementById('btn-upd-win-min')?.addEventListener('click', () => invoke?.('window_minimize'));
    document.getElementById('btn-upd-win-close')?.addEventListener('click', () => invoke?.('window_close'));

    const topbar = document.querySelector('.update-gate-topbar');
    topbar?.addEventListener('mousedown', (e) => {
      if (e.button !== 0 || e.target.closest('.no-drag, button')) return;
      invoke?.('window_start_dragging');
    });

    document.getElementById('update-github-link')?.addEventListener('click', (e) => {
      e.preventDefault();
      const url = e.currentTarget.getAttribute('data-url') || state.updateInfo?.release_page_url;
      if (url) invoke?.('open_external_url', { url });
    });

    document.getElementById('btn-start-mandatory-update')?.addEventListener('click', async () => {
      if (state.updateInProgress || !state.updateInfo?.download_url) return;
      state.updateInProgress = true;

      const btn = document.getElementById('btn-start-mandatory-update');
      const btnText = document.getElementById('btn-start-update-text');
      const errBox = document.getElementById('update-error-box');
      if (btn) btn.disabled = true;
      if (errBox) {
        errBox.classList.add('hidden');
        errBox.textContent = '';
      }
      updateMandatoryProgressUI({ stage: 'downloading', percent: 2, speed: null });

      try {
        await invoke('install_app_update', {
          downloadUrl: state.updateInfo.download_url,
          isInstaller: Boolean(state.updateInfo.is_installer),
        });
      } catch (err) {
        state.updateInProgress = false;
        if (btn) btn.disabled = false;
        if (btnText) btnText.textContent = t('update.retryBtn');
        if (errBox) {
          errBox.textContent = String(err);
          errBox.classList.remove('hidden');
        }
      }
    });
  }

  async function init() {
    window.I18nManager.init({ locales: window.FOIDY_LOCALES });
    window.ThemeManager.init({ defaultTheme: 'monochrome', defaultMode: 'dark' });

    window.ThemeManager.subscribe((detail) => {
      invoke?.('update_window_theme', { isDark: detail.resolvedMode === 'dark' });
    });

    if (invoke) {
      try {
        const isWin11 = await invoke('check_is_windows_11');
        if (isWin11) document.documentElement.classList.add('win11');
      } catch (_) {}

      try {
        const cfg = await invoke('get_config');
        state.config = cfg;
        state.tier = cfg.default_rank || 'emerald_plus';
        window.ThemeManager.setTheme(cfg.theme, true);
        window.ThemeManager.setMode(cfg.theme_mode, true);
        window.I18nManager.setLanguage(cfg.language, true);
        invoke('update_window_theme', { isDark: window.ThemeManager.getResolvedMode() === 'dark' });
        applyConfigToSettingsUI(cfg);
        document.querySelectorAll('.rank-seg-btn').forEach((b) =>
          b.classList.toggle('active', b.getAttribute('data-rank') === state.tier)
        );
      } catch (_) {}
    }

    if (listen) {
      await listen('sync-progress', (event) => {
        if (event?.payload) updateLoaderProgress(event.payload);
      });
      await listen('update-progress', (event) => {
        if (event?.payload) updateMandatoryProgressUI(event.payload);
      });
    }

    document.addEventListener(
      'error',
      (e) => {
        const img = e.target;
        if (!(img instanceof HTMLImageElement) || img.dataset.fallbackApplied) return;
        img.dataset.fallbackApplied = '1';
        if (img.classList.contains('pick-splash-bg')) {
          img.style.display = 'none';
          return;
        }
        const svg =
          '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">' +
          '<defs><linearGradient id="hg" x1="0" y1="0" x2="0" y2="1">' +
          '<stop offset="0%" stop-color="#85909e"/><stop offset="100%" stop-color="#4e5662"/>' +
          '</linearGradient></defs>' +
          '<path fill="url(#hg)" fill-rule="evenodd" d="' +
          'M32 10C38 13.5 43.5 17 47.5 21.5C45.5 27.5 46.5 33.5 51.5 39.5C47.5 44.5 44.5 49 40 53.5' +
          'C42.5 46.5 42.5 41 39.5 36.5C36.5 36 35 39.5 32 43.5C29 39.5 27.5 36 24.5 36.5' +
          'C21.5 41 21.5 46.5 24 53.5C19.5 49 16.5 44.5 12.5 39.5C17.5 33.5 18.5 27.5 16.5 21.5' +
          'C20.5 17 26 13.5 32 10Z' +
          'M20.5 26.5C24.5 27.2 28.5 29.8 29.8 33.6C25.5 34.4 21.8 32.5 20.5 26.5Z' +
          'M43.5 26.5C39.5 27.2 35.5 29.8 34.2 33.6C38.5 34.4 42.2 32.5 43.5 26.5Z"/>' +
          '</svg>';
        img.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
      },
      true
    );

    bindMandatoryUpdateControls();
    bindEvents();
    syncRoleChips();
    renderTeams();
    renderActiveTargetPill();
    syncMaximizeState();

    requestAnimationFrame(() => {
      requestAnimationFrame(() => {
        invoke?.('window_show');
      });
    });

    if (invoke) {
      invoke('check_app_update')
        .then((upd) => {
          if (upd && upd.has_update && upd.mandatory && upd.download_url) {
            showMandatoryUpdateGate(upd);
          }
        })
        .catch(() => {});
      runBootstrap(false);
    }
  }

  document.addEventListener('DOMContentLoaded', init);
})();
