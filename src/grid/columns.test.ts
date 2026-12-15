import { describe, expect, it } from 'vitest';
import type { Field, ViewConfig } from '../../shared/types.ts';
import { defaultWidth, gridColumns, visibleColumns } from './columns.ts';

const field = (id: string, name: string, type: Field['type'], primary = false): Field => ({
  id,
  tableId: 'tbl_test',
  name,
  type,
  primary,
  order: 0,
  broken: false,
  options: {},
});

const config: ViewConfig = {
  hidden: [],
  widths: {},
  rowHeight: 'short',
  filter: null,
  sort: [],
  group: null,
  footer: {},
  stack: null,
  cardFields: [],
  hiddenStacks: [],
  automations: [],
  unassigned: false,
  cover: null,
  dateField: null,
  form: null,
};

const fields = [
  field('fld_invoice', 'Invoice', 'text', true),
  field('fld_client', 'Client', 'text'),
  field('fld_amount', 'Amount', 'currency'),
  field('fld_status', 'Status', 'singleSelect'),
  field('fld_due', 'Due', 'date'),
  field('fld_owner', 'Owner', 'user'),
];

const documentFields = [
  field('fld_title', 'Title', 'text', true),
  field('fld_file', 'File', 'attachment'),
  field('fld_status', 'Status', 'singleSelect'),
  field('fld_type', 'Document type', 'singleSelect'),
  field('fld_correspondent', 'Correspondent', 'link'),
  field('fld_date', 'Document date', 'date'),
];

describe('visibleColumns', () => {
  const columns = gridColumns(fields, config, null);

  it('keeps a partly visible or oversized column instead of rendering blank space', () => {
    expect(visibleColumns(columns, 252, 400)).toEqual([1, 3]);
    expect(visibleColumns(columns, 252, 300)).toEqual([1, 3]);
  });

  it('keeps one column of overscan for smooth horizontal scrolling', () => {
    expect(visibleColumns(columns, 252, 432)).toEqual([1, 3]);
  });
});

describe('phone grid columns', () => {
  it('keeps every visible field in the table order so it remains searchable and scrollable', () => {
    const columns = gridColumns(fields, config, null, true);
    expect(columns.map((c) => c.field.name)).toEqual(['Invoice', 'Client', 'Amount', 'Status', 'Due', 'Owner']);
    expect(columns.map((c) => c.width)).toEqual([84, 127, 86, 85, 65, 96]);
    expect(columns.map((c) => c.left)).toEqual([4, 88, 215, 301, 386, 451]);
  });

  it('still respects hidden fields and ignores wider desktop widths', () => {
    const columns = gridColumns(fields, { ...config, hidden: ['fld_status'], widths: { fld_amount: 104 } }, null, true);
    expect(columns.map((c) => c.field.name)).toEqual(['Invoice', 'Client', 'Amount', 'Due', 'Owner']);
    expect(columns.find((c) => c.field.name === 'Amount')?.width).toBe(86);
  });

  it('widens the lead slot only while selecting so phone checkboxes fit', () => {
    const columns = gridColumns(fields, config, null, true, true);
    expect(columns[0].left).toBe(32);
    expect(columns[1].left).toBe(116);
  });
});

describe('document grid columns', () => {
  it('gives document headers enough room for their full names', () => {
    expect(defaultWidth(field('fld_file', 'File', 'attachment'), true)).toBe(180);
    expect(defaultWidth(field('fld_type', 'Document type', 'singleSelect'), true)).toBe(170);
    expect(defaultWidth(field('fld_correspondent', 'Correspondent', 'link'), true)).toBe(170);
    expect(defaultWidth(field('fld_date', 'Document date', 'date'), true)).toBe(170);
  });

  it('prioritizes triage metadata over the file chip on phone', () => {
    const columns = gridColumns(documentFields, config, null, true, false, true);
    expect(columns.map((c) => c.field.name)).toEqual(['Title', 'Status', 'Document type', 'Correspondent', 'Document date']);
    expect(columns.map((c) => c.width)).toEqual([130, 84, 128, 170, 170]);
    expect(columns.map((c) => c.left)).toEqual([4, 134, 218, 346, 516]);
  });
});
