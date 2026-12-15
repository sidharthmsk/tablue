import { useEffect, useRef, useState, type DragEvent } from 'react';
import type { User, Workspace } from '../../shared/types.ts';
import { ApiError, asApiError } from '../api.ts';
import { inboxViewId, isDocumentLibrary } from '../documents/library.ts';
import { reportUpload, saveDocumentFiles } from '../documents/upload.ts';
import { Grid } from '../grid/Grid.tsx';
import { ViewTabs } from '../grid/ViewTabs.tsx';
import { Calendar } from '../calendar/Calendar.tsx';
import { ListView } from '../list/ListView.tsx';
import { FormView } from '../form/FormView.tsx';
import { Gallery } from '../gallery/Gallery.tsx';
import { Kanban } from '../kanban/Kanban.tsx';
import { RecordSheet } from '../record/RecordSheet.tsx';
import { navigate } from '../router.ts';
import { rememberRecent } from '../stores/recent.ts';
import { loadTable, useTable } from '../stores/tables.ts';
import { step } from '../stores/undo.ts';
import { showToast } from '../stores/toasts.ts';
import { ErrorBoundary } from '../ui/ErrorBoundary.tsx';
import { EmptyState } from '../ui/glyph/EmptyState.tsx';
import { Icon } from '../ui/Icon.tsx';
import { GlyphLoader } from '../ui/glyph/GlyphLoader.tsx';
import { Header } from './Header.tsx';

export function TablePage({ tableId, viewId, recordId, me, workspace }: {
  tableId: string;
  viewId: string | null;
  recordId: string | null;
  me: User;
  workspace: Workspace | null;
}) {
  const schema = useTable(tableId);
  const [problem, setProblem] = useState<string | null>(null);
  const [dropOver, setDropOver] = useState(false);
  const [uploadBusy, setUploadBusy] = useState(false);
  const dragDepth = useRef(0);

  useEffect(() => {
    loadTable(tableId).then(
      () => {},
      (e) => setProblem(e instanceof ApiError && e.status === 404
        ? "This table doesn't exist. It may have been deleted."
        : "Couldn't load this table. Reload the page to try again."),
    );
  }, [tableId]);

  // The open view is what was visited; a table with no views is visited as itself.
  useEffect(() => {
    if (!schema) return;
    const open = schema.views.find((v) => v.id === viewId) ?? schema.views[0];
    rememberRecent(open ? 'view' : 'table', open ? open.id : tableId);
  }, [schema, viewId, tableId]);

  // ⌘Z and ⇧⌘Z (or Ctrl+Y). Text fields keep the browser's own undo, and open popovers and dialogs keep their keys.
  useEffect(() => {
    function onKeyDown(e: KeyboardEvent) {
      if (!(e.metaKey || e.ctrlKey) || e.altKey) return;
      const key = e.key.toLowerCase();
      const dir = key === 'z' ? (e.shiftKey ? 'redo' : 'undo') : key === 'y' && e.ctrlKey && !e.shiftKey ? 'redo' : null;
      if (!dir || e.defaultPrevented || document.querySelector('.tb-popover, dialog[open]')) return;
      if ((e.target as HTMLElement).closest?.('input, textarea, select, [contenteditable="true"]')) return;
      e.preventDefault();
      void step(tableId, dir);
    }
    document.addEventListener('keydown', onKeyDown);
    return () => document.removeEventListener('keydown', onKeyDown);
  }, [tableId]);

  if (problem) {
    return <div className="tb-page"><EmptyState glyph="000010000" title={problem} /></div>;
  }
  if (!schema || !workspace) return <GlyphLoader />;
  const table = workspace.tables.find((t) => t.id === tableId) ?? schema.table;
  const view = schema.views.find((v) => v.id === viewId) ?? schema.views[0];
  const documentLibrary = isDocumentLibrary(schema, workspace);

  async function addFiles(files: FileList | File[]) {
    if (files.length === 0) return;
    setUploadBusy(true);
    try {
      const result = await saveDocumentFiles(schema!, view!, me, files);
      reportUpload(result);
      const inbox = inboxViewId(schema!);
      if (result.created > 0 && inbox) navigate(`/t/${schema!.table.id}/${inbox}`);
    } catch (err) {
      showToast(asApiError(err).message);
    } finally {
      setUploadBusy(false);
    }
  }

  function dragEnter(e: DragEvent<HTMLDivElement>) {
    if (!documentLibrary || !e.dataTransfer.types.includes('Files')) return;
    e.preventDefault();
    dragDepth.current += 1;
    setDropOver(true);
  }

  function dragLeave(e: DragEvent<HTMLDivElement>) {
    if (!documentLibrary) return;
    e.preventDefault();
    dragDepth.current = Math.max(0, dragDepth.current - 1);
    if (dragDepth.current === 0) setDropOver(false);
  }

  function drop(e: DragEvent<HTMLDivElement>) {
    dragDepth.current = 0;
    setDropOver(false);
    if (!documentLibrary || e.defaultPrevented || (e.target as HTMLElement).closest('.tb-files')) return;
    if (e.dataTransfer.files.length === 0) return;
    e.preventDefault();
    void addFiles(e.dataTransfer.files);
  }

  return (
    <div
      className="tb-table-page"
      onDragEnter={dragEnter}
      onDragOver={(e) => documentLibrary && e.dataTransfer.types.includes('Files') && e.preventDefault()}
      onDragLeave={dragLeave}
      onDrop={drop}
    >
      <Header table={table} schema={schema} workspace={workspace} view={view} me={me} favorite={workspace.favorites.includes(table.id)} route={{ name: 'table', tableId, viewId: view.id, recordId }} />
      <div className={recordId ? 'tb-view-tabs-wrap tb-view-tabs-wrap--sheet' : 'tb-view-tabs-wrap'}>
        <ViewTabs schema={schema} view={view} favorites={workspace.favorites} hideAdd={recordId !== null} />
      </div>
      <ErrorBoundary key={view.id}>
        {view.type === 'grid' ? (
          <Grid key={view.id} schema={schema} view={view} workspace={workspace} me={me} sheetOpen={recordId !== null} openRecordId={recordId} />
        ) : view.type === 'kanban' ? (
          <Kanban key={view.id} schema={schema} view={view} workspace={workspace} me={me} sheetOpen={recordId !== null} />
        ) : view.type === 'gallery' ? (
          <Gallery key={view.id} schema={schema} view={view} workspace={workspace} me={me} sheetOpen={recordId !== null} />
        ) : view.type === 'calendar' ? (
          <Calendar key={view.id} schema={schema} view={view} workspace={workspace} me={me} sheetOpen={recordId !== null} />
        ) : view.type === 'list' ? (
          <ListView key={view.id} schema={schema} view={view} workspace={workspace} me={me} sheetOpen={recordId !== null} />
        ) : (
          <FormView key={view.id} schema={schema} view={view} workspace={workspace} />
        )}
      </ErrorBoundary>
      {recordId && (
        <ErrorBoundary key={recordId}>
          <RecordSheet schema={schema} view={view} recordId={recordId} workspace={workspace} />
        </ErrorBoundary>
      )}
      {documentLibrary && dropOver && (
        <div className="tb-document-drop" role="status">
          <Icon name="arrowUp" size="md" />
          <strong>{uploadBusy ? 'Adding documents…' : 'Drop files to add documents'}</strong>
          <span>Each file becomes one record.</span>
        </div>
      )}
    </div>
  );
}
