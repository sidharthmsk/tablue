import { useEffect, useState, type MouseEvent } from 'react';
import type { AppDetail, User, Workspace } from '../../shared/types.ts';
import { api, ApiError } from '../api.ts';
import { RecordSheet } from '../record/RecordSheet.tsx';
import { navigate } from '../router.ts';
import { SidebarButton } from '../shell/Sidebar.tsx';
import { Breadcrumb } from '../shell/Breadcrumbs.tsx';
import type { Route } from '../router.ts';
import { loadTable, useTable } from '../stores/tables.ts';
import { showToast } from '../stores/toasts.ts';
import { rememberRecent } from '../stores/recent.ts';
import { loadWorkspace, setFavorite } from '../stores/workspace.ts';
import { copyText } from '../ui/copyText.ts';
import { ConfirmDialog } from '../ui/Dialog.tsx';
import { ErrorBoundary } from '../ui/ErrorBoundary.tsx';
import { GlyphLoader } from '../ui/glyph/GlyphLoader.tsx';
import { Icon } from '../ui/Icon.tsx';
import { Menu } from '../ui/Menu.tsx';
import { useMedia } from '../ui/useMedia.ts';
import { AppDialog } from './AppDialog.tsx';
import { AppFrame, type FrameProblem } from './AppFrame.tsx';
import { ViewCode } from './ViewCode.tsx';

const FILE = { ts: 'app.ts', tsx: 'app.tsx', js: 'app.js' } as const;

/** "Invoices", "Invoices and Clients", "Invoices, Clients and Time log". */
function names(list: string[]): string {
  return list.length <= 1 ? (list[0] ?? '') : `${list.slice(0, -1).join(', ')} and ${list[list.length - 1]}`;
}

/** `/a/:app`: one app filling the page, with its header and footer (apps spec §7). */
export function AppScreen({ appId, record, me, workspace, route }: {
  appId: string;
  record: { table: string; id: string } | null;
  me: User;
  workspace: Workspace | null;
  route: Route;
}) {
  const [detail, setDetail] = useState<AppDetail | null>(null);
  const [missing, setMissing] = useState<string | null>(null);
  const [problem, setProblem] = useState<FrameProblem | null>(null);
  const [loaded, setLoaded] = useState<number | null>(null);
  // Remounting the frame is Reload.
  const [run, setRun] = useState(0);
  const [pop, setPop] = useState<{ kind: 'menu'; anchor: HTMLElement } | { kind: 'delete' | 'code' } | { kind: 'edit'; tab: 'app' | 'versions' } | null>(null);
  const [copied, setCopied] = useState(false);
  // A phone header keeps the name: Edit app and Share move into the actions menu.
  const phone = useMedia('(max-width: 767px)');

  const summary = workspace?.apps.find((a) => a.id === appId);
  const current = summary?.currentVersion;

  useEffect(() => rememberRecent('app', appId), [appId]);

  // Grants and the language come with the detail; refetched when the app changes.
  useEffect(() => {
    let cancelled = false;
    api<AppDetail>('GET', `/apps/${appId}`).then(
      (d) => !cancelled && setDetail(d),
      (e) => !cancelled && setMissing(e instanceof ApiError && e.status === 404
        ? "This app doesn't exist. It may have been deleted."
        : "Couldn't load this app. Reload the page to try again."),
    );
    return () => {
      cancelled = true;
    };
  }, [appId, current]);

  if (missing) {
    return (
      <div className="tb-page">
        <p className="tb-form-error">{missing}</p>
      </div>
    );
  }
  if (!detail || !workspace) return <GlyphLoader />;

  const project = workspace.projects.find((p) => p.id === detail.projectId);
  const tableName = (id: string) => workspace.tables.find((t) => t.id === id)?.name ?? id;
  const granted = Object.keys(detail.access);
  const reads = granted.map(tableName);
  const writes = granted.filter((id) => detail.access[id].level === 'write').map(tableName);
  const favorite = workspace.favorites.includes(appId);
  const name = summary?.name ?? detail.name;
  const icon = summary ? summary.icon : detail.icon;
  const share = async () => {
    if (await copyText(`${location.origin}/a/${appId}`)) {
      if (phone) showToast('Link copied');
      else {
        setCopied(true);
        setTimeout(() => setCopied(false), 2000);
      }
    } else showToast("Couldn't copy the link.");
  };
  const reload = () => {
    setProblem(null);
    setLoaded(null);
    setRun((n) => n + 1);
  };

  return (
    <div className="tb-app-screen">
      <header className="tb-header">
        <SidebarButton />
        <Breadcrumb workspace={workspace} project={project} item={{ kind: 'app', id: appId, name, icon }} route={route} />
        {detail.projectId !== null && (
          <button type="button" className="tb-icon-btn" aria-label="Favorite" aria-pressed={favorite} onClick={() => setFavorite(appId, !favorite)}>
            <Icon name="star" size="sm" filled={favorite} />
          </button>
        )}
        <div className="tb-header__spacer" />
        {reads.length > 0 && (
          <span className="tb-app-screen__tables" title={`This app can use ${names(reads)}`}>
            <Icon name="lock" size="sm" />
            {reads.join(', ')}
          </span>
        )}
        {!phone && (
          <>
            <button type="button" className="tb-btn tb-btn--sm" onClick={() => setPop({ kind: 'edit', tab: 'app' })}>
              <Icon name="code" size="sm" />
              Edit app
            </button>
            <button type="button" className="tb-btn tb-btn--sm" onClick={share}>
              {copied ? 'Link copied' : 'Share'}
            </button>
          </>
        )}
        <button
          type="button"
          className="tb-icon-btn"
          aria-label="App actions"
          aria-haspopup="menu"
          onClick={(e: MouseEvent<HTMLElement>) => setPop(pop ? null : { kind: 'menu', anchor: e.currentTarget })}
        >
          <Icon name="more" />
        </button>
      </header>

      {problem && (
        <div className="tb-app-screen__bar" role="alert">
          <Icon name="warning" size="sm" />
          <span className="tb-app-screen__bar-text">
            {problem.kind === 'error' && <>The app hit an error: {problem.message}{problem.line ? ` (line ${problem.line})` : ''}</>}
            {problem.kind === 'left' && 'This app tried to leave its page and was stopped.'}
            {problem.kind === 'timeout' && "The app didn't start."}
          </span>
          <button type="button" className="tb-btn tb-btn--sm" onClick={reload}>Reload</button>
          {problem.kind === 'error' && <button type="button" className="tb-btn tb-btn--sm" onClick={() => setPop({ kind: 'code' })}>View code</button>}
        </div>
      )}
      {loaded !== null && current !== undefined && current > loaded && (
        <div className="tb-app-screen__bar tb-app-screen__bar--info" role="status">
          <span className="tb-app-screen__bar-text">Updated to v{current}</span>
          <button type="button" className="tb-btn tb-btn--sm" onClick={reload}>Reload</button>
        </div>
      )}

      <AppFrame
        key={run}
        appId={appId}
        access={detail.access}
        me={me}
        onProblem={setProblem}
        onStarted={setLoaded}
        onOpenRecord={(table, id) => navigate(`/a/${appId}?table=${encodeURIComponent(table)}&record=${encodeURIComponent(id)}`)}
        onToast={(text) => showToast(text)}
      />

      <footer className="tb-app-screen__footer">
        <span className="tb-app-screen__grants">
          <Icon name="lock" size="sm" />
          <span className="tb-app-screen__grants-text">
            {reads.length === 0 ? 'Uses no tables.' : `Reads ${names(reads)}.`}
            {writes.length > 0 && ` Writes ${names(writes)}.`}
          </span>
        </span>
        <span className="tb-app-screen__file">{FILE[detail.lang]} · v{loaded ?? current}</span>
      </footer>

      {record && detail.access[record.table] && <AppRecord table={record.table} recordId={record.id} workspace={workspace} />}

      {pop?.kind === 'menu' && (
        <Menu
          anchor={pop.anchor}
          label="App actions"
          onClose={() => setPop(null)}
          items={[
            ...(phone ? [
              { label: 'Edit app', onSelect: () => setPop({ kind: 'edit', tab: 'app' }) },
              { label: 'Share link', onSelect: () => void share() },
            ] : []),
            { label: 'View code', onSelect: () => setPop({ kind: 'code' }) },
            { label: 'Versions', onSelect: () => setPop({ kind: 'edit', tab: 'versions' }) },
            { label: 'Delete app', danger: true, onSelect: () => setPop({ kind: 'delete' }) },
          ]}
        />
      )}
      {pop?.kind === 'code' && <ViewCode title={`${name} · v${detail.currentVersion} · ${FILE[detail.lang]}`} source={detail.source} onClose={() => setPop(null)} />}
      {pop?.kind === 'edit' && (
        <AppDialog
          mode={{ kind: 'edit', app: detail, tab: pop.tab }}
          onClose={() => setPop(null)}
          onSaved={(d) => {
            const newer = d.currentVersion !== detail.currentVersion;
            setDetail(d);
            // Grants apply at once on the server; a new version needs the frame reloaded.
            if (newer) reload();
          }}
        />
      )}
      {pop?.kind === 'delete' && (
        <ConfirmDialog
          title={`Delete ${name}?`}
          confirmLabel="Delete app"
          danger
          onClose={() => setPop(null)}
          onConfirm={async () => {
            await api('DELETE', `/apps/${appId}`);
            navigate('/', { replace: true });
            await loadWorkspace();
          }}
        >
          This deletes the app and all its versions. Its tables and records stay. This can't be undone.
        </ConfirmDialog>
      )}
    </div>
  );
}

/** The record sheet over the app, for `tabula.openRecord`. */
export function AppRecord({ table, recordId, workspace }: { table: string; recordId: string; workspace: Workspace }) {
  const schema = useTable(table);
  useEffect(() => {
    if (!schema) void loadTable(table).catch(() => showToast("Couldn't open that record."));
  }, [schema, table]);
  const view = schema?.views[0];
  if (!schema || !view) return <GlyphLoader />;
  return (
    <ErrorBoundary key={recordId}>
      <RecordSheet schema={schema} view={view} recordId={recordId} workspace={workspace} />
    </ErrorBoundary>
  );
}
