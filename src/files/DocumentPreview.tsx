import { useEffect, useState } from 'react';
import type { Attachment } from '../../shared/types.ts';
import { fileTextUrl, fileUrl } from './files.ts';
import { fileStateLabel, previewKind } from './fileState.ts';
import { Icon } from '../ui/Icon.tsx';

/** A private, read-only preview for the file types the workspace can safely show. */
export function DocumentPreview({ file }: { file: Attachment }) {
  const kind = previewKind(file);
  const [text, setText] = useState<string | null>(null);
  const [error, setError] = useState(false);
  const [brokenThumb, setBrokenThumb] = useState<string | null>(null);

  useEffect(() => {
    if (kind !== 'text') return;
    let live = true;
    fetch(fileTextUrl(file), { credentials: 'same-origin' })
      .then((res) => res.ok ? res.text() : Promise.reject(new Error('preview failed')))
      .then((value) => live && setText(value))
      .catch(() => live && setError(true));
    return () => { live = false; };
  }, [file.id, kind]);

  if (!kind) return null;
  return (
    <section className="tb-document-preview" aria-label={`Preview of ${file.name}`}>
      <header className="tb-document-preview__bar">
        <span className="tb-document-preview__name">{file.name}</span>
        <span className="tb-document-preview__state">{fileStateLabel(file.textState)}</span>
        <a className="tb-btn tb-btn--sm tb-btn--ghost" href={fileUrl(file)} target="_blank" rel="noreferrer">Open</a>
        <a className="tb-btn tb-btn--sm tb-btn--ghost" href={fileUrl(file, true)} download aria-label={`Download ${file.name}`}>
          <Icon name="arrowDown" size={14} />
        </a>
      </header>
      <div className="tb-document-preview__body">
        {kind === 'pdf' && (file.thumbUrl && brokenThumb !== file.thumbUrl ? (
          <a className="tb-document-preview__open" href={fileUrl(file)} target="_blank" rel="noreferrer">
            <img className="tb-document-preview__thumb" src={file.thumbUrl} alt={`First page of ${file.name}`} onError={() => setBrokenThumb(file.thumbUrl ?? null)} />
          </a>
        ) : (
          <object data={fileUrl(file)} type="application/pdf" aria-label={file.name}>
            <a href={fileUrl(file)} target="_blank" rel="noreferrer">Open {file.name}</a>
          </object>
        ))}
        {kind === 'image' && <img src={fileUrl(file)} alt={file.name} />}
        {kind === 'text' && (error
          ? <p className="tb-form-error">Couldn't load the text preview.</p>
          : text === null ? <p className="tb-muted">Loading preview…</p> : <pre>{text}</pre>)}
      </div>
    </section>
  );
}
