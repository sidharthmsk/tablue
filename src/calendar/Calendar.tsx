import { useEffect, useId, useRef, useState, type MouseEvent, type PointerEvent, type ReactNode } from 'react';
import { createPortal } from 'react-dom';
import type { CellValue, Field, TableSchema, User, View, ViewConfig, Where, Workspace } from '../../shared/types.ts';
import { fieldZone, formatTime, fromLocal, toLocal } from '../../shared/dateTime.ts';
import { CellContent } from '../grid/Cell.tsx';
import { countConditions } from '../grid/filterModel.ts';
import { formatDate, type CellContext } from '../grid/format.ts';
import { prefill } from '../grid/prefill.ts';
import { FilterPopover } from '../grid/toolbar/FilterPopover.tsx';
import { PanelButton, SearchBox, ToolButton, ToolbarMore } from '../grid/toolbar/Toolbar.tsx';
import { cardTitle } from '../kanban/KanbanCard.tsx';
import { navigate, withRecord } from '../router.ts';
import { currentList, useRecordList, type RecordList } from '../stores/records.ts';
import { updateViewConfig } from '../stores/tables.ts';
import { createRecords, updateRecords } from '../stores/writes.ts';
import { useStore } from '../stores/store.ts';
import { headerSlot } from '../table/headerSlot.ts';
import { useMedia } from '../ui/useMedia.ts';
import { startDrag } from '../ui/drag.ts';
import { useSideTray } from '../ui/sideTray.ts';
import { EmptyState } from '../ui/glyph/EmptyState.tsx';
import { VIEW_GLYPHS } from '../ui/glyph/bits.ts';
import { Icon } from '../ui/Icon.tsx';
import { Popover } from '../ui/Popover.tsx';
import { Select } from '../ui/Select.tsx';
import { Menu } from '../ui/Menu.tsx';
import { useDebounced } from '../ui/useDebounced.ts';
import { addDays, monthDays, monthOf, shiftMonth, today, type Month } from './month.ts';

/** The query endpoint's largest page. */
const PAGE = 500;
/** Pages a month loads at most: 2,000 records. */
const MAX_PAGES = 4;
/** Lines a day has for records; past that, the last becomes "n more". */
const PER_DAY = 3;
/** Records a day shows as a dot on a phone: one each, then "+N". */
const DOTS = 3;
/** Records the no-date panel loads at a time. */
const SIDE_PAGE = 50;
/** Where a record dropped on the no-date panel goes. */
const NO_DATE = 'none';

const monthName = new Intl.DateTimeFormat(undefined, { month: 'long', year: 'numeric', timeZone: 'UTC' });
/** "Nov 2026": a phone toolbar has room for the month, not for its whole name. */
const monthNameShort = new Intl.DateTimeFormat(undefined, { month: 'short', year: 'numeric', timeZone: 'UTC' });
const weekday = new Intl.DateTimeFormat(undefined, { weekday: 'short', timeZone: 'UTC' });
/** Mo Tu We: two letters fit a phone column and still tell Tue from Thu, Sat from Sun. */
const weekdayNarrow = new Intl.DateTimeFormat(undefined, { weekday: 'short', timeZone: 'UTC' });
const longDay = new Intl.DateTimeFormat(undefined, { weekday: 'long', day: 'numeric', month: 'long', timeZone: 'UTC' });
const date = (iso: string) => new Date(`${iso}T00:00:00Z`);

/** The tray's chip: whether it is open, and how to flip it. */
interface PanelToggle {
  open: boolean;
  onToggle: () => void;
}

/** A record being dragged to another day, or to NO_DATE. */
interface Drag {
  id: string;
  to: string | null;
}

const isDate = (f: Field) => f.type === 'date' || f.type === 'dateTime';

/** A month of records placed on days by a date field; a date and time goes on its day in the field's zone. */
export function Calendar({ schema, view, workspace, me, sheetOpen }: { schema: TableSchema; view: View; workspace: Workspace; me: User; sheetOpen: boolean }) {
  const tableId = schema.table.id;
  const { config } = view;
  const save = (patch: Partial<ViewConfig>) => updateViewConfig(tableId, view.id, patch);
  const [search, setSearch] = useState('');
  const searched = useDebounced(search.trim(), 200) || undefined;
  const [month, setMonth] = useState<Month>(() => monthOf(today()));
  const primary = schema.fields.find((f) => f.primary)!;
  const dateField = schema.fields.find((f) => f.id === config.dateField && isDate(f) && !f.broken) ?? null;

  const toolbar = (noDate: number | null, panel: PanelToggle | null) => (
    <CalendarToolbar
      fields={schema.fields}
      users={workspace.users}
      config={config}
      dateField={dateField}
      noDate={noDate}
      panel={panel}
      month={month}
      onMonth={setMonth}
      search={search}
      onSearch={setSearch}
      onChange={save}
    />
  );

  return dateField ? (
    <MonthGrid
      key={dateField.id}
      schema={schema}
      view={view}
      workspace={workspace}
      me={me}
      primary={primary}
      dateField={dateField}
      month={month}
      search={searched}
      sheetOpen={sheetOpen}
      toolbar={toolbar}
    />
  ) : (
    <>
      {toolbar(null, null)}
      <div className="tb-page">
        <EmptyState
          glyph={VIEW_GLYPHS.calendar}
          title={schema.fields.some((f) => isDate(f) && !f.broken)
            ? 'Pick a date field in the toolbar to place records on the calendar.'
            : 'Add a date field to this table to see its records on a calendar.'}
        />
      </div>
    </>
  );
}

function MonthGrid({ schema, view, workspace, me, primary, dateField, month, search, sheetOpen, toolbar }: {
  schema: TableSchema;
  view: View;
  workspace: Workspace;
  me: User;
  primary: Field;
  dateField: Field;
  month: Month;
  search: string | undefined;
  sheetOpen: boolean;
  /** The toolbar, given how many records have no date and how the tray is set. */
  toolbar: (noDate: number | null, panel: PanelToggle | null) => ReactNode;
}) {
  const tableId = schema.table.id;
  const days = monthDays(month);
  const first = days[0];
  const last = days[days.length - 1];
  const inRange: Where = { and: [{ [dateField.id]: { after: addDays(first, -1) } }, { [dateField.id]: { before: addDays(last, 1) } }] } as Where;
  const status = schema.fields.find((f) => f.type === 'singleSelect' && !f.broken && view.config.cardFields.includes(f.id))
    ?? schema.fields.find((f) => f.type === 'singleSelect' && !f.broken)
    ?? null;
  const filter = view.config.filter;
  const where: Where = filter ? { and: [filter, inRange] } : inRange;
  const { list, cache, state } = useRecordList(
    tableId,
    { where, search, sort: [{ field: dateField.id, dir: 'asc' }], fields: [primary.id, dateField.id, ...(status ? [status.id] : [])] },
    PAGE,
  );
  const ctx: CellContext = { users: workspace.users, titles: cache.titles };
  // Records without a date, for the side panel; loaded even while it's closed for their count.
  const empty = { [dateField.id]: { empty: true } } as Where;
  const side = useRecordList(
    tableId,
    { where: filter ? { and: [filter, empty] } : empty, search, sort: [], fields: [primary.id, dateField.id] },
    SIDE_PAGE,
  );
  const [sidePages, setSidePages] = useState(1);
  // Records without a date ride in a tray: it takes room only when it has records and the month still fits beside it.
  const tray = useSideTray({ wanted: view.config.unassigned, count: side.state.total, columns: 7, columnWidth: 110, gap: 1, openAt: 968, dockAt: 788 });
  const panel = tray.mode !== 'closed';
  const [drag, setDragState] = useState<Drag | null>(null);
  const dragRef = useRef<Drag | null>(null);
  const setDrag = (d: Drag | null) => {
    dragRef.current = d;
    setDragState(d);
  };
  const [overflow, setOverflow] = useState<{ day: string; anchor: HTMLElement } | null>(null);
  // A record's or a day's right-click menu.
  const [menu, setMenu] = useState<{ kind: 'event'; id: string; from: RecordList; anchor: HTMLElement } | { kind: 'day'; day: string; anchor: HTMLElement } | null>(null);
  const grid = useRef<HTMLDivElement>(null);
  const sideRef = useRef<HTMLElement>(null);
  // The tray itself, so a press anywhere else can close it.
  const panelEl = useRef<HTMLElement>(null);
  // An event moved with the keyboard, to focus where it lands.
  const pendingFocus = useRef<string | null>(null);
  // A phone stacks the month as a compact grid of dots; every width six weeks fit the viewport.
  const compact = useMedia('(max-width: 640px)');
  const now = today();

  // A busy month loads past the first page, up to MAX_PAGES.
  const pages = state.total === null ? 1 : Math.min(MAX_PAGES, Math.max(1, Math.ceil(state.total / PAGE)));
  useEffect(() => {
    void list.ensure(Array.from({ length: pages }, (_, i) => i));
  }, [list, pages]);

  useEffect(() => {
    void side.list.ensure(Array.from({ length: sidePages }, (_, i) => i));
  }, [side.list, sidePages]);

  useEffect(() => () => {
    if (currentList.get() === list || currentList.get() === side.list) currentList.set(null);
  }, [list, side.list]);

  // A date and time field places records on their day in its zone; a date field on its date.
  const zone = dateField.type === 'dateTime' ? fieldZone(dateField) : null;
  /** The day a value falls on, as "YYYY-MM-DD". */
  const dayOf = (value: CellValue | undefined): string | null => {
    if (typeof value !== 'string') return null;
    return zone ? (toLocal(value, zone)?.date ?? null) : value;
  };
  /** `day` as the field's value, keeping the time `was` had, or 9 am for a new one. */
  const onDay = (day: string, was?: CellValue): string | null => {
    if (!zone) return day;
    const time = (typeof was === 'string' && toLocal(was, zone)?.time) || '09:00';
    return fromLocal(day, time, zone);
  };

  // An event moved with Alt+arrows: put focus back on it where it landed.
  useEffect(() => {
    const id = pendingFocus.current;
    if (!id) return;
    pendingFocus.current = null;
    grid.current?.querySelector<HTMLElement>(`[data-event="${id}"]`)?.focus();
  });

  // A press anywhere but the open tray puts it away, and so does Esc; its own popovers and
  // dialogs are part of it. The board's tray does the same.
  useEffect(() => {
    if (!panel) return;
    function onPointerDown(e: globalThis.PointerEvent) {
      const target = e.target instanceof Element ? e.target : null;
      if (!target || panelEl.current?.contains(target)) return;
      // The toggle closes it with its own click; closing here too would reopen it on that click.
      if (target.closest('.tb-popover, dialog[open], [data-panel-toggle]')) return;
      tray.close();
    }
    function onKeyDown(e: globalThis.KeyboardEvent) {
      if (e.key !== 'Escape' || e.defaultPrevented || document.querySelector('.tb-popover, dialog[open]')) return;
      if ((e.target as HTMLElement).closest?.('input, textarea, select')) return;
      tray.close();
    }
    document.addEventListener('pointerdown', onPointerDown, true);
    document.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('pointerdown', onPointerDown, true);
      document.removeEventListener('keydown', onKeyDown);
    };
  }, [panel]);

  const byDay = new Map<string, string[]>();
  for (const id of list.loadedIds()) {
    const value = dayOf(cache.get(id)?.fields[dateField.id]);
    if (value === null) continue;
    const day = drag?.id === id && drag.to ? drag.to : value;
    byDay.set(day, [...(byDay.get(day) ?? []), id]);
  }
  // A dragged record shows on its target day, so move it there if it came from elsewhere.
  if (drag?.to && drag.to !== NO_DATE) {
    for (const [day, ids] of byDay) if (day !== drag.to && ids.includes(drag.id)) byDay.set(day, ids.filter((x) => x !== drag.id));
    const ids = byDay.get(drag.to) ?? [];
    if (!ids.includes(drag.id)) byDay.set(drag.to, [...ids, drag.id]);
  }
  const sideIds = side.list.loadedIds();

  function open(id: string, from: RecordList = list) {
    currentList.set(from);
    navigate(withRecord(id));
  }

  async function newRecord(day: string | null) {
    const values: Record<string, CellValue> = { ...prefill(view.config.filter, schema.fields, me.id), [dateField.id]: day && onDay(day) };
    const into = day ? list : side.list;
    const created = await createRecords(tableId, [{ fields: values }], {}, { list: into });
    const id = created?.[0]?.id;
    if (id) open(id, into);
  }

  function dayAt(x: number, y: number): string | null {
    const inside = (el: HTMLElement) => {
      const r = el.getBoundingClientRect();
      return x >= r.left && x < r.right && y >= r.top && y < r.bottom;
    };
    if (sideRef.current && inside(sideRef.current)) return NO_DATE;
    for (const el of grid.current?.querySelectorAll<HTMLElement>('[data-day]') ?? []) {
      if (inside(el)) return el.dataset.day!;
    }
    return null;
  }

  function eventPointerDown(e: PointerEvent<HTMLButtonElement>, id: string) {
    if (dragRef.current) return;
    startDrag(e.nativeEvent, e.currentTarget, {
      onStart: () => setDrag({ id, to: null }),
      onMove: (x, y) => {
        const to = dayAt(x, y);
        if (dragRef.current && to !== dragRef.current.to) setDrag({ id, to });
      },
      onDrop: () => {
        const d = dragRef.current;
        setDrag(null);
        const was = cache.get(id)?.fields[dateField.id] ?? null;
        const from = dayOf(was);
        const to = d?.to === NO_DATE ? null : (d?.to ?? undefined);
        if (to === undefined || to === from) return;
        void updateRecords(tableId, [{ id, fields: { [dateField.id]: to && onDay(to, was) } }]).then(() => {
          if (to === null) void side.list.refresh();
        });
      },
      onCancel: () => setDrag(null),
      scrollers: () => [grid.current, sideRef.current?.querySelector<HTMLElement>('.tb-kanban__cards')].filter((el): el is HTMLElement => !!el),
    });
  }

  /** The colour of a record's status choice: its chip's left bar on a desktop, its dot on a phone. */
  const dotColor = (id: string): string => {
    const value = status ? cache.get(id)?.fields[status.id] : null;
    return status?.options.choices?.find((c) => c.name === value)?.color ?? 'gray';
  };

  const eventButton = (id: string, from: RecordList = list) => {
    const label = cardTitle(primary, cache.get(id), ctx);
    const raw = cache.get(id)?.fields[dateField.id];
    const day = dayOf(raw);
    const time = zone && typeof raw === 'string' ? formatTime(raw, zone) : null;
    // A finger or mouse can drag it to another day; Alt with an arrow does the same from the keyboard.
    const moveBy = (delta: number) => {
      if (day === null) return; // a no-date record has no day to move from
      pendingFocus.current = id;
      void updateRecords(tableId, [{ id, fields: { [dateField.id]: onDay(addDays(day, delta), raw) } }]);
    };
    return (
      <button
        key={id}
        type="button"
        className={`tb-cal__event tb-cal__event--${dotColor(id)}${drag?.id === id ? ' tb-cal__event--dragging' : ''}`}
        data-event={id}
        title={day !== null ? `${label} · Alt+Arrow moves it a day` : label}
        onClick={() => {
          setOverflow(null);
          open(id, from);
        }}
        onPointerDown={(e) => eventPointerDown(e, id)}
        onKeyDown={(e) => {
          if (!e.altKey) return;
          const delta = e.key === 'ArrowLeft' ? -1 : e.key === 'ArrowRight' ? 1 : e.key === 'ArrowUp' ? -7 : e.key === 'ArrowDown' ? 7 : 0;
          if (delta === 0) return;
          e.preventDefault();
          moveBy(delta);
        }}
        onContextMenu={(e) => {
          e.preventDefault();
          e.stopPropagation();
          setMenu({ kind: 'event', id, from, anchor: e.currentTarget });
        }}
      >
        {time && <span className="tb-cal__time">{time}</span>}
        {label}
      </button>
    );
  };

  // The month the grid shows, in date order, for the agenda under it on a phone.
  const agenda = days
    .filter((day) => monthOf(day).month === month.month)
    .flatMap((day) => (byDay.get(day) ?? []).map((id) => ({ day, id })));

  return (
    <>
      {toolbar(side.state.total, { open: tray.open, onToggle: tray.toggle })}
      {(state.warning ?? side.state.warning) && <div className="tb-grid__warning" role="status">{state.warning ?? side.state.warning}</div>}
      <div ref={tray.ref} className={['tb-side-wrap', tray.mode === 'overlay' && 'tb-side-wrap--overlay', sheetOpen && 'tb-side-wrap--sheet'].filter(Boolean).join(' ')}>
        <div className="tb-cal">
          {state.error && (
            <div className="tb-kanban__note">
              <span>{state.error.message}</span>
              <button type="button" className="tb-btn tb-btn--sm" onClick={() => list.retry()}>Try again</button>
            </div>
          )}
          {state.total !== null && state.total > PAGE * MAX_PAGES && (
            <p className="tb-muted">This month has {state.total.toLocaleString()} records; the first {(PAGE * MAX_PAGES).toLocaleString()} show. Filter the view to see the rest.</p>
          )}
          <div className="tb-cal__weekdays" aria-hidden="true">
            {days.slice(0, 7).map((d) => (
              <div key={d}>
                <span className="tb-cal__wd-long">{weekday.format(date(d))}</span>
                <span className="tb-cal__wd-short">{weekdayNarrow.format(date(d)).slice(0, 2)}</span>
              </div>
            ))}
          </div>
          <div ref={grid} className="tb-cal__grid" style={{ gridTemplateRows: `repeat(${days.length / 7}, ${compact ? 'auto' : 'minmax(0, 1fr)'})` }}>
            {days.map((day) => {
              const ids = byDay.get(day) ?? [];
              const outside = monthOf(day).month !== month.month;
              const cls = ['tb-cal__day', outside && 'tb-cal__day--outside', day === now && 'tb-cal__day--today', drag?.to === day && 'tb-cal__day--target']
                .filter(Boolean)
                .join(' ');
              const shown = ids.length > PER_DAY ? ids.slice(0, PER_DAY - 1) : ids;
              return (
                <section
                  key={day}
                  className={cls}
                  data-day={day}
                  aria-label={`${longDay.format(date(day))}, ${ids.length} ${ids.length === 1 ? 'record' : 'records'}`}
                  onContextMenu={(e) => {
                    e.preventDefault();
                    setMenu({ kind: 'day', day, anchor: e.currentTarget });
                  }}
                >
                  <header className="tb-cal__head">
                    <span className="tb-cal__num">{date(day).getUTCDate()}</span>
                    <button type="button" className="tb-icon-btn tb-cal__add" aria-label={`New record on ${longDay.format(date(day))}`} onClick={() => void newRecord(day)}>
                      <Icon name="plus" size="xs" />
                    </button>
                  </header>
                  {shown.map((id) => eventButton(id))}
                  {shown.length < ids.length && (
                    <button type="button" className="tb-cal__more" aria-expanded={overflow?.day === day} onClick={(e) => setOverflow({ day, anchor: e.currentTarget })}>
                      {ids.length - shown.length} more
                    </button>
                  )}
                  {/* Phones: a 44 px column carries dots, not text. Same records, same click. */}
                  <div className="tb-cal__dots" aria-hidden="true">
                    {ids.slice(0, DOTS).map((id) => <span key={id} className={`tb-cal__dot tb-cal__dot--${dotColor(id)}`} />)}
                    {ids.length > DOTS && <span className="tb-cal__dot-more">+{ids.length - DOTS}</span>}
                  </div>
                </section>
              );
            })}
          </div>
          {/* The same month as a list: what the dots stand for, one row per record. Phones only. */}
          {compact && (
            <ul className="tb-cal__agenda" aria-label={`${monthName.format(new Date(Date.UTC(month.year, month.month, 1)))} records`}>
              {agenda.length === 0 ? (
                <li className="tb-cal__agenda-empty">No records this month</li>
              ) : (
                agenda.map(({ day, id }) => (
                  <li key={id}>
                    <button type="button" className="tb-cal__agenda-row" onClick={() => open(id)}>
                      <span className="tb-cal__agenda-date">{formatDate(day)}</span>
                      <span className="tb-cal__agenda-name">{cardTitle(primary, cache.get(id), ctx)}</span>
                      {status && <CellContent field={status} value={cache.get(id)?.fields[status.id]} ctx={ctx} />}
                    </button>
                  </li>
                ))
              )}
            </ul>
          )}
          {overflow && (
            <Popover anchor={overflow.anchor} label={longDay.format(date(overflow.day))} onClose={() => setOverflow(null)}>
              <div className="tb-stack tb-popover__body tb-cal__overflow">
                <p className="tb-field__label">{longDay.format(date(overflow.day))}</p>
                {(byDay.get(overflow.day) ?? []).map((id) => eventButton(id))}
              </div>
            </Popover>
          )}
          {menu && (
            <Menu
              anchor={menu.anchor}
              label={menu.kind === 'event' ? 'Record actions' : 'Day actions'}
              onClose={() => setMenu(null)}
              items={menu.kind === 'event'
                ? [{ label: 'Open record', onSelect: () => open(menu.id, menu.from) }]
                : [{ label: 'New record', onSelect: () => void newRecord(menu.day) }]}
            />
          )}
        </div>
        {panel && (
          <aside ref={(el) => { sideRef.current = el; panelEl.current = el; }} className={drag?.to === NO_DATE ? 'tb-side tb-side--target' : 'tb-side'} aria-label={`No ${dateField.name}`}>
            <button type="button" className="tb-icon-btn tb-side__close" aria-label="Close panel" onClick={tray.close}>
              <Icon name="close" size="sm" />
            </button>
            <section className="tb-kanban__col">
              <header className="tb-kanban__head">
                <span className="tb-tag tb-color-gray">No {dateField.name}</span>
                <span className="tb-kanban__count">{side.state.total?.toLocaleString() ?? ''}</span>
              </header>
              <div className="tb-kanban__cards tb-cal-side__events">
                {sideIds.map((id) => eventButton(id, side.list))}
                {side.state.error ? (
                  <div className="tb-kanban__note">
                    <span>{side.state.error.message}</span>
                    <button type="button" className="tb-btn tb-btn--sm" onClick={() => side.list.retry()}>Try again</button>
                  </div>
                ) : side.state.total !== null && sideIds.length < side.state.total ? (
                  <button type="button" className="tb-btn tb-btn--sm tb-btn--ghost" onClick={() => setSidePages((n) => n + 1)}>Load more</button>
                ) : sideIds.length === 0 && side.state.total !== null ? (
                  <p className="tb-muted tb-cal-side__hint">Every record has a date. Drag one here to clear it.</p>
                ) : null}
              </div>
              <div className="tb-kanban__foot">
                <button type="button" className="tb-btn tb-btn--sm tb-btn--ghost tb-kanban__new" onClick={() => void newRecord(null)}>
                  <Icon name="plus" size="sm" />
                  New
                </button>
              </div>
            </section>
          </aside>
        )}
      </div>
    </>
  );
}

function CalendarToolbar({ fields, users, config, dateField, noDate, panel, month, onMonth, search, onSearch, onChange }: {
  fields: Field[];
  users: User[];
  config: ViewConfig;
  dateField: Field | null;
  /** Records without a date, or null while unknown. */
  noDate: number | null;
  /** The tray's chip, when there is a date field to leave unset. */
  panel: PanelToggle | null;
  month: Month;
  onMonth: (month: Month) => void;
  search: string;
  onSearch: (search: string) => void;
  onChange: (patch: Partial<ViewConfig>) => void;
}) {
  const id = useId();
  const [open, setOpen] = useState<{ kind: 'filter' | 'date'; anchor: HTMLElement } | null>(null);
  const toggle = (kind: 'filter' | 'date') => (e: MouseEvent<HTMLButtonElement>) => setOpen(open?.kind === kind ? null : { kind, anchor: e.currentTarget });
  const close = () => setOpen(null);
  const dates = fields.filter((f) => isDate(f) && !f.broken);
  // A narrow month bar is "‹ Nov 2026 ›": Today, and the date field, live in the toolbar's menu.
  const narrowBar = useMedia('(max-width: 900px)');
  const compact = useMedia('(max-width: 640px)');
  const slots = useStore(headerSlot);
  const title = (narrowBar ? monthNameShort : monthName).format(new Date(Date.UTC(month.year, month.month, 1)));
  // The tray's chip reads better in the page header than at the end of a toolbar it can be cut from.
  const chip = dateField && panel ? <PanelButton label={`No ${dateField.name}`} count={noDate} open={panel.open} onToggle={panel.onToggle} /> : null;

  return (
    <div className="tb-toolbar">
      <div className="tb-row tb-cal__nav">
        <button type="button" className="tb-btn tb-btn--sm tb-cal__today" onClick={() => onMonth(monthOf(today()))}>Today</button>
        <button type="button" className="tb-icon-btn" aria-label="Previous month" onClick={() => onMonth(shiftMonth(month, -1))}>
          <Icon name="chevronRight" size="sm" />
        </button>
        <h2 className="tb-cal__title" aria-live="polite">{title}</h2>
        <button type="button" className="tb-icon-btn" aria-label="Next month" onClick={() => onMonth(shiftMonth(month, 1))}>
          <Icon name="chevronRight" size="sm" />
        </button>
      </div>
      <ToolButton icon="filter" label="Filter" accent detail={countConditions(config.filter) || null} open={open?.kind === 'filter'} onClick={toggle('filter')} />
      <ToolButton icon="calendar" label="Date field" detail={dateField?.name ?? null} open={open?.kind === 'date'} spare onClick={toggle('date')} />
      <SearchBox search={search} onSearch={onSearch} />
      <ToolbarMore
        label="More calendar controls"
        items={[
          ...(narrowBar ? [{ label: 'Today', onSelect: () => onMonth(monthOf(today())) }] : []),
          { label: dateField ? `Date field · ${dateField.name}` : 'Date field', onSelect: (anchor) => setOpen({ kind: 'date', anchor }) },
        ]}
      />
      {chip && (slots ? createPortal(chip, slots) : chip)}

      {open?.kind === 'filter' && (
        <FilterPopover anchor={open.anchor} fields={fields} users={users} filter={config.filter} onChange={(filter) => onChange({ filter })} onClose={close} />
      )}
      {open?.kind === 'date' && (
        <Popover anchor={open.anchor} label="Date field" onClose={close}>
          <div className="tb-stack tb-popover__body">
            {dates.length === 0 ? (
              <p className="tb-muted">Add a date field to place records on the calendar.</p>
            ) : (
              <div className="tb-field">
                <label className="tb-field__label" htmlFor={id}>Place records by</label>
                <Select
                  id={id}
                  label="Place records by"
                  value={dateField?.id ?? ''}
                  options={[{ value: '', label: 'None' }, ...dates.map((f) => ({ value: f.id, label: f.name }))]}
                  onChange={(v) => onChange({ dateField: v || null })}
                />
              </div>
            )}
          </div>
        </Popover>
      )}
    </div>
  );
}
