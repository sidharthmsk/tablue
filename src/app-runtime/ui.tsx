/**
 * `@tabula/ui`, the components apps import (apps spec §3). The controls are
 * the workspace's own (Select, DateInput, Menu, Popover, Icon), so an app
 * looks and behaves like the rest of Tablue; the layout pieces here give
 * every app the same page, spacing and empty states. Their types are in
 * crates/tabula-core/src/apps/ui.d.ts, which the prompt hands the AI.
 */
import { lazy, Suspense, useEffect, useId, useRef, useState, type ButtonHTMLAttributes, type CSSProperties, type InputHTMLAttributes, type ReactNode, type TextareaHTMLAttributes } from 'react';
import { createRoot } from 'react-dom/client';
import type { Field, TagColor } from '../../shared/types.ts';
import { LinkChip } from '../grid/Cell.tsx';
import { formatDateTimeValue, formatFullDate, formatMoney } from '../grid/format.ts';
import { DateInput as WorkspaceDateInput } from '../ui/DatePicker.tsx';
import { Icon, isIconName, type IconName } from '../ui/Icon.tsx';
import { Menu, type MenuItem } from '../ui/Menu.tsx';
import { Select as WorkspaceSelect, type SelectOption } from '../ui/Select.tsx';
import { useDebounced } from '../ui/useDebounced.ts';
import { openableUrl, type AppField, type AppMember } from './protocol.ts';
import { session } from './session.ts';

export { Icon, Menu, type IconName, type MenuItem };
import { Popover } from '../ui/Popover.tsx';
export { Popover };

const cx = (...names: (string | false | null | undefined)[]) => names.filter(Boolean).join(' ');
const COLORS: readonly TagColor[] = ['gray', 'blue', 'green', 'orange', 'purple', 'red', 'yellow'];
const tagColor = (c: string | undefined): TagColor => (COLORS.includes(c as TagColor) ? (c as TagColor) : 'gray');

// ---- Layout -----------------------------------------------------------------

/** The whole app: a centred column with a title row. Put everything else inside. */
export function Page({ title, subtitle, actions, width = 'normal', children }: {
  title?: ReactNode;
  subtitle?: ReactNode;
  /** Buttons on the right of the title. */
  actions?: ReactNode;
  /** narrow 640, normal 960, wide 1280, full: the frame's width. */
  width?: 'narrow' | 'normal' | 'wide' | 'full';
  children?: ReactNode;
}) {
  return (
    <main className={`tb-page tb-page--${width}`}>
      {(title || actions) && (
        <header className="tb-page__head">
          <div className="tb-page__heading">
            {title && <h1 className="tb-title">{title}</h1>}
            {subtitle && <p className="tb-page__subtitle">{subtitle}</p>}
          </div>
          {actions && <div className="tb-page__actions">{actions}</div>}
        </header>
      )}
      {children}
    </main>
  );
}

/** A titled part of a page. */
export function Section({ title, actions, children }: { title?: ReactNode; actions?: ReactNode; children?: ReactNode }) {
  return (
    <section className="tb-section">
      {(title || actions) && (
        <div className="tb-section__head">
          {title && <h2 className="tb-heading">{title}</h2>}
          {actions && <div className="tb-row">{actions}</div>}
        </div>
      )}
      {children}
    </section>
  );
}

/** A bordered box. With `onClick` it's a button. */
export function Card({ title, actions, padded = true, onClick, children }: {
  title?: ReactNode;
  actions?: ReactNode;
  /** false for a table or list that runs to the edges. */
  padded?: boolean;
  onClick?: () => void;
  children?: ReactNode;
}) {
  const body = (
    <>
      {(title || actions) && (
        <div className="tb-ui-card__head">
          {title && <h3 className="tb-heading">{title}</h3>}
          {actions && <div className="tb-row">{actions}</div>}
        </div>
      )}
      {children}
    </>
  );
  const className = cx('tb-ui-card', padded && 'tb-ui-card--padded', onClick && 'tb-ui-card--button');
  return onClick ? <button type="button" className={className} onClick={onClick}>{body}</button> : <div className={className}>{body}</div>;
}

type Gap = 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8;
const gapStyle = (gap: Gap): CSSProperties => ({ gap: `var(--tb-space-${gap})` });

/** Children in a column. `gap` is a spacing step: 1 is 4 px, 4 is 16 px, 8 is 40 px. */
export function Stack({ gap = 4, children }: { gap?: Gap; children?: ReactNode }) {
  return <div className="tb-ui-stack" style={gapStyle(gap)}>{children}</div>;
}

/** Children in a row, centred vertically. Wraps on narrow screens unless `wrap` is false. */
export function Row({ gap = 2, align = 'center', justify = 'start', wrap = true, children }: {
  gap?: Gap;
  align?: 'start' | 'center' | 'end' | 'stretch' | 'baseline';
  justify?: 'start' | 'center' | 'end' | 'between';
  wrap?: boolean;
  children?: ReactNode;
}) {
  const style: CSSProperties = {
    ...gapStyle(gap),
    alignItems: align === 'start' || align === 'end' ? `flex-${align}` : align,
    justifyContent: justify === 'between' ? 'space-between' : justify === 'start' || justify === 'end' ? `flex-${justify}` : justify,
    flexWrap: wrap ? 'wrap' : 'nowrap',
  };
  return <div className="tb-ui-row" style={style}>{children}</div>;
}

/** Takes the free space in a Row or Toolbar, pushing what follows to the end. */
export function Spacer() {
  return <div className="tb-ui-spacer" />;
}

/** Equal columns at least `min` px wide, as many as fit: cards, stats, galleries. */
export function Grid({ min = 240, gap = 4, children }: { min?: number; gap?: Gap; children?: ReactNode }) {
  return <div className="tb-ui-grid" style={{ ...gapStyle(gap), gridTemplateColumns: `repeat(auto-fill, minmax(min(${min}px, 100%), 1fr))` }}>{children}</div>;
}

/** The row of controls above a list: search, filters, then actions after a Spacer. */
export function Toolbar({ children }: { children?: ReactNode }) {
  return <div className="tb-ui-toolbar" role="toolbar">{children}</div>;
}

/** What a list shows when it has nothing in it. */
export function EmptyState({ icon = 'inbox', title, children, action }: {
  icon?: IconName;
  title: ReactNode;
  /** A sentence on what goes here or how to add the first one. */
  children?: ReactNode;
  action?: ReactNode;
}) {
  return (
    <div className="tb-ui-empty">
      <span className="tb-ui-empty__icon"><Icon name={isIconName(icon) ? icon : 'inbox'} size="lg" /></span>
      <p className="tb-ui-empty__title">{title}</p>
      {children && <p className="tb-ui-empty__text">{children}</p>}
      {action}
    </div>
  );
}

/** A muted line while data loads. */
export function Loading({ label = 'Loading…' }: { label?: string }) {
  return <div className="tb-ui-loading" role="status"><span className="tb-ui-spinner" aria-hidden="true" />{label}</div>;
}

/** A number with a label: totals and counts at the top of a page. Put several in a Grid. */
export function Stat({ label, value, hint }: { label: ReactNode; value: ReactNode; hint?: ReactNode }) {
  return (
    <div className="tb-stat">
      <span className="tb-stat__label">{label}</span>
      <span className="tb-stat__value">{value}</span>
      {hint && <span className="tb-meta">{hint}</span>}
    </div>
  );
}

// ---- Controls ---------------------------------------------------------------

type ButtonProps = {
  variant?: 'default' | 'primary' | 'ghost' | 'danger';
  size?: 'sm' | 'md';
  icon?: IconName;
} & ButtonHTMLAttributes<HTMLButtonElement>;

/** A button. One `primary` per screen, for its main action. */
export function Button({ variant = 'default', size = 'md', icon, className, children, type = 'button', ...rest }: ButtonProps) {
  return (
    <button type={type} className={cx('tb-btn', variant !== 'default' && `tb-btn--${variant}`, size === 'sm' && 'tb-btn--sm', className)} {...rest}>
      {icon && <Icon name={icon} size="sm" />}
      {children}
    </button>
  );
}

/** A square button with just an icon. `label` is what a screen reader says and the tooltip. */
export function IconButton({ icon, label, className, type = 'button', ...rest }: { icon: IconName; label: string } & ButtonHTMLAttributes<HTMLButtonElement>) {
  return (
    <button type={type} className={cx('tb-icon-btn', className)} aria-label={label} title={label} {...rest}>
      <Icon name={icon} size="md" />
    </button>
  );
}

/** A text box. Fills its Field; give it a width with `style` when it stands alone. */
export function Input({ className, ...rest }: InputHTMLAttributes<HTMLInputElement>) {
  return <input className={cx('tb-input', className)} {...rest} />;
}

/** A search box with an icon. */
export function SearchInput({ value, onChange, placeholder = 'Search', ...rest }: {
  value: string;
  onChange: (value: string) => void;
} & Omit<InputHTMLAttributes<HTMLInputElement>, 'value' | 'onChange'>) {
  return (
    <span className="tb-ui-search">
      <Icon name="search" size="sm" />
      <input className="tb-input" type="search" aria-label={placeholder} placeholder={placeholder} value={value} onChange={(e) => onChange(e.target.value)} {...rest} />
    </span>
  );
}

export function TextArea({ className, ...rest }: TextareaHTMLAttributes<HTMLTextAreaElement>) {
  return <textarea className={cx('tb-input tb-textarea', className)} {...rest} />;
}

/** A label above one control, with an optional hint or error under it. */
export function Field({ label, hint, error, children }: { label: ReactNode; hint?: ReactNode; error?: ReactNode; children: ReactNode }) {
  return (
    <label className="tb-field tb-ui-field">
      <span className="tb-field__label">{label}</span>
      {children}
      {error ? <span className="tb-field__error" role="alert">{error}</span> : hint && <span className="tb-meta">{hint}</span>}
    </label>
  );
}

export type Option = string | { value: string; label?: string; color?: string; icon?: IconName };

/** A dropdown, in place of `<select>`. `null` shows the placeholder. */
export function Select({ value, options, onChange, label, placeholder = 'Choose…', disabled }: {
  value: string | null;
  /** Strings, or `{ value, label, color }`; `color` shows the option as a tag. */
  options: Option[];
  onChange: (value: string) => void;
  /** Names the list for screen readers. */
  label: string;
  placeholder?: string;
  disabled?: boolean;
}) {
  const opts: SelectOption<string>[] = options.map((o) =>
    typeof o === 'string' ? { value: o, label: o } : { value: o.value, label: o.label ?? o.value, color: o.color ? tagColor(o.color) : undefined, icon: o.icon },
  );
  return <WorkspaceSelect value={value ?? ''} options={opts} onChange={onChange} label={label} disabled={disabled} placeholder={placeholder} className="tb-ui-select" />;
}

/** A single select field's choices as Select options, in their colors. */
export function choiceOptions(field: AppField | undefined): Option[] {
  return (field?.choices ?? []).map((c) => ({ value: c.name, color: c.color }));
}

/**
 * Several of a field's options at once, as chips with a list to tick. `value`
 * is an array of option names; `null` and `[]` are none. Each tick and removal
 * calls `onChange` with the new list, or null when the last one goes.
 */
export function MultiSelect({ value, options, onChange, label, disabled }: {
  value: string[] | null;
  /** Strings, or `{ value, label, color }`; `color` shows the option as a tag. */
  options: Option[];
  onChange: (value: string[] | null) => void;
  label: string;
  disabled?: boolean;
}) {
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const chosen = value ?? [];
  const colorOf = (name: string) => {
    const o = options.find((x) => (typeof x === 'string' ? x : x.value) === name);
    return typeof o === 'object' ? o.color : undefined;
  };
  const labelOf = (name: string) => {
    const o = options.find((x) => (typeof x === 'string' ? x : x.value) === name);
    return typeof o === 'object' ? (o.label ?? o.value) : name;
  };
  const toggle = (name: string) => {
    const next = chosen.includes(name) ? chosen.filter((n) => n !== name) : [...chosen, name];
    onChange(next.length > 0 ? next : null);
  };
  return (
    <div className="tb-ui-links">
      {chosen.map((name) => (
        <Tag key={name} color={colorOf(name)}>
          {labelOf(name)}
          {!disabled && (
            <button type="button" className="tb-chip__remove" aria-label={`Remove ${labelOf(name)}`} onClick={() => toggle(name)}>
              <Icon name="close" size="xs" />
            </button>
          )}
        </Tag>
      ))}
      {!disabled && (
        <Button size="sm" variant="ghost" icon="plus" aria-haspopup="listbox" aria-expanded={anchor !== null} onClick={(e) => setAnchor(anchor ? null : e.currentTarget)}>
          {chosen.length > 0 ? 'Add' : 'Choose'}
        </Button>
      )}
      {anchor && (
        <Popover anchor={anchor} label={label} className="tb-picker" onClose={() => setAnchor(null)}>
          <ul className="tb-picker__list" role="listbox" aria-label={label} aria-multiselectable="true">
            {options.map((o) => {
              const name = typeof o === 'string' ? o : o.value;
              const on = chosen.includes(name);
              return (
                <li key={name} role="option" aria-selected={on} className="tb-picker__option" onClick={() => toggle(name)}>
                  <Tag color={colorOf(name)}>{labelOf(name)}</Tag>
                  {on && <span className="tb-picker__check"><Icon name="check" size="sm" /></span>}
                </li>
              );
            })}
            {options.length === 0 && <li className="tb-picker__empty">This field has no options yet</li>}
          </ul>
        </Popover>
      )}
    </div>
  );
}

/** A date control with Tablue's calendar, in place of `<input type="date">`. Values are "YYYY-MM-DD"; null is empty. */
export function DateInput({ value, onChange, label, placeholder }: { value: string | null; onChange: (value: string | null) => void; label: string; placeholder?: string }) {
  return <WorkspaceDateInput label={label} value={value || null} onChange={onChange} placeholder={placeholder} />;
}

/** A checkbox with its label to the right. */
export function Checkbox({ checked, onChange, label, disabled }: { checked: boolean; onChange: (checked: boolean) => void; label?: ReactNode; disabled?: boolean }) {
  return (
    <label className="tb-ui-check">
      <input type="checkbox" checked={checked} disabled={disabled} onChange={(e) => onChange(e.target.checked)} />
      {label && <span>{label}</span>}
    </label>
  );
}

/** A few mutually exclusive choices side by side: tabs, filters, views. */
export function Segmented({ value, options, onChange, label }: { value: string; options: Option[]; onChange: (value: string) => void; label: string }) {
  return (
    <div className="tb-segmented" role="group" aria-label={label}>
      {options.map((o) => {
        const v = typeof o === 'string' ? o : o.value;
        return (
          <button key={v} type="button" aria-pressed={v === value} onClick={() => onChange(v)}>
            {typeof o === 'string' ? o : (o.label ?? o.value)}
          </button>
        );
      })}
    </div>
  );
}

/** A colored label: a status, a category. */
export function Tag({ color = 'gray', children }: { color?: string; children?: ReactNode }) {
  return <span className={`tb-tag tb-color-${tagColor(color)}`}>{children}</span>;
}

/** A button that opens a menu of actions. Without children it's a "more" icon button. */
export function MenuButton({ label, items, icon = 'more', children, variant = 'ghost' }: {
  label: string;
  items: MenuItem[];
  icon?: IconName;
  children?: ReactNode;
  variant?: ButtonProps['variant'];
}) {
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const toggle = (e: { currentTarget: HTMLElement }) => setAnchor(anchor ? null : e.currentTarget);
  return (
    <>
      {children ? (
        <Button variant={variant} aria-haspopup="menu" aria-expanded={anchor !== null} onClick={toggle}>{children}</Button>
      ) : (
        <IconButton icon={icon} label={label} aria-haspopup="menu" aria-expanded={anchor !== null} onClick={toggle} />
      )}
      {anchor && <Menu anchor={anchor} label={label} items={items} onClose={() => setAnchor(null)} />}
    </>
  );
}

/** A modal. Esc, the backdrop and Cancel call `onClose`. Put the buttons in `actions`, primary last. */
export function Dialog({ open, title, onClose, actions, children, width = 'normal' }: {
  open: boolean;
  title: ReactNode;
  onClose: () => void;
  actions?: ReactNode;
  children?: ReactNode;
  width?: 'normal' | 'wide';
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  useEffect(() => {
    const d = ref.current;
    if (!d) return;
    if (open && !d.open) d.showModal();
    else if (!open && d.open) d.close();
  }, [open]);
  if (!open) return null;
  return (
    <dialog
      ref={ref}
      className={cx('tb-dialog', width === 'wide' && 'tb-ui-dialog--wide')}
      aria-labelledby={titleId}
      onCancel={(e) => {
        e.preventDefault();
        onClose();
      }}
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="tb-ui-stack" style={gapStyle(4)}>
        <h2 id={titleId} className="tb-dialog__title">{title}</h2>
        {children}
        {actions && <div className="tb-row tb-dialog__actions">{actions}</div>}
      </div>
    </dialog>
  );
}

// ---- Data -------------------------------------------------------------------

export interface Column<T> {
  /** A field ID or any unique key. */
  key: string;
  header: ReactNode;
  /** The cell; defaults to `row[key]` as text. */
  render?: (row: T) => ReactNode;
  align?: 'left' | 'right';
  /** A CSS width, such as 120 or '30%'. */
  width?: number | string;
  /** The header sorts by this column, through the Table's `onSort`. */
  sortable?: boolean;
}

export interface TableSort {
  key: string;
  dir: 'asc' | 'desc';
}

/**
 * Rows and columns. `onRowClick` makes rows clickable; `empty` shows when there are none.
 * With `onSort`, sortable headers are buttons: the Table only reports the sort, so
 * order the rows yourself or pass it to list().
 */
export function Table<T>({ rows, columns, rowKey, onRowClick, empty, sort, onSort }: {
  rows: T[];
  columns: Column<T>[];
  rowKey: (row: T) => string;
  onRowClick?: (row: T) => void;
  empty?: ReactNode;
  sort?: TableSort | null;
  onSort?: (sort: TableSort) => void;
}) {
  if (rows.length === 0 && empty) return <>{empty}</>;
  const header = (c: Column<T>) => {
    if (!c.sortable || !onSort) return c.header;
    const dir = sort?.key === c.key ? sort.dir : null;
    return (
      <button type="button" className="tb-ui-sort" onClick={() => onSort({ key: c.key, dir: dir === 'asc' ? 'desc' : 'asc' })}>
        {c.header}
        <span className={cx('tb-ui-sort__arrow', dir && `tb-ui-sort__arrow--${dir}`)} aria-hidden="true"><Icon name="chevron" size="xs" /></span>
      </button>
    );
  };
  return (
    <div className="tb-ui-table-wrap">
      <table className="tb-table">
        <thead>
          <tr>
            {columns.map((c) => (
              <th
                key={c.key}
                style={{ width: c.width, textAlign: c.align }}
                aria-sort={sort?.key === c.key ? (sort.dir === 'asc' ? 'ascending' : 'descending') : undefined}
              >
                {header(c)}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {rows.map((row) => (
            <tr
              key={rowKey(row)}
              className={onRowClick ? 'tb-ui-table__row--button' : undefined}
              tabIndex={onRowClick ? 0 : undefined}
              onClick={onRowClick && (() => onRowClick(row))}
              onKeyDown={onRowClick && ((e) => e.key === 'Enter' && e.target === e.currentTarget && onRowClick(row))}
            >
              {columns.map((c) => (
                <td key={c.key} style={{ textAlign: c.align }}>
                  {c.render ? c.render(row) : String((row as Record<string, unknown>)[c.key] ?? '')}
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

/** A bordered list of rows. Use ListItem for each. */
export function List({ children }: { children?: ReactNode }) {
  return <ul className="tb-ui-list">{children}</ul>;
}

/** One row of a List: an optional leading icon or check, a title and a line under it, and trailing content. */
export function ListItem({ title, subtitle, leading, trailing, onClick }: {
  title: ReactNode;
  subtitle?: ReactNode;
  leading?: ReactNode;
  trailing?: ReactNode;
  onClick?: () => void;
}) {
  const main = (
    <span className="tb-ui-list__main">
      <span className="tb-ui-list__title">{title}</span>
      {subtitle && <span className="tb-ui-list__sub">{subtitle}</span>}
    </span>
  );
  return (
    <li className="tb-ui-list__item">
      {leading}
      {onClick ? <button type="button" className="tb-ui-list__button" onClick={onClick}>{main}</button> : main}
      {trailing && <span className="tb-ui-list__trailing">{trailing}</span>}
    </li>
  );
}


/** A small count or status beside a title or tab. */
export function Badge({ tone = 'default', children }: { tone?: 'default' | 'accent' | 'danger'; children?: ReactNode }) {
  return <span className={cx('tb-ui-badge', tone !== 'default' && `tb-ui-badge--${tone}`)}>{children}</span>;
}

/** How far along something is. `value` runs from 0 to `max`. */
export function ProgressBar({ value, max = 100, label, color }: { value: number; max?: number; label: string; color?: TagColor }) {
  const pct = max > 0 ? Math.max(0, Math.min(100, (value / max) * 100)) : 0;
  return (
    <div className="tb-ui-progress" role="progressbar" aria-label={label} aria-valuemin={0} aria-valuemax={max} aria-valuenow={value}>
      <span className={cx('tb-ui-progress__bar', color && `tb-ui-progress__bar--${tagColor(color)}`)} style={{ width: `${pct}%` }} />
    </div>
  );
}

// ---- People -------------------------------------------------------------------

const findUser = (id: string): AppMember | undefined => session.tabula?.users.find((u) => u.id === id);

/** A person's initials in their color. Takes a user ID or one of `tabula.users`. */
export function Avatar({ user, size = 'sm' }: { user: string | AppMember | null | undefined; size?: 'sm' | 'lg' }) {
  const u = typeof user === 'string' ? findUser(user) : user;
  return (
    <span className={cx('tb-avatar', size === 'lg' && 'tb-avatar--lg', `tb-color-${u?.color ?? 'gray'}`)} title={u?.name} aria-hidden="true">
      {u?.initials ?? '?'}
    </span>
  );
}

/** The workspace's current members as Select options, for a user field or an assignee filter. */
export function userOptions(): Option[] {
  return (session.tabula?.users ?? []).filter((u) => u.active).map((u) => ({ value: u.id, label: u.name }));
}

// ---- Feedback -----------------------------------------------------------------

/** A short message at the bottom of the screen: "Saved", "Moved to Done". */
export function toast(text: string) {
  session.tabula?.toast(text);
}

/**
 * Asks before something that can't be undone. Resolves true for the confirm
 * button, false for Cancel, Esc or a click outside.
 */
export function confirm({ title, message, confirmLabel = 'OK', cancelLabel = 'Cancel', danger = false }: {
  title: string;
  message?: ReactNode;
  confirmLabel?: string;
  cancelLabel?: string;
  /** A red confirm button, for deleting. */
  danger?: boolean;
}): Promise<boolean> {
  const returnFocus = document.activeElement as HTMLElement | null;
  const host = document.createElement('div');
  document.body.append(host);
  const root = createRoot(host);
  return new Promise((resolve) => {
    let settled = false;
    const done = (ok: boolean) => {
      if (settled) return;
      settled = true;
      resolve(ok);
      // After this click's handlers, not inside them.
      setTimeout(() => {
        root.unmount();
        host.remove();
        returnFocus?.focus();
      });
    };
    root.render(
      <Dialog
        open
        title={title}
        onClose={() => done(false)}
        actions={
          <>
            <Button onClick={() => done(false)}>{cancelLabel}</Button>
            <Button variant={danger ? 'danger' : 'primary'} onClick={() => done(true)}>{confirmLabel}</Button>
          </>
        }
      >
        {message && <p className="tb-ui-dialog__text">{message}</p>}
      </Dialog>,
    );
  });
}

// ---- Record values ------------------------------------------------------------

/** The workspace's formatters take a full field; an app's field has the options they read. */
function asField(f: AppField): Field {
  return {
    id: f.id,
    tableId: '',
    name: f.name,
    type: f.type,
    primary: f.primary,
    order: 0,
    broken: false,
    options: { decimals: f.decimals, currency: f.currency, linkTableId: f.linkTableId, single: f.single, timeZone: f.timeZone },
  } as Field;
}

/** Long text as one line of plain text: Markdown marks, link targets and code blocks dropped. */
export function markdownText(markdown: string): string {
  return markdown
    .replace(/```[\s\S]*?(```|$)/g, ' ')
    .replace(/!?\[([^\]]*)\]\([^)]*\)/g, '$1')
    .replace(/^[ \t]{0,3}(#{1,6}[ \t]+|>[ \t]?|[-*+][ \t]+\[[ xX]\][ \t]+|[-*+][ \t]+|\d+[.)][ \t]+)/gm, '')
    .replace(/\*\*|__|~~|`/g, '')
    .replace(/\s+/g, ' ')
    .trim();
}

/** A web, mail or phone link. The frame can't open pages itself, so the workspace opens it in a new tab. */
function ExternalLink({ href, children }: { href: string; children: ReactNode }) {
  const url = openableUrl(href);
  if (!url) return <>{children}</>;
  return (
    <a
      className="tb-ui-link"
      href={url}
      onClick={(e) => {
        e.preventDefault();
        e.stopPropagation();
        session.tabula?.openUrl(url);
      }}
    >
      {children}
    </a>
  );
}

const granted = (tableId: string | undefined) => !!tableId && !!session.tabula?.tables.some((t) => t.id === tableId);

/** Linked records as chips. When the app can read their table, a chip opens its record. */
function LinkChips({ field, ids, titles }: { field: AppField; ids: string[]; titles?: Record<string, string | null> }) {
  const open = granted(field.linkTableId);
  return (
    <span className="tb-ui-tags">
      {ids.map((id) => {
        const chip = <LinkChip id={id} title={titles?.[id] ?? null} />;
        return open ? (
          <button
            key={id}
            type="button"
            className="tb-ui-chip-button"
            onClick={(e) => {
              e.stopPropagation();
              session.tabula?.openRecord(field.linkTableId!, id);
            }}
          >
            {chip}
          </button>
        ) : <span key={id}>{chip}</span>;
      })}
    </span>
  );
}

/**
 * A record's value as the workspace shows it: a select as a colored tag, a date
 * as "15 Nov 2026", a date and time on its field's clock, money with its
 * currency, a person with their avatar, links by their titles, email, phone and
 * url as links, long text as a short preview.
 */
export function FieldValue({ field, value, titles }: {
  field: AppField | undefined;
  value: unknown;
  /** From list() or get(), to show linked records by name. */
  titles?: Record<string, string | null>;
}) {
  if (value === null || value === undefined || value === '' || (Array.isArray(value) && value.length === 0)) return <span className="tb-muted">—</span>;
  const text = String(value);
  switch (field?.type) {
    case 'singleSelect': {
      const choice = field.choices?.find((c) => c.name === value);
      return <Tag color={choice?.color}>{text}</Tag>;
    }
    case 'multiSelect':
      return (
        <span className="tb-ui-tags">
          {(Array.isArray(value) ? value : []).map((name) => (
            <Tag key={String(name)} color={field.choices?.find((c) => c.name === name)?.color}>{String(name)}</Tag>
          ))}
        </span>
      );
    case 'checkbox':
      return value ? <Icon name="check" size="sm" /> : <span className="tb-muted">—</span>;
    case 'date':
      return <span className="tb-num">{formatFullDate(text)}</span>;
    case 'dateTime':
      return <span className="tb-num">{formatDateTimeValue(asField(field), text)}</span>;
    case 'number':
    case 'currency':
      return <span className="tb-num">{typeof value === 'number' ? formatMoney(asField(field), value) : text}</span>;
    case 'link':
      return <LinkChips field={field} ids={(Array.isArray(value) ? value : [value]).map(String)} titles={titles} />;
    case 'user': {
      const user = findUser(text);
      return (
        <span className={cx('tb-person', user && !user.active && 'tb-inactive')}>
          <Avatar user={user} />
          <span>{user?.name ?? 'Unknown person'}</span>
        </span>
      );
    }
    case 'email':
      return <ExternalLink href={`mailto:${text}`}>{text}</ExternalLink>;
    case 'phone':
      return <ExternalLink href={`tel:${text.replace(/[^\d+]/g, '')}`}>{text}</ExternalLink>;
    case 'url':
      return <ExternalLink href={text}>{text.replace(/^https?:\/\/(www\.)?/i, '').replace(/\/$/, '')}</ExternalLink>;
    case 'longText':
      return <span className="tb-ui-clamp">{markdownText(text)}</span>;
    default:
      return <>{text}</>;
  }
}

// ---- Editing record values ----------------------------------------------------

/** A text box that keeps what's typed until Enter or leaving it, then reports it once. Esc puts the value back. */
function DraftInput({ value, onCommit, label, disabled, type = 'text', inputMode, parse }: {
  value: string;
  onCommit: (text: string) => void;
  label: string;
  disabled?: boolean;
  type?: string;
  inputMode?: InputHTMLAttributes<HTMLInputElement>['inputMode'];
  /** Rejects text that isn't a value: the box goes back to the saved one. */
  parse?: (text: string) => boolean;
}) {
  const [draft, setDraft] = useState<string | null>(null);
  function commit() {
    if (draft === null) return;
    setDraft(null);
    if (draft !== value && (!parse || parse(draft))) onCommit(draft);
  }
  return (
    <Input
      type={type}
      inputMode={inputMode}
      aria-label={label}
      disabled={disabled}
      value={draft ?? value}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === 'Enter') e.currentTarget.blur();
        else if (e.key === 'Escape' && draft !== null) {
          e.stopPropagation();
          setDraft(null);
        }
      }}
    />
  );
}

const parseNumber = (text: string): number | null | undefined => {
  const s = text.replace(/[\s,]/g, '').replace('−', '-').replace(/^[^\d.+-]+/, '');
  if (s === '') return null;
  const n = Number(s);
  return Number.isFinite(n) ? n : undefined;
};

const MarkdownEditor = lazy(() => import('../grid/editors/MarkdownInput.tsx'));

/**
 * The right control for a field: a Select for single select and user fields, a
 * DateInput, a Checkbox, a number box, a Markdown editor for long text, a
 * RecordPicker for links. `onChange` gets a value ready for create() or
 * update(), once: on a pick, or when a text box loses focus or gets Enter.
 */
export function FieldInput({ field, value, onChange, titles, label, disabled }: {
  field: AppField | undefined;
  value: unknown;
  onChange: (value: unknown) => void;
  /** From list() or get(), to name linked records. */
  titles?: Record<string, string | null>;
  /** For screen readers; defaults to the field's name. */
  label?: string;
  disabled?: boolean;
}) {
  if (!field) return null;
  const name = label ?? field.name;
  const str = value === null || value === undefined ? '' : String(value);
  switch (field.type) {
    case 'singleSelect':
      return (
        <Select
          value={str || null}
          options={[{ value: '', label: 'None' }, ...choiceOptions(field)]}
          onChange={(v) => onChange(v || null)}
          label={name}
          placeholder="None"
          disabled={disabled}
        />
      );
    case 'user': {
      const options = userOptions();
      const current = str && !options.some((o) => typeof o !== 'string' && o.value === str) ? [{ value: str, label: findUser(str)?.name ?? 'Unknown person' }] : [];
      return <Select value={str || null} options={[{ value: '', label: 'Nobody' }, ...current, ...options]} onChange={(v) => onChange(v || null)} label={name} placeholder="Nobody" disabled={disabled} />;
    }
    case 'multiSelect': {
      const names = Array.isArray(value) ? value.map(String) : [];
      if (disabled) return <FieldValue field={field} value={names} />;
      return <MultiSelect value={names} options={choiceOptions(field)} onChange={onChange} label={name} />;
    }
    case 'date':
    case 'dateTime':
      // A date and time field's picker shows its clock, so it takes the field.
      return <WorkspaceDateInput field={asField(field)} value={str || null} onChange={onChange} label={name} />;
    case 'checkbox':
      return <Checkbox checked={value === true} onChange={onChange} disabled={disabled} />;
    case 'number':
    case 'currency':
      return (
        <DraftInput
          value={str}
          label={name}
          disabled={disabled}
          inputMode="decimal"
          parse={(t) => parseNumber(t) !== undefined}
          onCommit={(t) => onChange(parseNumber(t))}
        />
      );
    case 'longText':
      if (disabled) return <FieldValue field={field} value={value} />;
      return (
        <Suspense fallback={<TextArea value={str} readOnly aria-label={name} />}>
          <MarkdownEditor field={asField(field)} value={str} ctx={{ users: [], titles: {} }} onCommit={(v) => onChange(v)} />
        </Suspense>
      );
    case 'link': {
      const ids = (Array.isArray(value) ? value : value ? [value] : []).map(String);
      if (!granted(field.linkTableId) || disabled) return <FieldValue field={field} value={ids} titles={titles} />;
      return <RecordPicker table={field.linkTableId!} value={ids} single={field.single} titles={titles} label={name} onChange={onChange} />;
    }
    default: {
      const type = field.type === 'email' ? 'email' : field.type === 'phone' ? 'tel' : field.type === 'url' ? 'url' : 'text';
      return <DraftInput value={str} label={name} disabled={disabled} type={type} onCommit={(t) => onChange(t.trim() || null)} />;
    }
  }
}

interface Found {
  id: string;
  title: string | null;
}

/**
 * Picks records of a granted table for a link field: the chosen ones as chips,
 * and a button that searches the table. Each pick and removal calls `onChange`
 * with the new list of IDs, or null when it's empty.
 */
export function RecordPicker({ table, value, onChange, single = false, titles, label, disabled }: {
  /** The linked table's ID; the app must be granted it. */
  table: string;
  value: string[] | null;
  onChange: (ids: string[] | null) => void;
  /** One record at most: a pick replaces it. */
  single?: boolean;
  titles?: Record<string, string | null>;
  label: string;
  disabled?: boolean;
}) {
  const ids = value ?? [];
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const [known, setKnown] = useState<Record<string, string | null>>({});
  const title = (id: string) => (id in known ? known[id] : (titles?.[id] ?? null));
  const primary = session.tabula?.tables.find((t) => t.id === table)?.fields.find((f) => f.primary)?.id;

  // Names for chosen records the caller didn't pass titles for.
  const missing = ids.filter((id) => !(id in known) && !(titles && id in titles)).slice(0, 20).join(',');
  useEffect(() => {
    if (!missing || !primary) return;
    let live = true;
    const handle = session.tabula!.table(table);
    void Promise.all(missing.split(',').map((id) => handle.get(id).then(
      (r) => [id, titleOf((r as { record: { fields: Record<string, unknown> } }).record.fields[primary])] as const,
      () => [id, null] as const,
    ))).then((pairs) => live && setKnown((k) => ({ ...k, ...Object.fromEntries(pairs) })));
    return () => {
      live = false;
    };
  }, [missing, primary, table]);

  function pick(r: Found) {
    setKnown((k) => ({ ...k, [r.id]: r.title }));
    if (single) {
      setAnchor(null);
      onChange([r.id]);
    } else onChange([...ids, r.id]);
  }

  return (
    <div className="tb-ui-links">
      {ids.map((id) => (
        <LinkChip key={id} id={id} title={title(id)}>
          {!disabled && (
            <button type="button" className="tb-chip__remove" aria-label={`Remove ${title(id) ?? 'Untitled'}`} onClick={() => {
              const rest = ids.filter((x) => x !== id);
              onChange(rest.length ? rest : null);
            }}>
              <Icon name="close" size="xs" />
            </button>
          )}
        </LinkChip>
      ))}
      {!disabled && (
        <Button size="sm" variant="ghost" icon={single && ids.length ? undefined : 'plus'} aria-haspopup="dialog" aria-expanded={anchor !== null} onClick={(e) => setAnchor(anchor ? null : e.currentTarget)}>
          {single && ids.length ? 'Change' : ids.length ? 'Add' : `Choose`}
        </Button>
      )}
      {anchor && (
        <Popover anchor={anchor} label={label} className="tb-picker tb-picker--link" onClose={() => setAnchor(null)}>
          <RecordSearch table={table} primary={primary} exclude={ids} label={label} onPick={pick} />
        </Popover>
      )}
    </div>
  );
}

const titleOf = (v: unknown): string | null => (v === null || v === undefined || v === '' ? null : String(v));

function RecordSearch({ table, primary, exclude, label, onPick }: { table: string; primary?: string; exclude: string[]; label: string; onPick: (r: Found) => void }) {
  const id = useId();
  const [query, setQuery] = useState('');
  const [active, setActive] = useState(0);
  const searched = useDebounced(query.trim(), 200);
  const [found, setFound] = useState<{ for: string; records: Found[]; error?: string } | null>(null);

  useEffect(() => {
    let live = true;
    session.tabula!.table(table).list({ search: searched || undefined, limit: 20, ...(primary ? { fields: [primary] } : {}) }).then(
      (page) => {
        const records = (page as { records: { id: string; fields: Record<string, unknown> }[] }).records;
        if (live) setFound({ for: searched, records: records.map((r) => ({ id: r.id, title: primary ? titleOf(r.fields[primary]) : null })) });
      },
      (e: Error) => live && setFound({ for: searched, records: [], error: e.message }),
    );
    return () => {
      live = false;
    };
  }, [table, primary, searched]);

  const stale = !found || found.for !== query.trim();
  const shown = stale ? [] : found.records.filter((r) => !exclude.includes(r.id));
  const at = Math.min(active, shown.length - 1);

  return (
    <>
      <input
        className="tb-input tb-picker__search"
        placeholder="Find a record"
        aria-label={`Find a record for ${label}`}
        role="combobox"
        aria-expanded="true"
        aria-controls={`${id}-list`}
        aria-activedescendant={at >= 0 ? `${id}-${at}` : undefined}
        data-autofocus=""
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
          } else if (e.key === 'Enter') {
            e.preventDefault();
            if (!stale && at >= 0) onPick(shown[at]);
          }
        }}
      />
      <ul id={`${id}-list`} role="listbox" aria-label={label} className="tb-picker__list">
        {shown.map((r, i) => (
          <li
            key={r.id}
            id={`${id}-${i}`}
            role="option"
            aria-selected={i === at}
            className="tb-picker__option"
            onPointerDown={(e) => e.preventDefault()}
            onPointerMove={(e) => (e.movementX || e.movementY) && setActive(i)}
            onClick={() => onPick(r)}
          >
            <LinkChip id={r.id} title={r.title} />
          </li>
        ))}
        {stale && <li className="tb-picker__empty">Searching…</li>}
        {!stale && found.error && <li className="tb-picker__empty">{found.error}</li>}
        {!stale && !found.error && shown.length === 0 && <li className="tb-picker__empty">No records found</li>}
      </ul>
    </>
  );
}
