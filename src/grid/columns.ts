import type { Field, FieldType, ViewConfig } from '../../shared/types.ts';

/** The slot before the primary column: a hover checkbox that selects or drags its row. */
export const LEAD_WIDTH = 32;
export const MOBILE_LEAD_WIDTH = 4;
export const ADD_WIDTH = 44;
/** The record sheet's width, as `.tb-sheet` sets it. */
export const SHEET_WIDTH = 480;

const WIDTHS: Record<FieldType, number> = {
  text: 180,
  longText: 260,
  number: 120,
  currency: 130,
  singleSelect: 140,
  multiSelect: 220,
  date: 140,
  dateTime: 190,
  checkbox: 90,
  link: 200,
  user: 160,
  email: 200,
  phone: 150,
  url: 200,
  attachment: 200,
};

const DOCUMENT_WIDTHS: Record<string, number> = { File: 180, 'Document type': 170, Correspondent: 170, Tags: 170, 'Document date': 170 };

/** Compact phone widths; every visible field stays in the horizontal scroll area. */
const PHONE_WIDTHS: Record<FieldType, number> = {
  text: 127,
  longText: 132,
  number: 80,
  currency: 86,
  singleSelect: 85,
  multiSelect: 120,
  date: 65,
  dateTime: 110,
  checkbox: 64,
  link: 104,
  user: 96,
  email: 120,
  phone: 104,
  url: 104,
  attachment: 180,
};

/** The type's width, widened so the header's name fits beside its icon (up to 320). */
export function defaultWidth(field: Field, document = false, narrowDocument = false): number {
  if (document) {
    if (narrowDocument && field.primary) return 130;
    if (narrowDocument && field.name === 'Status') return 84;
    if (narrowDocument && field.name === 'Document type') return 128;
    return DOCUMENT_WIDTHS[field.name] ?? WIDTHS[field.type];
  }
  const base = field.primary ? 220 : WIDTHS[field.type];
  return Math.max(base, Math.min(320, Math.ceil(field.name.length * 7.5 + 48)));
}

export interface Column {
  field: Field;
  width: number;
  /** From the grid's left edge, the lead slot included. */
  left: number;
}

/** The scrolling columns overlapping [left, right), plus one either side, as [from, to). */
export function visibleColumns(columns: Column[], left: number, right: number): [number, number] {
  let from = 1;
  while (from < columns.length && columns[from].left + columns[from].width <= left) from++;
  let to = from;
  while (to < columns.length && columns[to].left < right) to++;
  return [Math.max(1, from - 1), Math.min(columns.length, to + 1)];
}

/** The primary field first, then the others in order, minus hidden ones. */
export function gridColumns(fields: Field[], config: ViewConfig, resizing: { id: string; width: number } | null, narrow = false, selecting = false, document = false): Column[] {
  const primary = fields.find((f) => f.primary);
  const phoneDocument = narrow && document;
  const visible = fields.filter((f) => !f.primary && !config.hidden.includes(f.id) && !(phoneDocument && f.name === 'File'));
  const ordered = [
    ...(primary ? [primary] : []),
    ...visible,
  ];
  let left = narrow && !selecting ? MOBILE_LEAD_WIDTH : LEAD_WIDTH;
  return ordered.map((field) => {
    // A sorted column's arrow needs room, so its name isn't cut off.
    const arrow = config.sort.some((s) => s.field === field.id) ? 16 : 0;
    const base = phoneDocument
      ? defaultWidth(field, true, true) + arrow
      : narrow
        ? (field.primary ? 84 : PHONE_WIDTHS[field.type]) + arrow
        : (config.widths[field.id] ?? defaultWidth(field, document) + arrow);
    const width = resizing?.id === field.id ? resizing.width : base;
    const col = { field, width, left };
    left += width;
    return col;
  });
}

/** Links to many records and attachments can't be sorted or grouped, and broken fields have no column. */
export function isSortable(field: Field): boolean {
  return !field.broken && field.type !== 'attachment' && !(field.type === 'link' && !field.options.single);
}
