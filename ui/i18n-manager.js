(function (global) {
  'use strict';

  const STORAGE_KEY = 'foidy_language';

  function detectSystemLanguage() {
    try {
      const navLang = (typeof navigator !== 'undefined' && (navigator.language || navigator.userLanguage)) || '';
      if (String(navLang).trim().toLowerCase().startsWith('ru')) {
        return 'ru';
      }
      if (navLang) {
        return 'en';
      }
    } catch (_) {}
    return 'en';
  }

  function normalizeLanguage(lang) {
    if (!lang) return detectSystemLanguage();
    const lower = String(lang).trim().toLowerCase();
    if (lower === 'en' || lower === 'english' || lower.startsWith('en-') || lower.startsWith('en_')) return 'en';
    if (lower === 'ru' || lower === 'russian' || lower.startsWith('ru-') || lower.startsWith('ru_')) return 'ru';
    return detectSystemLanguage();
  }

  class I18nEngine {
    constructor() {
      this.currentLang = detectSystemLanguage();
      this.locales = {};
      this.listeners = new Set();
      this.isInitialized = false;
    }

    init(options = {}) {
      if (options.locales) {
        this.locales = options.locales;
      }

      let savedLang = null;
      try {
        savedLang = localStorage.getItem(STORAGE_KEY);
      } catch (_) {}

      this.currentLang = normalizeLanguage(options.lang || savedLang || options.defaultLang || detectSystemLanguage());

      if (typeof options.onLangChange === 'function') {
        this.listeners.add(options.onLangChange);
      }

      this.applyToDOM();
      this.isInitialized = true;
      return this;
    }

    registerLocales(locales) {
      if (locales && typeof locales === 'object') {
        this.locales = Object.assign(this.locales, locales);
        if (this.isInitialized) {
          this.applyToDOM();
        }
      }
      return this;
    }

    setLanguage(lang, persist = true) {
      const normalized = normalizeLanguage(lang);
      this.currentLang = normalized;

      if (persist) {
        try {
          localStorage.setItem(STORAGE_KEY, normalized);
        } catch (_) {}
      }

      this.applyToDOM();
      this._notify();
      return this;
    }

    getLanguage() {
      return this.currentLang;
    }

    t(keyPath, params = {}) {
      if (!keyPath || typeof keyPath !== 'string') return '';

      const dict = this.locales[this.currentLang] || {};
      const fallback = this.locales['ru'] || {};

      let val = keyPath.split('.').reduce((obj, key) => (obj && obj[key] !== undefined ? obj[key] : undefined), dict);

      if (val === undefined) {
        val = keyPath.split('.').reduce((obj, key) => (obj && obj[key] !== undefined ? obj[key] : undefined), fallback);
      }

      if (val === undefined) {
        return keyPath;
      }

      return String(val).replace(/\{(\w+)\}/g, (_, key) => {
        return params[key] !== undefined ? params[key] : `{${key}}`;
      });
    }

    applyToDOM(root = document) {
      if (!root || !root.querySelectorAll) return;

      const textEls = root.querySelectorAll('[data-i18n]');
      textEls.forEach((el) => {
        const key = el.getAttribute('data-i18n');
        if (key) {
          el.textContent = this.t(key);
        }
      });

      const tooltipEls = root.querySelectorAll('[data-i18n-tooltip]');
      tooltipEls.forEach((el) => {
        const key = el.getAttribute('data-i18n-tooltip');
        if (key) {
          el.setAttribute('data-tooltip', this.t(key));
        }
      });

      const placeholderEls = root.querySelectorAll('[data-i18n-placeholder]');
      placeholderEls.forEach((el) => {
        const key = el.getAttribute('data-i18n-placeholder');
        if (key) {
          el.setAttribute('placeholder', this.t(key));
        }
      });

      const ariaEls = root.querySelectorAll('[data-i18n-aria]');
      ariaEls.forEach((el) => {
        const key = el.getAttribute('data-i18n-aria');
        if (key) {
          el.setAttribute('aria-label', this.t(key));
        }
      });

      if (typeof document !== 'undefined' && document.documentElement) {
        document.documentElement.setAttribute('lang', this.currentLang);
        document.documentElement.setAttribute('data-lang', this.currentLang);
      }
    }

    subscribe(callback) {
      if (typeof callback === 'function') {
        this.listeners.add(callback);
        return () => this.listeners.delete(callback);
      }
      return () => {};
    }

    _notify() {
      const detail = { lang: this.currentLang };
      this.listeners.forEach((fn) => {
        try {
          fn(detail);
        } catch (e) {
          console.error('[I18nManager] listener error:', e);
        }
      });

      if (typeof window !== 'undefined') {
        window.dispatchEvent(new CustomEvent('foidy-language-changed', { detail }));
      }
    }
  }

  const instance = new I18nEngine();

  if (typeof module !== 'undefined' && module.exports) {
    module.exports = instance;
  }
  global.I18nManager = instance;

})(typeof window !== 'undefined' ? window : this);
