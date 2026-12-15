import { useEffect, useId, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import type { Project, Table } from '../../shared/types.ts';
import { asApiError } from '../api.ts';
import { moveTableToProject } from '../stores/workspace.ts';
import { showToast } from '../stores/toasts.ts';
import { Select } from '../ui/Select.tsx';
import { useAction } from '../ui/useAction.ts';

/** Moves the table to another project. A table in use stays, and the dialog says why. */
export function MoveTableDialog({ table, projects, onClose }: {
  table: Table;
  /** The projects it can go to, without the one it is in. */
  projects: Project[];
  onClose: () => void;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  const selectId = useId();
  const [to, setTo] = useState(projects[0]?.id ?? '');
  const [why, setWhy] = useState<string | null>(null);
  const { run, busy, error } = useAction(async () => {
    try {
      await moveTableToProject(table.id, to);
    } catch (e) {
      const err = asApiError(e);
      // Linked to another table, or used by an app: the server says what to remove first.
      if (err.code === 'table_linked' || err.code === 'table_in_app') {
        setWhy(err.message);
        return;
      }
      throw err;
    }
    showToast(`Moved ${table.name} to ${projects.find((p) => p.id === to)?.name}.`);
    onClose();
  });

  useEffect(() => {
    ref.current?.showModal();
  }, []);

  return createPortal(
    <dialog
      ref={ref}
      className="tb-dialog"
      aria-labelledby={titleId}
      onClose={onClose}
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose(); // the backdrop is a Cancel
      }}
    >
      <form className="tb-stack" onSubmit={(e) => { e.preventDefault(); if (why) onClose(); else run(); }}>
        <h2 id={titleId} className="tb-dialog__title">{why ? `Can't move ${table.name}` : `Move ${table.name}`}</h2>
        {why ? (
          <>
            <p className="tb-muted">{why}</p>
            <div className="tb-row tb-dialog__actions">
              <button className="tb-btn tb-btn--primary" autoFocus>OK</button>
            </div>
          </>
        ) : (
          <>
            <div className="tb-field">
              <label className="tb-field__label" htmlFor={selectId}>Project</label>
              <Select
                id={selectId}
                label="Project"
                value={to}
                options={projects.map((p) => ({ value: p.id, label: p.name, color: p.color }))}
                onChange={setTo}
              />
            </div>
            {error && <p className="tb-form-error" role="alert">{error.message}</p>}
            <div className="tb-row tb-dialog__actions">
              <button type="button" className="tb-btn" onClick={onClose}>Cancel</button>
              <button className="tb-btn tb-btn--primary" disabled={busy || !to}>Move table</button>
            </div>
          </>
        )}
      </form>
    </dialog>,
    document.body,
  );
}
