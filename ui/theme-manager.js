(function (global) {
  'use strict';

  const STORAGE_KEYS = {
    THEME: 'foidy_theme_preset',
    MODE: 'foidy_theme_mode',
  };

  function normalizeThemePreset(id) {
    if (!id) return 'monochrome';
    const lower = String(id).trim().toLowerCase();
    if (lower === 'monochrome') return 'monochrome';
    if (lower === 'foidy' || lower === 'purple') return 'purple';
    if (lower === 'midnight' || lower === 'oled') return 'oled';
    return lower;
  }

  const THEMES = [
    {
      id: 'monochrome',
      name: 'Монохром',
      description: 'Чистая минималистичная палитра',
      badge: 'По умолчанию',
      accentColor: '#333333',
    },
    {
      id: 'purple',
      name: 'Фиолетовая',
      description: 'Мягкий фиолетовый акцент',
      badge: 'Цветная',
      accentColor: '#8a5cf5',
    },
    {
      id: 'oled',
      name: 'Контрастная (OLED)',
      description: 'Глубокий чёрный 0% и чистый белый',
      badge: 'Контраст',
      accentColor: '#000000',
    },
  ];

  const MODES = [
    { id: 'dark', name: 'Тёмная', icon: '🌙' },
    { id: 'light', name: 'Светлая', icon: '☀️' },
    { id: 'system', name: 'Системная', icon: '💻' },
  ];

  class ThemeEngine {
    constructor() {
      this.currentTheme = 'monochrome';
      this.currentMode = 'dark';
      this.resolvedMode = 'dark';
      this.listeners = new Set();
      this.systemMediaQuery = null;
      this._boundSystemListener = null;
      this.isInitialized = false;
    }

    getAvailableThemes() {
      return [...THEMES];
    }

    getAvailableModes() {
      return [...MODES];
    }

    init(options = {}) {
      if (this.isInitialized) return this;

      const savedTheme = normalizeThemePreset(localStorage.getItem(STORAGE_KEYS.THEME));
      const savedMode = localStorage.getItem(STORAGE_KEYS.MODE);

      this.currentTheme = normalizeThemePreset(options.theme || savedTheme || options.defaultTheme || 'monochrome');
      this.currentMode = options.mode || savedMode || options.defaultMode || 'dark';

      if (window.matchMedia) {
        this.systemMediaQuery = window.matchMedia('(prefers-color-scheme: dark)');
        this._boundSystemListener = (e) => {
          if (this.currentMode === 'system') {
            this.resolvedMode = e.matches ? 'dark' : 'light';
            this.applyToDOM();
            this._notify();
          }
        };
        this.systemMediaQuery.addEventListener('change', this._boundSystemListener);
      }

      this._resolveMode();
      this.applyToDOM();

      if (typeof options.onThemeChange === 'function') {
        this.listeners.add(options.onThemeChange);
      }

      this.isInitialized = true;
      return this;
    }

    setTheme(themeId, persist = true) {
      const normalized = normalizeThemePreset(themeId);
      const valid = THEMES.some((t) => t.id === normalized);
      const targetTheme = valid ? normalized : 'monochrome';

      this.currentTheme = targetTheme;
      if (persist) {
        try {
          localStorage.setItem(STORAGE_KEYS.THEME, targetTheme);
        } catch (_) {}
      }

      this.applyToDOM();
      this._notify();
      return this;
    }

    setMode(mode, persist = true) {
      const valid = MODES.some((m) => m.id === mode);
      const targetMode = valid ? mode : 'dark';

      this.currentMode = targetMode;
      if (persist) {
        try {
          localStorage.setItem(STORAGE_KEYS.MODE, targetMode);
        } catch (_) {}
      }

      this._resolveMode();
      this.applyToDOM();
      this._notify();
      return this;
    }

    applyToDOM() {
      const root = document.documentElement;
      const body = document.body;
      const isDark = this.resolvedMode === 'dark';

      root.setAttribute('data-theme', this.currentTheme);
      root.setAttribute('data-mode', this.currentMode);
      root.setAttribute('data-resolved-mode', this.resolvedMode);

      if (body) {
        body.setAttribute('data-theme', this.currentTheme);
        body.setAttribute('data-mode', this.currentMode);
      }

      root.classList.toggle('dark', isDark);
      if (body) {
        body.classList.toggle('dark', isDark);
      }
    }

    _resolveMode() {
      if (this.currentMode === 'system') {
        if (this.systemMediaQuery) {
          this.resolvedMode = this.systemMediaQuery.matches ? 'dark' : 'light';
        } else {
          this.resolvedMode = 'dark';
        }
      } else {
        this.resolvedMode = this.currentMode;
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
      const detail = {
        theme: this.currentTheme,
        mode: this.currentMode,
        resolvedMode: this.resolvedMode,
      };

      this.listeners.forEach((fn) => {
        try {
          fn(detail);
        } catch (e) {
          console.error('[ThemeManager] listener error:', e);
        }
      });

      window.dispatchEvent(new CustomEvent('foidy-theme-changed', { detail }));
    }

    getTheme() {
      return this.currentTheme;
    }

    getMode() {
      return this.currentMode;
    }

    getResolvedMode() {
      return this.resolvedMode;
    }
  }

  const instance = new ThemeEngine();

  if (typeof module !== 'undefined' && module.exports) {
    module.exports = instance;
  }
  global.ThemeManager = instance;

})(typeof window !== 'undefined' ? window : this);
