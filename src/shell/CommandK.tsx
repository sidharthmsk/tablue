import { useEffect, useId, useRef, useState } from 'react';
import type { ItemIcon, RecordHit, User, Workspace } from '../../shared/types.ts';
import { prefill } from '../grid/prefill.ts';
import { navigate, type Route } from '../router.ts';
import { useStore } from '../stores/store.ts';
import { tables } from '../stores/tables.ts';
import { createRecords } from '../stores/writes.ts';
import { exportCsv } from '../table/exportCsv.ts';
import { type IconName } from '../ui/Icon.tsx';
import { type Bits } from '../ui/glyph/bits.ts';
import { Glyph } from '../ui/glyph/Glyph.tsx';
import { viewGlyph } from '../ui/viewGlyph.ts';
import { ItemGlyph } from '../ui/ItemGlyph.tsx';
import { MOD } from '../ui/keys.ts';
import { useMedia } from '../ui/useMedia.ts';
import { recentItems, recentTableOrder } from '../stores/recent.ts';
import { searchRecords } from '../search/search.ts';
import { searchRecords as searchTable } from '../grid/editors/linkSearch.ts';
import { rank, type RankItem } from './rank.ts';
import { Highlight } from './sidebar/Highlight.tsx';

interface Command {
  key: string;
  label: string;
  detail?: string;
  icon: IconName;
  /** A table's or app's own emoji or icon, shown instead of `icon`. */
  custom?: ItemIcon | null;
  /** A view's 3×3 glyph, shown instead of `icon`. */
  glyph?: Bits;
  /** A key that does the same thing. */
  hint?: string;
  /** Text marked in the label and detail. */
  matchQuery?: string;
  run: () => void | Promise<void>;
}

/** Records matching `q` across the workspace, from the server's search index. */
function useRecordHits(q: string, on: boolean, tableIds: string[]) {
  const [hits, setHits] = useState<{ q: string; records: RecordHit[] }>({ q: '', records: [] });
  const tablesKey = tableIds.join(',');
  useEffect(() => {
    if (q.length < 2) return;
    const ctrl = new AbortController();
    const timer = setTimeout(() => {
      if (on) {
        searchRecords(q, ctrl.signal).then((res) => setHits({ q, records: res.records.slice(0, 8) }), () => {});
        return;
      }
      // Without a search index, ask each table directly: the current and recent ones first, a dozen at most.
      Promise.all(tableIds.slice(0, 12).map((tableId) =>
        searchTable(tableId, q).then((rs) => rs.slice(0, 3).map((r): RecordHit => ({ tableId, recordId: r.id, title: r.title ?? '', cells: [] })), () => []),
      )).then((all) => {
        if (!ctrl.signal.aborted) setHits({ q, records: all.flat().slice(0, 8) });
      });
    }, 150);
    return () => {
      clearTimeout(timer);
      ctrl.abort();
    };
  }, [q, on, tablesKey]);
  return { records: q.length >= 2 && hits.q === q ? hits.records : [], searching: q.length >= 2 && hits.q !== q };
}

/** Jump to any table, view, app or record, and run an action. Arrow keys, Enter and Esc. */
export function CommandK({ route, workspace, me, initialQuery = '', onClose, onHelp, onToggleSidebar }: {
  route: Route;
  workspace: Workspace;
  me: User;
  /** Text to open with, such as the sidebar filter's. */
  initialQuery?: string;
  onClose: () => void;
  onHelp: () => void;
  onToggleSidebar: () => void;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const id = useId();
  // A phone dialog is 358 px wide: the long placeholder would be cut mid-phrase.
  const narrow = useMedia('(max-width: 480px)');
  const [query, setQuery] = useState(initialQuery);
  const [active, setActive] = useState(0);
  const schemas = useStore(tables);

  useEffect(() => {
    ref.current?.showModal();
  }, []);

  // The page's own actions: only behind `>`, or on an empty query under Actions.
  const actions: Command[] = [];
  const schema = route.name === 'table' ? schemas[route.tableId] : undefined;
  if (route.name === 'table' && schema) {
    const view = schema.views.find((v) => v.id === route.viewId) ?? schema.views[0];
    actions.push({
      key: 'new-record',
      label: 'New record',
      detail: schema.table.name,
      icon: 'plus',
      run: async () => {
        const created = await createRecords(schema.table.id, [{ fields: prefill(view?.config.filter ?? null, schema.fields, me.id) }]);
        if (created) navigate(`/t/${schema.table.id}${view ? `/${view.id}` : ''}?record=${created[0].id}`);
      },
    });
    if (view) {
      actions.push({ key: 'export-csv', label: 'Export view as CSV', detail: `${schema.table.name} · ${view.name}`, icon: 'download', run: () => exportCsv(view) });
    }
  }
  actions.push(
    { key: 'sidebar', label: 'Show or hide the sidebar', icon: 'sidebar', hint: `${MOD}\\`, run: onToggleSidebar },
    { key: 'help', label: 'Keyboard shortcuts', icon: 'keyboard', hint: '?', run: onHelp },
  );

  const projectName = (projectId: string) => workspace.projects.find((p) => p.id === projectId)?.name ?? '';
  const projectLabel = (projectId: string | null) => (projectId ? projectName(projectId) : 'Home');
  const tableById = new Map(workspace.tables.map((t) => [t.id, t]));
  const recentRank = new Map(recentItems().map((r, i) => [`${r.kind}:${r.id}`, i]));

  // One list of apps, tables and views, each with the detail the row shows.
  const rows: { item: RankItem; command: Command }[] = [
    ...workspace.apps.map((a) => ({
      item: { key: `app:${a.id}`, kind: 'app' as const, label: a.name, detail: `app · ${projectLabel(a.projectId)}`, recent: recentRank.get(`app:${a.id}`) },
      command: { key: `app:${a.id}`, label: a.name, detail: `app · ${projectLabel(a.projectId)}`, icon: 'app' as const, custom: a.icon, run: () => navigate(`/a/${a.id}`) },
    })),
    ...workspace.tables.map((t) => ({
      item: { key: `table:${t.id}`, kind: 'table' as const, label: t.name, detail: `table · ${projectName(t.projectId)}`, recent: recentRank.get(`table:${t.id}`) },
      command: { key: `table:${t.id}`, label: t.name, detail: `table · ${projectName(t.projectId)}`, icon: 'table' as const, custom: t.icon, run: () => navigate(`/t/${t.id}`) },
    })),
    ...workspace.views.map((v) => {
      const table = tableById.get(v.tableId);
      const detail = `view of ${table?.name ?? 'table'} · ${projectName(table?.projectId ?? '')}`;
      return {
        item: { key: `view:${v.id}`, kind: 'view' as const, label: v.name, detail, recent: recentRank.get(`view:${v.id}`) },
        command: { key: `view:${v.id}`, label: v.name, detail, icon: 'table' as const, glyph: viewGlyph(v), run: () => navigate(`/t/${v.tableId}/${v.id}`) },
      };
    }),
  ];
  const commands: Command[] = [...actions];
  const commandByKey = new Map(rows.map((r) => [r.item.key, r.command]));

  const trimmed = query.trim();
  const commandsMode = trimmed.startsWith('>');
  const commandQuery = commandsMode ? trimmed.slice(1).trim() : '';
  const recordQuery = commandsMode ? '' : trimmed;
  const current = route.name === 'table' ? route.tableId : null;
  const searchOrder = [...new Set([...(current ? [current] : []), ...recentTableOrder(workspace), ...workspace.tables.map((t) => t.id)])]
    .filter((tid) => workspace.tables.some((t) => t.id === tid));
  const { records, searching } = useRecordHits(recordQuery, workspace.search !== 'off', searchOrder);
  const recordCommands: Command[] = records.slice(0, 5).map((r) => {
    const t = workspace.tables.find((x) => x.id === r.tableId);
    return { key: `rec:${r.recordId}`, label: r.title || 'Untitled', detail: t?.name, icon: 'record', run: () => navigate(`/t/${r.tableId}?record=${r.recordId}`) };
  });

  /** A recent entry as the row Ctrl+K shows: a view reads "Table › View". */
  function recentRows(): Command[] {
    return recentItems().slice(0, 8).flatMap((r): Command[] => {
      if (r.kind === 'app') {
        const app = workspace.apps.find((a) => a.id === r.id);
        return app ? [{ key: `recent:app:${app.id}`, label: app.name, detail: projectLabel(app.projectId), icon: 'app', custom: app.icon, run: () => navigate(`/a/${app.id}`) }] : [];
      }
      if (r.kind === 'table') {
        const table = tableById.get(r.id);
        return table ? [{ key: `recent:table:${table.id}`, label: table.name, detail: projectName(table.projectId), icon: 'table', custom: table.icon, run: () => navigate(`/t/${table.id}`) }] : [];
      }
      const view = workspace.views.find((v) => v.id === r.id);
      const table = view && tableById.get(view.tableId);
      return view && table
        ? [{ key: `recent:view:${view.id}`, label: `${table.name} › ${view.name}`, detail: projectName(table.projectId), icon: 'table', glyph: viewGlyph(view), run: () => navigate(`/t/${table.id}/${view.id}`) }]
        : [];
    });
  }

  let groups: { label: string | null; items: Command[] }[];
  const unmatched = commandsMode
    ? rank(commands.map((c): RankItem => ({ key: c.key, kind: 'app', label: c.label, detail: c.detail ?? '' })), commandQuery)
      .map((r) => ({ ...commands.find((c) => c.key === r.key)!, matchQuery: commandQuery }))
    : rank(rows.map((r) => r.item), trimmed)
      .map((item) => ({ ...commandByKey.get(item.key)!, matchQuery: trimmed }));
  if (commandsMode) {
    groups = [{ label: 'Commands', items: unmatched }];
  } else if (trimmed) {
    groups = [
      { label: null, items: unmatched },
      { label: 'Records', items: recordCommands },
    ];
  } else {
    groups = [
      { label: 'Recent', items: recentRows() },
      { label: 'Actions', items: actions },
    ];
  }
  groups = groups.filter((g) => g.items.length > 0);

  let at0 = 0;
  const shown = groups.map((g) => ({
    label: g.label,
    items: g.items.map((command) => ({ command, i: at0++ })),
  }));
  const matches = shown.flatMap((g) => g.items.map((x) => x.command));
  const at = Math.min(active, matches.length - 1);

  useEffect(() => {
    if (at >= 0) document.getElementById(`${id}-${at}`)?.scrollIntoView({ block: 'nearest' });
  }, [id, at]);

  function run(c: Command) {
    onClose();
    void c.run();
  }

  return (
    <dialog
      ref={ref}
      className="tb-dialog tb-command"
      aria-label="Go to or run"
      onClose={onClose}
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose(); // the backdrop
      }}
    >
      <input
        className="tb-command__input"
        placeholder={narrow ? 'Search, or > for commands' : 'Find a table, view, app or record — > for commands'}
        aria-label="Search"
        role="combobox"
        aria-expanded="true"
        aria-controls={`${id}-list`}
        aria-activedescendant={at >= 0 ? `${id}-${at}` : undefined}
        autoFocus
        value={query}
        onChange={(e) => {
          setQuery(e.target.value);
          setActive(0);
        }}
        onKeyDown={(e) => {
          if (e.key === 'ArrowDown') {
            e.preventDefault();
            setActive(Math.min(matches.length - 1, at + 1));
          } else if (e.key === 'ArrowUp') {
            e.preventDefault();
            setActive(Math.max(0, at - 1));
          } else if (e.key === 'Enter' && !e.nativeEvent.isComposing) {
            e.preventDefault();
            if (at >= 0) run(matches[at]);
          }
        }}
      />
      <div id={`${id}-list`} role="listbox" aria-label="Results" className="tb-command__list">
        {shown.map((g) => (
          <div key={g.label ?? 'items'} role="group" aria-label={g.label ?? undefined} className="tb-command__group">
            {g.label && <div className="tb-command__section" aria-hidden="true">{g.label}</div>}
            {g.items.map(({ command: c, i }) => (
              <div
                key={c.key}
                id={`${id}-${i}`}
                role="option"
                aria-selected={i === at}
                className="tb-command__item"
                onPointerMove={() => i !== at && setActive(i)}
                onClick={() => run(c)}
              >
                <span className="tb-command__icon">{c.glyph ? <Glyph bits={c.glyph} size={14} /> : <ItemGlyph icon={c.custom} fallback={c.icon} size={14} />}</span>
                <span className="tb-command__label"><Highlight text={c.label} query={c.matchQuery ?? ''} /></span>
                {c.detail && <span className="tb-command__detail"><Highlight text={c.detail} query={c.matchQuery ?? ''} /></span>}
                {c.hint && <kbd className="tb-command__hint">{c.hint}</kbd>}
              </div>
            ))}
          </div>
        ))}
      </div>
      {matches.length === 0 && (
        <p className="tb-command__empty">
          {searching && recordQuery ? 'Searching records…' : `Nothing matches “${commandsMode ? commandQuery : trimmed}”.`}
        </p>
      )}
      {/* The keys that work here, said once, where they are needed. */}
      <footer className="tb-command__foot">
        <span><kbd className="tb-kbd">↑↓</kbd> move</span>
        <span><kbd className="tb-kbd">↵</kbd> open</span>
        <span><kbd className="tb-kbd">esc</kbd> close</span>
        <span className="tb-command__commands"><kbd className="tb-kbd">&gt;</kbd> for commands</span>
      </footer>
    </dialog>
  );
}
