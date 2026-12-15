import { useState } from 'react';
import type { AppDetail, RestoreVersionRequest, VersionDetail, VersionSummary } from '../../shared/types.ts';
import { api, asApiError } from '../api.ts';
import { useStore } from '../stores/store.ts';
import { useFetch } from '../stores/useFetch.ts';
import { showToast } from '../stores/toasts.ts';
import { workspace } from '../stores/workspace.ts';
import { GlyphLoader } from '../ui/glyph/GlyphLoader.tsx';
import { ViewCode } from './ViewCode.tsx';

const FILE = { ts: 'app.ts', tsx: 'app.tsx', js: 'app.js' } as const;

/** "2 min ago", "3 h ago", "12 Oct". */
function ago(iso: string): string {
  const s = (Date.now() - Date.parse(iso)) / 1000;
  if (s < 60) return 'just now';
  if (s < 3600) return `${Math.floor(s / 60)} min ago`;
  if (s < 86400) return `${Math.floor(s / 3600)} h ago`;
  return new Date(iso).toLocaleDateString(undefined, { day: 'numeric', month: 'short', year: s > 300 * 86400 ? 'numeric' : undefined });
}

/** Every saved version, newest first, with View code and Restore (apps spec §7). */
export function Versions({ app, onRestored }: { app: AppDetail; onRestored: (detail: AppDetail) => void }) {
  const ws = useStore(workspace);
  const { data, error, reload } = useFetch(`${app.id}:${app.currentVersion}`, () => api<VersionSummary[]>('GET', `/apps/${app.id}/versions`));
  const [viewing, setViewing] = useState<VersionDetail | null>(null);
  const [busy, setBusy] = useState<number | null>(null);
  const person = (id: string | null) => (id && ws?.users.find((u) => u.id === id)?.name) || 'Someone';

  async function view(n: number) {
    try {
      setViewing(await api<VersionDetail>('GET', `/apps/${app.id}/versions/${n}`));
    } catch (e) {
      showToast(asApiError(e).message);
    }
  }

  async function restore(n: number) {
    setBusy(n);
    try {
      const detail = await api<AppDetail>('POST', `/apps/${app.id}/versions/${n}/restore`, { baseVersion: app.currentVersion } satisfies RestoreVersionRequest);
      showToast(`Restored v${n} as v${detail.currentVersion}.`);
      onRestored(detail);
    } catch (e) {
      const err = asApiError(e);
      showToast(err.code === 'version_conflict' ? 'Someone saved a new version first. The list is up to date now.' : err.message);
      reload();
    } finally {
      setBusy(null);
    }
  }

  if (error) return <p className="tb-form-error">{error.message}</p>;
  if (!data) return <GlyphLoader />;
  return (
    <>
      <ul className="tb-versions">
        {data.map((v) => (
          <li key={v.version} className="tb-versions__row">
            <span className="tb-versions__n">v{v.version}</span>
            <span className="tb-versions__who">
              <span>
                {person(v.createdBy)}
                {v.via === 'mcp' && ` via ${v.tokenName ?? 'MCP'}`}
                {v.restoredFrom !== null && <span className="tb-muted"> · restored from v{v.restoredFrom}</span>}
              </span>
              <span className="tb-meta">{FILE[v.lang]} · {ago(v.createdAt)}</span>
            </span>
            {v.version === app.currentVersion && <span className="tb-tag tb-color-green">Current</span>}
            <button type="button" className="tb-btn tb-btn--sm" onClick={() => view(v.version)}>View code</button>
            {v.version !== app.currentVersion && (
              <button type="button" className="tb-btn tb-btn--sm" disabled={busy !== null} onClick={() => restore(v.version)}>
                {busy === v.version ? 'Restoring…' : 'Restore'}
              </button>
            )}
          </li>
        ))}
      </ul>
      {viewing && <ViewCode title={`${app.name} · v${viewing.version}`} source={viewing.source} onClose={() => setViewing(null)} />}
    </>
  );
}
