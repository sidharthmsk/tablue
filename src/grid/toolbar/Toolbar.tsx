import { useState, type MouseEvent, type Ref } from 'react';
import { Icon, type IconName } from '../../ui/Icon.tsx';
import { Menu } from '../../ui/Menu.tsx';

export function SearchBox({ search, onSearch, onFocus, onBlur, autoFocus, status, onFind, onLeave, inputRef }: {
  search: string;
  onSearch: (search: string) => void;
  onFocus?: () => void;
  onBlur?: () => void;
  autoFocus?: boolean;
  /** How many matches, or which one is showing ("3 of 12 matches"). */
  status?: string | null;
  /** Enter or Shift+Enter: go to the next or previous match. */
  onFind?: (back: boolean) => void;
  /** Escape in an empty box: back to the view. */
  onLeave?: () => void;
  inputRef?: Ref<HTMLInputElement>;
}) {
  // Below 1280 the box is an icon until it is clicked: the click lands on the label, which focuses
  // the input, and the box opens around it (see the toolbar rules in tabula.css).
  return (
    <label className="tb-search" title="Search records">
      <Icon name="search" size="sm" />
      <span className="tb-sr-only">Search records</span>
      <input
        ref={inputRef}
        type="search"
        placeholder="Search records"
        value={search}
        onChange={(e) => onSearch(e.target.value)}
        onFocus={onFocus}
        onBlur={onBlur}
        autoFocus={autoFocus}
        onKeyDown={(e) => {
          if (e.key === 'Escape' && (search || onLeave)) {
            e.stopPropagation();
            if (search) onSearch('');
            else onLeave?.();
          } else if (e.key === 'Enter' && onFind && search.trim()) {
            e.preventDefault();
            onFind(e.shiftKey);
          }
        }}
      />
      {search.trim() && status && <span className="tb-search__count" aria-live="polite">{status}</span>}
    </label>
  );
}

/** Shows or hides a view's side panel of records the view can't place, with how many there are. */
export function PanelButton({ label, count, open, onToggle }: { label: string; count: number | null; open: boolean; onToggle: () => void }) {
  return (
    <button
      type="button"
      className={open ? 'tb-toolbar__btn tb-toolbar__btn--active' : 'tb-toolbar__btn'}
      aria-pressed={open}
      aria-label={count === null ? label : `${label} · ${count.toLocaleString()}`}
      data-panel-toggle=""
      onClick={onToggle}
    >
      <Icon name="panel" size="sm" />
      <span className="tb-panel-label">{label}{count !== null && ' · '}</span>
      {count !== null && <span className="tb-panel-count">{count.toLocaleString()}</span>}
    </button>
  );
}

export function ToolButton({ ref, icon, label, detail, open, accent, spare, className = '', onClick }: {
  ref?: Ref<HTMLButtonElement>;
  icon: IconName;
  label: string;
  /** Shown as "Label · detail" and highlighted when set. */
  detail: string | number | null;
  open: boolean;
  /** The count carries the accent, for the one control whose state matters most (a filter). */
  accent?: boolean;
  /** A display option a narrow toolbar can offer from its menu instead of the row. */
  spare?: boolean;
  className?: string;
  onClick: (e: MouseEvent<HTMLButtonElement>) => void;
}) {
  const name = detail === null ? label : `${label} · ${detail}`;
  return (
    <button
      ref={ref}
      type="button"
      className={[detail === null ? 'tb-toolbar__btn' : 'tb-toolbar__btn tb-toolbar__btn--active', spare && 'tb-toolbar__btn--spare', className].filter(Boolean).join(' ')}
      aria-label={name}
      aria-expanded={open}
      onClick={onClick}
    >
      <Icon name={icon} size="md" />
      <span className="tb-toolbar__btn-text">
        <span className="tb-toolbar__btn-label">{label}</span>
        {detail !== null && <> <span className="tb-toolbar__sep">·</span> {accent ? <span className="tb-badge">{detail}</span> : <span className="tb-toolbar__detail">{detail}</span>}</>}
      </span>
    </button>
  );
}

/**
 * The toolbar's own menu: below 1100 a view has more display options than its row can hold, so
 * they move here rather than being clipped off the edge. Each one opens where the menu was.
 */
export function ToolbarMore({ label, items }: {
  label: string;
  items: { label: string; onSelect: (anchor: HTMLElement) => void }[];
}) {
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  return (
    <>
      <button
        type="button"
        className="tb-toolbar__btn tb-toolbar__more"
        aria-label={label}
        aria-haspopup="menu"
        aria-expanded={anchor !== null}
        onClick={(e) => setAnchor(anchor ? null : e.currentTarget)}
      >
        <Icon name="more" size="sm" />
      </button>
      {anchor && (
        <Menu
          anchor={anchor}
          label={label}
          onClose={() => setAnchor(null)}
          items={items.map((item) => ({ label: item.label, onSelect: () => item.onSelect(anchor) }))}
        />
      )}
    </>
  );
}
