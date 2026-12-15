import { describe, expect, it } from 'vitest';
import { documentTitle } from './documentTitle.ts';

describe('documentTitle', () => {
  it('uses the file name without its extension', () => {
    expect(documentTitle('Electricity bill 2026-11.pdf')).toBe('Electricity bill 2026-11');
    expect(documentTitle('Résumé.txt')).toBe('Résumé');
  });

  it('falls back for hidden or extension-only names', () => {
    expect(documentTitle('.hidden')).toBe('Untitled document');
    expect(documentTitle('.pdf')).toBe('Untitled document');
  });
});
