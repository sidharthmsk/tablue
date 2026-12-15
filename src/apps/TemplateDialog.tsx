import { useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import type { AppDetail, TemplateSummary } from '../../shared/types.ts';
import { api, asApiError } from '../api.ts';
import { navigate } from '../router.ts';
import { loadWorkspace } from '../stores/workspace.ts';
import { showToast } from '../stores/toasts.ts';
import { useFetch } from '../stores/useFetch.ts';
import { GlyphLoader } from '../ui/glyph/GlyphLoader.tsx';
import { Icon } from '../ui/Icon.tsx';

/** "Tasks · 4 fields · 1 app". The primary field is the table's own, so it counts. */
function makes(table: TemplateSummary['tables'][number]): string {
  const fields = table.fields.length + 1;
  return `${table.name} · ${fields} field${fields === 1 ? '' : 's'}`;
}

/**
 * Create from template (#138): one click installs a template's tables and an
 * app already holding write access on them, then opens the app.
 */
export function TemplateDialog({ projectId, onClose }: { projectId: string; onClose: () => void }) {
  const ref = useRef<HTMLDialogElement>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const { data, error } = useFetch('templates', () => api<TemplateSummary[]>('GET', '/templates'));

  useEffect(() => {
    ref.current?.showModal();
  }, []);

  function close() {
    if (!busy) onClose();
  }

  async function install(key: string) {
    if (busy) return;
    setBusy(key);
    try {
      const detail = await api<AppDetail>('POST', `/projects/${projectId}/templates/${key}`);
      await loadWorkspace();
      onClose();
      navigate(`/a/${detail.id}`);
    } catch (e) {
      showToast(asApiError(e).message);
      setBusy(null);
    }
  }

  return createPortal(
    <dialog
      ref={ref}
      className="tb-dialog tb-app-dialog tb-template-dialog"
      aria-label="Choose a template"
      onClose={onClose}
      onCancel={(e) => {
        e.preventDefault();
        close();
      }}
      onClick={(e) => {
        if (e.target === e.currentTarget) close();
      }}
    >
      <header className="tb-app-dialog__header">
        <div>
          <h2 className="tb-dialog__title">Choose a template</h2>
          <p className="tb-meta">Each one makes the tables it needs and an app already set up for them, in one step.</p>
        </div>
        <button type="button" className="tb-icon-btn" aria-label="Close" onClick={close}>
          <Icon name="close" />
        </button>
      </header>
      <div className="tb-template-grid" aria-busy={busy !== null}>
        {error && <p className="tb-form-error" role="alert">{error.message}</p>}
        {!error && !data && <GlyphLoader />}
        {(data ?? []).map((t) => (
          <button
            key={t.key}
            type="button"
            className="tb-template-card"
            disabled={busy !== null}
            onClick={() => void install(t.key)}
          >
            <span className="tb-template-card__emoji" aria-hidden="true">{t.emoji}</span>
            <span className="tb-template-card__name">{t.name}</span>
            <span className="tb-template-card__desc">{t.description}</span>
            {/* One line per thing it makes, so a two-table template doesn't break mid-phrase. */}
            <span className="tb-template-card__makes">
              {t.tables.map((table) => <span key={table.name}>{makes(table)}</span>)}
              <span>{busy === t.key ? 'Creating…' : '1 app'}</span>
            </span>
          </button>
        ))}
      </div>
      <footer className="tb-app-dialog__footer">
        <span className="tb-meta">What it makes is ordinary afterwards: add fields, edit the app, delete either.</span>
        <div className="tb-header__spacer" />
        <button type="button" className="tb-btn" disabled={busy !== null} onClick={close}>Cancel</button>
      </footer>
    </dialog>,
    document.body,
  );
}
