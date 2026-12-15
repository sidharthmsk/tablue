import { describe, expect, it } from 'vitest';
import type { Field, FieldType, User, Where } from '../../shared/types.ts';
import { chipsOf, chipText, removeChip } from './chips.ts';
import { formatDate } from './format.ts';

function field(id: string, name: string, type: FieldType, options: Field['options'] = {}): Field {
  return { id, tableId: 't', name, type, options, primary: false, order: 0, broken: false };
}
const fields = [
  field('cat', 'Category', 'singleSelect', { choices: [{ id: 'c1', name: 'Food & Drinks', color: 'red' }] }),
  field('paid', 'Paid with', 'singleSelect', { choices: [{ id: 'c2', name: 'Credit Card', color: 'blue' }] }),
  field('amt', 'Amount', 'currency', { currency: 'INR', decimals: 2 }),
  field('who', 'Owner', 'user'),
  field('ok', 'Reimbursable', 'checkbox'),
  field('day', 'Date', 'date'),
  field('note', 'Notes', 'text'),
  field('tags', 'Tags', 'multiSelect', { choices: [{ id: 'c3', name: 'Urgent', color: 'red' }, { id: 'c4', name: 'Travel', color: 'blue' }] }),
];
const users = [{ id: 'usr_1', name: 'Asha Rao', active: true } as User];
const ctx = { users, titles: {} };
const three: Where = { and: [{ cat: { is: 'Food & Drinks' } }, { paid: { is: 'Credit Card' } }, { amt: { gt: 100 } }] } as Where;
const texts = (w: Where | null) => {
  const chips = chipsOf(w, fields, ctx);
  return Array.isArray(chips) ? chips.map(chipText) : chips;
};

describe('chipsOf', () => {
  it('gives one chip per condition', () => {
    expect(texts(three)).toEqual(['Category is Food & Drinks', 'Paid with is Credit Card', 'Amount > ₹100.00']);
  });
  it('lists a multiple select condition\'s options', () => {
    expect(texts({ and: [{ tags: { hasAll: ['Urgent', 'Travel'] } }, { tags: { hasAny: ['Urgent', 'Travel'] } }, { tags: { hasNone: ['Travel'] } }] } as Where))
      .toEqual(['Tags has all of Urgent and Travel', 'Tags has any of Urgent or Travel', 'Tags has none of Travel']);
  });
  it('reads an or', () => {
    expect(texts({ or: [{ note: { contains: 'uber' } }, { amt: { lt: 5 } }] } as Where)).toEqual(['Notes contains uber', 'Amount < ₹5.00']);
  });
  it('gives up on nesting', () => {
    expect(chipsOf({ and: [{ or: [{ amt: { gt: 1 } }, { amt: { lt: 0 } }] }] } as Where, fields, ctx)).toBe('custom');
  });
  it('is null with no filter', () => {
    expect(chipsOf(null, fields, ctx)).toBeNull();
  });
  it('names people', () => {
    expect(texts({ who: { is: 'usr_1' } } as Where)).toEqual(['Owner is Asha Rao']);
    expect(texts({ who: { is: 'me' } } as Where)).toEqual(['Owner is Me']);
  });
  it('reads checkboxes without a value', () => {
    const [on] = chipsOf({ ok: { is: true } } as Where, fields, ctx) as ReturnType<typeof chipsOf> & object[];
    expect(on).toMatchObject({ op: 'is checked', value: null });
    expect(texts({ ok: { is: false } } as Where)).toEqual(['Reimbursable is not checked']);
  });
  it('reads empty without a value', () => {
    const [c] = chipsOf({ note: { empty: true } } as Where, fields, ctx) as object[];
    expect(c).toMatchObject({ op: 'is empty', value: null });
  });
  it('formats dates', () => {
    expect(texts({ day: { after: '2025-03-01' } } as Where)).toEqual([`Date is after ${formatDate('2025-03-01')}`]);
  });
  it('shows an unknown choice as it is', () => {
    expect(texts({ cat: { is: 'Travel' } } as Where)).toEqual(['Category is Travel']);
  });
});

describe('removeChip', () => {
  it('keeps the rest in order', () => {
    expect(removeChip(three, fields, 1)).toEqual({ and: [{ cat: { is: 'Food & Drinks' } }, { amt: { gt: 100 } }] });
  });
  it('clears the last one', () => {
    expect(removeChip({ amt: { gt: 100 } } as Where, fields, 0)).toBeNull();
  });
});
