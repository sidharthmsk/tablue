import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { Attachment } from '../../shared/types.ts';
import { DocumentPreview } from './DocumentPreview.tsx';

const pdf: Attachment = {
  id: 'fil_pdf',
  name: 'policy.pdf',
  size: 1024,
  type: 'application/pdf',
  textState: 'done',
  thumbUrl: '/api/files/fil_pdf/thumb',
};

describe('DocumentPreview', () => {
  it('shows the PDF first-page thumbnail instead of an unreliable embedded viewer', () => {
    const html = renderToStaticMarkup(<DocumentPreview file={pdf} />);
    expect(html).toMatch(/<a[^>]*href="\/api\/files\/fil_pdf"[^>]*><img class="tb-document-preview__thumb"/);
    expect(html).not.toContain('<object');
  });

  it('falls back to the embedded viewer when a PDF has no thumbnail', () => {
    const html = renderToStaticMarkup(<DocumentPreview file={{ ...pdf, thumbUrl: null }} />);
    expect(html).toContain('<object data="/api/files/fil_pdf" type="application/pdf"');
  });
});
