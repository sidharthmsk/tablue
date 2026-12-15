import { describe, expect, it } from 'vitest';
import { fromLocal, parseTime, toLocal } from './dateTime.ts';
import { parseDateTime, parseValue } from './paste.ts';
import type { Field } from './types.ts';

const KOLKATA = 'Asia/Kolkata';

describe('date and time zones', () => {
  it('reads instants on the zone clock', () => {
    expect(toLocal('2025-09-01T09:30:00Z', KOLKATA)).toEqual({ date: '2025-09-01', time: '15:00' });
    expect(toLocal('2025-08-31T20:00:00Z', KOLKATA)).toEqual({ date: '2025-09-01', time: '01:30' });
    expect(toLocal('2025-08-31T20:00:00Z', 'UTC')).toEqual({ date: '2025-08-31', time: '20:00' });
    expect(toLocal('nope', 'UTC')).toBeNull();
  });

  it('turns a wall clock into UTC, across daylight saving', () => {
    expect(fromLocal('2025-09-01', '15:00', KOLKATA)).toBe('2025-09-01T09:30:00Z');
    expect(fromLocal('2025-01-15', '09:00', 'America/New_York')).toBe('2025-01-15T14:00:00Z');
    expect(fromLocal('2025-07-15', '09:00', 'America/New_York')).toBe('2025-07-15T13:00:00Z');
    expect(fromLocal('2025-07-15', 'later', 'UTC')).toBeNull();
  });

  it('reads times people type', () => {
    expect(parseTime('3pm')).toBe('15:00');
    expect(parseTime('3:30 pm')).toBe('15:30');
    expect(parseTime('12am')).toBe('00:00');
    expect(parseTime('15.45')).toBe('15:45');
    expect(parseTime('9:05')).toBe('09:05');
    expect(parseTime('25:00')).toBeUndefined();
    expect(parseTime('15')).toBeUndefined();
  });
});

describe('parseDateTime', () => {
  it('keeps instants with an offset and reads the rest in the zone', () => {
    expect(parseDateTime('2025-09-02T10:00:00+02:00', KOLKATA)).toBe('2025-09-02T08:00:00Z');
    expect(parseDateTime('2025-09-01T09:30:00Z', KOLKATA)).toBe('2025-09-01T09:30:00Z');
    expect(parseDateTime('2025-09-01 15:00', KOLKATA)).toBe('2025-09-01T09:30:00Z');
    expect(parseDateTime('2025-09-01T15:00', KOLKATA)).toBe('2025-09-01T09:30:00Z');
    expect(parseDateTime('Sep 1, 2025 3pm', KOLKATA)).toBe('2025-09-01T09:30:00Z');
    expect(parseDateTime('1 Sep 2025, 15:00', KOLKATA)).toBe('2025-09-01T09:30:00Z');
    expect(parseDateTime('2025-09-01', KOLKATA)).toBe('2025-08-31T18:30:00Z');
    expect(parseDateTime('soon', KOLKATA)).toBeUndefined();
    expect(parseDateTime('2025-09-01 26:00', KOLKATA)).toBeUndefined();
  });

  it('is how pasting fills a date and time field', () => {
    const field = { id: 'fld_m', name: 'Meeting', type: 'dateTime', primary: false, options: { timeZone: KOLKATA } } as unknown as Field;
    expect(parseValue(field, '2025-09-01 15:00', { users: [] })).toEqual({ ok: true, value: '2025-09-01T09:30:00Z' });
    expect(parseValue(field, 'later', { users: [] })).toEqual({ ok: false });
  });
});
