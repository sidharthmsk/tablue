import { describe, expect, it } from 'vitest';
import { PLAIN_SEPARATORS } from '../../shared/paste.ts';
import type { Field, FieldOptions, FieldType, User } from '../../shared/types.ts';
import {
  autoMap, batches, choicesOf, COMMA_DECIMAL, convertRow, guessType, headersOf, mappingProblem, MAX_CHOICES, newFieldRequest, toIsoDate, type ConvertContext,
} from './plan.ts';

const field = (id: string, type: FieldType, name = id, options: FieldOptions = {}): Field => ({
  id, tableId: 'tbl_1', name, type, options, primary: false, order: 0, broken: false,
});
const users: User[] = [{ id: 'usr_a', name: 'Asha Rao', email: 'asha@studio.dev', role: 'admin', active: true, initials: 'AR', color: 'blue' }];
const ctx = (over: Partial<ConvertContext> = {}): ConvertContext => ({ users, linkIds: new Map(), separators: PLAIN_SEPARATORS, dayFirst: true, ...over });

describe('headersOf', () => {
  it('names blank and repeated headings, and pads short header rows', () => {
    expect(headersOf([['Name', '', 'name', 'Name'], ['a', 'b', 'c', 'd', 'e']], true)).toEqual(['Name', 'Column 2', 'name 2', 'Name 3', 'Column 5']);
    expect(headersOf([['a', 'b']], false)).toEqual(['Column 1', 'Column 2']);
    expect(headersOf([], true)).toEqual([]);
  });
});

describe('guessType', () => {
  it.each([
    [['1', '2.5', '-3', ''], 'number'],
    [['1,200', '3,400.50'], 'number'],
    [['2025-09-01', '01/02/2025', 'Sep 3, 2025'], 'date'],
    [['2025-09-01 10:00', '01/02/2025 3:30 pm', '2025-09-03T08:00:00Z'], 'dateTime'],
    [['yes', 'No', 'TRUE'], 'checkbox'],
    [['a@b.co', 'c@d.io'], 'email'],
    [['https://x.dev', 'http://y.org/p?q=1'], 'url'],
    [['one line', 'two\nlines'], 'longText'],
    [['Ada', 'Grace'], 'text'],
    [['', '  '], 'text'],
  ] as [string[], FieldType][])('%j → %s', (values, type) => expect(guessType(values)).toBe(type));

  it('makes a single select of a few values repeated over many rows', () => {
    expect(guessType(Array.from({ length: 12 }, (_, i) => ['Open', 'Done', 'Blocked'][i % 3]))).toBe('singleSelect');
    expect(guessType(['Open', 'Done', 'Open'])).toBe('text');
  });

  it('lets one in ten cells be a typo, which then shows as an error', () => {
    const dates = Array.from({ length: 9 }, (_, i) => `0${i + 1}/01/2026`);
    expect(guessType([...dates, '31/02/2026'])).toBe('date');
    expect(guessType([...dates, 'soon', 'later'])).toBe('text');
    expect(guessType(['1', '2', '3', '4', '5', '6', '7', '8', '9', 'about 10'])).toBe('number');
  });

  it('reads decimal commas when told to', () => {
    expect(guessType(['1,5', '2,75'], COMMA_DECIMAL)).toBe('number');
  });
});

describe('autoMap', () => {
  const fields = [field('fld_name', 'text', 'Name'), field('fld_amt', 'number', 'Amount Due'), { ...field('fld_x', 'text', 'Broken'), broken: true }];
  it('matches fields by name, makes new fields for the rest, skips empty columns', () => {
    const body = [['Ada', '10', '', 'p', '2025-01-01'], ['Grace', '20', '', 'q', '2025-01-02']];
    expect(autoMap(['name', ' amount  due', 'Empty', 'Broken', 'When'], body, fields)).toEqual([
      { kind: 'field', fieldId: 'fld_name' },
      { kind: 'field', fieldId: 'fld_amt' },
      { kind: 'skip' },
      { kind: 'new', name: 'Broken', type: 'text' },
      { kind: 'new', name: 'When', type: 'date' },
    ]);
  });

  it('picks a field only once', () => {
    expect(autoMap(['Name', 'NAME'], [['a', 'b']], fields)[1]).toEqual({ kind: 'new', name: 'NAME', type: 'text' });
  });
});

describe('mappingProblem', () => {
  const fields = [field('fld_name', 'text', 'Name')];
  it('catches a field picked twice, unnamed or taken new fields, and nothing to import', () => {
    expect(mappingProblem([{ kind: 'field', fieldId: 'fld_name' }, { kind: 'field', fieldId: 'fld_name' }], fields)).toMatch(/two columns/);
    expect(mappingProblem([{ kind: 'new', name: ' ', type: 'text' }], fields)).toMatch(/needs a name/);
    expect(mappingProblem([{ kind: 'new', name: 'name', type: 'text' }], fields)).toMatch(/already a field/);
    expect(mappingProblem([{ kind: 'new', name: 'A', type: 'text' }, { kind: 'new', name: 'a', type: 'text' }], fields)).toMatch(/already a field/);
    expect(mappingProblem([{ kind: 'skip' }], fields)).toMatch(/at least one/);
    expect(mappingProblem([{ kind: 'field', fieldId: 'fld_name' }, { kind: 'new', name: 'Price', type: 'number' }], fields)).toBeNull();
  });
});

describe('newFieldRequest', () => {
  it('sizes decimals from the data and gives single selects their options', () => {
    expect(newFieldRequest({ kind: 'new', name: ' Price ', type: 'number' }, ['1.5', '2.25', '1,200'])).toEqual({ name: 'Price', type: 'number', options: { decimals: 2 } });
    expect(newFieldRequest({ kind: 'new', name: 'S', type: 'singleSelect' }, ['Open', 'open', ' Done', ''])).toEqual({
      name: 'S', type: 'singleSelect', options: { choices: [{ name: 'Open', color: 'blue' }, { name: 'Done', color: 'green' }] },
    });
    expect(choicesOf(Array.from({ length: 300 }, (_, i) => `v${i}`))).toHaveLength(MAX_CHOICES);
  });

  it('gives multiple selects the parts between commas, as CSV export writes them', () => {
    expect(newFieldRequest({ kind: 'new', name: 'Tags', type: 'multiSelect' }, ['Urgent, Travel', 'travel', '', 'Software,Urgent'])).toEqual({
      name: 'Tags', type: 'multiSelect', options: { choices: [{ name: 'Urgent', color: 'blue' }, { name: 'Travel', color: 'green' }, { name: 'Software', color: 'orange' }] },
    });
  });
});

describe('toIsoDate', () => {
  it('reads day-first or month-first numeric dates', () => {
    expect(toIsoDate('03/04/2025', true)).toBe('2025-04-03');
    expect(toIsoDate('03/04/2025', false)).toBe('2025-03-04');
    expect(toIsoDate('31.12.2025', true)).toBe('2025-12-31');
    expect(toIsoDate('31/12/2025', false)).toBeUndefined();
    expect(toIsoDate('2025-09-01T10:30:00Z', true)).toBe('2025-09-01');
    expect(toIsoDate('1 Sep 2025', true)).toBe('2025-09-01');
  });
});

describe('convertRow', () => {
  const name = field('fld_name', 'text');
  const n = field('fld_n', 'number');
  const d = field('fld_d', 'date');
  const c = field('fld_c', 'checkbox');
  const s = field('fld_s', 'singleSelect', 'Status', { choices: [{ name: 'Open', color: 'blue' }] });
  const u = field('fld_u', 'user');
  const l = field('fld_l', 'link', 'Client', { linkTableId: 'tbl_2', single: true });
  const targets = [name, n, d, c, s, u, l];

  it('converts each cell the way typing does', () => {
    const linkIds = new Map([['fld_l', new Map([['acme', 'rec_acme']])]]);
    const row = convertRow(['  Ada ', '1,200.5', '03/04/2025', 'yes', 'open', 'asha@studio.dev', 'ACME'], targets, ctx({ linkIds }));
    expect(row).toEqual({
      errors: [],
      fields: { fld_name: 'Ada', fld_n: 1200.5, fld_d: '2025-04-03', fld_c: true, fld_s: 'Open', fld_u: 'usr_a', fld_l: ['rec_acme'] },
    });
  });

  it('leaves empty cells out and sends cells that do not fit as empty, by column', () => {
    const row = convertRow(['', 'lots', 'someday', 'maybe', 'Closed', 'Nobody', 'Globex', 'extra'], targets, ctx());
    expect(row.fields).toEqual({ fld_n: null, fld_d: null, fld_c: null, fld_s: null, fld_u: null, fld_l: null });
    expect(row.errors.map((e) => e.col)).toEqual([1, 2, 3, 4, 5, 6]);
    expect(row.errors[3].message).toBe('Status has no option "Closed"');
  });

  it('splits a multiple select cell at commas and names options it lacks', () => {
    const tags = field('fld_t', 'multiSelect', 'Tags', { choices: [{ name: 'Urgent', color: 'red' }, { name: 'Travel', color: 'blue' }] });
    expect(convertRow(['travel, Urgent'], [tags], ctx())).toEqual({ fields: { fld_t: ['Travel', 'Urgent'] }, errors: [] });
    expect(convertRow(['Urgent, Home, Gym'], [tags], ctx()).errors).toEqual([{ col: 0, message: 'Tags has no option "Home", "Gym"' }]);
  });

  it('reads "no" as an unticked box and skips columns without a target', () => {
    expect(convertRow(['no', 'x'], [c, null], ctx()).fields).toEqual({ fld_c: false });
  });

  it('reads dates and times day first or month first, on the field clock', () => {
    const m = field('fld_m', 'dateTime', 'Meeting', { timeZone: 'Asia/Kolkata' });
    expect(convertRow(['03/04/2025 3:30 pm'], [m], ctx()).fields).toEqual({ fld_m: '2025-04-03T10:00:00Z' });
    expect(convertRow(['2025-04-03T10:00:00Z'], [m], ctx()).fields).toEqual({ fld_m: '2025-04-03T10:00:00Z' });
    expect(convertRow(['2025-04-03 15:30'], [m], ctx()).fields).toEqual({ fld_m: '2025-04-03T10:00:00Z' });
    expect(convertRow(['later'], [m], ctx()).errors[0].message).toContain("isn't a date and time");
  });

  it('uses the chosen number separators', () => {
    expect(convertRow(['1.234,5'], [n], ctx({ separators: COMMA_DECIMAL })).fields).toEqual({ fld_n: 1234.5 });
  });
});

describe('batches', () => {
  it('splits by count and by size, keeping order', () => {
    expect(batches([1, 2, 3, 4, 5], 2)).toEqual([[1, 2], [3, 4], [5]]);
    expect(batches(['aaaa', 'bbbb', 'cc'], 10, 14)).toEqual([['aaaa', 'bbbb'], ['cc']]);
    expect(batches(['toolarge'], 10, 1)).toEqual([['toolarge']]);
    expect(batches([], 10)).toEqual([]);
  });
});
