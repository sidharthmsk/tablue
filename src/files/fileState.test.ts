import { describe, expect, it } from 'vitest';
import type { Attachment, FileTextState } from '../../shared/types.ts';
import { fileStateLabel, previewKind } from './fileState.ts';
import { fileTextUrl } from './files.ts';

const file = (type: string, name: string): Attachment => ({
  id: 'fil_1', name, size: 10, type, textState: 'done',
});

describe('document file state', () => {
  it('labels every extraction state', () => {
    const labels: Record<FileTextState, string> = {
      pending: 'Extracting…',
      done: 'Text indexed',
      failed: 'Text extraction failed',
      skipped: 'No text: scanned or binary',
    };
    for (const [state, label] of Object.entries(labels)) expect(fileStateLabel(state as FileTextState)).toBe(label);
  });

  it('uses the capped same-origin route for text previews', () => {
    expect(fileTextUrl(file('text/plain', 'a.txt'))).toBe('/api/files/fil_1/text');
  });

  it('chooses a safe preview kind', () => {
    expect(previewKind(file('application/pdf', 'a.pdf'))).toBe('pdf');
    expect(previewKind(file('application/octet-stream', 'a.pdf'))).toBeNull();
    expect(previewKind(file('image/png', 'a.png'))).toBe('image');
    expect(previewKind(file('text/plain', 'a.txt'))).toBe('text');
    expect(previewKind(file('text/html', 'a.html'))).toBeNull();
    expect(previewKind(file('application/octet-stream', 'a.bin'))).toBeNull();
  });
});
