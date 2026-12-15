import { describe, expect, it } from 'vitest';
import { addDays, monthDays, shiftMonth } from './month.ts';

describe('monthDays', () => {
  it('fills whole weeks from Monday', () => {
    // September 2025 starts on a Monday and ends on a Tuesday.
    const days = monthDays({ year: 2025, month: 8 });
    expect(days[0]).toBe('2025-09-01');
    expect(days.at(-1)).toBe('2025-10-05');
    expect(days.length % 7).toBe(0);
  });

  it('reaches back into the previous month and year', () => {
    // January 2026 starts on a Thursday.
    const days = monthDays({ year: 2026, month: 0 });
    expect(days.slice(0, 4)).toEqual(['2025-12-29', '2025-12-30', '2025-12-31', '2026-01-01']);
    expect(days.at(-1)).toBe('2026-02-01');
  });

  it('can start weeks on Sunday', () => {
    const days = monthDays({ year: 2026, month: 1 }, 0);
    // February 2026 starts on a Sunday and ends on a Saturday: exactly four weeks.
    expect(days[0]).toBe('2026-02-01');
    expect(days.length).toBe(28);
  });

  it('handles leap years', () => {
    expect(monthDays({ year: 2028, month: 1 })).toContain('2028-02-29');
    expect(addDays('2028-02-28', 1)).toBe('2028-02-29');
    expect(addDays('2027-02-28', 1)).toBe('2027-03-01');
  });
});

describe('shiftMonth', () => {
  it('wraps across years both ways', () => {
    expect(shiftMonth({ year: 2025, month: 11 }, 1)).toEqual({ year: 2026, month: 0 });
    expect(shiftMonth({ year: 2026, month: 0 }, -1)).toEqual({ year: 2025, month: 11 });
    expect(shiftMonth({ year: 2026, month: 5 }, -18)).toEqual({ year: 2024, month: 11 });
  });
});
