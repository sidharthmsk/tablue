import { useEffect, useId, useRef, useState, useSyncExternalStore } from 'react';
import type { CellValue, Field, RecordDetail, RecordMeta, TableRecord, TableSchema, View, Workspace } from '../../shared/types.ts';
import { api, asApiError } from '../api.ts';
import { isDocumentLibrary } from '../documents/library.ts';
import { DocumentPreview } from '../files/DocumentPreview.tsx';
import { attachmentsOf } from '../files/files.ts';
import { FieldInput } from '../grid/editors/FieldInput.tsx';
import { cellText, formatDateTime, sameValue, type CellContext } from '../grid/format.ts';
import { navigate, withRecord } from '../router.ts';
import { currentList, recordCache, type ListState } from '../stores/records.ts';
import { useStore } from '../stores/store.ts';
import { showToast } from '../stores/toasts.ts';
import { deleteRecords, updateRecords } from '../stores/writes.ts';
import { copyText } from '../ui/copyText.ts';
import { ConfirmDialog } from '../ui/Dialog.tsx';
import { GlyphLoader } from '../ui/glyph/GlyphLoader.tsx';
import { FIELD_ICONS, Icon } from '../ui/Icon.tsx';
import { Menu } from '../ui/Menu.tsx';
import { useExitAnimation } from '../ui/useExitAnimation.ts';

const noSubscribe = () => () => {};
const noState = (): ListState | null => null;
const closeSheet = () => navigate(withRecord(null));
const fieldsKey = (r: TableRecord | undefined) => (r ? JSON.stringify(Object.entries(r.fields).sort(([a], [b]) => (a < b ? -1 : 1))) : '');

/** What had focus when the sheet opened (normally the grid), to give it back when the sheet closes. */
let returnTo: HTMLElement | null = null;

/** A record's fields in a sheet on the right, over the current view. */
export function RecordSheet({ schema, view, recordId, workspace }: { schema: TableSchema; view: View; recordId: string; workspace: Workspace }) {
  const tableId = schema.table.id;
  const documentLibrary = isDocumentLibrary(schema, workspace);
  const path = `/tables/${tableId}/records/${encodeURIComponent(recordId)}`;
  const cache = recordCache(tableId);
  useStore(cache.version);
  const record = cache.get(recordId);
  const list = useStore(currentList);
  const listState = useSyncExternalStore(list ? list.store.subscribe : noSubscribe, list ? list.store.get : noState);
  const sheet = useRef<HTMLElement>(null);
  const [visible, setVisible] = useState(true);
  const { mounted, closing, onAnimationEnd } = useExitAnimation(visible);
  const close = () => setVisible(false);
  const closed = useRef(false);
  useEffect(() => {
    if (mounted || closed.current) return;
    closed.current = true;
    closeSheet();
  }, [mounted]);
  const seen = useRef(false);
  const deleting = useRef(false);
  // The record's values when `meta` was fetched; other values mean "Updated" is stale.
  const metaFor = useRef('');
  const [menu, setMenu] = useState<HTMLElement | null>(null);
  // Flashes "Saved" in the header after an edit lands.
  const [saved, setSaved] = useState(0);
  useEffect(() => {
    if (!saved) return;
    const t = setTimeout(() => setSaved(0), 1800);
    return () => clearTimeout(t);
  }, [saved]);
  const [confirming, setConfirming] = useState(false);
  const [meta, setMeta] = useState<RecordMeta | null>(null);
  const titleId = useId();
  const fieldId = useId();

  // Always fetch: lists load only the fields their view shows.
  useEffect(() => {
    const release = cache.hold(recordId);
    let live = true;
    const fetchedAt = cache.writeClock;
    api<RecordDetail>('GET', path).then(
      (res) => {
        if (!live) return;
        cache.merge(res.records, res.titles, fetchedAt);
        metaFor.current = fieldsKey(cache.get(recordId));
        setMeta(res.meta);
      },
      (e) => {
        if (!live) return;
        const error = asApiError(e);
        showToast(error.status === 404 ? "This record doesn't exist. It may have been deleted." : error.message);
        close();
      },
    );
    // Opened from a menu or a toast, focus may be on the body, or on the grid that a closing menu hands it to.
    const active = document.activeElement;
    if (active instanceof HTMLElement && active !== document.body && !active.closest('.tb-sheet')) returnTo = active;
    sheet.current?.focus({ preventScroll: true });
    return () => {
      live = false;
      release();
      // Closed rather than stepped to another record: give focus back.
      if (!new URLSearchParams(location.search).has('record') && (!document.activeElement || document.activeElement === document.body)) {
        if (returnTo?.isConnected) returnTo.focus({ preventScroll: true });
        returnTo = null;
      }
    };
  }, [tableId, recordId]);

  // Each record starts at its preview, not at the scroll position of the previous one.
  useEffect(() => {
    sheet.current?.querySelector('.tb-sheet__body')?.scrollTo({ top: 0 });
  }, [recordId]);

  // Deleted while open, by someone else: say so and close.
  useEffect(() => {
    if (record) seen.current = true;
    else if (seen.current && !deleting.current) {
      showToast('This record was deleted.');
      close();
    }
  }, [record]);

  // After the record changes (an edit here, another tab, psql), refetch the detail so "Updated" stays current.
  const key = fieldsKey(record);
  useEffect(() => {
    if (!meta || !key || key === metaFor.current) return;
    let live = true;
    const timer = setTimeout(() => {
      api<RecordDetail>('GET', path).then(
        (res) => {
          if (!live) return;
          metaFor.current = key;
          setMeta(res.meta);
        },
        () => {},
      );
    }, 500);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [key, meta]);

  // A menu item that was clicked is gone with its menu: keep focus in the sheet, so its keys keep working.
  useEffect(() => {
    if (!menu && (!document.activeElement || document.activeElement === document.body)) sheet.current?.focus({ preventScroll: true });
  }, [menu]);

  // A press outside the sheet closes it, as it closes a popover. Its own popovers,
  // dialogs and toasts are part of it; anything else — the grid, the header, the page — is not.
  useEffect(() => {
    function onPointerDown(e: PointerEvent) {
      const target = e.target instanceof Element ? e.target : null;
      if (!target || !target.isConnected) return;
      if (target.closest('.tb-sheet, .tb-popover, .tb-view-tabs-wrap, .tb-toolbar, dialog[open], .tb-toasts')) return;
      // A field saves on blur. The sheet goes on the press, before the browser's focus change
      // would blur the field, so hand it the blur now or the last typed sentence is lost.
      const active = document.activeElement;
      if (active instanceof HTMLElement && active !== sheet.current && sheet.current?.contains(active)) active.blur();
      close();
    }
    document.addEventListener('pointerdown', onPointerDown);
    return () => document.removeEventListener('pointerdown', onPointerDown);
  }, []);

  const offset = list && listState ? list.offsetOf(recordId) : undefined;
  const total = listState?.total ?? 0;

  async function go(delta: 1 | -1) {
    if (!list || offset === undefined) return;
    const next = offset + delta;
    if (next < 0 || next >= total) return;
    await list.fetchPages([Math.floor(next / list.pageSize)]);
    const nextId = list.idAt(next);
    if (nextId) navigate(withRecord(nextId), { replace: true });
  }

  // ←/→ step and Esc closes, while focus is in the sheet and not in a field or popover.
  useEffect(() => {
    function onKeyDown(e: KeyboardEvent) {
      if (e.defaultPrevented || document.querySelector('.tb-popover, dialog[open]')) return;
      const target = e.target as HTMLElement;
      if (!sheet.current?.contains(target) || target.closest('input, textarea, select')) return;
      if (e.key === 'Escape') {
        e.preventDefault();
        close();
      } else if (e.key === 'ArrowRight' || e.key === 'ArrowLeft') {
        e.preventDefault();
        void go(e.key === 'ArrowRight' ? 1 : -1);
      }
    }
    document.addEventListener('keydown', onKeyDown);
    return () => document.removeEventListener('keydown', onKeyDown);
  });

  const ctx: CellContext = { users: workspace.users, titles: cache.titles };
  const fields = schema.fields.filter((f) => !f.broken);
  const ordered = [...fields.filter((f) => f.primary), ...fields.filter((f) => !f.primary)];
  const shown = ordered.filter((f) => f.primary || !view.config.hidden.includes(f.id));
  if (documentLibrary) {
    const priority = ['Status', 'Document type', 'Correspondent', 'Document date'];
    shown.sort((a, b) => {
      const rank = (f: Field) => f.primary ? -1 : priority.indexOf(f.name) === -1 ? priority.length : priority.indexOf(f.name);
      return rank(a) - rank(b);
    });
  }
  const hidden = ordered.filter((f) => !f.primary && view.config.hidden.includes(f.id));
  const primary = fields.find((f) => f.primary);
  const fileField = fields.find((f) => f.name === 'File' && f.type === 'attachment');
  const previewFile = record && fileField ? attachmentsOf(record.fields[fileField.id])[0] : undefined;
  const title = (record && primary && cellText(primary, record.fields[primary.id], ctx)) || 'Untitled';
  const creator = meta?.createdBy ? workspace.users.find((u) => u.id === meta.createdBy) : undefined;

  function save(field: Field, value: CellValue, titles?: Record<string, string | null>) {
    if (titles) cache.merge([], titles);
    if (sameValue(cache.get(recordId)?.fields[field.id], value)) return;
    void updateRecords(tableId, [{ id: recordId, fields: { [field.id]: value } }]).then((ok) => ok && setSaved(Date.now()));
  }

  const fieldRow = (f: Field) => {
    const id = `${fieldId}-${f.id}`;
    const input = <FieldInput id={id} field={f} value={record!.fields[f.id] ?? null} ctx={ctx} onCommit={(v, t) => save(f, v, t)} />;
    // A checkbox is its own label: its name reads on the same line, not as an orphan box under a heading.
    if (f.type === 'checkbox') {
      return (
        <div key={f.id} className="tb-sheet__field tb-sheet__field--check">
          <label className="tb-sheet__check" htmlFor={id}>
            {input}
            <span className="tb-field__label">
              <Icon name={FIELD_ICONS[f.type]} size="sm" />
              {f.name}
            </span>
          </label>
        </div>
      );
    }
    return (
      <div key={f.id} className="tb-sheet__field">
        <label className="tb-field__label" htmlFor={id}>
          <Icon name={FIELD_ICONS[f.type]} size="sm" />
          {f.name}
        </label>
        {input}
      </div>
    );
  };

  if (!mounted) return null;
  return (
    <aside ref={sheet} className={`tb-sheet${documentLibrary ? ' tb-sheet--document' : ''}`} role="dialog" aria-labelledby={titleId} tabIndex={-1} data-closing={closing ? '' : undefined} onAnimationEnd={onAnimationEnd}>
      <header className="tb-sheet__header">
        {/* The record's name, and where it sits in the view: content in a header that used to be empty (#57). */}
        <h2 id={titleId} className="tb-sheet__title">{record && meta ? title : ''}</h2>
        {saved > 0 && <span className="tb-sheet__saved" role="status"><Icon name="check" size="xs" />Saved</span>}
        <span className="tb-sheet__count">{offset !== undefined ? `${(offset + 1).toLocaleString()} of ${total.toLocaleString()}` : ''}</span>
        <span className="tb-sheet__spacer" />
        <button type="button" className="tb-icon-btn" aria-label="Previous record" disabled={offset === undefined || offset === 0} onClick={() => void go(-1)}>
          <Icon name="chevronLeft" size="sm" />
        </button>
        <button type="button" className="tb-icon-btn" aria-label="Next record" disabled={offset === undefined || offset >= total - 1} onClick={() => void go(1)}>
          <Icon name="chevronRight" size="sm" />
        </button>
        <button type="button" className="tb-icon-btn" aria-label="Record actions" aria-haspopup="menu" aria-expanded={menu !== null} onClick={(e) => setMenu(e.currentTarget)}>
          <Icon name="more" size="sm" />
        </button>
        <button type="button" className="tb-icon-btn" aria-label="Close" title="Close (Esc)" onClick={close}>
          <Icon name="close" size="sm" />
        </button>
      </header>
      <div className="tb-sheet__body">
        {/* Fields wait for the full record: a field the list didn't load would look empty, and saving it would clear it. */}
        {!record || !meta ? (
          <GlyphLoader />
        ) : (
          <>
            {previewFile && <DocumentPreview file={previewFile} />}
            {shown.map(fieldRow)}
            {hidden.length > 0 && (
              <details className="tb-sheet__hidden">
                <summary><Icon name="chevronRight" size="xs" />Hidden in this view · {hidden.length}</summary>
                <div className="tb-sheet__hidden-fields">{hidden.map(fieldRow)}</div>
              </details>
            )}
          </>
        )}
      </div>
      {meta && (
        <footer className="tb-sheet__footer">
          <span>{creator ? `Created by ${creator.name} · ${formatDateTime(meta.createdAt)}` : `Created ${formatDateTime(meta.createdAt)}`}</span>
          {/* A record untouched since it was made says so once, in the same formatter. */}
          {formatDateTime(meta.updatedAt) !== formatDateTime(meta.createdAt) && <span>Updated {formatDateTime(meta.updatedAt)}</span>}
        </footer>
      )}
      {menu && (
        <Menu
          anchor={menu}
          label="Record actions"
          onClose={() => setMenu(null)}
          items={[
            {
              label: 'Copy link',
              onSelect: () => void copyText(location.origin + withRecord(recordId)).then((ok) => showToast(ok ? 'Link copied' : "Couldn't copy the link")),
            },
            { label: 'Delete record', danger: true, onSelect: () => setConfirming(true) },
          ]}
        />
      )}
      {/* The same question the grid asks: one destructive path in the product, not two. */}
      {confirming && (
        <ConfirmDialog
          title="Delete 1 record?"
          confirmLabel="Delete record"
          danger
          onClose={() => setConfirming(false)}
          onConfirm={async () => {
            deleting.current = true;
            if (await deleteRecords(tableId, [recordId])) close();
            else deleting.current = false;
          }}
        >
          They're removed for everyone. This can't be undone.
        </ConfirmDialog>
      )}
    </aside>
  );
}
