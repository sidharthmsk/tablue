/** Appearance settings kept per browser. Pure, so it can be tested without a DOM. */
export type ThemeChoice = 'system' | 'light' | 'dark' | 'white' | 'black';
export type Accent = 'blue' | 'violet' | 'teal' | 'green' | 'amber' | 'rose' | 'mono';

export interface Prefs {
  theme: ThemeChoice;
  accent: Accent;
  /** Body text in px, 13 to 19. Everything else scales with it. */
  textSize: number;
}

export const ACCENTS: readonly { key: Accent; label: string; color: string }[] = [
  { key: 'blue', label: 'Blue', color: '#3B82F6' },
  { key: 'violet', label: 'Violet', color: '#8B5CF6' },
  { key: 'teal', label: 'Teal', color: '#14B8A6' },
  { key: 'green', label: 'Green', color: '#22C55E' },
  { key: 'amber', label: 'Amber', color: '#F59E0B' },
  { key: 'rose', label: 'Rose', color: '#F43F5E' },
  { key: 'mono', label: 'Mono', color: '#E5E5E5' },
];

const THEMES: readonly ThemeChoice[] = ['system', 'light', 'dark', 'white', 'black'];
export const TEXT_MIN = 13;
export const TEXT_MAX = 19;
/** Today's size; the CSS was written for it. */
export const BASE_TEXT = 13;
export const DEFAULT_PREFS: Prefs = { theme: 'black', accent: 'blue', textSize: 16 };

export function parsePrefs(raw: { theme: string | null; accent: string | null; textSize: string | null }): Prefs {
  const theme = THEMES.find((t) => t === raw.theme) ?? DEFAULT_PREFS.theme;
  const accent = ACCENTS.find((a) => a.key === raw.accent)?.key ?? DEFAULT_PREFS.accent;
  const n = raw.textSize === null ? NaN : Number(raw.textSize);
  const textSize = Number.isFinite(n) ? Math.min(TEXT_MAX, Math.max(TEXT_MIN, Math.round(n))) : DEFAULT_PREFS.textSize;
  return { theme, accent, textSize };
}

export function accentColor(accent: Accent, dark: boolean): string {
  if (accent === 'mono' && !dark) return '#111111';
  return ACCENTS.find((a) => a.key === accent)!.color;
}

/** WCAG relative luminance of a #RRGGBB colour. */
function luminance(hex: string): number {
  const n = Number.parseInt(hex.slice(1), 16);
  const channel = (v: number) => {
    v /= 255;
    return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * channel((n >> 16) & 255) + 0.7152 * channel((n >> 8) & 255) + 0.0722 * channel(n & 255);
}

/** WCAG contrast ratio between two #RRGGBB colours, 1 to 21. */
export function contrastRatio(a: string, b: string): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

/** White, the label a filled button wants when its fill is deep enough. */
const WHITE = '#FFFFFF';
/** The other ink: for a fill too light to carry white. */
const INK = '#000000';

/**
 * The fill a primary action uses, one step below the swatch: the swatch is the
 * accent's own colour (rings, text, soft fills), the fill is the deeper level a
 * button wears. All six colours carry white at 4.5:1 or better, so a primary
 * button and the today pill always read as fill-plus-white, never as a pressed
 * chip with dark ink. Mono keeps its ink, which is already the deepest value.
 */
const PRIMARY_FILLS: Readonly<Record<Exclude<Accent, 'mono'>, string>> = {
  blue: '#2563EB',
  violet: '#7C3AED',
  teal: '#0F766E',
  green: '#15803D',
  amber: '#B45309',
  rose: '#BE123C',
};

/**
 * A primary action's fill and label: one fill per accent, always white ink.
 * Every pair clears WCAG AA (4.5:1), which is why this is a palette rule and
 * not a per-button patch.
 */
export function primaryPair(accent: Accent, dark: boolean): { bg: string; fg: string } {
  if (accent === 'mono') return { bg: accentColor('mono', dark), fg: dark ? INK : WHITE };
  return { bg: PRIMARY_FILLS[accent], fg: WHITE };
}

/** Text drawn on the swatch itself: whichever ink reads better on that colour. */
export function onAccentColor(accent: Accent, dark: boolean): string {
  const color = accentColor(accent, dark);
  return contrastRatio(color, WHITE) >= contrastRatio(color, INK) ? WHITE : INK;
}

export function textScale(textSize: number): number {
  return textSize / BASE_TEXT;
}

/** Set once a browser has been through the switch from System to Black. */
export const BLACK_DEFAULT_KEY = 'tabula.theme.blackDefault';

/**
 * Black became the default for everyone in the redesign. A browser left on
 * System moves to Black once. A user who picks System again afterwards keeps it.
 */
export function migrateTheme(stored: string | null, done: string | null): { theme: string | null; markDone: boolean } {
  if (done === '1') return { theme: stored, markDone: false };
  return { theme: stored === 'system' ? 'black' : stored, markDone: true };
}
