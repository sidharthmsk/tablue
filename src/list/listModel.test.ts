import { describe, expect, it } from 'vitest';
import type { Field, FieldType } from '../../shared/types.ts';
import type { ColumnSpec } from '../kanban/KanbanColumn.tsx';
import { firstNumericField, orderSections } from './listModel.ts';

const spec = (key: string): ColumnSpec => ({
  key,
  choice: null,
  label: key,
  scope: { fields: [] },
  column: null,
});

const field = (type: FieldType, id: string): Field => ({
  id,
  tableId: 't',
  name: id,
  type,
  options: {},
  primary: false,
  order: 1,
  broken: false,
});

describe('orderSections', () => {
  it('puts the empty group first and keeps the choices in order', () => {
    expect(orderSections([spec('food'), spec('empty'), spec('bills')]).map((s) => s.key)).toEqual(['empty', 'food', 'bills']);
  });

  it('leaves a list with no empty group alone', () => {
    expect(orderSections([spec('food'), spec('bills')]).map((s) => s.key)).toEqual(['food', 'bills']);
  });
});

describe('firstNumericField', () => {
  it('picks the first number or money column', () => {
    expect(firstNumericField([field('date', 'due'), field('currency', 'amount'), field('number', 'count')])?.id).toBe('amount');
  });

  it('finds none in a list of text and dates', () => {
    expect(firstNumericField([field('text', 'name'), field('date', 'due')])).toBeNull();
  });
});
