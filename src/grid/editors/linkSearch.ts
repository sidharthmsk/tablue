import { parseValue, PLAIN_SEPARATORS } from '../../../shared/paste.ts';
import type { CellValue, Field, FieldType, QueryRequest, QueryResponse, TableSchema, Where } from '../../../shared/types.ts';
import { api } from '../../api.ts';
import { loadTable, tables } from '../../stores/tables.ts';
import { cellText } from '../format.ts';

export interface RecordOption {
  id: string;
  /** The primary value, or null when it's empty. */
  title: string | null;
  /** One or two other values, to tell similar records apart. */
  detail?: string;
}

const MAX_TITLES = 500;

async function schemaOf(tableId: string): Promise<TableSchema | undefined> {
  if (!tables.get()[tableId]) await loadTable(tableId);
  return tables.get()[tableId];
}

/** A table's primary field, loading its schema when this tab hasn't yet. */
export async function primaryField(tableId: string): Promise<Field | undefined> {
  return (await schemaOf(tableId))?.fields.find((f) => f.primary && !f.broken);
}

const titleOf = (value: CellValue | undefined): string | null => (value === null || value === undefined || value === '' ? null : String(value));

function query(tableId: string, req: QueryRequest) {
  return api<QueryResponse>('POST', `/tables/${tableId}/records/query`, req);
}

const TEXT_LIKE = new Set<FieldType>(['text', 'longText', 'email', 'phone', 'url']);

/**
 * Up to 20 records of a table matching `text` (everything when it's empty).
 * The query's search only reads text columns, so a number or date primary
 * matches text that parses as its value exactly; other text searches the table's text columns.
 */
export async function searchRecords(tableId: string, text: string): Promise<RecordOption[]> {
  const schema = await schemaOf(tableId);
  const primary = schema?.fields.find((f) => f.primary && !f.broken);
  // A couple of short fields to show under each title.
  const extra = (schema?.fields ?? []).filter((f) => !f.primary && !f.broken && !['link', 'user', 'longText', 'checkbox'].includes(f.type)).slice(0, 2);
  const req: QueryRequest = { fields: [...(primary ? [primary.id] : []), ...extra.map((f) => f.id)], limit: 20 };
  if (text && (!primary || TEXT_LIKE.has(primary.type))) req.search = text;
  else if (text && primary) {
    // Titles show numbers as the server writes them ("1200.5"), whatever the locale.
    // So a de-DE user's "1,5" reads as 15 here; titles never show "1,5".
    const parsed = parseValue(primary, text, { users: [], separators: PLAIN_SEPARATORS });
    if (parsed.ok && parsed.value !== null) req.where = { [primary.id]: { is: parsed.value } } as Where;
    else req.search = text;
  }
  const res = await query(tableId, req);
  return res.records.map((r) => ({
    id: r.id,
    title: primary ? titleOf(r.fields[primary.id]) : null,
    detail: extra
      .map((f) => {
        const text = cellText(f, r.fields[f.id], { users: [], titles: {} });
        // A choice reads on its own; a bare number or date needs its field's name.
        return !text || f.type === 'singleSelect' || f.type === 'email' || f.type === 'url' ? text : `${f.name}: ${text}`;
      })
      .filter(Boolean)
      .join(' · ') || undefined,
  }));
}

/** Titles of the given records, by ID. */
export async function fetchTitles(tableId: string, ids: string[]): Promise<Record<string, string | null>> {
  const primary = await primaryField(tableId);
  const where: Where = { id: { in: ids.slice(0, MAX_TITLES) } };
  const res = await query(tableId, { where, fields: primary ? [primary.id] : [], limit: MAX_TITLES });
  return Object.fromEntries(res.records.map((r) => [r.id, primary ? titleOf(r.fields[primary.id]) : null]));
}

/**
 * Record IDs for pasted link titles, in one query: lower-case title → ID.
 * Titles are read as the primary field's type, so "42,000" finds 42000.
 * Titles that match no record, or more than one, are left out.
 */
export async function findByTitles(tableId: string, titles: string[]): Promise<Map<string, string>> {
  const found = new Map<string, string>();
  const primary = await primaryField(tableId);
  if (!primary) return found;
  const wanted = new Map<string, CellValue>();
  for (const title of titles.slice(0, MAX_TITLES)) {
    const parsed = parseValue(primary, title, { users: [], separators: PLAIN_SEPARATORS });
    if (parsed.ok && parsed.value !== null) wanted.set(title.toLowerCase(), parsed.value);
  }
  if (wanted.size === 0) return found;
  const values = [...new Set(wanted.values())];
  const where: Where = { or: values.map((v) => ({ [primary.id]: { is: v } }) as Where) };
  const res = await query(tableId, { where, fields: [primary.id], limit: MAX_TITLES });
  const same = (a: CellValue | undefined, b: CellValue) =>
    typeof a === 'string' && typeof b === 'string' ? a.toLowerCase() === b.toLowerCase() : a === b;
  for (const [title, value] of wanted) {
    const hits = res.records.filter((r) => same(r.fields[primary.id], value));
    if (hits.length === 1) found.set(title, hits[0].id);
  }
  return found;
}
