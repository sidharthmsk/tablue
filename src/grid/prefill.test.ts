import { describe, expect, it } from 'vitest';
import type { Field, FieldType, Where } from '../../shared/types.ts';
import { prefill } from './prefill.ts';

function field(id: string, type: FieldType, broken = false): Field {
  const options = type === 'singleSelect' || type === 'multiSelect' ? { choices: [{ id: 'cho_1', name: 'Paid', color: 'green' as const }, { id: 'cho_2', name: 'Sent', color: 'blue' as const }] } : {};
  return { id, tableId: 'tbl_1', name: id, type, options, primary: false, order: 0, broken };
}

const fields = [
  field('fld_name', 'text'),
  field('fld_amt', 'number'),
  field('fld_stat', 'singleSelect'),
  field('fld_done', 'checkbox'),
  field('fld_own', 'user'),
  field('fld_cli', 'link'),
  field('fld_old', 'text', true),
  field('fld_mail', 'email'),
  field('fld_tags', 'multiSelect'),
];
const fill = (w: Where | null) => prefill(w, fields, 'usr_me');

describe('prefill', () => {
  it('copies every is condition of a top-level and', () => {
    expect(fill({ and: [{ fld_stat: { is: 'Paid' } }, { fld_amt: { is: 5 } }, { fld_done: true }] }))
      .toEqual({ fld_stat: 'Paid', fld_amt: 5, fld_done: true });
  });

  it('copies a lone condition, shorthand or not', () => {
    expect(fill({ fld_stat: 'Sent' })).toEqual({ fld_stat: 'Sent' });
    expect(fill({ fld_name: { is: 'Acme' } })).toEqual({ fld_name: 'Acme' });
  });

  it('turns "me" into the current user', () => {
    expect(fill({ fld_own: { is: 'me' } })).toEqual({ fld_own: 'usr_me' });
    expect(fill({ fld_own: 'usr_x' })).toEqual({ fld_own: 'usr_x' });
  });

  it('copies nothing from or, other operators, empties, links, ids, nesting and unknown or broken fields', () => {
    expect(fill(null)).toEqual({});
    expect(fill({ or: [{ fld_stat: 'Paid' }, { fld_stat: 'Sent' }] })).toEqual({});
    expect(fill({ and: [
      { fld_amt: { gt: 5 } },
      { fld_stat: { isNot: 'Paid' } },
      { fld_name: { is: null } },
      { fld_name: { is: '' } },
      { fld_cli: { has: 'rec_1' } },
      { id: { is: 'rec_1' } },
      { or: [{ fld_stat: 'Paid' }] },
      { fld_gone: 'x' },
      { fld_old: 'x' },
    ] })).toEqual({});
  });

  it('keeps the first value when a field repeats, and skips values of the wrong type', () => {
    expect(fill({ and: [{ fld_stat: 'Paid' }, { fld_stat: 'Sent' }] })).toEqual({ fld_stat: 'Paid' });
    expect(fill({ and: [{ fld_amt: { is: 'five' } }, { fld_done: { is: 'yes' } }, { fld_name: { is: 3 } }] })).toEqual({});
  });

  it('drops values the server would refuse to write, and uses the exact choice name', () => {
    expect(fill({ fld_stat: { is: 'Archived' } })).toEqual({});
    expect(fill({ fld_mail: { is: 'acme' } })).toEqual({});
    expect(fill({ fld_mail: { is: 'a@acme.com' } })).toEqual({ fld_mail: 'a@acme.com' });
    expect(fill({ fld_stat: { is: 'paid' } })).toEqual({ fld_stat: 'Paid' });
  });

  it('fills a multiple select from has all of, or the first of has any of', () => {
    expect(fill({ fld_tags: { hasAll: ['Sent', 'Paid', 'Gone'] } })).toEqual({ fld_tags: ['Sent', 'Paid'] });
    expect(fill({ fld_tags: { hasAny: ['Paid', 'Sent'] } })).toEqual({ fld_tags: ['Paid'] });
    expect(fill({ fld_tags: { hasNone: ['Paid'] } })).toEqual({});
    expect(fill({ fld_stat: { hasAll: ['Paid'] } })).toEqual({});
  });
});
