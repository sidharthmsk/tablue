import { describe, expect, it } from 'vitest';
import { ACCENTS, accentColor, contrastRatio, DEFAULT_PREFS, migrateTheme, onAccentColor, parsePrefs, primaryPair, textScale } from './prefsModel.ts';

const raw = (theme: string | null, accent: string | null, textSize: string | null) => ({ theme, accent, textSize });

describe('parsePrefs', () => {
  it('defaults to black, blue and 16 when nothing is stored', () => {
    expect(parsePrefs(raw(null, null, null))).toEqual({ theme: 'black', accent: 'blue', textSize: 16 });
    expect(DEFAULT_PREFS).toEqual({ theme: 'black', accent: 'blue', textSize: 16 });
  });

  it('keeps valid stored values, system included', () => {
    expect(parsePrefs(raw('system', 'rose', '13'))).toEqual({ theme: 'system', accent: 'rose', textSize: 13 });
    expect(parsePrefs(raw('light', 'mono', '19'))).toEqual({ theme: 'light', accent: 'mono', textSize: 19 });
  });

  it('falls back on junk and clamps the text size', () => {
    expect(parsePrefs(raw('purple', 'neon', 'big'))).toEqual(DEFAULT_PREFS);
    expect(parsePrefs(raw(null, null, '40')).textSize).toBe(19);
    expect(parsePrefs(raw(null, null, '2')).textSize).toBe(13);
    expect(parsePrefs(raw(null, null, '15.6')).textSize).toBe(16);
  });
});

describe('accent colours', () => {
  it('has the seven swatches in order', () => {
    expect(ACCENTS.map((a) => a.color)).toEqual(['#3B82F6', '#8B5CF6', '#14B8A6', '#22C55E', '#F59E0B', '#F43F5E', '#E5E5E5']);
  });

  it('turns mono dark on light themes', () => {
    expect(accentColor('mono', true)).toBe('#E5E5E5');
    expect(accentColor('mono', false)).toBe('#111111');
    expect(accentColor('blue', false)).toBe('#3B82F6');
  });

  it('puts black text on mono in the dark, white text otherwise', () => {
    expect(onAccentColor('mono', true)).toBe('#000000');
    expect(onAccentColor('mono', false)).toBe('#FFFFFF');
  });

  it('gives every accent a primary pair that clears AA', () => {
    for (const a of ACCENTS) {
      for (const dark of [true, false]) {
        const { bg, fg } = primaryPair(a.key, dark);
        expect(contrastRatio(bg, fg), `${a.key} ${dark ? 'dark' : 'light'}`).toBeGreaterThanOrEqual(4.5);
      }
    }
  });

  it('puts white on every colour fill, so one button style serves all six', () => {
    for (const key of ['blue', 'violet', 'teal', 'green', 'amber', 'rose'] as const) {
      for (const dark of [true, false]) {
        expect(primaryPair(key, dark).fg, `${key} ${dark ? 'dark' : 'light'}`).toBe('#FFFFFF');
      }
    }
  });

  it('deepens the fill without touching the swatch', () => {
    expect(primaryPair('blue', true).bg).toBe('#2563EB');
    expect(primaryPair('amber', false).bg).toBe('#B45309');
    expect(accentColor('blue', true)).toBe('#3B82F6');
    expect(accentColor('amber', true)).toBe('#F59E0B');
  });

  it('picks the ink the swatch itself can carry', () => {
    expect(onAccentColor('blue', true)).toBe('#000000');
    expect(onAccentColor('amber', true)).toBe('#000000');
    expect(onAccentColor('rose', false)).toBe('#000000');
  });
});

describe('textScale', () => {
  it('is size over 13', () => {
    expect(textScale(13)).toBe(1);
    expect(textScale(16)).toBeCloseTo(1.2308, 4);
  });
});

describe('migrateTheme', () => {
  it('moves System to Black once and marks it done', () => {
    expect(migrateTheme('system', null)).toEqual({ theme: 'black', markDone: true });
  });

  it('marks other browsers done without changing their theme', () => {
    expect(migrateTheme(null, null)).toEqual({ theme: null, markDone: true });
    expect(migrateTheme('light', null)).toEqual({ theme: 'light', markDone: true });
    expect(migrateTheme('black', null)).toEqual({ theme: 'black', markDone: true });
  });

  it('leaves System alone after the switch has happened', () => {
    expect(migrateTheme('system', '1')).toEqual({ theme: 'system', markDone: false });
  });
});
