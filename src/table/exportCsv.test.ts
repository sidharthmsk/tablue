import { describe, expect, it } from 'vitest';
import { downloadName } from './exportCsv.ts';

describe('downloadName', () => {
  it('prefers the UTF-8 name', () => {
    expect(downloadName(`attachment; filename="Caf_ - All.csv"; filename*=UTF-8''Caf%C3%A9%20-%20All.csv`, 'x.csv')).toBe('Café - All.csv');
  });
  it('falls back to the plain name, then the default', () => {
    expect(downloadName(`attachment; filename="Plain.csv"; filename*=UTF-8''%E0%A4`, 'x.csv')).toBe('Plain.csv');
    expect(downloadName(null, 'x.csv')).toBe('x.csv');
  });
});
