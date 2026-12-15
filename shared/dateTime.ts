/**
 * Date and time fields store instants; the API reads them back in UTC, like
 * 2025-09-01T09:30:00Z. People see and type them in the field's time zone.
 */
import type { Field } from './types.ts';

/** A day and a time of day on a wall clock: "2025-09-01", "15:00". */
export interface Local {
  date: string;
  time: string;
}

export function fieldZone(field: Field): string {
  return field.options.timeZone ?? 'UTC';
}

/** This browser's zone, which new date and time fields start in. */
export function browserZone(): string {
  try {
    return Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC';
  } catch {
    return 'UTC';
  }
}

const partFormats = new Map<string, Intl.DateTimeFormat>();
function partsIn(zone: string): Intl.DateTimeFormat {
  let f = partFormats.get(zone);
  if (!f) {
    try {
      f = new Intl.DateTimeFormat('en-US', {
        timeZone: zone,
        year: 'numeric',
        month: '2-digit',
        day: '2-digit',
        hour: '2-digit',
        minute: '2-digit',
        second: '2-digit',
        hourCycle: 'h23',
      });
    } catch {
      f = partsIn('UTC');
    }
    partFormats.set(zone, f);
  }
  return f;
}

/** Wall-clock fields of `ms` in `zone`. */
function wall(ms: number, zone: string): { y: number; mo: number; d: number; h: number; mi: number; s: number } {
  const get: Record<string, number> = {};
  for (const p of partsIn(zone).formatToParts(new Date(ms))) if (p.type !== 'literal') get[p.type] = Number(p.value);
  return { y: get.year, mo: get.month, d: get.day, h: get.hour % 24, mi: get.minute, s: get.second };
}

const pad = (n: number, w = 2) => String(n).padStart(w, '0');

/** An instant as the day and time it is in `zone`, or null when it doesn't parse. */
export function toLocal(iso: string, zone: string): Local | null {
  const ms = Date.parse(iso);
  if (Number.isNaN(ms)) return null;
  const w = wall(ms, zone);
  return { date: `${pad(w.y, 4)}-${pad(w.mo)}-${pad(w.d)}`, time: `${pad(w.h)}:${pad(w.mi)}` };
}

/** A wall-clock day and time in `zone` as the API's UTC form. */
export function fromLocal(date: string, time: string, zone: string): string | null {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(date);
  const t = /^(\d{1,2}):(\d{2})(?::(\d{2}))?$/.exec(time);
  if (!m || !t) return null;
  const guess = Date.UTC(+m[1], +m[2] - 1, +m[3], +t[1], +t[2], t[3] ? +t[3] : 0);
  if (Number.isNaN(guess)) return null;
  // The zone's offset at the guess, then again at the answer, for days the clocks change.
  const offset = (ms: number) => {
    const w = wall(ms, zone);
    return Date.UTC(w.y, w.mo - 1, w.d, w.h, w.mi, w.s) - ms;
  };
  let ms = guess - offset(guess);
  ms = guess - offset(ms);
  return utcIso(ms);
}

/** The API's form: UTC, to the second. */
export function utcIso(ms: number): string {
  return new Date(Math.floor(ms / 1000) * 1000).toISOString().replace('.000Z', 'Z');
}

/** "15:00", or "3:00 PM", by locale, of an instant in `zone`. */
export function formatTime(iso: string, zone: string, locale?: string): string {
  const ms = Date.parse(iso);
  if (Number.isNaN(ms)) return '';
  try {
    return new Intl.DateTimeFormat(locale, { hour: 'numeric', minute: '2-digit', timeZone: zone }).format(ms);
  } catch {
    return new Intl.DateTimeFormat(locale, { hour: 'numeric', minute: '2-digit', timeZone: 'UTC' }).format(ms);
  }
}

/** The zone's short name at `iso`, like "GMT+5:30" or "PDT". */
export function zoneLabel(zone: string, iso?: string): string {
  try {
    const parts = new Intl.DateTimeFormat('en-US', { timeZone: zone, timeZoneName: 'short' }).formatToParts(iso ? Date.parse(iso) : Date.now());
    return parts.find((p) => p.type === 'timeZoneName')?.value ?? zone;
  } catch {
    return zone;
  }
}

/** "3pm", "3:30 pm", "15:30", "15.30" as "HH:MM". */
export function parseTime(text: string): string | undefined {
  const m = /^(\d{1,2})(?:[:.](\d{2}))?(?::(\d{2}))?\s*([ap])?\.?m?\.?$/i.exec(text.trim());
  if (!m) return undefined;
  let h = +m[1];
  const mi = m[2] ? +m[2] : 0;
  if (!m[2] && !m[4]) return undefined;
  if (m[4]) {
    if (h < 1 || h > 12) return undefined;
    h = (h % 12) + (m[4].toLowerCase() === 'p' ? 12 : 0);
  }
  if (h > 23 || mi > 59) return undefined;
  return `${pad(h)}:${pad(mi)}`;
}
