import { useEffect, useState } from 'react';
import type {
  TokenLevel, ApiToken, CreateApiTokenRequest, CreatedApiToken, McpSettings, Table, TokenCall, TokenGrant, UpdateApiTokenRequest, Workspace,
} from '../../shared/types.ts';
import { api } from '../api.ts';
import { copyText } from '../ui/copyText.ts';
import { ConfirmDialog } from '../ui/Dialog.tsx';
import { Field } from '../ui/Field.tsx';
import { Select, type SelectOption } from '../ui/Select.tsx';
import { fieldError, useAction } from '../ui/useAction.ts';
import { effectiveAccess, LEVEL_LABELS, liveGrants, preview, setGrant, summary, type AccessSettings, type TableAccess } from './tokenAccess.ts';
import { EmptyState } from '../ui/glyph/EmptyState.tsx';
import { Glyph } from '../ui/glyph/Glyph.tsx';
import { projectGlyph } from './sidebar/projectGlyph.ts';

type Mode = 'read' | 'write' | 'restricted';

const MODES: [Mode, string][] = [['write', 'Whole workspace'], ['read', 'Whole workspace, read only'], ['restricted', 'Only what I choose']];

const LEVELS: TokenLevel[] = ['none', 'read', 'write', 'delete'];
type ProjectChoice = TokenLevel | 'unset';
type TableChoice = TokenLevel | 'inherit';

/** What's being edited: a new token (`id` null) or an existing one's access. */
interface Draft {
  id: string | null;
  name: string;
  mode: Mode;
  grants: TokenGrant[];
}

const settingsOf = (d: Draft): AccessSettings => ({
  scope: d.mode === 'read' ? 'read' : 'write',
  restricted: d.mode === 'restricted',
  grants: d.grants,
});
const modeOf = (t: ApiToken): Mode => (t.restricted ? 'restricted' : t.scope);

/** Personal access tokens for AI agents that connect to `/mcp`, and what each one may reach (#58). */
export function AccessTokens({ workspace }: { workspace: Workspace | null }) {
  const [tokens, setTokens] = useState<ApiToken[] | null>(null);
  const [settings, setSettings] = useState<McpSettings>({ deleteEnabled: false });
  const [draft, setDraft] = useState<Draft | null>(null);
  const [created, setCreated] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const [activity, setActivity] = useState<{ id: string; calls: TokenCall[] } | null>(null);
  const [revoking, setRevoking] = useState<ApiToken | null>(null);
  const projects = workspace?.projects ?? [];
  const tables = workspace?.tables ?? [];

  const load = async () => setTokens(await api<ApiToken[]>('GET', '/tokens'));
  useEffect(() => {
    void load();
    void api<McpSettings>('GET', '/tokens/settings').then(setSettings, () => {});
  }, []);

  const save = useAction(async () => {
    if (!draft) return;
    const s = settingsOf(draft);
    const grants = liveGrants(draft.grants, projects, tables);
    if (draft.id === null) {
      const body: CreateApiTokenRequest = { name: draft.name, scope: s.scope, restricted: s.restricted, grants };
      const res = await api<CreatedApiToken>('POST', '/tokens', body);
      const command = `claude mcp add --transport http tablue ${location.origin}/mcp --header "Authorization: Bearer ${res.secret}"`;
      setCreated(command);
      setCopied(await copyText(command));
    } else {
      const body: UpdateApiTokenRequest = { name: draft.name, scope: s.scope, restricted: s.restricted, grants };
      await api<ApiToken>('PATCH', `/tokens/${draft.id}`, body);
    }
    setDraft(null);
    await load();
  });

  async function showActivity(id: string) {
    if (activity?.id === id) return setActivity(null);
    setActivity({ id, calls: await api<TokenCall[]>('GET', `/tokens/${id}/activity`) });
  }

  return (
    <section className="tb-section">
      <div className="tb-row">
        <span style={{ flex: 1 }} />
        {!draft && (
          <button className="tb-btn tb-btn--primary tb-btn--sm" onClick={() => { setCreated(null); setDraft({ id: null, name: '', mode: 'write', grants: [] }); }}>
            New token
          </button>
        )}
      </div>
      <p className="tb-muted">
        Agents such as Claude Code and Cursor can read and edit records through the MCP server at <code>{location.origin}/mcp</code>.
        Give each one its own token, and limit it to the projects and tables it needs. It can never do more than you can.
        {settings.deleteEnabled ? ' Deleting rows over MCP is on for this server.' : ' Deleting rows over MCP is off for this server (MCP_ALLOW_DELETE), so no token can delete.'}
      </p>

      {draft && (
        <TokenEditor
          draft={draft}
          onChange={setDraft}
          projects={projects}
          tables={tables}
          deleteEnabled={settings.deleteEnabled}
          busy={save.busy}
          error={save.error}
          onSave={() => save.run()}
          onCancel={() => setDraft(null)}
        />
      )}

      {created && (
        <div className="tb-access__created">
          <p className="tb-muted">Copy this now; the token isn't shown again. Run it to add Tablue to Claude Code, or use the URL and header in any MCP client.</p>
          <div className="tb-row">
            <input className="tb-input" style={{ flex: 1 }} readOnly value={created} aria-label="Setup command" onFocus={(e) => e.target.select()} />
            <button className="tb-btn" onClick={async () => setCopied(await copyText(created))}>{copied ? 'Copied' : 'Copy'}</button>
          </div>
        </div>
      )}

      {tokens && tokens.length === 0 && !draft && <EmptyState glyph="000010000" title="No tokens yet" body="Create one to let an MCP client read or write this workspace." />}
      {tokens && tokens.length > 0 && (
        <ul className="tb-list tb-access__tokens">
          {tokens.map((t) => (
            <li key={t.id} className="tb-access__token">
              <div className="tb-row" style={{ width: '100%' }}>
                <div className="tb-list__main">
                  <span>{t.name}</span>
                  <span className="tb-list__sub">
                    …{t.hint} · Created {day(t.createdAt)} · {t.lastUsedAt ? `Last used ${when(t.lastUsedAt)}` : 'Never used'}
                  </span>
                  <span className="tb-list__sub tb-access__summary">{summary(t, tables, settings.deleteEnabled)}</span>
                </div>
                <span className={t.restricted ? 'tb-tag tb-color-blue' : 'tb-tag'}>{t.restricted ? 'Scoped' : 'Workspace'}</span>
                <button className="tb-btn tb-btn--sm" onClick={() => { setCreated(null); setDraft({ id: t.id, name: t.name, mode: modeOf(t), grants: t.grants }); }}>
                  Edit access
                </button>
                <button className="tb-btn tb-btn--sm tb-btn--ghost" aria-expanded={activity?.id === t.id} onClick={() => void showActivity(t.id)}>Activity</button>
                <button className="tb-btn tb-btn--sm tb-btn--ghost" onClick={() => setRevoking(t)}>Revoke</button>
              </div>
              {activity?.id === t.id && <Activity calls={activity.calls} />}
            </li>
          ))}
        </ul>
      )}
      {revoking && (
        <ConfirmDialog
          title={`Revoke ${revoking.name}?`}
          confirmLabel="Revoke token"
          danger
          onClose={() => setRevoking(null)}
          onConfirm={async () => {
            await api('DELETE', `/tokens/${revoking.id}`);
            if (draft?.id === revoking.id) setDraft(null);
            await load();
          }}
        >
          Agents using it stop working at once. This can't be undone.
        </ConfirmDialog>
      )}
    </section>
  );
}

function TokenEditor({ draft, onChange, projects, tables, deleteEnabled, busy, error, onSave, onCancel }: {
  draft: Draft;
  onChange: (d: Draft) => void;
  projects: Workspace['projects'];
  tables: Table[];
  deleteEnabled: boolean;
  busy: boolean;
  error: ReturnType<typeof useAction>['error'];
  onSave: () => void;
  onCancel: () => void;
}) {
  const rows = effectiveAccess(settingsOf(draft), tables, deleteEnabled);
  const byTable = new Map(rows.map((r) => [r.table.id, r]));
  const p = preview(rows);
  const grantOf = (g: (x: TokenGrant) => boolean) => draft.grants.find(g)?.level;
  const levelOptions = (first: SelectOption<string>): SelectOption<string>[] => [
    first,
    ...LEVELS.map((l) => ({ value: l, label: l === 'delete' && !deleteEnabled ? `${LEVEL_LABELS[l]} (off on this server)` : LEVEL_LABELS[l] })),
  ];

  return (
    <form className="tb-access__editor" onSubmit={(e) => { e.preventDefault(); onSave(); }}>
      <h3 className="tb-access__heading">{draft.id === null ? 'New token' : `Access for ${draft.name}`}</h3>
      <Field label="Token name" placeholder="Claude Code on my laptop" required value={draft.name} onChange={(e) => onChange({ ...draft, name: e.target.value })} error={fieldError(error, 'name')} />
      <div className="tb-stack" style={{ gap: 6 }}>
        <span className="tb-field__label">Access</span>
        <div className="tb-segmented" role="group" aria-label="Access">
          {MODES.map(([value, label]) => (
            <button key={value} type="button" aria-pressed={draft.mode === value} onClick={() => onChange({ ...draft, mode: value })}>{label}</button>
          ))}
        </div>
        <span className="tb-muted tb-access__hint">
          {draft.mode === 'restricted'
            ? 'Set a level on a project for all its tables, and on a table to change it there. A deny always wins, and anything not granted is hidden.'
            : draft.mode === 'read'
              ? 'Reads every table. Writes nothing.'
              : `Reads and writes every table${deleteEnabled ? ', and deletes rows' : ''}.`}
        </span>
      </div>

      {draft.mode === 'restricted' && (
        <div className="tb-access__tree" role="tree" aria-label="Projects and tables">
          {projects.length === 0 && <p className="tb-muted">No projects yet.</p>}
          {projects.map((project) => {
            const pLevel = grantOf((g) => g.projectId === project.id);
            return (
              <div key={project.id} role="treeitem" aria-expanded="true" aria-selected="false" className="tb-access__project">
                <div className="tb-access__node">
                  <Glyph bits={projectGlyph(project, { projects })} size={16} />
                  <span className="tb-access__name">{project.name}</span>
                  <Select<ProjectChoice>
                    label={`${project.name} access`}
                    value={pLevel ?? 'unset'}
                    options={levelOptions({ value: 'unset', label: 'Not granted' }) as SelectOption<ProjectChoice>[]}
                    onChange={(v) => onChange({ ...draft, grants: setGrant(draft.grants, { projectId: project.id }, v === 'unset' ? null : v) })}
                  />
                </div>
                <div role="group">
                  {tables.filter((t) => t.projectId === project.id).map((table) => {
                    const tLevel = grantOf((g) => g.tableId === table.id);
                    const row = byTable.get(table.id)!;
                    return (
                      <div key={table.id} role="treeitem" aria-selected="false" className="tb-access__node tb-access__node--table">
                        <span className="tb-access__name">{table.name}</span>
                        <Effective row={row} />
                        <Select<TableChoice>
                          label={`${table.name} access`}
                          value={tLevel ?? 'inherit'}
                          options={levelOptions({ value: 'inherit', label: 'Same as project' }) as SelectOption<TableChoice>[]}
                          onChange={(v) => onChange({ ...draft, grants: setGrant(draft.grants, { tableId: table.id }, v === 'inherit' ? null : v) })}
                        />
                      </div>
                    );
                  })}
                </div>
              </div>
            );
          })}
        </div>
      )}

      <div className="tb-access__preview" aria-label="Effective access">
        <span className="tb-field__label">What this token can do</span>
        <div className="tb-access__columns">
          <PreviewList title="Read" tables={p.read} projects={projects} />
          <PreviewList title="Write" tables={p.write} projects={projects} />
          <PreviewList title="Delete" tables={p.delete} projects={projects} note={deleteEnabled ? undefined : 'Off on this server'} />
          <PreviewList title="Hidden" tables={p.hidden} projects={projects} />
        </div>
      </div>

      {error && !error.path && <p className="tb-form-error" role="alert">{error.message}</p>}
      {error?.path?.startsWith('grants') && <p className="tb-form-error" role="alert">{error.message}</p>}
      <div className="tb-row">
        <button className="tb-btn tb-btn--primary" disabled={busy}>{draft.id === null ? 'Create token' : 'Save access'}</button>
        <button type="button" className="tb-btn" onClick={onCancel}>Cancel</button>
      </div>
    </form>
  );
}

const EFFECTIVE: Record<TokenLevel, [string, string]> = {
  none: ['Hidden', 'tb-color-red'],
  read: ['Read', 'tb-color-gray'],
  write: ['Write', 'tb-color-blue'],
  delete: ['Delete', 'tb-color-purple'],
};

function Effective({ row }: { row: TableAccess }) {
  const [label, color] = EFFECTIVE[row.level];
  const from = row.source === 'table' ? 'set here' : row.source === 'project' ? 'from project' : 'nothing granted';
  return (
    <span className={`tb-tag ${color}`} title={`${label}, ${from}`}>
      {label}
      <span className="tb-access__from">· {from}</span>
    </span>
  );
}

function PreviewList({ title, tables, projects, note }: { title: string; tables: Table[]; projects: Workspace['projects']; note?: string }) {
  const name = (t: Table) => `${projects.find((p) => p.id === t.projectId)?.name ?? ''} / ${t.name}`;
  return (
    <div className="tb-access__column">
      <strong>{title} · {tables.length}</strong>
      {note && <span className="tb-muted">{note}</span>}
      <ul>
        {tables.map((t) => <li key={t.id}>{name(t)}</li>)}
      </ul>
    </div>
  );
}

const OUTCOME: Record<TokenCall['outcome'], [string, string]> = {
  ok: ['Allowed', 'tb-color-green'],
  denied: ['Denied', 'tb-color-red'],
  error: ['Failed', 'tb-color-orange'],
};

function Activity({ calls }: { calls: TokenCall[] }) {
  if (calls.length === 0) return <p className="tb-muted tb-access__activity">No calls yet.</p>;
  return (
    <table className="tb-access__activity">
      <thead>
        <tr><th>When</th><th>Tool</th><th>Table</th><th>Result</th></tr>
      </thead>
      <tbody>
        {calls.map((c, i) => {
          const [label, color] = OUTCOME[c.outcome];
          return (
            <tr key={i}>
              <td>{when(c.at)}</td>
              <td><code>{c.tool}</code></td>
              <td>{c.tableName ?? (c.tableId ? <span className="tb-muted">{c.tableId}</span> : '—')}</td>
              <td><span className={`tb-tag ${color}`}>{label}</span></td>
            </tr>
          );
        })}
      </tbody>
    </table>
  );
}

function day(iso: string): string {
  return new Date(iso).toLocaleDateString(undefined, { day: 'numeric', month: 'short', year: 'numeric' });
}

function when(iso: string): string {
  return new Date(iso).toLocaleString(undefined, { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' });
}

