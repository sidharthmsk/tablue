import { useEffect, useState } from 'react';
import type { SearchBackend, SearchSettings as Settings, UpdateSearchSettingsRequest } from '../../shared/types.ts';
import { api } from '../api.ts';
import { loadWorkspace } from '../stores/workspace.ts';
import { Field } from '../ui/Field.tsx';
import { GlyphLoader } from '../ui/glyph/GlyphLoader.tsx';
import { fieldError, useAction } from '../ui/useAction.ts';

const BACKENDS: [SearchBackend, string, string][] = [
  ['off', 'Off', 'Search matches table and view names only.'],
  ['postgres', 'Built-in', 'Records, fields and options, indexed in this Postgres with pg_trgm. Close spellings match too.'],
  ['meilisearch', 'Meilisearch', 'Records, fields and options, indexed in your Meilisearch server.'],
];

/** Admins choose where record search runs. Off by default. */
export function SearchSettings() {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [backend, setBackend] = useState<SearchBackend>('off');
  const [url, setUrl] = useState('');
  const [key, setKey] = useState('');
  const [index, setIndex] = useState('tabula');

  const load = async () => {
    const s = await api<Settings>('GET', '/search/settings');
    setSettings(s);
    return s;
  };
  useEffect(() => {
    void load().then((s) => {
      setBackend(s.backend);
      setUrl(s.meiliUrl ?? '');
      setIndex(s.meiliIndex);
    });
  }, []);

  // Poll while indexing so progress shows.
  const indexing = settings?.status.state === 'indexing';
  useEffect(() => {
    if (!indexing) return;
    const timer = setInterval(() => void load(), 1500);
    return () => clearInterval(timer);
  }, [indexing]);

  const save = useAction(async () => {
    const body: UpdateSearchSettingsRequest = { backend };
    if (backend === 'meilisearch' && !settings?.meiliFromEnv) {
      body.meiliUrl = url;
      body.meiliIndex = index;
      if (key) body.meiliKey = key;
    }
    setSettings(await api<Settings>('PUT', '/search/settings', body));
    setKey('');
    await loadWorkspace();
    // Indexing starts in the background.
    setTimeout(() => void load(), 300);
  });
  const reindex = useAction(async () => {
    await api('POST', '/search/reindex');
    setTimeout(() => void load(), 300);
  });

  if (!settings) return <GlyphLoader />;
  const fromEnv = settings.meiliFromEnv;
  const changed =
    backend !== settings.backend ||
    (backend === 'meilisearch' && (url !== (settings.meiliUrl ?? '') || index !== settings.meiliIndex || key !== ''));
  const { status } = settings;

  return (
    <section className="tb-section">
      <p className="tb-muted">Record search keeps an index of every table, updated as records change, including edits made in psql.</p>
      <div className="tb-segmented" role="group" aria-label="Search backend">
        {BACKENDS.map(([value, label]) => (
          <button key={value} type="button" aria-pressed={backend === value} onClick={() => setBackend(value)}>
            {label}
          </button>
        ))}
      </div>
      <p className="tb-muted">{BACKENDS.find(([v]) => v === backend)?.[2]}</p>
      {backend === 'meilisearch' && fromEnv && (
        <p className="tb-muted">
          The server's environment sets this: <code>{settings.meiliUrl}</code>, index <code>{settings.meiliIndex}</code>
          {settings.meiliKeySet ? ', with an API key' : ', without an API key'}.
        </p>
      )}
      {backend === 'meilisearch' && !fromEnv && (
        <div className="tb-search-settings__meili">
          <Field label="URL" placeholder="http://localhost:7700" value={url} onChange={(e) => setUrl(e.target.value)} error={fieldError(save.error, 'meiliUrl')} />
          <Field
            label="API key"
            type="password"
            autoComplete="off"
            placeholder={settings.meiliKeySet ? 'Saved. Type to replace it.' : 'Optional'}
            value={key}
            onChange={(e) => setKey(e.target.value)}
            error={fieldError(save.error, 'meiliKey')}
          />
          <Field label="Index" value={index} onChange={(e) => setIndex(e.target.value)} error={fieldError(save.error, 'meiliIndex')} />
        </div>
      )}
      {save.error && (fromEnv || !save.error.path?.startsWith('meili')) && <p className="tb-form-error">{save.error.message}</p>}
      <div className="tb-row">
        <button className="tb-btn tb-btn--primary" disabled={!changed || save.busy} onClick={() => save.run()}>
          {save.busy ? 'Checking…' : 'Save'}
        </button>
        {settings.backend !== 'off' && (
          <>
            <span className="tb-muted" style={{ flex: 1 }}>
              {status.state === 'indexing'
                ? `Indexing… ${status.tablesDone} of ${status.tablesTotal} tables`
                : status.state === 'error'
                  ? `Indexing failed: ${status.error}`
                  : settings.indexed !== undefined
                    ? `${settings.indexed.toLocaleString()} records indexed`
                    : 'Ready'}
            </span>
            <button className="tb-btn tb-btn--ghost tb-btn--sm" disabled={reindex.busy || indexing} onClick={() => reindex.run()}>
              Rebuild index
            </button>
          </>
        )}
      </div>
    </section>
  );
}
