import { useEffect, useId, useMemo, useRef, useState, type ReactNode } from 'react';
import { createPortal } from 'react-dom';
import type {
  AppDetail,
  CheckAppRequest,
  CheckReport as Report,
  CreateAppRequest,
  CreateDraftRequest,
  CreatedDraft,
  SaveVersionRequest,
  UpdateAppRequest,
} from '../../shared/types.ts';
import { api, asApiError, type ApiError } from '../api.ts';
import { ConfirmDialog } from '../ui/Dialog.tsx';
import { navigate } from '../router.ts';
import { session } from '../stores/session.ts';
import { useStore } from '../stores/store.ts';
import { showToast } from '../stores/toasts.ts';
import { useFetch } from '../stores/useFetch.ts';
import { loadWorkspace, setFavorite, workspace } from '../stores/workspace.ts';
import { Icon } from '../ui/Icon.tsx';
import { useDebounced } from '../ui/useDebounced.ts';
import { AccessPicker, accessSummary, type Access } from './AccessPicker.tsx';
import { AppFrame, type FrameProblem } from './AppFrame.tsx';
import { PromptStep } from './PromptStep.tsx';
import { UploadStep, type Code } from './UploadStep.tsx';
import { Versions } from './Versions.tsx';

const FILE = { ts: 'app.ts', tsx: 'app.tsx', js: 'app.js' } as const;

export type AppDialogMode = { kind: 'new'; projectId: string | null } | { kind: 'edit'; app: AppDetail; tab?: 'app' | 'versions' };

/** The upload check, 300 ms after its inputs settle. Null while one is pending. */
function useCheck(body: CheckAppRequest | null): Report | null {
  const raw = body ? JSON.stringify(body) : null;
  const key = useDebounced(raw, 300);
  const { data } = useFetch(key, () => api<Report>('POST', '/apps/check', JSON.parse(key!)));
  return key === raw ? (data ?? null) : null;
}

function same(a: Access, b: Access): boolean {
  return JSON.stringify(Object.entries(a).sort()) === JSON.stringify(Object.entries(b).sort());
}

function Step({ n, title, hint, children }: { n: number; title: string; hint: string; children: ReactNode }) {
  return (
    <section className="tb-app-step" aria-label={title}>
      <div className="tb-app-step__head">
        <span className="tb-app-step__n" aria-hidden="true">{n}</span>
        <div>
          <h3 className="tb-app-step__title">{title}</h3>
          <p className="tb-meta">{hint}</p>
        </div>
      </div>
      {children}
    </section>
  );
}

/**
 * New app and Edit app (apps spec §7): describe it and pick its data, copy
 * the prompt, add the code. Edit app adds a Versions tab.
 */
export function AppDialog({ mode, onClose, onSaved }: { mode: AppDialogMode; onClose: () => void; onSaved?: (detail: AppDetail) => void }) {
  const ref = useRef<HTMLDialogElement>(null);
  const nameRef = useRef<HTMLInputElement>(null);
  const taskRef = useRef<HTMLTextAreaElement>(null);
  const titleId = useId();
  const ws = useStore(workspace);
  const me = useStore(session);
  const editing = mode.kind === 'edit' ? mode.app : null;
  const projectId = editing ? editing.projectId : (mode as { projectId: string | null }).projectId;
  const project = projectId ? ws?.projects.find((p) => p.id === projectId) : undefined;
  // The Home app may use tables from any project.
  const tables = useMemo(
    () => (projectId ? ws?.tables.filter((t) => t.projectId === projectId) : ws?.tables) ?? [],
    [ws, projectId],
  );
  const scope = projectId ? { projectId } : { home: true };

  const [tab, setTab] = useState<'app' | 'versions'>(mode.kind === 'edit' ? (mode.tab ?? 'app') : 'app');
  const [name, setName] = useState(editing?.name ?? '');
  const [task, setTask] = useState('');
  const [access, setAccess] = useState<Access>(editing?.access ?? {});
  const [code, setCode] = useState<Code | null>(null);
  const [favorite, setFav] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<ApiError | null>(null);
  const [preview, setPreview] = useState<{ draftId: string; problem: FrameProblem | null } | null>(null);
  const [current, setCurrent] = useState(editing);
  const [confirmClose, setConfirmClose] = useState(false);

  useEffect(() => {
    ref.current?.showModal();
    // showModal focuses the first focusable control, which is the header's Close. Start where the work is.
    const frame = requestAnimationFrame(() => (current ? taskRef : nameRef).current?.focus());
    return () => cancelAnimationFrame(frame);
  }, []);

  const accessChanged = current ? !same(access, current.access) : false;
  // New code is checked as it would be saved; in Edit app, new access is checked against the current code.
  const checkBody: CheckAppRequest | null = code
    ? { source: code.source, lang: code.lang, ...scope, access }
    : current && accessChanged
      ? { source: current.source, lang: current.lang, ...scope, access }
      : null;
  const report = useCheck(checkBody);
  const pending = checkBody !== null && report === null;

  const nameOk = name.trim().length > 0;
  const canSave = editing
    ? nameOk && !busy && (code ? report?.ok === true : !pending) && (code !== null || accessChanged || name.trim() !== current!.name)
    : nameOk && !busy && code !== null && report?.ok === true;

  // Anything typed or pasted since the dialog opened, so a close can ask first.
  const dirty = current
    ? name.trim() !== current.name || task.trim() !== '' || code !== null || accessChanged
    : name.trim() !== '' || task.trim() !== '' || code !== null || Object.keys(access).length > 0;

  function requestClose() {
    if (dirty) setConfirmClose(true);
    else onClose();
  }

  async function save() {
    setBusy(true);
    setError(null);
    try {
      if (!current) {
        const detail = await api<AppDetail>('POST', projectId ? `/projects/${projectId}/apps` : '/home-app', {
          name: name.trim(),
          description: task.trim(),
          access,
          source: code!.source,
          lang: code!.lang,
        } satisfies CreateAppRequest);
        if (favorite) await setFavorite(detail.id, true);
        await loadWorkspace();
        onClose();
        // The Home app appears on Home; a project app opens its own page.
        if (projectId) navigate(`/a/${detail.id}`);
        return;
      }
      let detail = current;
      const patch: UpdateAppRequest = {};
      if (name.trim() !== current.name) patch.name = name.trim();
      if (accessChanged) patch.access = access;
      if (Object.keys(patch).length > 0) detail = await api<AppDetail>('PATCH', `/apps/${current.id}`, patch);
      if (code) {
        detail = await api<AppDetail>('POST', `/apps/${current.id}/versions`, {
          source: code.source,
          lang: code.lang,
          baseVersion: current.currentVersion,
        } satisfies SaveVersionRequest);
        showToast(`Saved v${detail.currentVersion}.`);
      }
      onSaved?.(detail);
      await loadWorkspace();
      onClose();
    } catch (e) {
      const err = asApiError(e);
      setError(err.code === 'version_conflict'
        ? Object.assign(err, { message: 'Someone saved a new version while you were editing. Close this, reload the app, and add your code again.' })
        : err);
    } finally {
      setBusy(false);
    }
  }

  async function startPreview() {
    if (!code) return;
    setError(null);
    try {
      const { draftId } = await api<CreatedDraft>('POST', '/apps/drafts', {
        ...scope,
        access,
        source: code.source,
        lang: code.lang,
      } satisfies CreateDraftRequest);
      setPreview({ draftId, problem: null });
    } catch (e) {
      setError(asApiError(e));
    }
  }

  const title = current ? `Edit ${current.name}` : project ? `New app in ${project.name}` : 'Home app';

  return (
    <>
      {createPortal(
        <dialog
          ref={ref}
          className="tb-dialog tb-app-dialog"
          aria-labelledby={titleId}
          onClose={onClose}
          onCancel={(e) => {
            // Esc: ask before throwing away a long description or pasted code.
            if (dirty) {
              e.preventDefault();
              setConfirmClose(true);
            }
          }}
          onClick={(e) => {
            if (e.target === e.currentTarget) requestClose(); // the backdrop asks too, when there is work to lose
          }}
        >
      <header className="tb-app-dialog__header">
        <div>
          <h2 id={titleId} className="tb-dialog__title">{title}</h2>
          {!current && (
            <p className="tb-meta">An app is one file. Tablue runs it in a sandbox with the UI styles and an SDK client limited to the data you pick.</p>
          )}
        </div>
        {current && (
          <div className="tb-segmented" role="tablist" aria-label="Edit app">
            <button type="button" role="tab" aria-selected={tab === 'app'} aria-pressed={tab === 'app'} onClick={() => setTab('app')}>App</button>
            <button type="button" role="tab" aria-selected={tab === 'versions'} aria-pressed={tab === 'versions'} onClick={() => setTab('versions')}>Versions</button>
          </div>
        )}
        <button type="button" className="tb-icon-btn" aria-label="Close" onClick={requestClose}>
          <Icon name="close" />
        </button>
      </header>

      {preview && (
        <div className="tb-app-dialog__preview">
          <div className="tb-app-dialog__preview-bar">
            <button type="button" className="tb-btn tb-btn--sm" onClick={() => setPreview(null)}>Back</button>
            <span className="tb-meta">Preview · reads real data, can't save changes</span>
          </div>
          {preview.problem && (
            <div className="tb-app-screen__bar" role="alert">
              <Icon name="warning" size="sm" />
              <span className="tb-app-screen__bar-text">
                {preview.problem.kind === 'error' && <>The app hit an error: {preview.problem.message}{preview.problem.line ? ` (line ${preview.problem.line})` : ''}</>}
                {preview.problem.kind === 'left' && 'This app tried to leave its page and was stopped.'}
                {preview.problem.kind === 'timeout' && "The app didn't start."}
              </span>
            </div>
          )}
          {me.status === 'signedIn' && (
            <AppFrame
              key={preview.draftId}
              appId={current?.id ?? 'draft'}
              draftId={preview.draftId}
              access={access}
              me={me.me}
              onProblem={(problem) => setPreview((p) => p && { ...p, problem })}
              onStarted={() => {}}
              onOpenRecord={() => showToast('Records open from the saved app.')}
              onToast={(text) => showToast(text)}
            />
          )}
        </div>
      )}

      {!preview && tab === 'versions' && current && (
        <div className="tb-app-dialog__body tb-app-dialog__body--single">
          <Versions
            app={current}
            onRestored={(d) => {
              setCurrent(d);
              onSaved?.(d);
              void loadWorkspace();
            }}
          />
        </div>
      )}

      {!preview && tab === 'app' && (
        <div className="tb-app-dialog__body">
          <div className="tb-app-dialog__col">
            <Step n={1} title={current ? 'Describe the change and check its data' : 'Describe it and pick its data'} hint="The app can only reach the tables and fields you tick here.">
              <label className="tb-field">
                <span className="tb-field__label">Name</span>
                <input ref={nameRef} className="tb-input" required maxLength={100} value={name} onChange={(e) => setName(e.target.value)} placeholder="Cash flow" />
              </label>
              <label className="tb-field">
                <span className="tb-field__label">{current ? 'What should change?' : 'What should it do?'}</span>
                <textarea
                  ref={taskRef}
                  className="tb-input tb-app-dialog__task"
                  value={task}
                  onChange={(e) => setTask(e.target.value)}
                  placeholder={current ? 'Add a chart of totals by month.' : 'Show collected, awaiting and overdue totals for Invoices, and list overdue ones with a Mark paid button.'}
                />
              </label>
              <div className="tb-field">
                <span className="tb-field__label">Data it can use</span>
                <AccessPicker tables={tables} projects={projectId ? undefined : ws?.projects} value={access} onChange={setAccess} />
                <p className="tb-meta">{accessSummary(access, tables)}</p>
              </div>
            </Step>
            <Step n={3} title={`Add ${code?.fileName ?? (current ? FILE[current.lang] : 'app.tsx')}`} hint="Upload the file the AI wrote, or paste its code.">
              <UploadStep
                code={code}
                onCode={setCode}
                report={report}
                reportNote={!code && current && report ? `In v${current.currentVersion}'s code with the new access. Saving the access still works, but the app may fail until its code is updated.` : undefined}
                keeping={current ? `v${current.currentVersion} · ${FILE[current.lang]}` : undefined}
              />
            </Step>
          </div>
          <div className="tb-app-dialog__col tb-app-dialog__col--prompt">
            <Step n={2} title="Copy the prompt" hint="Paste it into any AI chat. It has the IDs, field types, access rules and SDK calls the app needs.">
              <PromptStep
                request={current
                  ? { appId: current.id, name: name.trim() || current.name, task, access }
                  : { ...scope, name: name.trim() || (projectId ? 'New app' : 'Home app'), task, access }}
              />
            </Step>
          </div>
        </div>
      )}

      <footer className="tb-app-dialog__footer">
        {error && <p className="tb-form-error tb-app-dialog__error" role="alert">{error.message}</p>}
        {!current && projectId && (
          <label className="tb-row tb-app-dialog__check">
            <input type="checkbox" checked={favorite} onChange={(e) => setFav(e.target.checked)} />
            <span>Add to Favorites</span>
          </label>
        )}
        <div className="tb-header__spacer" />
        <button type="button" className="tb-btn" onClick={requestClose}>{tab === 'versions' ? 'Close' : 'Cancel'}</button>
        {tab === 'app' && (
          <>
            <button type="button" className="tb-btn" disabled={!code || report?.ok !== true || !!preview} onClick={startPreview}>
              <Icon name="eye" size="sm" />
              Preview
            </button>
            <button type="button" className="tb-btn tb-btn--primary" disabled={!canSave} onClick={save}>
              {busy ? 'Saving…' : current ? (code ? `Save as v${current.currentVersion + 1}` : 'Save') : 'Create app'}
            </button>
          </>
        )}
      </footer>
        </dialog>,
        document.body,
      )}
      {confirmClose && (
        <ConfirmDialog
          title="Discard changes?"
          confirmLabel="Discard"
          danger
          onClose={() => setConfirmClose(false)}
          onConfirm={async () => {
            onClose();
          }}
        >
          The name, the description, the data access and any code you pasted are not saved.
        </ConfirmDialog>
      )}
    </>
  );
}
