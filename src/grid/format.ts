import { attachmentsOf } from '../files/files.ts';
import { fieldZone, formatTime, toLocal } from '../../shared/dateTime.ts';
import { numberFormat, numberStyle } from '../../shared/paste.ts';
import type { CellValue, Field, User } from '../../shared/types.ts';

export interface CellContext {
  users: User[];
  /** Linked record ID → its primary value. */
  titles: Readonly<Record<string, string | null>>;
  /** The view's search, highlighted where it matches. */
  search?: string;
}

export function formatNumber(field: Field, value: number): string {
  return numberFormat(field).format(value);
}

/**
 * The locale money is written in. `en-US` writes one short symbol ($, €, £, ₹)
 * where the runtime locale writes a disambiguated one (US$): the column is a
 * fixed width, and `US$1,800` is the first thing to ellipsise at a large text size.
 */
const MONEY_LOCALE = 'en-US';

/** A number or money value for display: a typographic minus, so −₹1,199.00 lines up with the digits. */
export function formatMoney(field: Field, value: number): string {
  const formatted = field.type === 'currency' ? numberFormat(field, MONEY_LOCALE).format(value) : formatNumber(field, value);
  return formatted.replace('-', '\u2212');
}

const formats = new Map<string, Intl.DateTimeFormat>();
function dateFormat(locale: string | undefined, options: Intl.DateTimeFormatOptions): Intl.DateTimeFormat {
  const key = `${locale ?? ''}|${JSON.stringify(options)}`;
  let f = formats.get(key);
  if (!f) formats.set(key, (f = new Intl.DateTimeFormat(locale, { ...options, timeZone: 'UTC' })));
  return f;
}
const DAY_MONTH = { day: 'numeric', month: 'short' } as const;
const DAY_MONTH_YEAR = { day: 'numeric', month: 'short', year: 'numeric' } as const;

/** Three letters, whatever the locale: en-GB writes "Sept", ICU writes "oct." in French. */
const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];

/** A formatted date with its month forced to three letters, in the locale's own order. */
function text(f: Intl.DateTimeFormat, d: Date): string {
  return f.formatToParts(d).map((p) => (p.type === 'month' ? MONTHS[d.getUTCMonth()] : p.value)).join('');
}

/** As `text`, for a span: a shared month belongs to the start, a second one to the end. */
function rangeText(f: Intl.DateTimeFormat, a: Date, b: Date): string {
  const short = (d: Date) => MONTHS[d.getUTCMonth()];
  return f.formatRangeToParts(a, b)
    .map((p) => (p.type === 'month' ? short(p.source === 'endRange' ? b : a) : p.value))
    .join('');
}

function parse(iso: string): Date | null {
  const d = new Date(`${iso}T00:00:00Z`);
  return Number.isNaN(d.getTime()) ? null : d;
}

/** "18 Oct" (or "Oct 18", by locale), with the year when it isn't `year`. */
export function formatDate(iso: string, locale?: string, year = new Date().getFullYear()): string {
  const d = parse(iso);
  if (!d) return iso;
  return text(dateFormat(locale, d.getUTCFullYear() === year ? DAY_MONTH : DAY_MONTH_YEAR), d);
}

/** A date with its year, always: a record's own value, where the year is part of it. */
export function formatFullDate(iso: string, locale?: string): string {
  const d = parse(iso);
  if (!d) return iso;
  return text(dateFormat(locale, DAY_MONTH_YEAR), d);
}

/** The clock part of a timestamp: "17:14", or "5:14 PM" where the locale writes it that way. */
function timeFormat(locale: string | undefined): Intl.DateTimeFormat {
  const key = `${locale ?? ''}|time`;
  let f = formats.get(key);
  if (!f) formats.set(key, (f = new Intl.DateTimeFormat(locale, { hour: '2-digit', minute: '2-digit' })));
  return f;
}

/**
 * A record's timestamp, in the same shape as its date fields plus the time:
 * "19 Nov 2026, 17:14". One formatter for created and updated, so they read alike.
 */
export function formatDateTime(iso: string, locale?: string): string {
  const at = new Date(iso);
  if (Number.isNaN(at.getTime())) return iso;
  return `${formatFullDate(iso.slice(0, 10), locale)}, ${timeFormat(locale).format(at)}`;
}

const DAY = 86_400_000;

/** Today, Yesterday, a weekday within the last week, else the date. */
export function formatRelativeDate(iso: string, today: Date, locale?: string): string {
  const d = parse(iso);
  if (!d) return iso;
  const days = Math.round((Date.UTC(today.getFullYear(), today.getMonth(), today.getDate()) - d.getTime()) / DAY);
  if (days === 0) return 'Today';
  if (days === 1) return 'Yesterday';
  if (days > 1 && days < 7) return dateFormat(locale, { weekday: 'short' }).format(d);
  return formatDate(iso, locale, today.getFullYear());
}

/** A date and time field's value in its zone: "18 Oct, 15:00"; `relative` says "Today, 15:00". */
export function formatDateTimeValue(field: Field, iso: string, opts: { relative?: Date; locale?: string } = {}): string {
  const zone = fieldZone(field);
  const local = toLocal(iso, zone);
  if (!local) return iso;
  const day = opts.relative ? formatRelativeDate(local.date, opts.relative, opts.locale) : formatDate(local.date, opts.locale);
  return `${day}, ${formatTime(iso, zone, opts.locale)}`;
}

/** A footer's date span: "17–24 Oct", "28 Sep – 3 Oct", or one date when both ends agree. */
export function formatDateRange(minIso: string, maxIso: string, locale?: string): string {
  const a = parse(minIso);
  const b = parse(maxIso);
  if (!a || !b) return `${minIso} – ${maxIso}`;
  const year = new Date().getFullYear();
  const f = dateFormat(locale, a.getUTCFullYear() === year && b.getUTCFullYear() === year ? DAY_MONTH : DAY_MONTH_YEAR);
  if (a.getTime() === b.getTime()) return text(f, a);
  // ICU puts thin spaces round the dash; keep "17–24" tight and "Sep – 3" open, in plain spaces.
  return rangeText(f, a, b).replace(/(\d)\s*–\s*(\d)/, '$1–$2').replace(/\s+–\s+/, ' – ');
}

/** A value as plain text, for copying. */
export function cellText(field: Field, value: CellValue | undefined, ctx: CellContext): string {
  if (value === null || value === undefined) return '';
  switch (field.type) {
    case 'currency':
      return typeof value === 'number' ? formatMoney(field, value) : '';
    case 'number':
      return typeof value === 'number' ? formatNumber(field, value) : '';
    case 'date':
      return typeof value === 'string' ? formatDate(value) : '';
    case 'dateTime':
      return typeof value === 'string' ? formatDateTimeValue(field, value) : '';
    case 'checkbox':
      return value === true ? 'Checked' : '';
    case 'user':
      return ctx.users.find((u) => u.id === value)?.name ?? '';
    case 'link':
      return Array.isArray(value) ? value.map((id) => (typeof id === 'string' ? (ctx.titles[id] ?? 'Untitled') : '')).join(', ') : '';
    case 'multiSelect':
      return Array.isArray(value) ? value.join(', ') : '';
    case 'attachment':
      return attachmentsOf(value).map((f) => f.name).join(', ');
    default:
      return String(value);
  }
}

/** The text an editor starts with: numbers unformatted but with the locale's decimal mark, dates as ISO, times on the field's clock. */
export function editText(field: Field, value: CellValue | undefined): string {
  if (value === null || value === undefined) return '';
  if (field.type === 'number' || field.type === 'currency') {
    return typeof value === 'number' ? String(value).replace('.', numberStyle(field).decimal) : '';
  }
  if (field.type === 'dateTime' && typeof value === 'string') {
    const local = toLocal(value, fieldZone(field));
    return local ? `${local.date} ${local.time}` : value;
  }
  return typeof value === 'string' ? value : '';
}

/**
 * What an unfocused editor shows: the formatted value, so a currency field reads
 * "$4,200" in the record because it does in the grid, and a date reads "10 Sep 2026".
 */
export function idleText(field: Field, value: CellValue | undefined): string {
  if (value === null || value === undefined) return '';
  switch (field.type) {
    case 'currency':
      return typeof value === 'number' ? formatMoney(field, value) : '';
    case 'number':
      return typeof value === 'number' ? formatNumber(field, value) : '';
    case 'date':
      return typeof value === 'string' ? formatFullDate(value) : '';
    case 'dateTime':
      return typeof value === 'string' ? formatDateTimeValue(field, value) : '';
    default:
      return editText(field, value);
  }
}

/** Whether two cell values are the same, so an edit that changes nothing sends nothing. */
export function sameValue(a: CellValue | undefined, b: CellValue | undefined): boolean {
  return JSON.stringify(a ?? null) === JSON.stringify(b ?? null);
}
