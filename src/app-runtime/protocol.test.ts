import { expect, it } from 'vitest';
import type { Field, TableGrant, TableSchema } from '../../shared/types.ts';
import { appSchema, openableUrl, sizeMessage, uploadRefusal } from './protocol.ts';

function field(id: string, name: string, primary = false): Field {
  return {
    id,
    tableId: 'tbl_One001',
    name,
    type: 'text',
    options: {},
    primary,
    order: 0,
    broken: false,
  };
}

const schema: TableSchema = {
  table: { id: 'tbl_One001', projectId: 'prj_One001', name: 'Tasks', order: 0, icon: null },
  fields: [
    field('fld_Title1', 'Title', true),
    field('fld_List01', 'List'),
    field('fld_Done01', 'Done'),
    field('fld_Other1', 'Other'),
  ],
  views: [],
};

it('narrows a table to its granted fields in table order, always with the primary', () => {
  const grant: TableGrant = { level: 'write', fields: ['fld_Other1', 'fld_List01'] };
  const out = appSchema(schema, grant, false);
  expect(out.id).toBe('tbl_One001');
  expect(out.level).toBe('write');
  expect(out.fields.map((f) => f.id)).toEqual(['fld_Title1', 'fld_List01', 'fld_Other1']);
});

it('reports every table as read in a draft', () => {
  const out = appSchema(schema, { level: 'write', fields: ['fld_List01'] }, true);
  expect(out.level).toBe('read');
});

it('opens only web, mail and phone links', () => {
  expect(openableUrl('example.com/a')).toBe('https://example.com/a');
  expect(openableUrl('http://example.com')).toBe('http://example.com/');
  expect(openableUrl('mailto:a@b.co')).toBe('mailto:a@b.co');
  expect(openableUrl('tel:+911234')).toBe('tel:+911234');
  expect(openableUrl('javascript:alert(1)')).toBeNull();
  expect(openableUrl('data:text/html,hi')).toBeNull();
  expect(openableUrl('JavaScript:alert(1)')).toBeNull();
  expect(openableUrl('a b.com')).toBeNull();
  expect(openableUrl('')).toBeNull();
});

it('accepts a finite size message, and nothing else', () => {
  expect(sizeMessage({ type: 'size', height: 412.4 })).toBe(412.4);
  expect(sizeMessage({ type: 'size', height: 0 })).toBe(0);
  expect(sizeMessage({ type: 'size', height: Number.POSITIVE_INFINITY })).toBeNull();
  expect(sizeMessage({ type: 'size', height: Number.NaN })).toBeNull();
  expect(sizeMessage({ type: 'size', height: '412' })).toBeNull();
  expect(sizeMessage({ type: 'size' })).toBeNull();
  expect(sizeMessage({ type: 'toast', text: 'hi' })).toBeNull();
  expect(sizeMessage(null)).toBeNull();
  expect(sizeMessage('size')).toBeNull();
});

it('lets an app upload only to a granted attachment field of a table it writes', () => {
  const files: TableSchema = { ...schema, fields: [...schema.fields, { ...field('fld_File01', 'File'), type: 'attachment' }] };
  const write = appSchema(files, { level: 'write', fields: ['fld_File01', 'fld_List01'] }, false);
  expect(uploadRefusal(write, 'fld_File01')).toBeNull();
  expect(uploadRefusal(write, 'fld_List01')?.code).toBe('invalid_request');
  expect(uploadRefusal(write, 'fld_Other1')?.code).toBe('app_forbidden');
  expect(uploadRefusal(appSchema(files, { level: 'read', fields: ['fld_File01'] }, false), 'fld_File01')?.code).toBe('app_forbidden');
  expect(uploadRefusal(appSchema(files, { level: 'write', fields: ['fld_File01'] }, true), 'fld_File01')?.code).toBe('app_forbidden');
  expect(uploadRefusal(undefined, 'fld_File01')?.code).toBe('app_forbidden');
});
