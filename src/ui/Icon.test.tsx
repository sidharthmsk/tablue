import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { Icon, isIconName } from './Icon.tsx';

describe('upload icon', () => {
  it('is available and renders an arrow into a tray', () => {
    expect(isIconName('upload')).toBe(true);
    const html = renderToStaticMarkup(<Icon name="upload" />);
    expect(html).toContain('M8 10V3.5');
    expect(html).toContain('M3.5 10.5v2h9v-2');
  });
});
