import type { AggFn, AggregateItem, Field, FieldType, ViewConfig } from '../../shared/types.ts';
import { fieldZone, toLocal } from '../../shared/dateTime.ts';
import { formatDate, formatDateRange, formatDateTimeValue, formatMoney } from './format.ts';

export const AGG_LABELS: Record<AggFn, string> = {
  count: 'Count',
  sum: 'Sum',
  avg: 'Average',
  min: 'Min',
  max: 'Max',
  empty: 'Empty',
  filled: 'Filled',
};

/** The totals the footer offers for a type. The record count is always shown, so "count" isn't offered. */
export function aggsFor(type: FieldType): AggFn[] {
  switch (type) {
    case 'number':
    case 'currency':
      return ['sum', 'avg', 'min', 'max', 'empty', 'filled'];
    case 'date':
    case 'dateTime':
      return ['min', 'max', 'empty', 'filled'];
    default:
      return ['empty', 'filled'];
  }
}

/** Money and number columns total themselves until someone picks otherwise. */
export function defaultFooter(field: Field): AggFn | null {
  return field.type === 'number' || field.type === 'currency' ? 'sum' : null;
}

/**
 * The opt-out from a default total. "count" is never offered (the record count
 * is always shown), so it's free to mean "None" on a column that would sum.
 */
export const FOOTER_NONE: AggFn = 'count';

/** The total a column shows in this view, or null for none. */
export function footerFn(field: Field, config: ViewConfig): AggFn | null {
  const stored = config.footer[field.id];
  if (stored === FOOTER_NONE) return null;
  return stored ?? defaultFooter(field);
}

/** A date column's "min" is shown as its range, min to max. */
const isRange = (field: Field, fn: AggFn) => (field.type === 'date' || field.type === 'dateTime') && fn === 'min';

export function footerLabel(field: Field, fn: AggFn): string {
  return isRange(field, fn) ? 'Range' : AGG_LABELS[fn];
}

/** What to ask the server for: a range needs both ends. */
export function footerItems(field: Field, fn: AggFn): AggregateItem[] {
  return isRange(field, fn) ? [{ field: field.id, fn: 'min' }, { field: field.id, fn: 'max' }] : [{ field: field.id, fn }];
}

/** `values` are the answers to `footerItems`, in order. */
export function formatTotal(field: Field, fn: AggFn, values: (number | string | null)[]): string {
  const [value] = values;
  if (value === null || value === undefined) return '—';
  if (fn === 'count' || fn === 'empty' || fn === 'filled') return Number(value).toLocaleString();
  if (typeof value === 'string' && field.type === 'dateTime') {
    // A range of days in the field's zone; one time on its own.
    const max = values[1];
    const zone = fieldZone(field);
    const day = (iso: string) => toLocal(iso, zone)?.date ?? iso;
    return isRange(field, fn) && typeof max === 'string' ? formatDateRange(day(value), day(max)) : formatDateTimeValue(field, value);
  }
  if (typeof value === 'string') {
    const max = values[1];
    return isRange(field, fn) && typeof max === 'string' ? formatDateRange(value, max) : formatDate(value);
  }
  return formatMoney(field, value);
}
