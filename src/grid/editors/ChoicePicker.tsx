import { useEffect, useId, useRef, useState, type KeyboardEvent, type ReactNode } from 'react';
import type { Field, User } from '../../../shared/types.ts';
import { Icon } from '../../ui/Icon.tsx';
import { Popover } from '../../ui/Popover.tsx';

export interface ChoiceOption {
  value: string;
  /** Shown and searched. */
  label: string;
  /** Also searched, not shown: a person's email. */
  keywords?: string;
  content: ReactNode;
}

export function choiceOptions(field: Field): ChoiceOption[] {
  return (field.options.choices ?? []).map((c) => ({
    value: c.name,
    label: c.name,
    content: <span className={`tb-tag tb-color-${c.color}`}>{c.name}</span>,
  }));
}

/** Active people, plus the current value when it's someone who has left. */
export function userOptions(users: User[], current: string | null): ChoiceOption[] {
  return users
    .filter((u) => u.active || u.id === current)
    .map((u) => ({
      value: u.id,
      label: u.name,
      keywords: u.email,
      content: (
        <span className={u.active ? 'tb-person' : 'tb-person tb-inactive'}>
          <span className={`tb-avatar tb-avatar--sm tb-color-${u.color}`} aria-hidden="true">{u.initials}</span>
          <span>{u.name}</span>
        </span>
      ),
    }));
}

/**
 * A searchable list in a popover. Arrow keys move, Enter or a click picks.
 * "Clear" comes last when there's a value and no search, and "Create" when a
 * search matches nothing exactly. The current value starts highlighted, so
 * Enter twice changes nothing.
 */
export function ChoicePicker({
  anchor, label, options, value, query: initial = '', clearable = true, searchable, className = '', onPick, onCreate, onCancel, onDismiss, onTab,
}: {
  anchor: HTMLElement;
  label: string;
  options: ChoiceOption[];
  value: string | null;
  /** The search to start with, such as the key that opened the picker. */
  query?: string;
  /** Offer "Clear" when there's a value. */
  clearable?: boolean;
  /** Show the search box. By default only for lists longer than a few options. */
  searchable?: boolean;
  className?: string;
  /** null clears the value. */
  onPick: (value: string | null) => void;
  /** Offers "Create" for a search with no exact match. */
  onCreate?: (name: string) => void;
  /** Esc. */
  onCancel: () => void;
  /** A press outside; defaults to onCancel. */
  onDismiss?: () => void;
  /** Tab or Shift+Tab, to end the edit and move. Without it, Tab leaves the picker as usual. */
  onTab?: (move: 'left' | 'right') => void;
}) {
  const id = useId();
  const list = useRef<HTMLUListElement>(null);
  const [query, setQuery] = useState(initial);
  const showSearch = searchable ?? (options.length > 7 || onCreate !== undefined || initial !== '');
  const current = value === null ? 0 : Math.max(0, options.findIndex((o) => o.value === value));
  const [active, setActive] = useState(initial.trim() ? 0 : current);
  const q = query.trim().toLowerCase();
  const matches = options.filter((o) => `${o.label} ${o.keywords ?? ''}`.toLowerCase().includes(q));
  const items: Item[] = matches.map((o) => ({ kind: 'option', option: o }));
  if (onCreate && q && !options.some((o) => o.label.toLowerCase() === q)) items.push({ kind: 'create', name: query.trim() });
  if (clearable && value !== null && !q) items.push({ kind: 'clear' });
  const at = Math.min(active, items.length - 1);

  // Keep the active option in view as the arrow keys move through a long list.
  useEffect(() => {
    if (at >= 0) document.getElementById(`${id}-${at}`)?.scrollIntoView({ block: 'nearest' });
  }, [id, at]);

  function choose(item: Item | undefined) {
    if (!item) return;
    if (item.kind === 'option') onPick(item.option.value);
    else if (item.kind === 'clear') onPick(null);
    else onCreate?.(item.name);
  }

  function onKeyDown(e: KeyboardEvent) {
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      setActive(Math.min(items.length - 1, at + 1));
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      setActive(Math.max(0, at - 1));
    } else if (e.key === 'Enter') {
      e.preventDefault();
      if (at >= 0) choose(items[at]);
    } else if (e.key === 'Tab' && onTab) {
      e.preventDefault();
      onTab(e.shiftKey ? 'left' : 'right');
    }
  }

  // Without a search box the list itself takes focus, so the arrow keys still work.
  useEffect(() => {
    if (!showSearch) list.current?.focus();
  }, [showSearch]);

  return (
    <Popover anchor={anchor} label={label} className={`tb-picker ${className}`} onClose={onDismiss ?? onCancel} onEscape={onCancel}>
      {showSearch && (
        <input
          className="tb-input tb-picker__search"
          placeholder={onCreate ? 'Search or create an option' : 'Search'}
          aria-label={`Search ${label}`}
          role="combobox"
          aria-expanded="true"
          aria-controls={`${id}-list`}
          aria-activedescendant={at >= 0 ? `${id}-${at}` : undefined}
          value={query}
          onChange={(e) => {
            setQuery(e.target.value);
            setActive(e.target.value.trim() ? 0 : current);
          }}
          onKeyDown={onKeyDown}
        />
      )}
      <ul
        ref={list}
        id={`${id}-list`}
        role="listbox"
        aria-label={label}
        className={showSearch ? 'tb-picker__list' : 'tb-picker__list tb-picker__list--bare'}
        tabIndex={showSearch ? undefined : -1}
        aria-activedescendant={!showSearch && at >= 0 ? `${id}-${at}` : undefined}
        onKeyDown={showSearch ? undefined : onKeyDown}
      >
        {items.map((item, i) => (
          <li
            key={item.kind === 'option' ? item.option.value : `\u0000${item.kind}`}
            id={`${id}-${i}`}
            role="option"
            aria-selected={i === at}
            className={`tb-picker__option${item.kind !== 'option' ? ' tb-picker__option--action' : ''}`}
            onPointerDown={(e) => e.preventDefault()}
            // Only a real move: the list can open under a resting pointer, and that shouldn't move the highlight.
            onPointerMove={(e) => {
              if (e.movementX || e.movementY) setActive(i);
            }}
            onClick={() => choose(item)}
          >
            {item.kind === 'option' ? (
              <>
                {item.option.content}
                {item.option.value === value && <span className="tb-picker__check"><Icon name="check" size="sm" /></span>}
              </>
            ) : item.kind === 'clear' ? (
              <><Icon name="close" size="sm" /><span>Clear</span></>
            ) : (
              <><Icon name="plus" size="sm" /><span>Create <span className="tb-tag">{item.name}</span></span></>
            )}
          </li>
        ))}
        {items.length === 0 && <li className="tb-picker__empty">No matches</li>}
      </ul>
    </Popover>
  );
}

type Item = { kind: 'option'; option: ChoiceOption } | { kind: 'clear' } | { kind: 'create'; name: string };
