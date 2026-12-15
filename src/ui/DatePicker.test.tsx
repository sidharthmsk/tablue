import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { DateInput } from './DatePicker.tsx';

afterEach(() => vi.useRealTimers());

describe('DateInput', () => {
  it('shows the year for Document date fields', () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date(2026, 10, 26, 15));
    const html = renderToStaticMarkup(<DateInput label="Document date" value="2026-12-01" onChange={() => {}} />);
    expect(html).toMatch(/1 Dec 2026|Dec 1, 2026/);
  });
});
