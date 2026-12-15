import { useEffect, useId, useRef, useState } from 'react';
import { useFetch } from '../../stores/useFetch.ts';
import { Icon } from '../../ui/Icon.tsx';
import { LinkChip } from '../Cell.tsx';
import { Popover } from '../../ui/Popover.tsx';
import { useDebounced } from '../../ui/useDebounced.ts';
import { searchRecords, type RecordOption } from './linkSearch.ts';

/**
 * Searches another table and keeps the chosen records as chips, in order.
 * Single links save on pick. Many links save with "Done", ⌘/Ctrl+Enter, Tab
 * or a press outside, and Backspace in an empty search removes the last chip.
 * Esc cancels.
 */
export function LinkPicker({ anchor, tableId, label, single, value, titles, onCommit, onCancel, onTab }: {
  anchor: HTMLElement;
  /** The table to pick from. */
  tableId: string;
  label: string;
  single: boolean;
  value: string[];
  /** Titles already known, such as the cache's. */
  titles: Readonly<Record<string, string | null>>;
  /** `picked`: ended by a pick or Done, rather than a press outside. */
  onCommit: (ids: string[], titles: Record<string, string | null>, picked: boolean) => void;
  onCancel: () => void;
  /** Tab or Shift+Tab, to save and move. Without it, Tab leaves the search as usual. */
  onTab?: (ids: string[], titles: Record<string, string | null>, move: 'left' | 'right') => void;
}) {
  const id = useId();
  const [chosen, setChosen] = useState<string[]>(value);
  const [known, setKnown] = useState<Record<string, string | null>>({});
  const [query, setQuery] = useState('');
  const [active, setActive] = useState(0);
  const searched = useDebounced(query.trim(), 200);
  const results = useFetch(`${tableId}\u0000${searched}`, () => searchRecords(tableId, searched));
  // Until the search settles and its results arrive, the list is stale: Enter would pick a record the text no longer matches.
  const settled = query.trim() === searched;
  const error = settled ? results.error : null;
  const stale = !settled || results.data === undefined;
  const shown = stale ? [] : results.data!.filter((r) => !chosen.includes(r.id));
  const at = Math.min(active, shown.length - 1);
  const done = useRef(false);
  const title = (rid: string) => (rid in known ? known[rid] : (titles[rid] ?? null));
  const titlesOf = (ids: string[]) => Object.fromEntries(ids.map((rid) => [rid, title(rid)]));

  // Keep the active record in view as the arrow keys move through the list.
  useEffect(() => {
    if (at >= 0) document.getElementById(`${id}-${at}`)?.scrollIntoView({ block: 'nearest' });
  }, [id, at]);

  function finish(ids: string[], picked: boolean, extra: Record<string, string | null> = {}) {
    if (done.current) return;
    done.current = true;
    onCommit(ids, { ...titlesOf(ids), ...extra }, picked);
  }

  function pick(r: RecordOption) {
    if (single) return finish([r.id], true, { [r.id]: r.title });
    setKnown({ ...known, [r.id]: r.title });
    setChosen([...chosen, r.id]);
    setQuery('');
    setActive(0);
  }

  // A single link has nothing left to choose once its record is removed, so that saves too.
  function remove(rid: string) {
    if (single) return finish([], true);
    setChosen(chosen.filter((x) => x !== rid));
  }

  return (
    <Popover anchor={anchor} label={label} className="tb-picker tb-picker--link" onClose={() => finish(chosen, false)} onEscape={onCancel}>
      <input
        className="tb-input tb-picker__search"
        placeholder="Find a record"
        aria-label={`Find a record for ${label}`}
        role="combobox"
        aria-expanded="true"
        aria-controls={`${id}-list`}
        aria-activedescendant={at >= 0 ? `${id}-${at}` : undefined}
        value={query}
        onChange={(e) => {
          setQuery(e.target.value);
          setActive(0);
        }}
        onKeyDown={(e) => {
          if (e.key === 'ArrowDown') {
            e.preventDefault();
            setActive(Math.max(0, Math.min(shown.length - 1, at + 1)));
          } else if (e.key === 'ArrowUp') {
            e.preventDefault();
            setActive(Math.max(0, at - 1));
          } else if (e.key === 'Enter' && (e.metaKey || e.ctrlKey) && !single) {
            e.preventDefault();
            finish(chosen, true);
          } else if (e.key === 'Enter') {
            e.preventDefault();
            if (stale) return;
            if (at >= 0) pick(shown[at]);
            else if (!single) finish(chosen, true);
          } else if (e.key === 'Backspace' && query === '' && chosen.length > 0 && !single && !e.repeat) {
            // Not for a single link, where it would clear and save; held down, it would empty the list.
            e.preventDefault();
            remove(chosen[chosen.length - 1]);
          } else if (e.key === 'Tab' && onTab && !done.current) {
            e.preventDefault();
            done.current = true;
            onTab(chosen, titlesOf(chosen), e.shiftKey ? 'left' : 'right');
          }
        }}
      />
      {chosen.length > 0 && (
        <div className="tb-picker__chips">
          {chosen.map((rid) => (
            <LinkChip key={rid} id={rid} title={title(rid)}>
              <button
                type="button"
                className="tb-chip__remove"
                aria-label={`Remove ${title(rid) ?? 'Untitled'}`}
                // Keep focus in the search: this chip is about to go.
                onPointerDown={(e) => e.preventDefault()}
                onClick={() => remove(rid)}
              >
                <Icon name="close" size="xs" />
              </button>
            </LinkChip>
          ))}
        </div>
      )}
      <ul id={`${id}-list`} role="listbox" aria-label={label} className="tb-picker__list">
        {shown.map((r, i) => (
          <li
            key={r.id}
            id={`${id}-${i}`}
            role="option"
            aria-selected={i === at}
            className="tb-picker__option"
            onPointerDown={(e) => e.preventDefault()}
            // Only a real move: the list can open under a resting pointer, and that shouldn't move the highlight.
            onPointerMove={(e) => {
              if (e.movementX || e.movementY) setActive(i);
            }}
            onClick={() => pick(r)}
          >
            <LinkChip id={r.id} title={r.title} />
            {r.detail && <span className="tb-picker__detail">{r.detail}</span>}
          </li>
        ))}
        {stale && !error && <li className="tb-picker__empty">Searching…</li>}
        {error && <li className="tb-picker__empty">{error.message}</li>}
        {!stale && shown.length === 0 && <li className="tb-picker__empty">No records found</li>}
      </ul>
      {!single && (
        <div className="tb-picker__footer">
          <button type="button" className="tb-btn tb-btn--sm tb-btn--primary" onClick={() => finish(chosen, true)}>Done</button>
        </div>
      )}
    </Popover>
  );
}
