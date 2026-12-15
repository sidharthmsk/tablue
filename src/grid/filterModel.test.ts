import { describe, expect, it } from 'vitest';
import type { Field, FieldType, Where } from '../../shared/types.ts';
import { countConditions, filteredFields, fromWhere, toWhere, type FlatFilter } from './filterModel.ts';

function field(id: string, type: FieldType): Field {
  return { id, tableId: 'tbl_1', name: id, type, options: {}, primary: false, order: 0, broken: false };
}

const fields = [
  field('fld_name', 'text'),
  field('fld_amt', 'number'),
  field('fld_stat', 'singleSelect'),
  field('fld_done', 'checkbox'),
  field('fld_cli', 'link'),
  field('fld_tags', 'multiSelect'),
];

describe('toWhere', () => {
  it('is null with no complete conditions', () => {
    expect(toWhere({ conjunction: 'and', rows: [] })).toBeNull();
    expect(toWhere({ conjunction: 'and', rows: [{ field: 'fld_name', op: 'contains', value: '' }] })).toBeNull();
  });

  it('sends one condition on its own', () => {
    expect(toWhere({ conjunction: 'and', rows: [{ field: 'fld_name', op: 'contains', value: 'inv' }] }))
      .toEqual({ fld_name: { contains: 'inv' } });
  });

  it('joins several and drops incomplete ones', () => {
    const flat: FlatFilter = {
      conjunction: 'or',
      rows: [
        { field: 'fld_stat', op: 'empty', value: null },
        { field: 'fld_amt', op: 'gt', value: null },
        { field: 'fld_amt', op: 'gt', value: 5 },
        { field: 'fld_done', op: 'is', value: false },
        { field: 'fld_cli', op: 'notEmpty', value: null },
      ],
    };
    expect(toWhere(flat)).toEqual({
      or: [
        { fld_stat: { empty: true } },
        { fld_amt: { gt: 5 } },
        { fld_done: { is: false } },
        { fld_cli: { empty: false } },
      ],
    });
  });
});

describe('fromWhere', () => {
  it('reads what toWhere writes', () => {
    const flat: FlatFilter = {
      conjunction: 'and',
      rows: [
        { field: 'fld_name', op: 'isNot', value: 'x' },
        { field: 'fld_amt', op: 'lte', value: 2 },
        { field: 'fld_stat', op: 'notEmpty', value: null },
      ],
    };
    expect(fromWhere(toWhere(flat), fields)).toEqual(flat);
    expect(fromWhere(null, fields)).toEqual({ conjunction: 'and', rows: [] });
  });

  it('understands shorthand and null values', () => {
    expect(fromWhere({ fld_stat: 'Paid' }, fields)?.rows).toEqual([{ field: 'fld_stat', op: 'is', value: 'Paid' }]);
    expect(fromWhere({ fld_name: { is: null } }, fields)?.rows).toEqual([{ field: 'fld_name', op: 'empty', value: null }]);
    expect(fromWhere({ fld_name: { isNot: '' } }, fields)?.rows).toEqual([{ field: 'fld_name', op: 'notEmpty', value: null }]);
  });

  it('reads and writes link has', () => {
    const flat: FlatFilter = { conjunction: 'and', rows: [{ field: 'fld_cli', op: 'has', value: 'rec_1' }] };
    expect(toWhere(flat)).toEqual({ fld_cli: { has: 'rec_1' } });
    expect(fromWhere({ fld_cli: { has: 'rec_1' } }, fields)).toEqual(flat);
  });

  it('reads and writes multiple select lists, skipping empty ones', () => {
    const flat: FlatFilter = { conjunction: 'or', rows: [
      { field: 'fld_tags', op: 'hasAny', value: ['Urgent', 'Travel'] },
      { field: 'fld_tags', op: 'hasNone', value: ['Software'] },
    ] };
    const w = { or: [{ fld_tags: { hasAny: ['Urgent', 'Travel'] } }, { fld_tags: { hasNone: ['Software'] } }] } as Where;
    expect(toWhere(flat)).toEqual(w);
    expect(fromWhere(w, fields)).toEqual(flat);
    expect(toWhere({ conjunction: 'and', rows: [{ field: 'fld_tags', op: 'hasAll', value: [] }] })).toBeNull();
    expect(fromWhere({ fld_tags: { hasAll: 'Urgent' } } as unknown as Where, fields)).toBeNull();
    expect(fromWhere({ fld_stat: { hasAny: ['Paid'] } } as unknown as Where, fields)).toBeNull();
  });

  it("is null for filters the menu can't show", () => {
    const cases: Where[] = [
      { and: [{ or: [{ fld_stat: 'Paid' }] }] },
      { fld_stat: { in: ['Paid'] } },
      { fld_name: { in: ['INV-1', 'INV-2'] } },
      { '@createdAt': { after: '2025-01-01' } },
      { fld_gone: 'x' },
      { id: { in: ['rec_1'] } },
      { fld_amt: { contains: '1' } },
    ];
    for (const w of cases) expect(fromWhere(w, fields)).toBeNull();
  });
});

describe('countConditions', () => {
  it('counts leaves', () => {
    expect(countConditions(null)).toBe(0);
    expect(countConditions({ fld_name: 'a' })).toBe(1);
    expect(countConditions({ and: [{ fld_name: 'a' }, { or: [{ fld_amt: 1 }, { fld_amt: 2 }] }] })).toBe(3);
  });
});

describe('filteredFields', () => {
  it('finds fields at any depth', () => {
    const w = { and: [{ fld_amt: { gt: 1 } }, { or: [{ fld_stat: { is: 'A' } }, { fld_amt: { lt: 9 } }] }] } as Where;
    expect([...filteredFields(w)].sort()).toEqual(['fld_amt', 'fld_stat']);
    expect(filteredFields(null).size).toBe(0);
  });
});
