import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { ViewConfig } from '../../../shared/types.ts';
import { ViewControl } from './ViewControl.tsx';

const config = { filter: { fld_status: 'New' }, sort: [], group: null, hidden: [], widths: {}, footer: {}, rowHeight: 'short', cardFields: [], cover: null, stack: null, unassigned: false } as unknown as ViewConfig;

describe('ViewControl', () => {
  it('uses the filter glyph when a filter is active', () => {
    const html = renderToStaticMarkup(<ViewControl fields={[]} users={[]} config={config} onChange={() => {}} request={null} matches={{ shown: 1, total: 2 }} />);
    expect(html).toContain('M2.75 4h10.5M4.75 8h6.5M6.75 12h2.5');
  });
});
