/** Old entry points, kept so callers don't change. New code imports from prefs.ts. */
import { applyPrefs, isDark, prefs, setPrefs, watchSystemTheme as watch } from './prefs.ts';
import type { ThemeChoice } from './prefsModel.ts';

export type { ThemeChoice };

export function getThemeChoice(): ThemeChoice {
  return prefs.get().theme;
}

export function setThemeChoice(choice: ThemeChoice) {
  setPrefs({ theme: choice });
}

/** The theme on screen, with `system` resolved. */
export function exactTheme(): 'light' | 'white' | 'dark' | 'black' {
  const { theme } = prefs.get();
  if (theme !== 'system') return theme;
  return isDark() ? 'dark' : 'light';
}

/** Calls `fn` whenever the prefs change. Returns an unsubscribe. */
export function onThemeChange(fn: () => void): () => void {
  return prefs.subscribe(fn);
}

export const applyTheme = applyPrefs;
export const watchSystemTheme = watch;
