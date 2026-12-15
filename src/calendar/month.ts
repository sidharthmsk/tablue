/** Calendar math on "YYYY-MM-DD" days, in UTC so no time zone shifts a day. */

export interface Month {
  year: number;
  /** 0 to 11. */
  month: number;
}

function toDate(iso: string): Date {
  return new Date(`${iso}T00:00:00Z`);
}

function toIso(d: Date): string {
  return d.toISOString().slice(0, 10);
}

export function addDays(iso: string, n: number): string {
  const d = toDate(iso);
  d.setUTCDate(d.getUTCDate() + n);
  return toIso(d);
}

export function shiftMonth({ year, month }: Month, by: number): Month {
  const m = year * 12 + month + by;
  return { year: Math.floor(m / 12), month: ((m % 12) + 12) % 12 };
}

export function monthOf(iso: string): Month {
  const d = toDate(iso);
  return { year: d.getUTCFullYear(), month: d.getUTCMonth() };
}

/** Today in the browser's time zone. */
export function today(): string {
  const d = new Date();
  return toIso(new Date(Date.UTC(d.getFullYear(), d.getMonth(), d.getDate())));
}

/**
 * The days a month view shows: whole weeks from the one holding the 1st to
 * the one holding the last day. `weekStart` is 0 for Sunday, 1 for Monday.
 */
export function monthDays({ year, month }: Month, weekStart = 1): string[] {
  const first = new Date(Date.UTC(year, month, 1));
  const last = new Date(Date.UTC(year, month + 1, 0));
  const lead = (first.getUTCDay() - weekStart + 7) % 7;
  const trail = (weekStart + 6 - last.getUTCDay() + 7) % 7;
  const start = toIso(first);
  const count = lead + last.getUTCDate() + trail;
  return Array.from({ length: count }, (_, i) => addDays(start, i - lead));
}
