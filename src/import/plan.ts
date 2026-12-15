/** Turning CSV columns into fields and cells into record values (#60). */
import { browserZone } from '../../shared/dateTime.ts';
import { parseDate, parseNumber, parseValue, PLAIN_SEPARATORS, splitTitles, type Separators } from '../../shared/paste.ts';
import { typeLabel } from '../../shared/fieldTypes.ts';
import type { CellValue, Choice, CreateFieldRequest, Field, FieldType, TagColor, User } from '../../shared/types.ts';

/** Where one CSV column goes. */
export type Target =
  | { kind: 'skip' }
  | { kind: 'field'; fieldId: string }
  | { kind: 'new'; name: string; type: FieldType };

/** The types a column can create a field as. Links and users map onto existing fields only. */
export const NEW_FIELD_TYPES: FieldType[] = ['text', 'longText', 'number', 'currency', 'date', 'dateTime', 'checkbox', 'singleSelect', 'multiSelect', 'email', 'url', 'phone'];

/** A single select made from a column gets at most this many options (the server's limit). */
export const MAX_CHOICES = 200;

/** Decimal comma separators, as semicolon CSVs from European Excel write numbers. */
export const COMMA_DECIMAL: Separators = { group: '.', decimal: ',' };

/** Column headings: the first row's cells, or "Column 1", "Column 2"…; blank and repeated ones are numbered. */
export function headersOf(rows: string[][], hasHeader: boolean): string[] {
  const width = Math.max(0, ...rows.map((r) => r.length));
  const first = hasHeader ? (rows[0] ?? []) : [];
  const seen = new Map<string, number>();
  return Array.from({ length: width }, (_, i) => {
    let name = (first[i] ?? '').trim() || `Column ${i + 1}`;
    const key = name.toLowerCase();
    const n = (seen.get(key) ?? 0) + 1;
    seen.set(key, n);
    if (n > 1) name = `${name} ${n}`;
    return name;
  });
}

/** The cells of column `col`, header excluded. */
export function columnValues(body: string[][], col: number): string[] {
  return body.map((r) => r[col] ?? '');
}

const CHECK_WORDS = new Set(['true', 'false', 'yes', 'no', 'y', 'n', 'x', '✓', 'checked', 'unchecked']);

/**
 * The type a new field for these cells should be: the narrowest one the
 * non-empty cells fit. Numbers, dates, emails and URLs need nine in ten to
 * fit, so one typo doesn't make a text field (the typo is flagged instead).
 * Few distinct values repeated over many rows make a single select.
 */
export function guessType(values: string[], separators: Separators = PLAIN_SEPARATORS): FieldType {
  const cells = values.map((v) => v.trim()).filter(Boolean);
  if (cells.length === 0) return 'text';
  const all = (test: (s: string) => boolean) => cells.every(test);
  const most = (test: (s: string) => boolean) => cells.filter(test).length >= cells.length * 0.9;
  if (all((s) => CHECK_WORDS.has(s.toLowerCase())) && cells.some((s) => !/^x$/i.test(s))) return 'checkbox';
  if (most((s) => parseNumber(s, separators) !== undefined)) return 'number';
  if (most((s) => splitTime(s) !== undefined)) return 'dateTime';
  if (most((s) => toIsoDate(s, true) !== undefined || toIsoDate(s, false) !== undefined)) return 'date';
  if (most((s) => /^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(s))) return 'email';
  if (most((s) => /^https?:\/\/\S+$/i.test(s))) return 'url';
  if (cells.some((s) => s.includes('\n') || s.length > 255)) return 'longText';
  const distinct = new Set(cells);
  if (cells.length >= 10 && distinct.size <= Math.min(20, cells.length / 3)) return 'singleSelect';
  return 'text';
}

/**
 * Each column's target to start with: the field of the same name (ignoring
 * case and spaces), else a new field of the guessed type, or skipped when the
 * column is empty. No field is picked twice.
 */
export function autoMap(headers: string[], body: string[][], fields: Field[], separators: Separators = PLAIN_SEPARATORS): Target[] {
  const norm = (s: string) => s.trim().toLowerCase().replace(/\s+/g, ' ');
  const taken = new Set<string>();
  return headers.map((h, col) => {
    const values = columnValues(body, col);
    const field = fields.find((f) => !f.broken && !taken.has(f.id) && norm(f.name) === norm(h));
    if (field) {
      taken.add(field.id);
      return { kind: 'field', fieldId: field.id };
    }
    if (values.every((v) => v.trim() === '')) return { kind: 'skip' };
    return { kind: 'new', name: h, type: guessType(values, separators) };
  });
}

/** What's wrong with a mapping, if anything: a field picked twice, a new field without a name or with a taken one. */
export function mappingProblem(targets: Target[], fields: Field[]): string | null {
  const used = new Set<string>();
  const names = new Set(fields.map((f) => f.name.trim().toLowerCase()));
  for (const t of targets) {
    if (t.kind === 'field') {
      if (used.has(t.fieldId)) return `${fields.find((f) => f.id === t.fieldId)?.name ?? 'A field'} is picked for two columns.`;
      used.add(t.fieldId);
    } else if (t.kind === 'new') {
      const n = t.name.trim().toLowerCase();
      if (!n) return 'Each new field needs a name.';
      if (names.has(n)) return `There's already a field named ${t.name.trim()}.`;
      names.add(n);
    }
  }
  if (!targets.some((t) => t.kind !== 'skip')) return 'Pick at least one column to import.';
  return null;
}

/**
 * The request that makes a new field. A single select gets the column's
 * distinct values as options; a multiple select, the distinct parts between
 * commas, as CSV export writes them.
 */
export function newFieldRequest(target: Extract<Target, { kind: 'new' }>, values: string[]): CreateFieldRequest {
  const name = target.name.trim();
  switch (target.type) {
    case 'number':
      return { name, type: 'number', options: { decimals: Math.min(8, Math.max(0, ...values.map(decimalsOf))) } };
    case 'currency':
      return { name, type: 'currency', options: { currency: 'INR', decimals: 2 } };
    case 'singleSelect':
      return { name, type: 'singleSelect', options: { choices: choicesOf(values) } };
    // Times without a zone are read on this browser's clock.
    case 'dateTime':
      return { name, type: 'dateTime', options: { timeZone: browserZone() } };
    case 'multiSelect':
      return { name, type: 'multiSelect', options: { choices: choicesOf(values.flatMap(splitTitles)) } };
    default:
      return { name, type: target.type };
  }
}

function decimalsOf(text: string): number {
  const m = /[.,](\d+)\s*$/.exec(text.trim());
  // "1,200" is a thousands separator, not three decimals.
  return m && m[1].length !== 3 ? m[1].length : 0;
}

const COLORS: TagColor[] = ['blue', 'green', 'orange', 'purple', 'red', 'yellow', 'gray'];

/** Distinct values in first-seen order, as options, up to MAX_CHOICES. */
export function choicesOf(values: string[]): Choice[] {
  const seen = new Map<string, string>();
  for (const v of values) {
    const s = v.trim();
    if (s && !seen.has(s.toLowerCase())) seen.set(s.toLowerCase(), s);
    if (seen.size >= MAX_CHOICES) break;
  }
  return [...seen.values()].map((name, i) => ({ name, color: COLORS[i % COLORS.length] }));
}

/** "01/09/2025 10:30" or "2025-09-01T10:30:00Z" as its date and the rest, when the date reads either way round. */
function splitTime(text: string): { date: string; rest: string } | undefined {
  const m = /^(.+?)[ T](\d{1,2}[:.]\d{2}.*)$/.exec(text.trim());
  if (!m) return undefined;
  const date = toIsoDate(m[1], true) ?? toIsoDate(m[1], false);
  return date ? { date: m[1], rest: m[2] } : undefined;
}

/** d/m/y or m/d/y with /, . or -, and a 4-digit year, as ISO. Other dates go to parseDate. */
export function toIsoDate(text: string, dayFirst: boolean): string | undefined {
  const s = text.trim();
  const m = /^(\d{1,2})[/.-](\d{1,2})[/.-](\d{4})$/.exec(s);
  if (m) {
    const [d, mo] = dayFirst ? [+m[1], +m[2]] : [+m[2], +m[1]];
    return parseDate(`${m[3]}-${mo}-${d}`);
  }
  // ISO with a time, as many exports write it: the date part.
  const t = /^(\d{4}-\d{2}-\d{2})[T ]\d{2}:\d{2}/.exec(s);
  return parseDate(t ? t[1] : s);
}

export interface ConvertContext {
  users: User[];
  /** For link fields: target record IDs by lower-case title, per field ID. */
  linkIds: ReadonlyMap<string, ReadonlyMap<string, string>>;
  separators: Separators;
  /** 03/04/2025 is 3 April (true) or March 4 (false). */
  dayFirst: boolean;
}

export interface CellError {
  col: number;
  message: string;
}

export interface ConvertedRow {
  fields: Record<string, CellValue>;
  errors: CellError[];
}

function misfit(field: Field, text: string): string {
  switch (field.type) {
    case 'number':
    case 'currency':
      return `"${text}" isn't a number`;
    case 'date':
      return `"${text}" isn't a date. Use 2025-09-01, 01/09/2025 or Sep 1, 2025`;
    case 'dateTime':
      return `"${text}" isn't a date and time. Use 2025-09-01 15:00 or 01/09/2025 3:00 pm`;
    case 'singleSelect':
      return `${field.name} has no option "${text}"`;
    case 'multiSelect': {
      const names = new Set((field.options.choices ?? []).map((c) => c.name.toLowerCase()));
      const missing = splitTitles(text).filter((t) => !names.has(t.toLowerCase()));
      return `${field.name} has no option ${missing.map((t) => `"${t}"`).join(', ')}`;
    }
    case 'user':
      return `No one named "${text}" is in this workspace`;
    case 'link': {
      const missing = splitTitles(text).length > 1 && field.options.single ? 'only one record can be linked' : 'no single record has that title';
      return `"${text}": ${missing}`;
    }
    default:
      return `"${text}" isn't a valid ${typeLabel(field.type).toLowerCase()}`;
  }
}

/**
 * One CSV row as record values, using the same parsing as typing and pasting.
 * Empty cells are left out, so the record gets that field's default, or stays
 * empty when it has none; a checkbox only gets a value when the cell has one.
 * A cell that doesn't fit its field is sent as empty, so it never takes the
 * default the dialog said it would leave alone.
 */
export function convertRow(cells: string[], targets: (Field | null)[], ctx: ConvertContext): ConvertedRow {
  const fields: Record<string, CellValue> = {};
  const errors: CellError[] = [];
  targets.forEach((field, col) => {
    if (!field) return;
    const raw = cells[col] ?? '';
    if (raw.trim() === '') return;
    let text = raw;
    if (field.type === 'date') text = toIsoDate(raw, ctx.dayFirst) ?? raw;
    if (field.type === 'dateTime') {
      const split = splitTime(raw);
      const date = split && toIsoDate(split.date, ctx.dayFirst);
      text = split && date ? `${date}${/^\d{1,2}:\d{2}(:\d{2})?(\.\d+)?(Z|[+-]\d{2}(:?\d{2})?)$/i.test(split.rest) ? 'T' : ' '}${split.rest}` : (toIsoDate(raw, ctx.dayFirst) ?? raw);
    }
    if (field.type === 'checkbox') {
      const l = raw.trim().toLowerCase();
      if (['false', 'no', 'n', '0', 'unchecked'].includes(l)) {
        fields[field.id] = false;
        return;
      }
      if (['true', 'yes', 'y', 'x', '1', '✓', 'checked'].includes(l)) fields[field.id] = true;
      else {
        fields[field.id] = null;
        errors.push({ col, message: `"${raw.trim()}" isn't yes or no` });
      }
      return;
    }
    const parsed = parseValue(field, text, { users: ctx.users, linkIds: ctx.linkIds.get(field.id), separators: ctx.separators });
    if (parsed.ok) fields[field.id] = parsed.value;
    else {
      fields[field.id] = null;
      errors.push({ col, message: misfit(field, raw.trim()) });
    }
  });
  return { fields, errors };
}

/** Split into batches of at most `rows` records and roughly `bytes` of JSON, for the import endpoint. */
export function batches<T>(items: T[], rows = 500, bytes = 4 * 1024 * 1024): T[][] {
  const out: T[][] = [];
  let batch: T[] = [];
  let size = 0;
  for (const item of items) {
    const n = JSON.stringify(item).length;
    if (batch.length > 0 && (batch.length >= rows || size + n > bytes)) {
      out.push(batch);
      batch = [];
      size = 0;
    }
    batch.push(item);
    size += n;
  }
  if (batch.length > 0) out.push(batch);
  return out;
}
