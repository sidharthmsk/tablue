import type { Field, FieldType, FilterValue, Where } from '../../shared/types.ts';

/** The filter menu's operators. "empty" and "notEmpty" become `{ empty: bool }`. */
export type UiOp = 'is' | 'isNot' | 'contains' | 'gt' | 'gte' | 'lt' | 'lte' | 'before' | 'after' | 'onOrBefore' | 'onOrAfter' | 'has' | 'hasAny' | 'hasAll' | 'hasNone' | 'empty' | 'notEmpty';

export interface FilterRow {
  field: string;
  op: UiOp;
  /** A multiple select's options, for hasAny, hasAll and hasNone. */
  value: string | number | boolean | string[] | null;
}

/** One flat list of conditions joined by a single "and" or "or". */
export interface FlatFilter {
  conjunction: 'and' | 'or';
  rows: FilterRow[];
}

const LABELS: Record<UiOp, string> = {
  is: 'is',
  isNot: 'is not',
  contains: 'contains',
  gt: '>',
  gte: '≥',
  lt: '<',
  lte: '≤',
  before: 'is before',
  after: 'is after',
  onOrBefore: 'is on or before',
  onOrAfter: 'is on or after',
  has: 'includes',
  hasAny: 'has any of',
  hasAll: 'has all of',
  hasNone: 'has none of',
  empty: 'is empty',
  notEmpty: 'is not empty',
};

export function opLabel(op: UiOp): string {
  return LABELS[op];
}

/** The operators the menu offers per type, the default first. */
export function opsFor(type: FieldType): UiOp[] {
  switch (type) {
    case 'text':
    case 'longText':
    case 'email':
    case 'phone':
    case 'url':
      return ['contains', 'is', 'isNot', 'empty', 'notEmpty'];
    case 'number':
    case 'currency':
      return ['is', 'gt', 'gte', 'lt', 'lte', 'empty', 'notEmpty'];
    case 'date':
    case 'dateTime':
      return ['is', 'before', 'after', 'onOrBefore', 'onOrAfter', 'empty', 'notEmpty'];
    case 'singleSelect':
    case 'user':
      return ['is', 'isNot', 'empty', 'notEmpty'];
    case 'checkbox':
      return ['is'];
    case 'link':
      return ['has', 'empty', 'notEmpty'];
    case 'multiSelect':
      return ['hasAny', 'hasAll', 'hasNone', 'empty', 'notEmpty'];
    case 'attachment':
      return ['notEmpty', 'empty'];
  }
}

/** Operators whose value is a list of option names. */
export function isListOp(op: UiOp): boolean {
  return op === 'hasAny' || op === 'hasAll' || op === 'hasNone';
}

export function needsValue(op: UiOp): boolean {
  return op !== 'empty' && op !== 'notEmpty';
}

export function defaultRow(field: Field): FilterRow {
  return { field: field.id, op: opsFor(field.type)[0], value: field.type === 'checkbox' ? true : null };
}

function isComplete(row: FilterRow): boolean {
  if (Array.isArray(row.value)) return row.value.length > 0;
  return !needsValue(row.op) || (row.value !== null && row.value !== '');
}

function condition(row: FilterRow): Where {
  if (row.op === 'empty') return { [row.field]: { empty: true } } as Where;
  if (row.op === 'notEmpty') return { [row.field]: { empty: false } } as Where;
  return { [row.field]: { [row.op]: row.value } } as Where;
}

export function toWhere(f: FlatFilter): Where | null {
  const conditions = f.rows.filter(isComplete).map(condition);
  if (conditions.length === 0) return null;
  if (conditions.length === 1) return conditions[0];
  return f.conjunction === 'and' ? { and: conditions } : { or: conditions };
}

/** The menu's rows for `w`, or null when it's nested or uses operators the menu lacks. */
export function fromWhere(w: Where | null, fields: Field[]): FlatFilter | null {
  if (w === null) return { conjunction: 'and', rows: [] };
  const obj = w as Record<string, unknown>;
  for (const conjunction of ['and', 'or'] as const) {
    const list = obj[conjunction];
    if (!Array.isArray(list)) continue;
    const rows = (list as Where[]).map((x) => toRow(x, fields));
    return rows.every((r) => r !== null) ? { conjunction, rows: rows as FilterRow[] } : null;
  }
  const row = toRow(w, fields);
  return row ? { conjunction: 'and', rows: [row] } : null;
}

function toRow(w: Where, fields: Field[]): FilterRow | null {
  const keys = Object.keys(w);
  if (keys.length !== 1) return null;
  const field = fields.find((f) => f.id === keys[0]);
  if (!field) return null;
  const operand = (w as Record<string, unknown>)[keys[0]];
  let op: string;
  let value: unknown;
  if (operand !== null && typeof operand === 'object' && !Array.isArray(operand)) {
    const ops = Object.keys(operand);
    if (ops.length !== 1) return null;
    op = ops[0];
    value = (operand as Record<string, FilterValue>)[op];
  } else {
    op = 'is';
    value = operand;
  }
  if (op === 'empty') return typeof value === 'boolean' ? { field: field.id, op: value ? 'empty' : 'notEmpty', value: null } : null;
  if ((op === 'is' || op === 'isNot') && (value === null || value === '')) {
    return { field: field.id, op: op === 'is' ? 'empty' : 'notEmpty', value: null };
  }
  if (!opsFor(field.type).includes(op as UiOp)) return null;
  if (isListOp(op as UiOp)) {
    return Array.isArray(value) && value.every((v) => typeof v === 'string') ? { field: field.id, op: op as UiOp, value: [...value] } : null;
  }
  if (Array.isArray(value) || typeof value === 'object') return null;
  return { field: field.id, op: op as UiOp, value: value as FilterRow['value'] };
}

/** Conditions in a filter, for the toolbar's "Filter · 2". */
export function countConditions(w: Where | null): number {
  if (w === null) return 0;
  const obj = w as Record<string, unknown>;
  for (const key of ['and', 'or']) {
    const list = obj[key];
    if (Array.isArray(list)) return (list as Where[]).reduce((n, x) => n + countConditions(x), 0);
  }
  return 1;
}

/** The fields a filter looks at, at any depth, for the header's filter marks. */
export function filteredFields(w: Where | null): Set<string> {
  const out = new Set<string>();
  const walk = (x: Where) => {
    for (const [key, value] of Object.entries(x as Record<string, unknown>)) {
      if ((key === 'and' || key === 'or') && Array.isArray(value)) (value as Where[]).forEach(walk);
      else out.add(key);
    }
  };
  if (w) walk(w);
  return out;
}
