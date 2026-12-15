import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Field } from '../../shared/types.ts';
import { CellContent } from './Cell.tsx';

const ctx = { users: [], titles: {} };
const dateField = { id: 'fld_date', tableId: 'tbl_docs', name: 'Document date', type: 'date', options: {}, primary: false, order: 1, broken: false } as Field;

afterEach(() => vi.useRealTimers());

describe('CellContent', () => {
  it('shows document dates with an unambiguous year', () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date(2026, 10, 26, 15));
    const html = renderToStaticMarkup(<CellContent field={dateField} value="2026-11-20" ctx={ctx} />);
    expect(html).toMatch(/20 Nov 2026|Nov 20, 2026/);
    expect(html).not.toContain('>Fri<');
  });
});
