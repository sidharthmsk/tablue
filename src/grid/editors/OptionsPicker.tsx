import { useEffect, useId, useRef, useState } from 'react';
import type { Field, UpdateFieldRequest } from '../../../shared/types.ts';
import { api, asApiError } from '../../api.ts';
import { setFieldLocally } from '../../stores/tables.ts';
import { Icon } from '../../ui/Icon.tsx';
import { Popover } from '../../ui/Popover.tsx';
import { creatableName, matchingChoices, nextColor, toggleName } from './options.ts';

type Item = { kind: 'choice'; name: string } | { kind: 'create'; name: string };

/**
 * Picks a multiple select's options, shown as chips in the order picked.
 * Enter or a click toggles an option and keeps the list open; a search that
 * names no option offers "Create". Saves with "Done", ⌘/Ctrl+Enter, Tab or a
 * press outside; Backspace in an empty search removes the last chip; Esc cancels.
 */
export function OptionsPicker({ anchor, field, value, query: initial = '', creates = true, onCommit, onCancel, onTab }: {
  anchor: HTMLElement;
  field: Field;
  value: string[];
  /** The search to start with, such as the key that opened the picker. */
  query?: string;
  /** Whether a search that names no option offers to create it. */
  creates?: boolean;
  /** `picked`: ended by Done or the keyboard, rather than a press outside. */
  onCommit: (names: string[], picked: boolean) => void;
  onCancel: () => void;
  /** Tab or Shift+Tab, to save and move. Without it, Tab leaves the search as usual. */
  onTab?: (names: string[], move: 'left' | 'right') => void;
}) {
  const id = useId();
  const [chosen, setChosen] = useState<string[]>(value);
  const [query, setQuery] = useState(initial);
  const [active, setActive] = useState(0);
  const [creating, setCreating] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // Options made here show at once, before the table reloads.
  const [choices, setChoices] = useState(field.options.choices ?? []);
  useEffect(() => setChoices(field.options.choices ?? []), [field.options.choices]);
  const done = useRef(false);

  const create = creates ? creatableName(choices, query) : null;
  const items: Item[] = [
    ...matchingChoices(choices, query).map((c) => ({ kind: 'choice' as const, name: c.name })),
    ...(create ? [{ kind: 'create' as const, name: create }] : []),
  ];
  const at = Math.min(active, items.length - 1);

  useEffect(() => {
    if (at >= 0) document.getElementById(`${id}-${at}`)?.scrollIntoView({ block: 'nearest' });
  }, [id, at]);

  function finish(names: string[], picked: boolean) {
    if (done.current || creating) return;
    done.current = true;
    onCommit(names, picked);
  }

  function toggle(name: string) {
    setChosen((c) => toggleName(c, name));
    setQuery('');
    setActive(0);
  }

  async function add(name: string) {
    setCreating(true);
    setError(null);
    const next = [...choices, { name, color: nextColor(choices) }];
    try {
      const saved = await api<Field>('PATCH', `/fields/${field.id}`, { options: { ...field.options, choices: next } } satisfies UpdateFieldRequest);
      setFieldLocally(field.tableId, saved);
      setChoices(saved.options.choices ?? next);
      setChosen((c) => [...c, name]);
      setQuery('');
      setActive(0);
    } catch (e) {
      setError(asApiError(e).message);
    } finally {
      setCreating(false);
    }
  }

  function pick(item: Item) {
    if (item.kind === 'create') void add(item.name);
    else toggle(item.name);
  }

  const color = (name: string) => choices.find((c) => c.name === name)?.color ?? 'gray';

  return (
    <Popover anchor={anchor} label={field.name} className="tb-picker tb-picker--options" onClose={() => finish(chosen, false)} onEscape={onCancel}>
      <input
        className="tb-input tb-picker__search"
        placeholder={creates ? 'Find or create an option' : 'Find an option'}
        aria-label={`${creates ? 'Find or create an option' : 'Find an option'} for ${field.name}`}
        role="combobox"
        aria-expanded="true"
        aria-controls={`${id}-list`}
        aria-activedescendant={at >= 0 ? `${id}-${at}` : undefined}
        value={query}
        // Read-only rather than disabled while an option saves, so focus stays here.
        readOnly={creating}
        aria-busy={creating}
        onChange={(e) => {
          setQuery(e.target.value);
          setActive(0);
          setError(null);
        }}
        onKeyDown={(e) => {
          if (e.key === 'ArrowDown') {
            e.preventDefault();
            setActive(Math.max(0, Math.min(items.length - 1, at + 1)));
          } else if (e.key === 'ArrowUp') {
            e.preventDefault();
            setActive(Math.max(0, at - 1));
          } else if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
            e.preventDefault();
            finish(chosen, true);
          } else if (e.key === 'Enter') {
            e.preventDefault();
            // With nothing searched, Enter saves; otherwise it toggles the highlighted option.
            if (!query.trim()) finish(chosen, true);
            else if (at >= 0) pick(items[at]);
          } else if (e.key === 'Backspace' && query === '' && chosen.length > 0 && !e.repeat) {
            e.preventDefault();
            setChosen(chosen.slice(0, -1));
          } else if (e.key === 'Tab' && onTab && !done.current && !creating) {
            e.preventDefault();
            done.current = true;
            onTab(chosen, e.shiftKey ? 'left' : 'right');
          }
        }}
      />
      {chosen.length > 0 && (
        <div className="tb-picker__chips">
          {chosen.map((name) => (
            <span key={name} className={`tb-tag tb-color-${color(name)}`}>
              {name}
              <button
                type="button"
                className="tb-chip__remove"
                aria-label={`Remove ${name}`}
                // Keep focus in the search: this chip is about to go.
                onPointerDown={(e) => e.preventDefault()}
                onClick={() => setChosen(chosen.filter((n) => n !== name))}
              >
                <Icon name="close" size={12} />
              </button>
            </span>
          ))}
        </div>
      )}
      <ul id={`${id}-list`} role="listbox" aria-label={field.name} aria-multiselectable="true" className="tb-picker__list">
        {items.map((item, i) => (
          <li
            key={`${item.kind}:${item.name}`}
            id={`${id}-${i}`}
            role="option"
            aria-selected={i === at}
            aria-checked={item.kind === 'choice' ? chosen.includes(item.name) : undefined}
            className="tb-picker__option"
            onPointerDown={(e) => e.preventDefault()}
            onPointerMove={(e) => {
              if (e.movementX || e.movementY) setActive(i);
            }}
            onClick={() => pick(item)}
          >
            {item.kind === 'choice' ? (
              <>
                <span className={`tb-tag tb-color-${color(item.name)}`}>{item.name}</span>
                {chosen.includes(item.name) && <span className="tb-picker__check"><Icon name="check" size={14} /></span>}
              </>
            ) : (
              <span className="tb-picker__create">
                <Icon name="plus" size={14} />
                {creating ? 'Creating' : 'Create'} <span className={`tb-tag tb-color-${nextColor(choices)}`}>{item.name}</span>
              </span>
            )}
          </li>
        ))}
        {items.length === 0 && <li className="tb-picker__empty">{choices.length === 0 && creates ? 'Type to create an option' : 'No matches'}</li>}
      </ul>
      {error && <p className="tb-field__error tb-picker__error">{error}</p>}
      <div className="tb-picker__footer">
        <button type="button" className="tb-btn tb-btn--sm tb-btn--primary" disabled={creating} onClick={() => finish(chosen, true)}>Done</button>
      </div>
    </Popover>
  );
}
