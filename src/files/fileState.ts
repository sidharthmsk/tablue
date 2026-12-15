import type { Attachment, FileTextState } from '../../shared/types.ts';

export type PreviewKind = 'pdf' | 'image' | 'text';

export function fileStateLabel(state: FileTextState | undefined): string {
  switch (state) {
    case 'done': return 'Text indexed';
    case 'failed': return 'Text extraction failed';
    case 'skipped': return 'No text: scanned or binary';
    default: return 'Extracting…';
  }
}

/** File types the workspace can preview without executing active content. */
export function previewKind(file: Attachment): PreviewKind | null {
  if (file.type === 'application/pdf') return 'pdf';
  if (['image/png', 'image/jpeg', 'image/gif', 'image/webp', 'image/avif'].includes(file.type)) return 'image';
  if ((file.type.startsWith('text/') && file.type !== 'text/html') || ['application/json', 'application/xml'].includes(file.type)) return 'text';
  return null;
}
