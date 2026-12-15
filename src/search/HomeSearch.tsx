import { useEffect, useId, useMemo, useRef, useState, type ReactNode } from 'react';
import type { ItemIcon, SearchResponse, Workspace } from '../../shared/types.ts';
import { asApiError } from '../api.ts';
import { navigate } from '../router.ts';
import { FIELD_ICONS, Icon, type IconName } from '../ui/Icon.tsx';
import { projectGlyph } from '../shell/sidebar/projectGlyph.ts';
import { type Bits } from '../ui/glyph/bits.ts';
import { viewGlyph } from '../ui/viewGlyph.ts';
import { Glyph } from '../ui/glyph/Glyph.tsx';
import { EmptyState } from '../ui/glyph/EmptyState.tsx';
import { ItemGlyph } from '../ui/ItemGlyph.tsx';
import { matchNames, searchRecords } from './search.ts';

/** Waits this long after a keystroke before asking the server. */
const DEBOUNCE_MS = 120;

interface Item {
  key: string;
  icon: IconName;
  /** A table's own emoji or icon, shown instead of `icon`. */
  custom?: ItemIcon | null;
  /** A view's or project's 3×3 glyph, shown instead of `icon`. */
  glyph?: Bits;
  title: string;
  detail?: ReactNode;
  context: string;
  href: string;
}

interface Group {
  label: string;
  items: Item[];
}

/** The home page's search box: names in the browser, and records, fields and choices from the index when search is on. */
export function HomeSearch({ workspace }: { workspace: Workspace }) {
  const id = useId();
  const input = useRef<HTMLInputElement>(null);
  const [query, setQuery] = useState('');
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(0);
  const [remote, setRemote] = useState<{ q: string; res: SearchResponse } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const on = workspace.search !== 'off';
  const q = query.trim();

  useEffect(() => {
    if (!on || !q) return;
    const ctrl = new AbortController();
    const timer = setTimeout(() => {
      searchRecords(q, ctrl.signal)
        .then((res) => {
          setRemote({ q, res });
          setError(null);
        })
        .catch((e) => {
          if (!ctrl.signal.aborted) setError(asApiError(e).message);
        });
    }, DEBOUNCE_MS);
    return () => {
      clearTimeout(timer);
      ctrl.abort();
    };
  }, [on, q]);

  const groups = useMemo(() => buildGroups(workspace, q, on && remote ? remote.res : null), [workspace, q, on, remote]);
  const items = groups.flatMap((g) => g.items);
  const at = Math.min(active, Math.max(items.length - 1, 0));
  const pending = on && q !== '' && remote?.q !== q && !error;

  function go(item: Item | undefined) {
    if (!item) return;
    setOpen(false);
    navigate(item.href);
  }

  function onKeyDown(e: React.KeyboardEvent) {
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      setOpen(true);
      const n = items.length;
      if (n) setActive((at + (e.key === 'ArrowDown' ? 1 : n - 1)) % n);
    } else if (e.key === 'Enter') {
      e.preventDefault();
      go(items[at]);
    } else if (e.key === 'Escape') {
      if (query) setQuery('');
      else input.current?.blur();
      setOpen(false);
    }
  }

  let n = -1;
  return (
    <div className="tb-home-search" onBlur={(e) => !e.currentTarget.contains(e.relatedTarget) && setOpen(false)}>
      <label className={open && q ? 'tb-home-search__box tb-home-search__box--open' : 'tb-home-search__box'}>
        <Icon name="search" />
        <input
          ref={input}
          role="combobox"
          aria-expanded={open && q !== ''}
          aria-controls={`${id}-list`}
          aria-activedescendant={items[at] ? `${id}-${at}` : undefined}
          aria-label="Search"
          placeholder={on ? 'Search tables, views, fields and records…' : 'Search tables and views…'}
          value={query}
          onChange={(e) => {
            setQuery(e.target.value);
            setActive(0);
            setOpen(true);
          }}
          onFocus={() => setOpen(true)}
          onKeyDown={onKeyDown}
        />
        {query && <kbd className="tb-kbd">esc</kbd>}
      </label>
      {open && q && (
        <div className="tb-home-search__results" id={`${id}-list`} role="listbox" aria-label="Search results">
          {groups.map((g) => (
            <div key={g.label} className="tb-home-search__group" role="group" aria-label={g.label}>
              <div className="tb-home-search__label">{g.label}</div>
              {g.items.map((item) => {
                n += 1;
                const i = n;
                return (
                  <div
                    key={item.key}
                    id={`${id}-${i}`}
                    role="option"
                    aria-selected={i === at}
                    className="tb-home-search__item"
                    onMouseMove={() => i !== at && setActive(i)}
                    onMouseDown={(e) => e.preventDefault()}
                    onClick={() => go(item)}
                  >
                    <span className="tb-home-search__icon" aria-hidden="true">
                      {item.glyph ? <Glyph bits={item.glyph} size={14} /> : <ItemGlyph icon={item.custom} fallback={item.icon} size={14} />}
                    </span>
                    <span className="tb-home-search__main">
                      <span className="tb-home-search__title">{highlight(item.title, q)}</span>
                      {item.detail && <span className="tb-home-search__detail">{item.detail}</span>}
                    </span>
                    <span className="tb-home-search__context">{item.context}</span>
                  </div>
                );
              })}
            </div>
          ))}
          {items.length === 0 && !pending && (error
            ? <div className="tb-home-search__empty">{error}</div>
            : <EmptyState compact glyph="000010000" title={`Nothing matches “${q}”`} />)}
          <div className="tb-home-search__foot">
            <span><kbd className="tb-kbd">↑↓</kbd> move</span>
            <span><kbd className="tb-kbd">↵</kbd> open</span>
            <span className="tb-home-search__status">
              {pending
                ? 'Searching…'
                : !on
                  ? 'Record search is off. An admin can turn it on in Settings.'
                  : remote && remote.q === q
                    ? `${remote.res.tookMs} ms`
                    : ''}
            </span>
          </div>
        </div>
      )}
    </div>
  );
}

function buildGroups(ws: Workspace, q: string, res: SearchResponse | null): Group[] {
  if (!q) return [];
  const table = new Map(ws.tables.map((t) => [t.id, t]));
  const project = new Map(ws.projects.map((p) => [p.id, p]));
  const where = (tableId: string) => {
    const t = table.get(tableId);
    return t ? `${project.get(t.projectId)?.name ?? ''} › ${t.name}` : '';
  };
  const view = new Map(ws.views.map((v) => [v.id, v]));
  const glyphOfProject = (tableId: string) => {
    const p = project.get(table.get(tableId)?.projectId ?? '');
    return p && projectGlyph(p, ws);
  };
  const groups: Group[] = [];

  const names = matchNames(ws, q);
  if (names.length) {
    groups.push({
      label: 'Tables and views',
      items: names.map((m) => ({
        key: m.id,
        icon: 'table',
        glyph: m.kind === 'table' ? undefined : viewGlyph(view.get(m.id) ?? { type: m.viewType! }),
        custom: m.kind === 'table' ? table.get(m.tableId)?.icon : null,
        title: m.name,
        context: m.kind === 'table' ? m.context : `View of ${m.context}`,
        href: m.kind === 'table' ? `/t/${m.tableId}` : `/t/${m.tableId}/${m.id}`,
      })),
    });
  }
  if (!res) return groups;

  const records = res.records.filter((r) => table.has(r.tableId));
  if (records.length) {
    groups.push({
      label: 'Records',
      items: records.map((r) => ({
        key: `${r.tableId}:${r.recordId}`,
        icon: 'rows',
        glyph: glyphOfProject(r.tableId),
        title: r.title || 'Untitled',
        detail: r.cells.length ? (
          <>
            {r.cells.map((c) => (
              <span key={c.fieldId} className="tb-home-search__cell">
                <span className="tb-home-search__cell-name">{c.name}</span> {highlight(c.text, q)}
              </span>
            ))}
          </>
        ) : undefined,
        context: where(r.tableId),
        href: `/t/${r.tableId}?record=${r.recordId}`,
      })),
    });
  }
  const fields = [
    ...res.fields.filter((f) => table.has(f.tableId)).map((f) => ({
      key: f.fieldId,
      icon: FIELD_ICONS[f.type],
      title: f.name,
      context: `Field in ${where(f.tableId)}`,
      href: `/t/${f.tableId}`,
    })),
    ...res.options.filter((o) => table.has(o.tableId)).map((o) => ({
      key: `${o.fieldId}:${o.name}`,
      icon: 'singleSelect' as IconName,
      title: o.name,
      context: `${o.fieldName} option in ${where(o.tableId)}`,
      href: `/t/${o.tableId}`,
    })),
  ];
  if (fields.length) groups.push({ label: 'Fields and options', items: fields });
  return groups;
}

/** `text` with each case-insensitive match of `q` marked. */
function highlight(text: string, q: string): ReactNode {
  const lower = text.toLowerCase();
  const needle = q.toLowerCase();
  if (!needle || !lower.includes(needle)) return text;
  const out: ReactNode[] = [];
  let from = 0;
  for (let i = lower.indexOf(needle); i >= 0; i = lower.indexOf(needle, i + needle.length)) {
    out.push(text.slice(from, i), <mark key={i}>{text.slice(i, i + needle.length)}</mark>);
    from = i + needle.length;
  }
  out.push(text.slice(from));
  return out;
}
