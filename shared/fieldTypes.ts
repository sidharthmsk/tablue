import type { Field, FieldType, Table } from './types.ts';

export const FIELD_TYPES: { type: FieldType; label: string }[] = [
  { type: 'text', label: 'Single line text' },
  { type: 'longText', label: 'Long text' },
  { type: 'number', label: 'Number' },
  { type: 'currency', label: 'Currency' },
  { type: 'singleSelect', label: 'Single select' },
  { type: 'multiSelect', label: 'Multiple select' },
  { type: 'date', label: 'Date' },
  { type: 'dateTime', label: 'Date and time' },
  { type: 'checkbox', label: 'Checkbox' },
  { type: 'link', label: 'Link to table' },
  { type: 'user', label: 'User' },
  { type: 'email', label: 'Email' },
  { type: 'phone', label: 'Phone' },
  { type: 'url', label: 'URL' },
  { type: 'attachment', label: 'Attachment' },
];

export function typeLabel(type: FieldType): string {
  return FIELD_TYPES.find((t) => t.type === type)?.label ?? type;
}

/** Short human label, e.g. "Single select · 4 options". */
export function fieldSummary(field: Field, tables: Table[]): string {
  const o = field.options;
  let s: string;
  switch (field.type) {
    case 'link': {
      const t = tables.find((x) => x.id === o.linkTableId);
      s = `Link to ${t?.name ?? 'table'}`;
      break;
    }
    case 'singleSelect':
      s = `Single select · ${o.choices?.length ?? 0} options`;
      break;
    case 'multiSelect':
      s = `Multiple select · ${o.choices?.length ?? 0} options`;
      break;
    case 'currency':
      s = `Currency · ${o.currency ?? 'INR'}`;
      break;
    case 'dateTime':
      s = `Date and time · ${o.timeZone ?? 'UTC'}`;
      break;
    default:
      s = typeLabel(field.type);
  }
  return field.primary ? `${s} · primary` : s;
}

/** Machine-oriented description used in the AI prompt. */
export function fieldSpec(field: Field): string {
  const o = field.options;
  let s: string;
  switch (field.type) {
    case 'text':
      s = 'single line text';
      break;
    case 'longText':
      s = 'long text';
      break;
    case 'number':
      s = `number, ${o.decimals ?? 0} decimals`;
      break;
    case 'currency':
      s = `currency, ${o.currency ?? 'INR'}, ${o.decimals ?? 0} decimals`;
      break;
    case 'singleSelect':
      s = `single select: ${(o.choices ?? []).map((c) => c.name).join(', ')}`;
      break;
    case 'multiSelect':
      s = `multiple select (array of option names): ${(o.choices ?? []).map((c) => c.name).join(', ')}`;
      break;
    case 'date':
      s = 'date, YYYY-MM-DD';
      break;
    case 'dateTime':
      s = `date and time, ISO 8601 in UTC like 2025-09-01T09:30:00Z, shown in ${o.timeZone ?? 'UTC'}`;
      break;
    case 'checkbox':
      s = 'checkbox, true or false';
      break;
    case 'link':
      s = `link to ${o.linkTableId}, ${o.single ? 'one record' : 'many records'} (array of record IDs)`;
      break;
    case 'user':
      s = 'user (user ID)';
      break;
    case 'attachment':
      s = 'attachment (files uploaded in Tablue; read-only here)';
      break;
    default:
      s = field.type;
  }
  return field.primary ? `${s}, primary` : s;
}

/** Types that can be a table's primary field, i.e. a record's title. */
export const PRIMARY_TYPES: FieldType[] = ['text', 'number', 'date', 'dateTime', 'email', 'phone', 'url'];

