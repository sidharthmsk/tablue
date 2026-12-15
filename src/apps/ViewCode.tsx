import { useEffect, useId, useRef } from 'react';
import { createPortal } from 'react-dom';
import { Icon } from '../ui/Icon.tsx';

/** An app's code, read-only, with line numbers and no highlighting (apps spec §7). */
export function ViewCode({ title, source, onClose }: { title: string; source: string; onClose: () => void }) {
  const ref = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  useEffect(() => {
    ref.current?.showModal();
  }, []);
  const lines = source.replace(/\n$/, '').split('\n');
  return createPortal(
    <dialog
      ref={ref}
      className="tb-dialog tb-code-dialog"
      aria-labelledby={titleId}
      onClose={onClose}
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose(); // a read-only view: the backdrop dismisses it
      }}
    >
      <div className="tb-code-dialog__head">
        <h2 id={titleId} className="tb-dialog__title">{title}</h2>
        <span className="tb-meta">{lines.length} lines</span>
        <button type="button" className="tb-icon-btn" aria-label="Close" onClick={onClose} style={{ marginLeft: 'auto' }}>
          <Icon name="close" />
        </button>
      </div>
      <div className="tb-code" tabIndex={0} aria-label="Code">
        <pre className="tb-code__gutter" aria-hidden="true">{lines.map((_, i) => i + 1).join('\n')}</pre>
        <pre className="tb-code__text">{lines.join('\n')}</pre>
      </div>
    </dialog>,
    document.body,
  );
}
