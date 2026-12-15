import { useEffect, useId, useRef, useState, type ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { Field } from './Field.tsx';
import { useAction } from './useAction.ts';
import { useExitAnimation } from './useExitAnimation.ts';

type Props = {
  title: string;
  confirmLabel: string;
  danger?: boolean;
  /** Runs on confirm. A thrown ApiError's message shows in the dialog. */
  onConfirm: () => Promise<void>;
  onClose: () => void;
  children: ReactNode;
};

/** A modal question with Cancel and one action. Esc cancels. */
export function ConfirmDialog({ title, confirmLabel, danger = false, onConfirm, onClose, children }: Props) {
  const ref = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  const [visible, setVisible] = useState(true);
  const { mounted, closing, onAnimationEnd } = useExitAnimation(visible);
  const requestClose = () => setVisible(false);
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;
  const { run, busy, error } = useAction(async () => {
    await onConfirm();
    requestClose();
  });

  useEffect(() => {
    ref.current?.showModal();
  }, []);
  useEffect(() => {
    if (mounted) return;
    ref.current?.close();
    onCloseRef.current();
  }, [mounted]);

  if (!mounted) return null;
  return createPortal(
    <dialog
      ref={ref}
      className="tb-dialog"
      aria-labelledby={titleId}
      data-closing={closing ? '' : undefined}
      onAnimationEnd={onAnimationEnd}
      onCancel={(e) => { e.preventDefault(); requestClose(); }} // Esc runs the exit first
      onClick={(e) => {
        if (e.target === e.currentTarget) requestClose(); // the backdrop is a Cancel
      }}
    >
      <form className="tb-stack" onSubmit={(e) => { e.preventDefault(); run(); }}>
        <h2 id={titleId} className="tb-dialog__title">{title}</h2>
        <p className="tb-muted">{children}</p>
        {error && <p className="tb-form-error" role="alert">{error.message}</p>}
        <div className="tb-row tb-dialog__actions">
          <button type="button" className="tb-btn" onClick={requestClose}>Cancel</button>
          <button className={danger ? 'tb-btn tb-btn--danger' : 'tb-btn tb-btn--primary'} disabled={busy} autoFocus>
            {confirmLabel}
          </button>
        </div>
      </form>
    </dialog>,
    document.body,
  );
}

type NameProps = {
  title: string;
  label: string;
  submitLabel: string;
  onSubmit: (name: string) => Promise<void>;
  onClose: () => void;
};

/** A modal with one name field: creating projects and tables. Esc cancels. */
export function NameDialog({ title, label, submitLabel, onSubmit, onClose }: NameProps) {
  const ref = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  const [name, setName] = useState('');
  const [visible, setVisible] = useState(true);
  const { mounted, closing, onAnimationEnd } = useExitAnimation(visible);
  const requestClose = () => setVisible(false);
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;
  const { run, busy, error } = useAction(async () => {
    await onSubmit(name.trim());
    requestClose();
  });

  useEffect(() => {
    ref.current?.showModal();
  }, []);
  useEffect(() => {
    if (mounted) return;
    ref.current?.close();
    onCloseRef.current();
  }, [mounted]);

  if (!mounted) return null;
  return createPortal(
    <dialog
      ref={ref}
      className="tb-dialog"
      aria-labelledby={titleId}
      data-closing={closing ? '' : undefined}
      onAnimationEnd={onAnimationEnd}
      onCancel={(e) => { e.preventDefault(); requestClose(); }} // Esc runs the exit first
      onClick={(e) => {
        if (e.target === e.currentTarget) requestClose(); // the backdrop is a Cancel
      }}
    >
      <form className="tb-stack" onSubmit={(e) => { e.preventDefault(); run(); }}>
        <h2 id={titleId} className="tb-dialog__title">{title}</h2>
        <Field label={label} required maxLength={100} value={name} onChange={(e) => setName(e.target.value)} error={error?.message} autoFocus />
        <div className="tb-row tb-dialog__actions">
          <button type="button" className="tb-btn" onClick={requestClose}>Cancel</button>
          <button className="tb-btn tb-btn--primary" disabled={busy || !name.trim()}>{submitLabel}</button>
        </div>
      </form>
    </dialog>,
    document.body,
  );
}
