import { describe, expect, it } from 'vitest';
import type { TableSchema } from '../../shared/types.ts';
import { inboxViewId, isDocumentLibrary } from './library.ts';

describe('document library', () => {
  it('recognizes the library by its field shape after a rename', () => {
    const schema = {
      table: { id: 'tbl_docs', name: 'Paperwork' },
      views: [{ id: 'viw_inbox', name: 'Inbox' }],
      fields: ['File', 'Document type', 'Correspondent', 'Tags', 'Document date', 'Status', 'Notes'].map((name, i) => ({
        id: `fld_${i}`,
        name,
        type: name === 'File' ? 'attachment' : 'text',
      })),
    } as unknown as TableSchema;
    expect(isDocumentLibrary(schema, null)).toBe(true);
    expect(inboxViewId(schema)).toBe('viw_inbox');
    expect(isDocumentLibrary({ ...schema, fields: [] } as TableSchema, null)).toBe(false);
  });
});
