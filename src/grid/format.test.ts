import { describe, expect, it } from 'vitest';
import type { Field } from '../../shared/types.ts';
import { formatDate, formatDateRange, formatFullDate, formatMoney, formatRelativeDate } from './format.ts';

const inr = { id: 'f', tableId: 't', name: 'Amount', type: 'currency', options: { currency: 'INR', decimals: 2 }, primary: false, order: 1, broken: false } as Field;
const usd = { id: 'g', tableId: 't', name: 'MRR', type: 'currency', options: { currency: 'USD', decimals: 0 }, primary: false, order: 2, broken: false } as Field;
const today = new Date(2026, 9, 25, 15, 0); // Sunday 25 Oct 2026, local time

describe('formatMoney', () => {
  it('uses a real minus sign', () => {
    const s = formatMoney(inr, -1199);
    expect(s).toContain('−');
    expect(s).not.toContain('-');
    expect(s.replace('−', '-')).toBe(formatMoney(inr, 1199).replace(/^/, '-'));
  });
  it('formats zero', () => {
    expect(formatMoney(inr, 0)).toMatch(/0\.00$/);
    expect(formatMoney(inr, 0)).not.toContain('−');
  });
  it('writes one short currency symbol, not the disambiguated one', () => {
    expect(formatMoney(usd, 1800)).toBe('$1,800');
    expect(formatMoney(usd, 48000)).toBe('$48,000');
  });
});

describe('formatRelativeDate', () => {
  it.each([
    ['2026-10-25', 'Today'],
    ['2026-10-24', 'Yesterday'],
    ['2026-10-22', 'Thu'],
    ['2026-10-19', 'Mon'],
    ['2026-10-17', '17 Oct'],
    ['2026-10-27', '27 Oct'],
    ['2025-10-20', '20 Oct 2025'],
  ])('%s → %s', (iso, text) => {
    expect(formatRelativeDate(iso, today, 'en-GB')).toBe(text);
  });
  it('passes bad input through', () => {
    expect(formatRelativeDate('nope', today, 'en-GB')).toBe('nope');
  });
});

describe('formatDateRange', () => {
  it('shares the month within one', () => {
    expect(formatDateRange('2026-10-17', '2026-10-24', 'en-GB')).toBe('17–24 Oct');
  });
  it('spans months', () => {
    expect(formatDateRange('2026-09-28', '2026-10-03', 'en-GB')).toBe('28 Sep – 3 Oct');
  });
  it('collapses one day', () => {
    expect(formatDateRange('2026-10-24', '2026-10-24', 'en-GB')).toBe('24 Oct');
  });
  it('shows another year', () => {
    expect(formatDateRange('2025-01-02', '2025-01-05', 'en-GB')).toContain('2025');
  });
});

describe('formatDate', () => {
  it('drops the year this year', () => {
    expect(formatDate(`${new Date().getFullYear()}-03-01`, 'en-GB')).toBe('1 Mar');
  });

  it('keeps the year for a record value', () => {
    expect(formatFullDate('2026-09-10', 'en-GB')).toBe('10 Sep 2026');
    expect(formatFullDate('2027-01-10', 'en-GB')).toBe('10 Jan 2027');
  });

  // The runtime locale used to write "Sept" for September (en-GB) and "oct." (fr): one table of three-letter names.
  it('names every month in three letters', () => {
    const months = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
    months.forEach((name, i) => {
      const iso = `2026-${String(i + 1).padStart(2, '0')}-09`;
      expect(formatDate(iso, 'en-GB')).toMatch(new RegExp(`^9 ${name}( \\d{4})?$`));
    });
    expect(formatDate('2026-09-10', 'en-GB')).not.toContain('Sept');
  });
});
