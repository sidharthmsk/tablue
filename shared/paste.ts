import { fieldZone, fromLocal, parseTime, utcIso } from './dateTime.ts';
import type { CellValue, Field, User } from './types.ts';

/** Splits clipboard text into rows of cells, reading quoted cells the way spreadsheets write them. */
export function parseTsv(text: string): string[][] {
  const s = text.replace(/\r\n?/g, '\n');
  if (s === '') return [];
  const rows: string[][] = [];
  let row: string[] = [];
  let i = 0;
  for (;;) {
    const quoted = s[i] === '"' ? readQuoted(s, i) : undefined;
    let cell: string;
    if (quoted) {
      cell = quoted.cell;
      i = quoted.next;
    } else {
      let end = i;
      while (end < s.length && s[end] !== '\t' && s[end] !== '\n') end++;
      cell = s.slice(i, end);
      i = end;
    }
    row.push(cell);
    if (i >= s.length) {
      rows.push(row);
      return rows;
    }
    const delimiter = s[i++];
    if (delimiter === '\n') {
      rows.push(row);
      row = [];
      if (i >= s.length) return rows;
    }
  }
}

/**
 * The quoted cell whose opening quote is at `start`, and where it ends. The
 * closing quote must be followed by a tab, a line break or the end of the text.
 * Otherwise, or when the text ends first, the quote is ordinary text.
 */
function readQuoted(s: string, start: number): { cell: string; next: number } | undefined {
  let cell = '';
  for (let i = start + 1; i < s.length; i++) {
    if (s[i] !== '"') cell += s[i];
    else if (s[i + 1] === '"') {
      cell += '"';
      i++;
    } else {
      const after = s[i + 1];
      return after === undefined || after === '\t' || after === '\n' ? { cell, next: i + 1 } : undefined;
    }
  }
  return undefined;
}

/** Rows of cells as TSV, quoting cells that hold tabs, line breaks or quotes. */
export function toTsv(rows: string[][]): string {
  return rows.map((r) => r.map(quote).join('\t')).join('\n');
}

function quote(cell: string): string {
  return /[\t\n\r"]/.test(cell) ? `"${cell.replace(/"/g, '""')}"` : cell;
}

const NUMBER = /^(\d+\.?\d*|\.\d+)(e[-+]?\d+)?$/i;

/** How a locale writes numbers: its thousands separator and decimal mark. */
export interface Separators {
  group: string;
  decimal: string;
}

/** How a field's numbers are written, so what the grid shows reads back. */
export interface NumberStyle extends Separators {
  /** A currency field's code. */
  currency?: string;
  /** Exactly how the locale writes that currency: "kr", "zł", "$US", "€". */
  symbols?: string[];
}

/** Numbers as the server and JavaScript write them, and as en-style locales do. */
export const PLAIN_SEPARATORS: Separators = { group: ',', decimal: '.' };

/** Latin digits everywhere, so ar-EG or fa-IR copies read back. */
const LATN = { numberingSystem: 'latn' } as const;

const formats = new Map<string, Intl.NumberFormat>();

/**
 * The formatter the grid shows a number or currency field with, in `locale`
 * (the browser's when omitted). A currency code the browser doesn't know
 * formats as a plain number.
 */
export function numberFormat(field: Field, locale?: string): Intl.NumberFormat {
  const decimals = field.options.decimals ?? (field.type === 'currency' ? 2 : 0);
  const currency = field.type === 'currency' ? (field.options.currency ?? 'INR') : '';
  const key = `${locale ?? ''}|${currency}|${decimals}`;
  let format = formats.get(key);
  if (!format) {
    const digits = { ...LATN, minimumFractionDigits: decimals, maximumFractionDigits: decimals };
    try {
      format = new Intl.NumberFormat(locale, currency ? { ...digits, style: 'currency', currency } : digits);
    } catch {
      format = new Intl.NumberFormat(locale, digits);
    }
    formats.set(key, format);
  }
  return format;
}

function separatorsOf(format: Intl.NumberFormat): Separators {
  const parts = format.formatToParts(1234567.5);
  return {
    group: parts.find((p) => p.type === 'group')?.value ?? PLAIN_SEPARATORS.group,
    decimal: parts.find((p) => p.type === 'decimal')?.value ?? PLAIN_SEPARATORS.decimal,
  };
}

/** The separators `locale` formats plain numbers with (the browser's when omitted). */
export function localeSeparators(locale?: string): Separators {
  return separatorsOf(new Intl.NumberFormat(locale, LATN));
}

const styles = new Map<string, NumberStyle>();

/**
 * How `field`'s numbers are written in `locale`. A currency field takes its
 * separators and symbols from its own currency format, which can differ from
 * plain numbers (de-AT "€ 1.234,50", fr-CH "1'234.50 CHF").
 */
export function numberStyle(field: Field | null, locale?: string): NumberStyle {
  const currency = field?.type === 'currency' ? (field.options.currency ?? 'INR') : undefined;
  const key = `${locale ?? ''}|${currency ?? ''}`;
  let style = styles.get(key);
  if (style) return style;
  style = localeSeparators(locale);
  if (currency) {
    const symbols = new Set<string>();
    for (const currencyDisplay of ['symbol', 'narrowSymbol'] as const) {
      try {
        // One decimal place, so the decimal mark shows even for currencies without cents.
        const format = new Intl.NumberFormat(locale, { ...LATN, style: 'currency', currency, currencyDisplay, minimumFractionDigits: 1, maximumFractionDigits: 1 });
        if (currencyDisplay === 'symbol') style = separatorsOf(format);
        for (const p of format.formatToParts(-1234567.5)) if (p.type === 'currency') symbols.add(p.value.replace(/\p{Cf}/gu, ''));
      } catch {
        // A code the browser doesn't know: plain separators, and the code itself.
      }
    }
    style = { ...style, currency, symbols: [...symbols].sort((a, b) => b.length - a.length) };
  }
  styles.set(key, style);
  return style;
}

const FALLBACK_CODES = ['AED', 'AUD', 'BRL', 'CAD', 'CHF', 'CNY', 'DKK', 'EUR', 'GBP', 'HKD', 'INR', 'JPY', 'MXN', 'NOK', 'NZD', 'SEK', 'SGD', 'USD', 'ZAR'];
const FALLBACK_DOLLARS = ['US$', 'A$', 'CA$', 'HK$', 'NZ$', 'MX$', 'NT$', 'R$', 'S$', 'EC$'];

const supportedCodes = () => (typeof Intl.supportedValuesOf === 'function' ? Intl.supportedValuesOf('currency') : FALLBACK_CODES);

let isoCodes: Set<string> | undefined;
function isIsoCode(code: string): boolean {
  isoCodes ??= new Set(supportedCodes());
  return isoCodes.has(code);
}

let dollarForms: Set<string> | undefined;
/** Letters before a dollar sign that name a currency, as Intl writes them: US$, CA$, A$, R$… */
function isDollarForm(text: string): boolean {
  if (!dollarForms) {
    dollarForms = new Set(FALLBACK_DOLLARS);
    if (typeof Intl.supportedValuesOf === 'function') {
      for (const code of supportedCodes()) {
        for (const locale of ['en', 'en-CA', undefined]) {
          const symbol = new Intl.NumberFormat(locale, { style: 'currency', currency: code }).formatToParts(1).find((p) => p.type === 'currency')?.value;
          if (symbol && symbol.length > 1 && symbol.endsWith('$')) dollarForms.add(symbol.toUpperCase());
        }
      }
    }
  }
  return dollarForms.has(text.toUpperCase());
}

/** Written-out currency names that aren't ISO codes. */
const ALIASES = new Set(['RS', 'RS.']);

/**
 * Whether `letters` and `symbols` around a number name a currency: the field's
 * own code, an ISO code, an alias such as Rs., or a dollar form such as US$.
 */
function isCurrency(letters: string, symbols: string, currency: string | undefined): boolean {
  if (letters === '') return true;
  if (symbols !== '') return isDollarForm(letters + symbols);
  const l = letters.toUpperCase();
  return l === currency?.toUpperCase() || isIsoCode(l) || ALIASES.has(l);
}

const PREFIX = /^([A-Za-z]+\.?)?(\p{Sc}*)\s*/u;
const SUFFIX = /\s*([A-Za-z]+\.?)?(\p{Sc}*)$/u;
const MINUS = ['-', '−', '‐', '–'];

/** Digits, separators and a decimal mark as a JavaScript numeral, or undefined when the separators don't fit the locale. */
function normalize(s: string, { group, decimal }: Separators): string | undefined {
  s = s.replace(/[\s'’_]/g, '');
  if (group === '.') {
    // "." only as a real thousands separator, so "1.5" can't silently read as 15.
    const at = s.indexOf(decimal);
    const whole = at < 0 ? s : s.slice(0, at);
    const rest = at < 0 ? '' : s.slice(at + decimal.length);
    const chunks = whole.split('.');
    const grouped = chunks.length > 1 && /^[1-9]\d{0,2}$/.test(chunks[0]) && chunks.slice(1).every((c) => /^\d{3}$/.test(c));
    if (rest.includes('.') || (chunks.length > 1 && !grouped)) return undefined;
    return chunks.join('') + (at < 0 ? '' : `.${rest}`);
  }
  s = s.split(group).join('');
  if (decimal === '.') return s;
  // Neither mark is ".": a "." is the decimal point, unless the locale's mark is there too.
  if (s.includes('.')) return s.includes(decimal) ? undefined : s;
  return s.split(decimal).join('.');
}

/**
 * A number written by a person: a currency sign or code, spaces and thousands
 * separators are dropped. Letters that aren't a currency ("kg", "1.5k", "Q3")
 * and percentages don't fit. `style` defaults to the browser locale's plain
 * numbers, so "1.200,50 €" reads as 1200.5 in de-DE.
 */
export function parseNumber(text: string, style: NumberStyle = numberStyle(null)): number | undefined {
  let s = text.replace(/\p{Cf}/gu, '').trim();
  let negative = false;
  if (/^\(.*\)$/.test(s)) {
    negative = true;
    s = s.slice(1, -1).trim();
  }
  const sign = () => {
    const minus = MINUS.find((m) => s.startsWith(m));
    if (minus) {
      negative = !negative;
      s = s.slice(minus.length).trim();
    } else if (s.startsWith('+')) s = s.slice(1).trim();
  };
  // The field's currency exactly as the locale writes it: "kr", "zł", "S/", "$US".
  const symbol = (atEnd: boolean) => {
    const found = style.symbols?.find((sym) => (atEnd ? s.endsWith(sym) : s.startsWith(sym)));
    if (found) s = (atEnd ? s.slice(0, -found.length) : s.slice(found.length)).trim();
  };
  const affix = (re: RegExp) => {
    const m = re.exec(s)!;
    if (!isCurrency(m[1] ?? '', m[2], style.currency)) return false;
    s = s.slice(0, m.index) + s.slice(m.index + m[0].length);
    return true;
  };
  sign();
  symbol(false);
  sign();
  symbol(true);
  if (!affix(PREFIX)) return undefined; // $, ₹, USD, Rs., US$
  sign();
  if (!affix(SUFFIX)) return undefined; // 12 €, 12 USD
  const numeral = normalize(s, style);
  if (numeral === undefined || !NUMBER.test(numeral)) return undefined;
  const n = Number(numeral);
  return Number.isFinite(n) ? (negative ? -n : n) : undefined;
}

const MONTHS = ['january', 'february', 'march', 'april', 'may', 'june', 'july', 'august', 'september', 'october', 'november', 'december'];

function monthOf(name: string): number | undefined {
  const n = name.toLowerCase().replace(/\.$/, '');
  const i = MONTHS.findIndex((m) => m === n || m.slice(0, 3) === n || (n === 'sept' && m === 'september'));
  return i < 0 ? undefined : i + 1;
}

function isoDate(y: number, m: number, d: number): string | undefined {
  const t = new Date(Date.UTC(y, m - 1, d));
  if (t.getUTCFullYear() !== y || t.getUTCMonth() !== m - 1 || t.getUTCDate() !== d) return undefined;
  return `${String(y).padStart(4, '0')}-${String(m).padStart(2, '0')}-${String(d).padStart(2, '0')}`;
}

/** `2025-09-01`, `Sep 1, 2025` or `1 Sep 2025` as ISO. Without a year, `year` is used. */
export function parseDate(text: string, year = new Date().getFullYear()): string | undefined {
  const s = text.trim().replace(/\s+/g, ' ');
  let m = /^(\d{4})-(\d{1,2})-(\d{1,2})$/.exec(s);
  if (m) return isoDate(+m[1], +m[2], +m[3]);
  m = /^([a-z]+\.?) (\d{1,2})(?:st|nd|rd|th)?(?:,? (\d{4}))?$/i.exec(s);
  if (m) {
    const month = monthOf(m[1]);
    return month ? isoDate(m[3] ? +m[3] : year, month, +m[2]) : undefined;
  }
  m = /^(\d{1,2})(?:st|nd|rd|th)? ([a-z]+\.?),?(?: (\d{4}))?$/i.exec(s);
  if (m) {
    const month = monthOf(m[2]);
    return month ? isoDate(m[3] ? +m[3] : year, month, +m[1]) : undefined;
  }
  return undefined;
}

/**
 * A date and time as the API's UTC form. Text with `Z` or an offset is that
 * instant; anything else is a wall-clock time in `zone`, written as a date
 * parseDate reads and a time like 15:00 or 3:30pm. A date alone is midnight.
 */
export function parseDateTime(text: string, zone: string, year = new Date().getFullYear()): string | undefined {
  const s = text.trim().replace(/\s+/g, ' ');
  if (/^\d{4}-\d{2}-\d{2}[T ]\d{1,2}:\d{2}(?::\d{2}(?:\.\d+)?)?(?:Z|[+-]\d{2}(?::?\d{2})?)$/i.test(s)) {
    const ms = Date.parse(s.replace(' ', 'T'));
    return Number.isNaN(ms) ? undefined : utcIso(ms);
  }
  const day = parseDate(s, year);
  if (day) return fromLocal(day, '00:00', zone) ?? undefined;
  const m = /^(.*?)(?:,|\s|T|\sat\s)+(\d{1,2}(?:[:.]\d{2})?(?::\d{2})?\s*(?:[ap]\.?m?\.?)?)$/i.exec(s);
  if (!m) return undefined;
  const date = parseDate(m[1].replace(/,?\s*at$/i, ''), year);
  const time = parseTime(m[2]);
  return date && time ? (fromLocal(date, time, zone) ?? undefined) : undefined;
}

/** Link titles as the grid copies them: joined with ", ". */
export function splitTitles(text: string): string[] {
  return text.split(',').map((t) => t.trim()).filter(Boolean);
}

export type Parsed = { ok: true; value: CellValue } | { ok: false };

export interface ParseContext {
  users: User[];
  /** For link fields: the target's record IDs by lower-case title. */
  linkIds?: ReadonlyMap<string, string>;
  /** The year for dates written without one. */
  year?: number;
  /** The locale numbers are written in; the browser's when omitted. */
  locale?: string;
  /** Separators that override the locale's, for text that isn't locale-formatted. */
  separators?: Separators;
}

const TRUE_WORDS = new Set(['true', 'yes', 'x', '1', '✓', 'checked']);
const ok = (value: CellValue): Parsed => ({ ok: true, value });
const NO: Parsed = { ok: false };

/** Typed or pasted text as the API value for `field`, or `{ ok: false }` when it doesn't fit. */
export function parseValue(field: Field, text: string, ctx: ParseContext): Parsed {
  const s = text.trim();
  if (field.type === 'checkbox') return ok(TRUE_WORDS.has(s.toLowerCase()));
  if (s === '') return ok(null);
  switch (field.type) {
    case 'text':
    case 'longText':
      return ok(s);
    case 'email': {
      const at = s.indexOf('@');
      return at > 0 && s.indexOf('@', at + 1) < 0 && s.slice(at).includes('.') ? ok(s) : NO;
    }
    case 'url':
      return !/[\s\u0085]/.test(s) && s.includes('.') ? ok(s) : NO;
    case 'phone':
      return /^[\d +\-().]+$/.test(s) && /\d/.test(s) ? ok(s) : NO;
    case 'number':
    case 'currency': {
      const n = parseNumber(s, { ...numberStyle(field, ctx.locale), ...ctx.separators });
      return n === undefined ? NO : ok(n);
    }
    case 'date': {
      const d = parseDate(s, ctx.year);
      return d === undefined ? NO : ok(d);
    }
    case 'dateTime': {
      const d = parseDateTime(s, fieldZone(field), ctx.year);
      return d === undefined ? NO : ok(d);
    }
    case 'singleSelect': {
      const choices = field.options.choices ?? [];
      const choice = choices.find((c) => c.name === s) ?? choices.find((c) => c.name.toLowerCase() === s.toLowerCase());
      return choice ? ok(choice.name) : NO;
    }
    case 'multiSelect': {
      // "Urgent, Travel", the way copy and CSV export write them.
      const choices = field.options.choices ?? [];
      const names: string[] = [];
      for (const part of splitTitles(s)) {
        const choice = choices.find((c) => c.name === part) ?? choices.find((c) => c.name.toLowerCase() === part.toLowerCase());
        if (!choice) return NO;
        if (!names.includes(choice.name)) names.push(choice.name);
      }
      return ok(names.length > 0 ? names : null);
    }
    case 'user': {
      const l = s.toLowerCase();
      const user = ctx.users.find((u) => u.name.toLowerCase() === l || u.email.toLowerCase() === l);
      return user ? ok(user.id) : NO;
    }
    case 'link': {
      const ids: string[] = [];
      for (const title of splitTitles(s)) {
        const id = ctx.linkIds?.get(title.toLowerCase());
        if (!id) return NO;
        if (!ids.includes(id)) ids.push(id);
      }
      return field.options.single && ids.length > 1 ? NO : ok(ids);
    }
    case 'attachment':
      // Files are uploaded, not typed: text never fits.
      return NO;
  }
}
