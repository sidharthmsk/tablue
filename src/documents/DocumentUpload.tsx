import { useRef, useState } from 'react';
import type { TableSchema, User, View } from '../../shared/types.ts';
import { asApiError } from '../api.ts';
import { navigate } from '../router.ts';
import { showToast } from '../stores/toasts.ts';
import { Icon } from '../ui/Icon.tsx';
import { inboxViewId } from './library.ts';
import { reportUpload, saveDocumentFiles } from './upload.ts';

export function DocumentUpload({ schema, view, me }: { schema: TableSchema; view: View; me: User }) {
  const input = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState(false);

  async function add(files: FileList | File[]) {
    if (files.length === 0) return;
    setBusy(true);
    try {
      const result = await saveDocumentFiles(schema, view, me, files);
      reportUpload(result);
      const inbox = inboxViewId(schema);
      if (result.created > 0 && inbox) navigate(`/t/${schema.table.id}/${inbox}`);
    } catch (err) {
      showToast(asApiError(err).message);
    } finally {
      setBusy(false);
    }
  }

  return (
    <>
      <button type="button" className="tb-btn tb-btn--sm tb-btn--primary tb-document-upload" aria-label={busy ? 'Uploading files' : 'Upload files'} title={busy ? 'Uploading files' : 'Upload files'} onClick={() => input.current?.click()} disabled={busy}>
        <Icon name="upload" size={14} />
        <span className="tb-document-upload__label">{busy ? 'Uploading…' : 'Upload files'}</span>
      </button>
      <input
        ref={input}
        type="file"
        multiple
        hidden
        aria-label="Upload documents"
        onChange={(e) => {
          if (e.target.files) void add(e.target.files);
          e.target.value = '';
        }}
      />
    </>
  );
}
