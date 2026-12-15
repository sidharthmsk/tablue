import type { TableSchema, Workspace } from '../../shared/types.ts';

/** The field shape keeps document upload behavior after the user renames the table. */
export function isDocumentLibrary(schema: TableSchema, _workspace: Workspace | null): boolean {
  const names = new Set(schema.fields.map((f) => f.name));
  const required = ['File', 'Document type', 'Correspondent', 'Tags', 'Document date', 'Status', 'Notes'];
  return required.every((name) => names.has(name))
    && schema.fields.some((f) => f.name === 'File' && f.type === 'attachment');
}

/** The built-in triage view, when this schema is the document library. */
export function inboxViewId(schema: TableSchema): string | undefined {
  return isDocumentLibrary(schema, null)
    ? schema.views.find((view) => view.name === 'Inbox')?.id
    : undefined;
}
