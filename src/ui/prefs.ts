import { createStore } from '../stores/store.ts';
import { accentColor, BLACK_DEFAULT_KEY, migrateTheme, parsePrefs, primaryPair, textScale, type Prefs } from './prefsModel.ts';

const KEYS = { theme: 'tabula.theme', accent: 'tabula.accent', textSize: 'tabula.textSize' } as const;
const darkQuery = window.matchMedia('(prefers-color-scheme: dark)');

function read(): Prefs {
  const get = (k: string) => {
    try { return localStorage.getItem(k); } catch { return null; }
  };
  const { theme, markDone } = migrateTheme(get(KEYS.theme), get(BLACK_DEFAULT_KEY));
  if (markDone) {
    try {
      if (theme !== null) localStorage.setItem(KEYS.theme, theme);
      localStorage.setItem(BLACK_DEFAULT_KEY, '1');
    } catch {
      // Storage blocked: the switch reapplies on each load, which is harmless.
    }
  }
  return parsePrefs({ theme, accent: get(KEYS.accent), textSize: get(KEYS.textSize) });
}

export const prefs = createStore<Prefs>(read());

export function isDark(): boolean {
  const { theme } = prefs.get();
  return theme === 'dark' || theme === 'black' || (theme === 'system' && darkQuery.matches);
}

export function currentScale(): number {
  return textScale(prefs.get().textSize);
}

export function setPrefs(patch: Partial<Prefs>) {
  const next = { ...prefs.get(), ...patch };
  try {
    localStorage.setItem(KEYS.theme, next.theme);
    localStorage.setItem(KEYS.accent, next.accent);
    localStorage.setItem(KEYS.textSize, String(next.textSize));
  } catch {
    // Storage blocked: the change still applies until reload.
  }
  prefs.set(next);
  applyPrefs();
}

/** Classes for the palette, and CSS variables for the accent and text scale, on <html>. */
export function applyPrefs() {
  const p = prefs.get();
  const dark = isDark();
  const root = document.documentElement;
  root.classList.toggle('tb-dark', dark);
  root.classList.toggle('tb-light', !dark);
  root.classList.toggle('tb-black', p.theme === 'black');
  root.classList.toggle('tb-white', p.theme === 'white');
  root.dataset.accent = p.accent;
  const primary = primaryPair(p.accent, dark);
  root.style.setProperty('--tb-acc', accentColor(p.accent, dark));
  root.style.setProperty('--tb-on-accent', primary.fg);
  root.style.setProperty('--tb-primary-bg', primary.bg);
  root.style.setProperty('--tb-primary-fg', primary.fg);
  root.style.setProperty('--tb-scale', String(textScale(p.textSize)));
  const bg = getComputedStyle(root).getPropertyValue('--tb-bg').trim();
  if (bg) document.querySelector<HTMLMetaElement>('meta[name="theme-color"]')?.setAttribute('content', bg);
  // Subscribers (app frames, the grid) re-read through prefs.subscribe.
  prefs.set(p);
}

export function watchSystemTheme() {
  darkQuery.addEventListener('change', applyPrefs);
}
