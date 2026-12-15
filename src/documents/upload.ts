import type { CellValue, TableSchema, User, View } from '../../shared/types.ts';
import { uploadFile } from '../files/files.ts';
import { prefill } from '../grid/prefill.ts';
import { createRecords } from '../stores/writes.ts';
import { showToast } from '../stores/toasts.ts';
import { documentTitle } from './documentTitle.ts';

export interface UploadResult {
  uploaded: number;
  failed: number;
  created: number;
}

/** Uploads each file and creates one document record per successful upload. */
export async function saveDocumentFiles(
  schema: TableSchema,
  view: View,
  me: User,
  files: FileList | File[],
): Promise<UploadResult> {
  const chosen = Array.from(files);
  const primary = schema.fields.find((f) => f.primary);
  const fileField = schema.fields.find((f) => f.name === 'File' && f.type === 'attachment');
  if (!primary || !fileField) throw new Error('This table is missing its document fields.');

  const results = await Promise.allSettled(chosen.map((file) => uploadFile(file)));
  const attachments = results.flatMap((result) => result.status === 'fulfilled' ? [result.value] : []);
  const failed = results.length - attachments.length;
  const base: Record<string, CellValue> = prefill(view.config.filter, schema.fields, me.id);
  const status = schema.fields.find((f) => f.name === 'Status' && f.type === 'singleSelect');
  if (status && base[status.id] == null) base[status.id] = 'New';

  const records = attachments.map((file) => ({
    fields: {
      ...base,
      [primary.id]: documentTitle(file.name),
      [fileField.id]: [file],
    },
  }));
  const created = records.length > 0 ? await createRecords(schema.table.id, records) : null;
  return { uploaded: attachments.length, failed, created: created?.length ?? 0 };
}

export function reportUpload(result: UploadResult) {
  if (result.created > 0) showToast(`Added ${result.created} ${result.created === 1 ? 'document' : 'documents'}`);
  if (result.failed > 0) showToast(`${result.failed} ${result.failed === 1 ? 'file' : 'files'} couldn't be uploaded`);
  if (result.uploaded > 0 && result.created === 0) showToast("The files uploaded, but the records couldn't be created");
}
