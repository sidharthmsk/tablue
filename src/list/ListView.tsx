import { useEffect, useId, useRef, useState, type CSSProperties, type KeyboardEvent, type MouseEvent, type PointerEvent } from 'react';
import type { CellValue, Field, TableSchema, User, View, ViewConfig, Workspace } from '../../shared/types.ts';
import { canEdit } from '../grid/editors/CellEditor.tsx';
import { chipsOf, chipText, removeChip } from '../grid/chips.ts';
import { countConditions } from '../grid/filterModel.ts';
import { sameValue, type CellContext } from '../grid/format.ts';
import { prefill } from '../grid/prefill.ts';
import { FilterPopover } from '../grid/toolbar/FilterPopover.tsx';
import { SearchBox, ToolButton, ToolbarMore } from '../grid/toolbar/Toolbar.tsx';
import { SortPopover } from '../grid/toolbar/SortPopover.tsx';
import { columnSpecs, useColumnLists } from '../kanban/columns.ts';
import { indexAt, placementAt } from '../kanban/drop.ts';
import type { ColumnSpec } from '../kanban/KanbanColumn.tsx';
import { navigate, withRecord } from '../router.ts';
import { entry } from '../stores/history.ts';
import { currentList, recordCache, type RecordList } from '../stores/records.ts';
import { updateViewConfig } from '../stores/tables.ts';
import { createRecords, deleteRecords, moveRecord, updateRecords } from '../stores/writes.ts';
import { CardFieldsPopover, countCardFields } from '../ui/CardFieldsPopover.tsx';
import { ConfirmDialog } from '../ui/Dialog.tsx';
import { startDrag } from '../ui/drag.ts';
import { FIELD_ICONS, Icon } from '../ui/Icon.tsx';
import { Menu } from '../ui/Menu.tsx';
import { Popover } from '../ui/Popover.tsx';
import { Select } from '../ui/Select.tsx';
import { useDebounced } from '../ui/useDebounced.ts';
import { useMedia } from '../ui/useMedia.ts';
import { BulkBar } from './BulkBar.tsx';
import { ListSection, type SelectMods } from './ListSection.tsx';
import { firstNumericField, orderSections } from './listModel.ts';

/** Field columns a narrow list keeps beside the name; the rest fold into "+N". */
const KEEP_FIELDS = 3;

/** A row being dragged: the section it's over and its place there, counted without it. */
interface Drag {
  id: string;
  from: string;
  to: string;
  index: number;
}

/** Records as rows: the title and a few fields, in sections by a single select. */
export function ListView({ schema, view, workspace, me, sheetOpen }: { schema: TableSchema; view: View; workspace: Workspace; me: User; sheetOpen: boolean }) {
  const tableId = schema.table.id;
  const { config } = view;
  const save = (patch: Partial<ViewConfig>) => updateViewConfig(tableId, view.id, patch);
  const [search, setSearch] = useState('');
  const searched = useDebounced(search.trim(), 200) || undefined;
  const primary = schema.fields.find((f) => f.primary)!;
  const stack = schema.fields.find((f) => f.id === config.stack && f.type === 'singleSelect' && !f.broken) ?? null;
  const rowFields = config.cardFields
    .map((id) => schema.fields.find((f) => f.id === id))
    // The section says the single select, so it is not also a value column.
    .filter((f): f is Field => !!f && !f.broken && !f.primary && f.id !== stack?.id);
  const where = config.filter ?? undefined;
  const fields = [...new Set([primary.id, ...rowFields.map((f) => f.id), ...(stack ? [stack.id] : [])])];
  // Sections keep their choices in order, with records that have no choice first.
  const specs: ColumnSpec[] = stack
    ? orderSections(columnSpecs(stack, [], where, searched, fields, config.sort))
    : [{ key: 'all', choice: null, label: 'All records', scope: { where, search: searched, sort: config.sort, fields }, column: null }];
  const lists = useColumnLists(tableId, specs);
  const warning = [...lists.values()].map((list) => list.store.get().warning).find(Boolean) ?? null;
  const cache = recordCache(tableId);
  const ctx: CellContext = { users: workspace.users, titles: cache.titles };

  const [pages, setPages] = useState<Record<string, number>>({});
  const [drag, setDragState] = useState<Drag | null>(null);
  const dragRef = useRef<Drag | null>(null);
  const setDrag = (d: Drag | null) => {
    dragRef.current = d;
    setDragState(d);
  };
  const body = useRef<HTMLDivElement>(null);
  // A row to focus after the next render: one moved with the keyboard.
  const pendingFocus = useRef<string | null>(null);
  const [editing, setEditing] = useState<{ id: string; field: string } | null>(null);
  const [collapsed, setCollapsed] = useState<ReadonlySet<string>>(new Set());
  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set());
  const selectAnchor = useRef<string | null>(null);
  const [confirmDelete, setConfirmDelete] = useState(false);
  // The record menu from a right-clicked row; the section key tells the sheet which list to step through.
  const [rowMenu, setRowMenu] = useState<{ key: string; id: string; anchor: HTMLElement } | null>(null);
  const selecting = selected.size > 0;
  // A list shows fewer value columns as the pane narrows, rather than cutting the last one off:
  // five columns need ~892px, which the pane only reaches at 1280 and up.
  const narrow = useMedia('(max-width: 1279px)');
  // Between 768 and 999 the sidebar leaves too little for a third value column: keep two.
  const tight = useMedia('(min-width: 768px) and (max-width: 999px)');
  const phone = useMedia('(max-width: 767px)');
  // An open record sheet takes a responsive amount of the pane, so the list folds to two.
  const keep = sheetOpen ? 2 : tight ? 2 : KEEP_FIELDS;
  const shownFields = narrow || sheetOpen ? rowFields.slice(0, keep) : rowFields;
  // One template for the column names and every row, so a row's values sit under their heading:
  // the handle and select box lead, then the name, then one column per value.
  const colWidth = (type: string) =>
    type === 'user' ? 132
      : type === 'date' ? 132
        : type === 'dateTime' ? 190
          : type === 'number' || type === 'currency' ? 120
            : type === 'checkbox' ? 56
              : 104;
  const cols = [
    '44px',
    'minmax(min(220px, 36%), 1fr)',
    ...shownFields.map((f) => `${colWidth(f.type)}px`),
  ].join(' ');
  const phoneCols = [
    ...(selecting ? ['26px'] : []),
    'minmax(0, 1fr)',
    'auto',
  ].join(' ');
  const style = {
    '--tb-list-cols': cols,
    '--tb-list-cols-phone': phoneCols,
  } as CSSProperties;

  useEffect(() => {
    for (const [key, list] of lists) void list.ensure(Array.from({ length: pages[key] ?? 1 }, (_, i) => i));
  }, [lists, pages]);

  useEffect(() => {
    const id = pendingFocus.current;
    if (!id) return;
    pendingFocus.current = null;
    body.current?.querySelector<HTMLElement>(`[data-card="${id}"] .tb-list__title`)?.focus();
  });

  useEffect(() => () => {
    const list = currentList.get();
    if (list && [...lists.values()].includes(list)) currentList.set(null);
  }, [lists]);

  // Esc leaves selection mode, unless a popover, dialog or field has it.
  useEffect(() => {
    if (!selecting) return;
    function onKeyDown(e: globalThis.KeyboardEvent) {
      if (e.key !== 'Escape' || e.defaultPrevented || document.querySelector('.tb-popover, dialog[open], .tb-sheet')) return;
      if ((e.target as HTMLElement).closest?.('input:not([type="checkbox"]), textarea, select')) return;
      setSelected(new Set());
    }
    document.addEventListener('keydown', onKeyDown);
    return () => document.removeEventListener('keydown', onKeyDown);
  }, [selecting]);

  // "No status" shows only when it has records.
  const shown = specs.filter((s) => s.key !== 'empty' || (lists.get('empty')?.store.get().total ?? 0) > 0);
  const sumField = firstNumericField(rowFields);

  // The order shift-click ranges run in, with folded sections left out.
  const visibleOrder = shown.flatMap((spec) => {
    if (collapsed.has(spec.key)) return [];
    const list = lists.get(spec.key);
    if (!list) return [];
    return list.loadedIds().filter((id) => id !== drag?.id);
  });

  function idsOf(key: string): string[] {
    const ids = lists.get(key)?.loadedIds() ?? [];
    return drag ? ids.filter((x) => x !== drag.id) : ids;
  }

  function open(key: string, id: string) {
    const list = lists.get(key);
    if (list) currentList.set(list);
    navigate(withRecord(id));
  }

  async function add(spec: ColumnSpec) {
    const list = lists.get(spec.key);
    if (!list) return;
    const values: Record<string, CellValue> = prefill(config.filter, schema.fields, me.id);
    if (stack) values[stack.id] = spec.choice?.name ?? null;
    const { total } = list.store.get();
    // With every row loaded, the new one goes at the end; otherwise the section refreshes.
    const whole = total !== null && list.loadedIds().length >= total;
    const created = await createRecords(tableId, [{ fields: values }], {}, {
      list,
      offset: () => (whole ? (list.store.get().total ?? undefined) : undefined),
    });
    const id = created?.[0]?.id;
    if (id) open(spec.key, id);
  }

  function move(d: Drag) {
    const from = lists.get(d.from);
    const to = lists.get(d.to);
    if (!from || !to) return;
    if (d.from === d.to && from.offsetOf(d.id) === d.index) return;
    const ids = to.loadedIds().filter((x) => x !== d.id);
    const spec = specs.find((s) => s.key === d.to);
    const values = d.from !== d.to && stack ? { [stack.id]: spec?.choice?.name ?? null } : undefined;
    void moveRecord(tableId, d.id, { from, to, offset: d.index, placement: placementAt(ids, d.index), fields: values });
  }

  /** The section under y, else the nearest, and the drop index by row middles. */
  function target(y: number, id: string): { to: string; index: number } | null {
    const sections = [...(body.current?.querySelectorAll<HTMLElement>('[data-column]') ?? [])];
    if (sections.length === 0) return null;
    const dist = (el: HTMLElement) => {
      const r = el.getBoundingClientRect();
      return y < r.top ? r.top - y : y > r.bottom ? y - r.bottom : 0;
    };
    const section = sections.reduce((best, el) => (dist(el) < dist(best) ? el : best));
    const to = section.dataset.column!;
    const list = lists.get(to);
    if (!list) return null;
    const rows = [...section.querySelectorAll<HTMLElement>('[data-card]')].filter((el) => el.dataset.card !== id);
    const at = indexAt(rows.map((el) => {
      const r = el.getBoundingClientRect();
      return r.top + r.height / 2;
    }), y);
    const from = dragRef.current?.from;
    const draggedAt = from ? lists.get(from)?.offsetOf(id) : undefined;
    if (rows.length === 0) return { to, index: list.loadedIds().filter((x) => x !== id).length };
    if (at < rows.length) {
      const offset = Number(rows[at].dataset.offset);
      const shift = from === to && draggedAt !== undefined && draggedAt < offset ? 1 : 0;
      return { to, index: Math.max(0, offset - shift) };
    }
    const last = Number(rows[rows.length - 1].dataset.offset);
    let index = last + 1;
    if (from === to && draggedAt !== undefined && draggedAt < index) index -= 1;
    return { to, index: Math.max(0, index) };
  }

  function saveValue(id: string, field: Field, value: CellValue, titles?: Record<string, string | null>) {
    if (titles) cache.merge([], titles);
    if (sameValue(cache.get(id)?.fields[field.id], value)) return;
    void updateRecords(tableId, [{ id, fields: { [field.id]: value } }]);
  }

  /** A phone press held still selects the row, without opening it or starting a drag. */
  function startLongPress(e: PointerEvent<HTMLDivElement>, id: string) {
    const native = e.nativeEvent;
    const startX = native.clientX;
    const startY = native.clientY;
    let fired = false;
    let done = false;
    let timer = 0;
    const swallow = (ev: globalThis.MouseEvent) => {
      ev.preventDefault();
      ev.stopPropagation();
    };
    const blockContext = (ev: Event) => ev.preventDefault();
    const finish = () => {
      if (done) return;
      done = true;
      window.clearTimeout(timer);
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', up);
      window.removeEventListener('pointercancel', cancel);
      window.removeEventListener('contextmenu', blockContext, true);
      if (fired) window.setTimeout(() => window.removeEventListener('click', swallow, true), 0);
    };
    const fire = () => {
      if (done) return;
      fired = true;
      navigator.vibrate?.(10);
      window.getSelection()?.removeAllRanges();
      selectRow(id, {});
      window.addEventListener('click', swallow, true);
    };
    const move = (ev: globalThis.PointerEvent) => {
      if (ev.pointerId !== native.pointerId) return;
      if (Math.hypot(ev.clientX - startX, ev.clientY - startY) > 8) finish();
    };
    const up = (ev: globalThis.PointerEvent) => {
      if (ev.pointerId === native.pointerId) finish();
    };
    const cancel = (ev: globalThis.PointerEvent) => {
      if (ev.pointerId === native.pointerId) finish();
    };
    timer = window.setTimeout(fire, 450);
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', up);
    window.addEventListener('pointercancel', cancel);
    window.addEventListener('contextmenu', blockContext, true);
  }

  function rowPointerDown(e: PointerEvent<HTMLDivElement>, key: string, id: string) {
    const row = e.currentTarget;
    if (e.metaKey || e.ctrlKey || e.shiftKey) return;
    // A phone selects by holding a row; its rows don't drag, and a tap in selection mode is handled on click.
    if (phone) {
      if (e.pointerType === 'touch' && !selecting && !(e.target as HTMLElement).closest('input, [role=checkbox], .tb-list__field')) startLongPress(e, id);
      return;
    }
    // Presses on the box, a field or an open editor don't drag; the title does, and a click still opens it.
    if (dragRef.current || editing?.id === id || (e.target as HTMLElement).closest('input, [role=checkbox], .tb-list__field')) return;
    const start = lists.get(key)?.offsetOf(id) ?? 0;
    startDrag(e.nativeEvent, row, {
      onStart: () => setDrag({ id, from: key, to: key, index: start }),
      onMove: (_x, y) => {
        const d = dragRef.current;
        const at = d && target(y, id);
        if (d && at && (at.to !== d.to || at.index !== d.index)) setDrag({ ...d, ...at });
      },
      onDrop: () => {
        const d = dragRef.current;
        setDrag(null);
        if (d) move(d);
      },
      onCancel: () => setDrag(null),
      scrollers: () => (body.current ? [body.current] : []),
    });
  }

  /** Alt+Up and Alt+Down on a row's title move it one place within its section. */
  function titleKeyDown(e: KeyboardEvent<HTMLButtonElement>, key: string, id: string) {
    if (!e.altKey || (e.key !== 'ArrowUp' && e.key !== 'ArrowDown')) return;
    e.preventDefault();
    const list = lists.get(key);
    const at = list?.offsetOf(id);
    if (!list || at === undefined) return;
    const index = at + (e.key === 'ArrowUp' ? -1 : 1);
    if (index < 0 || index >= list.loadedIds().length) return;
    pendingFocus.current = id;
    move({ id, from: key, to: key, index });
  }

  function selectRow(id: string, mods: SelectMods) {
    if (mods.shift && selectAnchor.current) {
      const a = visibleOrder.indexOf(selectAnchor.current);
      const b = visibleOrder.indexOf(id);
      if (a >= 0 && b >= 0) {
        const [lo, hi] = a < b ? [a, b] : [b, a];
        const range = visibleOrder.slice(lo, hi + 1);
        setSelected((prev) => {
          const on = !prev.has(id);
          const next = new Set(prev);
          for (const x of range) {
            if (on) next.add(x);
            else next.delete(x);
          }
          return next;
        });
        return;
      }
    }
    setSelected((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
    selectAnchor.current = id;
  }

  async function setOnSelected(fields: Record<string, CellValue>, label: string) {
    const ids = [...selected].filter((id) => cache.get(id));
    if (ids.length === 0) return;
    await updateRecords(tableId, ids.map((id) => ({ id, fields })), { undo: entry(label) });
  }

  async function moveSelected(value: string | null) {
    if (stack) await setOnSelected({ [stack.id]: value }, 'bulk move');
  }

  async function setSelectedField(field: Field, value: CellValue) {
    await setOnSelected({ [field.id]: value }, 'bulk edit');
  }

  async function duplicateSelected() {
    const records = [...selected].flatMap((id) => {
      const record = cache.get(id);
      return record ? [{ fields: { ...record.fields } }] : [];
    });
    if (records.length === 0) return;
    await createRecords(tableId, records);
    setSelected(new Set());
  }

  async function deleteSelected() {
    const ids = [...selected];
    if (ids.length === 0) return;
    await deleteRecords(tableId, ids);
    setSelected(new Set());
  }

  return (
    <>
      <ListToolbar fields={schema.fields} users={workspace.users} config={config} stack={stack} search={search} onSearch={setSearch} onChange={save} ctx={ctx} />
      <div ref={body} className={['tb-list', selecting && 'tb-list--selecting', sheetOpen && 'tb-list--sheet'].filter(Boolean).join(' ')} style={style}>
        {warning && <div className="tb-grid__warning" role="status">{warning}</div>}
        <div className="tb-list__inner">
          <div className="tb-list__colhead">
            <span className="tb-list__colhead-gut" aria-hidden="true" />
            <span className="tb-list__colhead-title">
              <Icon name={FIELD_ICONS[primary.type]} size="xs" />
              <span>{primary.name}</span>
            </span>
            {shownFields.map((f) => (
              <span key={f.id} className={`tb-list__colhead-field tb-list__field--${f.type}`} title={f.name}>
                <Icon name={FIELD_ICONS[f.type]} size="xs" />
                <span>{f.name}</span>
              </span>
            ))}
          </div>
          {shown.map((spec) => {
            const list = lists.get(spec.key);
            if (!list) return null;
            return (
              <ListSection
                key={spec.key}
                spec={spec}
                list={list}
                primary={primary}
                fields={shownFields}
                sumField={sumField}
                ctx={ctx}
                collapsed={collapsed.has(spec.key)}
                draggingId={drag?.id ?? null}
                draggingFrom={drag?.from ?? null}
                dropIndex={drag?.to === spec.key ? drag.index : null}
                editing={editing}
                selected={selected}
                phone={phone}
                selecting={selecting}
                onToggle={() => setCollapsed((c) => {
                  const next = new Set(c);
                  if (!next.delete(spec.key)) next.add(spec.key);
                  return next;
                })}
                onAdd={() => void add(spec)}
                onOpen={(id) => open(spec.key, id)}
                onEdit={(id, field) => setEditing(field ? { id, field } : null)}
                onSave={(id, field, value, titles) => saveValue(id, field, value, titles)}
                onSelect={selectRow}
                onRowPointerDown={(e, id) => rowPointerDown(e, spec.key, id)}
                onRowContextMenu={(e, id) => {
                  // A text field keeps the browser's own menu, with its cut and paste.
                  if ((e.target as HTMLElement).closest('input, textarea')) return;
                  e.preventDefault();
                  setRowMenu({ key: spec.key, id, anchor: e.currentTarget });
                }}
                onTitleKeyDown={(e, id) => titleKeyDown(e, spec.key, id)}
                onLoadMore={() => setPages((p) => ({ ...p, [spec.key]: (p[spec.key] ?? 1) + 1 }))}
              />
            );
          })}
        </div>
        <span id="tb-list-move-hint" hidden>Drag, or press Alt with up or down, to move it.</span>
      </div>
      {rowMenu && (
        <Menu
          anchor={rowMenu.anchor}
          label="Record actions"
          onClose={() => setRowMenu(null)}
          items={[
            { label: 'Open record', onSelect: () => open(rowMenu.key, rowMenu.id) },
            { label: 'Select', onSelect: () => selectRow(rowMenu.id, {}) },
            {
              label: 'Delete record',
              danger: true,
              onSelect: () => {
                setSelected(new Set([rowMenu.id]));
                setConfirmDelete(true);
              },
            },
          ]}
        />
      )}
      {selecting && (
        <BulkBar
          count={selected.size}
          fields={schema.fields.filter(canEdit)}
          moveField={stack}
          ctx={ctx}
          onMove={moveSelected}
          onSet={setSelectedField}
          onDuplicate={duplicateSelected}
          onDelete={() => setConfirmDelete(true)}
          onClear={() => setSelected(new Set())}
        />
      )}
      {confirmDelete && (
        <ConfirmDialog
          title={selected.size === 1 ? 'Delete 1 record?' : `Delete ${selected.size.toLocaleString()} records?`}
          confirmLabel={selected.size === 1 ? 'Delete record' : 'Delete records'}
          danger
          onClose={() => setConfirmDelete(false)}
          onConfirm={deleteSelected}
        >
          They're removed for everyone. This can't be undone.
        </ConfirmDialog>
      )}
    </>
  );
}

type Kind = 'filter' | 'sections' | 'fields' | 'sort';

function ListToolbar({ fields, users, config, stack, search, onSearch, onChange, ctx }: {
  fields: Field[];
  users: User[];
  config: ViewConfig;
  stack: Field | null;
  search: string;
  onSearch: (search: string) => void;
  onChange: (patch: Partial<ViewConfig>) => void;
  ctx: CellContext;
}) {
  const id = useId();
  const [open, setOpen] = useState<{ kind: Kind; anchor: HTMLElement } | null>(null);
  const phone = useMedia('(max-width: 767px)');
  const toggle = (kind: Kind) => (e: MouseEvent<HTMLButtonElement>) => setOpen(open?.kind === kind ? null : { kind, anchor: e.currentTarget });
  const close = () => setOpen(null);
  const selects = fields.filter((f) => f.type === 'singleSelect' && !f.broken);
  const shownOnRows = countCardFields(fields, config.cardFields);
  const chips = chipsOf(config.filter, fields, ctx);
  const sectionsLabel = phone && stack ? stack.name : 'Sections';
  const sectionsDetail = phone ? null : (stack?.name ?? null);

  return (
    <div className="tb-toolbar tb-list__toolbar">
      <ToolButton className="tb-list__filter" icon="filter" label="Filter" accent detail={countConditions(config.filter) || null} open={open?.kind === 'filter'} onClick={toggle('filter')} />
      {chips === 'custom' ? (
        <span className="tb-list__chip">
          <button type="button" className="tb-list__chip-body" onClick={(e) => setOpen({ kind: 'filter', anchor: e.currentTarget })}>Custom filter</button>
          <button type="button" className="tb-list__chip-remove" aria-label="Clear filter" onClick={() => onChange({ filter: null })}>
            <Icon name="close" size="xs" />
          </button>
        </span>
      ) : (
        chips?.map((c) => (
          <span key={c.index} className="tb-list__chip">
            <button type="button" className="tb-list__chip-body" onClick={(e) => setOpen({ kind: 'filter', anchor: e.currentTarget })}>
              <span className="tb-list__chip-name">{c.name}</span> {c.op}
              {c.value !== null && <> <b>{c.value}</b></>}
            </button>
            <button
              type="button"
              className="tb-list__chip-remove"
              aria-label={`Remove filter ${chipText(c)}`}
              onClick={() => onChange({ filter: removeChip(config.filter!, fields, c.index) })}
            >
              <Icon name="close" size="xs" />
            </button>
          </span>
        ))
      )}
      {chips !== null && chips !== 'custom' && chips.length > 0 && (
        <button type="button" className="tb-list__clear" onClick={() => onChange({ filter: null })}>Clear</button>
      )}
      <span className="tb-list__divider" aria-hidden="true" />
      <ToolButton className="tb-list__sections" icon="group" label={sectionsLabel} detail={sectionsDetail} open={open?.kind === 'sections'} onClick={toggle('sections')} />
      <ToolButton className="tb-list__fields" icon={phone ? 'settings' : 'rows'} label="Fields" detail={shownOnRows || null} open={open?.kind === 'fields'} onClick={toggle('fields')} />
      <span className="tb-list__grow" />
      <ToolButton className="tb-list__sort" icon="sort" label="Sort" detail={config.sort.length || null} open={open?.kind === 'sort'} onClick={toggle('sort')} />
      <SearchBox search={search} onSearch={onSearch} />
      <ToolbarMore
        label="More list controls"
        items={[
          { label: `Fields · ${shownOnRows}`, onSelect: (anchor) => setOpen({ kind: 'fields', anchor }) },
        ]}
      />

      {open?.kind === 'filter' && (
        <FilterPopover anchor={open.anchor} fields={fields} users={users} filter={config.filter} onChange={(filter) => onChange({ filter })} onClose={close} />
      )}
      {open?.kind === 'sort' && (
        <SortPopover anchor={open.anchor} fields={fields} sort={config.sort} onChange={(sort) => onChange({ sort })} onClose={close} />
      )}
      {open?.kind === 'sections' && (
        <Popover anchor={open.anchor} label="Sections" onClose={close}>
          <div className="tb-stack tb-popover__body">
            {selects.length === 0 ? (
              <p className="tb-muted">Add a single select field to split the list by it.</p>
            ) : (
              <div className="tb-field">
                <label className="tb-field__label" htmlFor={`${id}-sections`}>Split the list by</label>
                <Select
                  id={`${id}-sections`}
                  label="Split the list by"
                  value={stack?.id ?? ''}
                  options={[{ value: '', label: 'None' }, ...selects.map((f) => ({ value: f.id, label: f.name }))]}
                  onChange={(v) => onChange({ stack: v || null })}
                />
              </div>
            )}
          </div>
        </Popover>
      )}
      {open?.kind === 'fields' && (
        <CardFieldsPopover anchor={open.anchor} fields={fields} value={config.cardFields} onChange={(cardFields) => onChange({ cardFields })} onClose={close} />
      )}
    </div>
  );
}
