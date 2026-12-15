import { describe, expect, it } from 'vitest';
import type { Field, FieldType, ViewConfig } from '../../shared/types.ts';
import { aggsFor, defaultFooter, footerFn, footerItems, footerLabel } from './aggregates.ts';

const field = (type: FieldType, id = 'f') => ({ id, tableId: 't', name: id, type, options: {}, primary: false, order: 1, broken: false }) as unknown as Field;
const config = (footer: ViewConfig['footer']) => ({ footer }) as ViewConfig;

describe('defaultFooter', () => {
  it('sums numbers and money', () => {
    expect(defaultFooter(field('number'))).toBe('sum');
    expect(defaultFooter(field('currency'))).toBe('sum');
  });
  it.each(['text', 'date', 'select', 'checkbox'] as FieldType[])('leaves %s alone', (t) => {
    expect(defaultFooter(field(t))).toBeNull();
  });
});

describe('footerFn', () => {
  it('honours a stored total', () => {
    expect(footerFn(field('currency'), config({ f: 'avg' }))).toBe('avg');
    expect(footerFn(field('text'), config({ f: 'filled' }))).toBe('filled');
  });
  it('falls back to the default', () => {
    expect(footerFn(field('number'), config({}))).toBe('sum');
    expect(footerFn(field('text'), config({}))).toBeNull();
  });
  it('treats the stored opt-out as none', () => {
    expect(footerFn(field('currency'), config({ f: 'count' }))).toBeNull();
  });
});

describe('date range', () => {
  it('offers Range in place of Min', () => {
    expect(aggsFor('date')).toEqual(['min', 'max', 'empty', 'filled']);
    expect(footerLabel(field('date'), 'min')).toBe('Range');
    expect(footerLabel(field('number'), 'min')).toBe('Min');
  });
  it('asks for both ends', () => {
    expect(footerItems(field('date'), 'min')).toEqual([{ field: 'f', fn: 'min' }, { field: 'f', fn: 'max' }]);
    expect(footerItems(field('number'), 'sum')).toEqual([{ field: 'f', fn: 'sum' }]);
  });
});
