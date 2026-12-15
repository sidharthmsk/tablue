import type { Field, Where } from '../../shared/types.ts';
import { fromWhere, opLabel, toWhere, type FilterRow } from './filterModel.ts';
import { formatDate, formatMoney, type CellContext } from './format.ts';

/** One filter condition as a removable chip: "Category" "is" "Food & Drinks". */
export interface Chip {
  index: number;
  field: string;
  name: string;
  op: string;
  value: string | null;
}

/**
 * The chips for a view's filter: null with no filter, 'custom' when it's
 * nested or uses operators the filter menu can't show.
 */
export function chipsOf(where: Where | null, fields: Field[], ctx: CellContext): Chip[] | 'custom' | null {
  if (where === null) return null;
  const flat = fromWhere(where, fields);
  if (!flat) return 'custom';
  return flat.rows.map((row, index) => chip(row, index, fields.find((f) => f.id === row.field)!, ctx));
}

function chip(row: FilterRow, index: number, field: Field, ctx: CellContext): Chip {
  const base = { index, field: field.id, name: field.name };
  if (field.type === 'checkbox' && (row.op === 'is' || row.op === 'isNot')) {
    const on = (row.value === true) === (row.op === 'is');
    return { ...base, op: on ? 'is checked' : 'is not checked', value: null };
  }
  if (row.value === null) return { ...base, op: opLabel(row.op), value: null };
  // "has all of" "Urgent and Travel"; any of and none of read with "or".
  if (Array.isArray(row.value)) return { ...base, op: opLabel(row.op), value: row.value.join(row.op === 'hasAll' ? ' and ' : ' or ') };
  return { ...base, op: opLabel(row.op), value: valueText(field, row.value, ctx) };
}

function valueText(field: Field, value: string | number | boolean, ctx: CellContext): string {
  switch (field.type) {
    case 'number':
    case 'currency':
      return typeof value === 'number' ? formatMoney(field, value) : String(value);
    case 'date':
    case 'dateTime':
      return typeof value === 'string' && /^\d{4}-\d{2}-\d{2}$/.test(value) ? formatDate(value) : String(value);
    case 'user':
      if (value === 'me') return 'Me';
      return ctx.users.find((u) => u.id === value)?.name ?? String(value);
    default:
      return String(value);
  }
}

export function chipText(c: Chip): string {
  return c.value === null ? `${c.name} ${c.op}` : `${c.name} ${c.op} ${c.value}`;
}

/** The filter without its `index`th condition; null once none are left. */
export function removeChip(where: Where, fields: Field[], index: number): Where | null {
  const flat = fromWhere(where, fields);
  if (!flat) return where;
  return toWhere({ ...flat, rows: flat.rows.filter((_, i) => i !== index) });
}
