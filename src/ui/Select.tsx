import { useRef, useState, type KeyboardEvent } from 'react';
import type { Field, TagColor } from '../../shared/types.ts';
import { FIELD_ICONS, Icon, type IconName } from './Icon.tsx';
import { Popover } from './Popover.tsx';

export interface SelectOption<T extends string> {
  value: T;
  label: string;
  /** Show the label as a tag in this color. */
  color?: TagColor;
  /** An icon before the label. */
  icon?: IconName;
}

/** A field as a select option: its type icon, then its name. */
export function fieldOption(f: Field): SelectOption<string> {
  return { value: f.id, label: f.name, icon: f.broken ? 'warning' : FIELD_ICONS[f.type] };
}

type Props<T extends string> = {
  value: T;
  options: SelectOption<T>[];
  onChange: (value: T) => void;
  /** Names the list, and the button too when no <label> points at `id`. */
  label: string;
  id?: string;
  disabled?: boolean;
  className?: string;
  /** Shown when `value` matches no option. */
  placeholder?: string;
};

/** A dropdown in the app's own style: a button that opens a list of options in a popover. */
export function Select<T extends string>({ value, options, onChange, label, id, disabled, className = '', placeholder }: Props<T>) {
  const [anchor, setAnchor] = useState<HTMLButtonElement | null>(null);
  const current = options.find((o) => o.value === value);

  return (
    <>
      <button
        type="button"
        id={id}
        className={`tb-select ${className}`}
        aria-label={id ? undefined : label}
        aria-haspopup="listbox"
        aria-expanded={anchor !== null}
        disabled={disabled}
        onClick={(e) => setAnchor(anchor ? null : e.currentTarget)}
        onKeyDown={(e) => {
          if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
          e.preventDefault();
          setAnchor(e.currentTarget);
        }}
      >
        <span className="tb-select__value">{current ? <OptionLabel option={current} /> : placeholder && <span className="tb-muted">{placeholder}</span>}</span>
        <Icon name="chevron" size="sm" />
      </button>
      {anchor && (
        <OptionList
          anchor={anchor}
          label={label}
          options={options}
          value={value}
          onPick={(v) => {
            setAnchor(null);
            anchor.focus();
            if (v !== value) onChange(v);
          }}
          onClose={() => setAnchor(null)}
        />
      )}
    </>
  );
}

function OptionList<T extends string>({ anchor, label, options, value, onPick, onClose }: {
  anchor: HTMLElement;
  label: string;
  options: SelectOption<T>[];
  value: T;
  onPick: (value: T) => void;
  onClose: () => void;
}) {
  const typed = useRef({ text: '', at: 0 });

  function onKeyDown(e: KeyboardEvent<HTMLDivElement>) {
    const items = [...e.currentTarget.querySelectorAll<HTMLElement>('[role="option"]')];
    const i = items.indexOf(document.activeElement as HTMLElement);
    let next: number | null = null;
    if (e.key === 'ArrowDown') next = Math.min(i + 1, items.length - 1);
    else if (e.key === 'ArrowUp') next = Math.max(i - 1, 0);
    else if (e.key === 'Home') next = 0;
    else if (e.key === 'End') next = items.length - 1;
    else if (e.key === 'Tab') onClose();
    else if (e.key.length === 1 && !e.metaKey && !e.ctrlKey && !e.altKey && e.key !== ' ') {
      // Type to jump to the first option starting with what was typed in the last half second.
      const now = Date.now();
      typed.current = { text: (now - typed.current.at < 500 ? typed.current.text : '') + e.key.toLowerCase(), at: now };
      const hit = options.findIndex((o) => o.label.toLowerCase().startsWith(typed.current.text));
      if (hit >= 0) next = hit;
    }
    if (next === null) return;
    e.preventDefault();
    items[next]?.focus();
  }

  return (
    <Popover anchor={anchor} label={label} role="listbox" className="tb-popover--select" onClose={onClose}>
      <div style={{ minWidth: anchor.offsetWidth - 10 }} onKeyDown={onKeyDown}>
        {options.map((o) => (
          <button
            key={o.value}
            type="button"
            role="option"
            aria-selected={o.value === value}
            data-autofocus={o.value === value ? '' : undefined}
            className="tb-menu__item tb-option"
            onClick={() => onPick(o.value)}
          >
            <span className="tb-select__value"><OptionLabel option={o} /></span>
            {o.value === value && <Icon name="check" size="sm" />}
          </button>
        ))}
      </div>
    </Popover>
  );
}

function OptionLabel({ option }: { option: SelectOption<string> }) {
  if (option.color) return <span className={`tb-tag tb-color-${option.color}`}>{option.label}</span>;
  if (option.icon) {
    return (
      <span className="tb-field-opt">
        <Icon name={option.icon} size="sm" />
        <span>{option.label}</span>
      </span>
    );
  }
  return option.label;
}
