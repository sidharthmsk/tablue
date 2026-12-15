declare module '@tabula/ui' {
  import type { ButtonHTMLAttributes, InputHTMLAttributes, JSX, ReactNode, TextareaHTMLAttributes } from 'react';
  import type { AppField, AppMember, RecordId, Titles } from 'tablue';

  export type IconName =
    | 'plus' | 'check' | 'close' | 'more' | 'trash' | 'pencil' | 'search' | 'filter' | 'sort' | 'calendar'
    | 'inbox' | 'star' | 'warning' | 'download' | 'copy' | 'expand' | 'settings' | 'users' | 'home'
    | 'table' | 'kanban' | 'gallery' | 'list' | 'notes' | 'form' | 'bolt' | 'lock' | 'eye' | 'layers'
    | 'chevron' | 'chevronLeft' | 'chevronRight' | 'globe' | 'record';
  export type TagColor = 'gray' | 'blue' | 'green' | 'orange' | 'purple' | 'red' | 'yellow';
  /** A spacing step: 1 = 4px, 2 = 8, 3 = 12, 4 = 16, 5 = 20, 6 = 24, 7 = 32, 8 = 40. */
  export type Gap = 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8;
  /** A string, or `{ value, label?, color? }`; `color` shows the option as a tag. */
  export type Option = string | { value: string; label?: string; color?: TagColor | string; icon?: IconName };
  export interface MenuItem { label: string; onSelect: () => void; icon?: IconName; danger?: boolean; disabled?: boolean; divider?: boolean }
  export interface Column<T> {
    /** A field ID or any unique key. */
    key: string;
    header: ReactNode;
    /** The cell; defaults to `row[key]` as text. */
    render?: (row: T) => ReactNode;
    align?: 'left' | 'right';
    width?: number | string;
    /** The header sorts by this column, through the Table's `onSort`. */
    sortable?: boolean;
  }
  export interface TableSort { key: string; dir: 'asc' | 'desc' }

  // Layout
  /** The whole app: a centred column with a title row. Wrap everything in one. */
  export function Page(p: { title?: ReactNode; subtitle?: ReactNode; actions?: ReactNode; width?: 'narrow' | 'normal' | 'wide' | 'full'; children?: ReactNode }): JSX.Element;
  export function Section(p: { title?: ReactNode; actions?: ReactNode; children?: ReactNode }): JSX.Element;
  /** A bordered box. `padded={false}` for a Table or List inside. With `onClick` it's a button. */
  export function Card(p: { title?: ReactNode; actions?: ReactNode; padded?: boolean; onClick?: () => void; children?: ReactNode }): JSX.Element;
  export function Stack(p: { gap?: Gap; children?: ReactNode }): JSX.Element;
  export function Row(p: { gap?: Gap; align?: 'start' | 'center' | 'end' | 'stretch' | 'baseline'; justify?: 'start' | 'center' | 'end' | 'between'; wrap?: boolean; children?: ReactNode }): JSX.Element;
  /** Pushes what follows it in a Row or Toolbar to the end. */
  export function Spacer(): JSX.Element;
  /** Equal columns at least `min` px wide (default 240), as many as fit. */
  export function Grid(p: { min?: number; gap?: Gap; children?: ReactNode }): JSX.Element;
  /** The row above a list: search, filters, a Spacer, then actions. */
  export function Toolbar(p: { children?: ReactNode }): JSX.Element;
  export function EmptyState(p: { icon?: IconName; title: ReactNode; children?: ReactNode; action?: ReactNode }): JSX.Element;
  export function Loading(p: { label?: string }): JSX.Element;
  export function Stat(p: { label: ReactNode; value: ReactNode; hint?: ReactNode }): JSX.Element;
  /** A small count or status beside a title or tab. */
  export function Badge(p: { tone?: 'default' | 'accent' | 'danger'; children?: ReactNode }): JSX.Element;
  /** How far along something is, 0 to `max` (default 100). */
  export function ProgressBar(p: { value: number; max?: number; label: string; color?: TagColor }): JSX.Element;

  // Controls
  export function Button(p: { variant?: 'default' | 'primary' | 'ghost' | 'danger'; size?: 'sm' | 'md'; icon?: IconName } & ButtonHTMLAttributes<HTMLButtonElement>): JSX.Element;
  export function IconButton(p: { icon: IconName; label: string } & ButtonHTMLAttributes<HTMLButtonElement>): JSX.Element;
  export function Input(p: InputHTMLAttributes<HTMLInputElement>): JSX.Element;
  export function SearchInput(p: { value: string; onChange: (value: string) => void } & Omit<InputHTMLAttributes<HTMLInputElement>, 'value' | 'onChange'>): JSX.Element;
  export function TextArea(p: TextareaHTMLAttributes<HTMLTextAreaElement>): JSX.Element;
  /** A label above one control, with a hint or error under it. */
  export function Field(p: { label: ReactNode; hint?: ReactNode; error?: ReactNode; children: ReactNode }): JSX.Element;
  /** A dropdown. Use it instead of <select>. `null` shows the placeholder. */
  export function Select(p: { value: string | null; options: Option[]; onChange: (value: string) => void; label: string; placeholder?: string; disabled?: boolean }): JSX.Element;
  /** A single select field's choices as Select options, in their colors. Also a multiple select's, for MultiSelect. */
  export function choiceOptions(field: AppField | undefined): Option[];
  /**
   * Several of a field's options at once, as chips with a list to tick. `value` is an array of option names;
   * null and [] are none. Each tick and removal calls `onChange` with the new list, or null when the last goes.
   */
  export function MultiSelect(p: { value: string[] | null; options: Option[]; onChange: (value: string[] | null) => void; label: string; disabled?: boolean }): JSX.Element;
  /** A date control with Tablue's calendar. Use it instead of <input type="date">. Values are "YYYY-MM-DD". */
  export function DateInput(p: { value: string | null; onChange: (value: string | null) => void; label: string; placeholder?: string }): JSX.Element;
  export function Checkbox(p: { checked: boolean; onChange: (checked: boolean) => void; label?: ReactNode; disabled?: boolean }): JSX.Element;
  /** A few exclusive choices side by side: tabs and quick filters. */
  export function Segmented(p: { value: string; options: Option[]; onChange: (value: string) => void; label: string }): JSX.Element;
  export function Tag(p: { color?: TagColor | string; children?: ReactNode }): JSX.Element;
  /** A button that opens a menu of actions; an icon button without children. */
  export function MenuButton(p: { label: string; items: MenuItem[]; icon?: IconName; variant?: 'default' | 'primary' | 'ghost' | 'danger'; children?: ReactNode }): JSX.Element;
  /** A modal. Esc and the backdrop call onClose. Buttons go in `actions`, primary last. */
  export function Dialog(p: { open: boolean; title: ReactNode; onClose: () => void; actions?: ReactNode; width?: 'normal' | 'wide'; children?: ReactNode }): JSX.Element | null;
  export function Icon(p: { name: IconName; size?: number }): JSX.Element;
  /** A person's initials in their color: a user ID or one of `tabula.users`. */
  export function Avatar(p: { user: string | AppMember | null | undefined; size?: 'sm' | 'lg' }): JSX.Element;
  /** The workspace's current members as Select options. */
  export function userOptions(): Option[];

  // Feedback
  /** A short message at the bottom of the screen. */
  export function toast(text: string): void;
  /** Asks before something that can't be undone; true for the confirm button. Use it instead of window.confirm. */
  export function confirm(p: { title: string; message?: ReactNode; confirmLabel?: string; cancelLabel?: string; danger?: boolean }): Promise<boolean>;

  // Data
  /** With `onSort`, sortable headers report the sort; order the rows yourself or pass it to list(). */
  export function Table<T>(p: { rows: T[]; columns: Column<T>[]; rowKey: (row: T) => string; onRowClick?: (row: T) => void; empty?: ReactNode; sort?: TableSort | null; onSort?: (sort: TableSort) => void }): JSX.Element;
  export function List(p: { children?: ReactNode }): JSX.Element;
  export function ListItem(p: { title: ReactNode; subtitle?: ReactNode; leading?: ReactNode; trailing?: ReactNode; onClick?: () => void }): JSX.Element;
  /**
   * A record's value as Tablue shows it, for every field type: selects as colored tags (a multiple select as
   * one tag per option), dates as "15 Nov 2026", money with its currency, people with avatars, links by title
   * (opening the record), email/phone/url as links, long text as a two-line preview.
   */
  export function FieldValue(p: { field: AppField | undefined; value: unknown; titles?: Titles }): JSX.Element;
  /**
   * The right control for a field: Select for single select and user, MultiSelect for multiple select,
   * DateInput, Checkbox, a number box, a Markdown editor for long text, RecordPicker for links. `onChange` gets
   * a value ready for create() or update(), once: on a pick, or when a text box loses focus or gets Enter. Use it
   * in record forms.
   */
  export function FieldInput(p: { field: AppField | undefined; value: unknown; onChange: (value: unknown) => void; titles?: Titles; label?: string; disabled?: boolean }): JSX.Element | null;
  /** Picks records of a granted table: chips plus a search. Each change reports the new IDs, or null when empty. */
  export function RecordPicker(p: { table: string; value: RecordId[] | null; onChange: (ids: RecordId[] | null) => void; single?: boolean; titles?: Titles; label: string; disabled?: boolean }): JSX.Element;
  /** Long text as one line of plain text, Markdown marks dropped. */
  export function markdownText(markdown: string): string;
}
