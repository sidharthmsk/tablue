import { useEffect, useState, type MouseEvent } from 'react';
import type { AppDetail, User, Workspace } from '../../shared/types.ts';
import { api, asApiError } from '../api.ts';
import { AppDialog } from '../apps/AppDialog.tsx';
import { AppFrame, type FrameProblem } from '../apps/AppFrame.tsx';
import { AppRecord } from '../apps/AppScreen.tsx';
import { ViewCode } from '../apps/ViewCode.tsx';
import { navigate } from '../router.ts';
import { showToast } from '../stores/toasts.ts';
import { loadWorkspace, setAppIcon } from '../stores/workspace.ts';
import { copyText } from '../ui/copyText.ts';
import { ConfirmDialog } from '../ui/Dialog.tsx';
import { Icon } from '../ui/Icon.tsx';
import { IconPicker } from '../ui/IconPicker.tsx';
import { ItemGlyph } from '../ui/ItemGlyph.tsx';
import { Menu } from '../ui/Menu.tsx';
import { GlyphLoader } from '../ui/glyph/GlyphLoader.tsx';

const FILE = { ts: 'app.ts', tsx: 'app.tsx', js: 'app.js' } as const;

type Pop =
  | { kind: 'menu'; anchor: HTMLElement }
  | { kind: 'icon'; anchor: HTMLElement }
  | { kind: 'edit'; tab: 'app' | 'versions' }
  | { kind: 'code' }
  | { kind: 'delete' }
  | { kind: 'record'; table: string; id: string }
  | null;

function dismissedKey(userId: string): string {
  return `tabula.homeApp.dismissed.${userId}`;
}

function setupDismissed(userId: string): boolean {
  try {
    return localStorage.getItem(dismissedKey(userId)) === '1';
  } catch {
    return false;
  }
}

/** The workspace's Home app, or a quiet row to make one (home app spec §6). */
export function HomeApp({ me, workspace }: { me: User; workspace: Workspace }) {
  const app = workspace.apps.find((a) => a.projectId === null);
  const [detail, setDetail] = useState<AppDetail | null>(null);
  const [problem, setProblem] = useState<FrameProblem | null>(null);
  const [run, setRun] = useState(0);
  const [pop, setPop] = useState<Pop>(null);
  const [dismissed, setDismissed] = useState(() => setupDismissed(me.id));
  const [settingUp, setSettingUp] = useState(false);

  useEffect(() => {
    if (!app) {
      setDetail(null);
      return;
    }
    let cancelled = false;
    api<AppDetail>('GET', `/apps/${app.id}`).then(
      (d) => !cancelled && setDetail(d),
      () => !cancelled && showToast("Couldn't load the Home app."),
    );
    return () => {
      cancelled = true;
    };
  }, [app?.id, app?.currentVersion]);

  if (!app) {
    if (dismissed) return null;
    return (
      <div className="tb-home-app-setup">
        <button type="button" className="tb-home-app-setup__action" onClick={() => setSettingUp(true)}>
          <Icon name="plus" size="lg" />
          Set up a Home dashboard
        </button>
        <button
          type="button"
          className="tb-icon-btn"
          aria-label="Dismiss"
          onClick={() => {
            setDismissed(true);
            try {
              localStorage.setItem(dismissedKey(me.id), '1');
            } catch {
              // The row comes back next time; nothing else depends on it.
            }
          }}
        >
          <Icon name="close" size="lg" />
        </button>
        {settingUp && <AppDialog mode={{ kind: 'new', projectId: null }} onClose={() => setSettingUp(false)} />}
      </div>
    );
  }

  async function copyLink() {
    if (await copyText(`${location.origin}/a/${app!.id}`)) showToast('Link copied');
    else showToast("Couldn't copy the link.");
  }

  const name = app.name;
  const icon = app.icon;

  return (
    <section className="tb-section tb-home-app" aria-labelledby="home-app">
      <div className="tb-row">
        <h2 className="tb-section__title tb-home-app__title" id="home-app">
          <span className="tb-muted" style={{ display: 'flex' }}><ItemGlyph icon={icon} fallback="app" size={16} /></span>
          {name}
        </h2>
        <div className="tb-header__spacer" />
        <button
          type="button"
          className="tb-icon-btn"
          aria-label="Home app actions"
          aria-haspopup="menu"
          onClick={(e: MouseEvent<HTMLElement>) => setPop(pop ? null : { kind: 'menu', anchor: e.currentTarget })}
        >
          <Icon name="more" />
        </button>
      </div>

      {problem && (
        <div className="tb-app-screen__bar" role="alert">
          <Icon name="warning" size="sm" />
          <span className="tb-app-screen__bar-text">
            {problem.kind === 'error' && <>The app hit an error: {problem.message}{problem.line ? ` (line ${problem.line})` : ''}</>}
            {problem.kind === 'left' && 'This app tried to leave its page and was stopped.'}
            {problem.kind === 'timeout' && "The app didn't start."}
          </span>
          <button type="button" className="tb-btn tb-btn--sm" onClick={() => { setProblem(null); setRun((n) => n + 1); }}>Reload</button>
          {problem.kind === 'error' && <button type="button" className="tb-btn tb-btn--sm" onClick={() => setPop({ kind: 'code' })}>View code</button>}
        </div>
      )}

      {!detail ? (
        <div className="tb-home-app__loading"><GlyphLoader size={20} /></div>
      ) : (
        <AppFrame
          key={`${detail.currentVersion}-${run}`}
          appId={app.id}
          access={detail.access}
          me={me}
          fit
          onProblem={setProblem}
          onStarted={() => {}}
          onOpenRecord={(table, id) => setPop({ kind: 'record', table, id })}
          onToast={(text) => showToast(text)}
        />
      )}

      {pop?.kind === 'menu' && (
        <Menu
          anchor={pop.anchor}
          label="Home app actions"
          onClose={() => setPop(null)}
          items={[
            { label: 'Edit app', onSelect: () => setPop({ kind: 'edit', tab: 'app' }) },
            { label: 'Open full screen', onSelect: () => navigate(`/a/${app.id}`) },
            { label: 'Versions', onSelect: () => setPop({ kind: 'edit', tab: 'versions' }) },
            { label: 'View code', onSelect: () => setPop({ kind: 'code' }) },
            { label: 'Change icon…', onSelect: () => setPop({ kind: 'icon', anchor: pop.anchor }) },
            { label: 'Copy link', onSelect: () => void copyLink() },
            { label: 'Delete app', danger: true, onSelect: () => setPop({ kind: 'delete' }) },
          ]}
        />
      )}
      {pop?.kind === 'icon' && (
        <IconPicker anchor={pop.anchor} name={name} current={icon} fallback="app" onPick={(next) => setAppIcon(app.id, next)} onClose={() => setPop(null)} />
      )}
      {pop?.kind === 'code' && detail && (
        <ViewCode title={`${name} · v${detail.currentVersion} · ${FILE[detail.lang]}`} source={detail.source} onClose={() => setPop(null)} />
      )}
      {pop?.kind === 'edit' && detail && (
        <AppDialog
          mode={{ kind: 'edit', app: detail, tab: pop.tab }}
          onClose={() => setPop(null)}
          onSaved={(d) => {
            setDetail(d);
            setProblem(null);
            setRun((n) => n + 1);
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
            try {
              await api('DELETE', `/apps/${app.id}`);
              await loadWorkspace();
            } catch (e) {
              showToast(asApiError(e).message);
            }
          }}
        >
          This deletes the app and all its versions. Its tables and records stay. This can't be undone.
        </ConfirmDialog>
      )}
      {pop?.kind === 'record' && detail?.access[pop.table] && (
        <AppRecord table={pop.table} recordId={pop.id} workspace={workspace} />
      )}
    </section>
  );
}
