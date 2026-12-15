import { useRef, useState } from 'react';
import { asApiError } from '../api.ts';
import type { Attachment } from '../../shared/types.ts';
import { Icon } from '../ui/Icon.tsx';
import { fileBadge, fileUrl, formatSize, isImage, uploadFile } from './files.ts';
import { fileStateLabel } from './fileState.ts';

/** A file's thumbnail, or its extension on a tile. */
export function FileThumb({ file, size = 'sm' }: { file: Attachment; size?: 'sm' | 'md' }) {
  const src = isImage(file) ? fileUrl(file) : size === 'md' ? file.thumbUrl : null;
  return src ? (
    <img className={`tb-file-thumb tb-file-thumb--${size}`} src={src} alt="" loading="lazy" draggable={false} />
  ) : (
    <span className={`tb-file-thumb tb-file-thumb--${size} tb-file-thumb--badge`} aria-hidden="true">{fileBadge(file.name)}</span>
  );
}

/**
 * An attachment cell's files, with add (picker, drop or paste) and remove.
 * Each change is saved at once through `onChange`; uploads run in parallel
 * and are added in the order they were chosen.
 */
export function AttachmentEditor({ label, files, onChange, autoFocus = false }: {
  label: string;
  files: Attachment[];
  onChange: (next: Attachment[]) => void;
  autoFocus?: boolean;
}) {
  const input = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState<string[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [over, setOver] = useState(false);
  // The latest list, so uploads that finish after another change add to it.
  const latest = useRef(files);
  latest.current = files;

  async function add(list: FileList | File[]) {
    const chosen = Array.from(list);
    if (chosen.length === 0) return;
    setError(null);
    setBusy((b) => [...b, ...chosen.map((f) => f.name)]);
    const results = await Promise.allSettled(chosen.map((f) => uploadFile(f)));
    setBusy((b) => {
      const left = [...b];
      for (const f of chosen) left.splice(left.indexOf(f.name), 1);
      return left;
    });
    const added = results.flatMap((r) => (r.status === 'fulfilled' ? [r.value] : []));
    const failed = results.find((r): r is PromiseRejectedResult => r.status === 'rejected');
    if (failed) setError(asApiError(failed.reason).message);
    if (added.length > 0) onChange([...latest.current, ...added]);
  }

  return (
    <div
      className={`tb-files${over ? ' tb-files--over' : ''}`}
      onDragOver={(e) => {
        if (!e.dataTransfer.types.includes('Files')) return;
        e.preventDefault();
        setOver(true);
      }}
      onDragLeave={() => setOver(false)}
      onDrop={(e) => {
        if (e.dataTransfer.files.length === 0) return;
        e.preventDefault();
        setOver(false);
        void add(e.dataTransfer.files);
      }}
      onPaste={(e) => {
        if (e.clipboardData.files.length === 0) return;
        e.preventDefault();
        void add(e.clipboardData.files);
      }}
    >
      {files.length > 0 && (
        <ul className="tb-files__list" aria-label={label}>
          {files.map((f) => (
            <li key={f.id} className="tb-files__item">
              <a className="tb-files__open" href={fileUrl(f)} target="_blank" rel="noreferrer" title={`Open ${f.name}`}>
                <FileThumb file={f} size="md" />
                <span className="tb-files__meta">
                  <span className="tb-files__name">{f.name}</span>
                  <span className="tb-files__size">{formatSize(f.size)}</span>
                  <span className="tb-files__state">{fileStateLabel(f.textState)}</span>
                </span>
              </a>
              <a className="tb-btn tb-btn--icon tb-btn--ghost tb-btn--sm" href={fileUrl(f, true)} download aria-label={`Download ${f.name}`} title="Download">
                <Icon name="arrowDown" size={14} />
              </a>
              <button
                type="button"
                className="tb-btn tb-btn--icon tb-btn--ghost tb-btn--sm"
                aria-label={`Remove ${f.name}`}
                title="Remove"
                onClick={() => onChange(files.filter((x) => x.id !== f.id))}
              >
                <Icon name="close" size={14} />
              </button>
            </li>
          ))}
        </ul>
      )}
      {busy.length > 0 && (
        <p className="tb-files__busy" role="status">
          Uploading {busy.length === 1 ? busy[0] : `${busy.length} files`}…
        </p>
      )}
      {error && <p className="tb-files__error" role="alert">{error}</p>}
      <button type="button" className="tb-files__add" data-autofocus={autoFocus || undefined} onClick={() => input.current?.click()}>
        <Icon name="plus" size={14} />
        <span>{files.length > 0 ? 'Add more files' : 'Add files'}</span>
        <span className="tb-files__hint">or drop them here</span>
      </button>
      <input
        ref={input}
        type="file"
        multiple
        hidden
        aria-label={`Upload files to ${label}`}
        onChange={(e) => {
          if (e.target.files) void add(e.target.files);
          e.target.value = '';
        }}
      />
    </div>
  );
}
