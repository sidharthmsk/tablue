import { useCallback, useEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from 'react';
import type {
  CellValue, Choice, Field, FieldChangePreview, FieldType, TableSchema, UpdateFieldRequest, User, View, ViewConfig, Workspace,
} from '../../shared/types.ts';
import { api, asApiError } from '../api.ts';
import { canEdit } from '../grid/editors/CellEditor.tsx';
import type { CellContext } from '../grid/format.ts';
import { sameValue } from '../grid/format.ts';
import { prefill } from '../grid/prefill.ts';
import { MAX_SELECTED } from '../grid/selection.ts';
import { SelectionBar } from '../grid/SelectionBar.tsx';
import { navigate, withRecord } from '../router.ts';
import { currentList, recordCache } from '../stores/records.ts';
import { loadTable, setFieldLocally, updateViewConfig } from '../stores/tables.ts';
import { showToast } from '../stores/toasts.ts';
import { createRecords, deleteRecords, moveRecord, updateRecords } from '../stores/writes.ts';
import { ConfirmDialog } from '../ui/Dialog.tsx';
import { startDrag } from '../ui/drag.ts';
import { Icon } from '../ui/Icon.tsx';
import { Menu } from '../ui/Menu.tsx';
import { NamePopover } from '../ui/NamePopover.tsx';
import { useSideTray } from '../ui/sideTray.ts';
import { useDebounced } from '../ui/useDebounced.ts';
import { columnSpecs, useColumnLists } from './columns.ts';
import { indexAt, keyTarget, moveChoice, nextColor, placementAt } from './drop.ts';
import { cardTitle, KanbanCard } from './KanbanCard.tsx';
import { KanbanColumn, type ColumnSpec } from './KanbanColumn.tsx';
import { KanbanToolbar, type HiddenColumn } from './KanbanToolbar.tsx';

/** Primary field types whose title a new card edits in place; others open the record. */
const INLINE_TYPES = new Set<FieldType>(['text', 'email', 'url', 'phone', 'number', 'currency', 'date', 'dateTime']);

/** A card being dragged. */
interface Drag {
  id: string;
  from: string;
  to: string;
  /** Position in `to`, counted without the moving card. */
  index: number;
  keyboard: boolean;
}

/** A column header being dragged: the choice and its position among the other shown choices. */
interface ColDrag {
  id: string;
  index: number;
}

type Pop =
  | { kind: 'menu'; spec: ColumnSpec; anchor: HTMLElement }
  | { kind: 'rename'; choice: Choice; anchor: HTMLElement }
  | { kind: 'delete'; choice: Choice; cleared: number }
  | { kind: 'add'; anchor: HTMLElement }
  | null;

export function Kanban({ schema, view, workspace, me, sheetOpen }: { schema: TableSchema; view: View; workspace: Workspace; me: User; sheetOpen: boolean }) {
  const tableId = schema.table.id;
  const { config } = view;
  const save = (patch: Partial<ViewConfig>) => updateViewConfig(tableId, view.id, patch);
  const [search, setSearch] = useState('');
  const searched = useDebounced(search.trim(), 200) || undefined;
  const primary = schema.fields.find((f) => f.primary)!;
  const stack = schema.fields.find((f) => f.id === config.stack && f.type === 'singleSelect' && !f.broken) ?? null;
  const choices = stack?.options.choices ?? [];
  const cardFields = config.cardFields
    .map((id) => schema.fields.find((f) => f.id === id))
    .filter((f): f is Field => !!f && !f.broken && !f.primary);
  const where = config.filter ?? undefined;
  const fields = [...new Set([primary.id, ...cardFields.map((f) => f.id), ...(stack ? [stack.id] : [])])];
  const specs: ColumnSpec[] = stack
    ? columnSpecs(stack, config.hiddenStacks, where, searched, fields)
    : [{ key: 'all', choice: null, label: 'All records', scope: { where, search: searched, sort: [], fields }, column: null }];
  const lists = useColumnLists(tableId, specs);
  const warning = [...lists.values()].map((list) => list.store.get().warning).find(Boolean) ?? null;
  const cache = recordCache(tableId);
  const ctx: CellContext = { users: workspace.users, titles: cache.titles };

  const [pages, setPages] = useState<Record<string, number>>({});
  const [editing, setEditing] = useState<string | null>(null);
  const [pop, setPop] = useState<Pop>(null);
  // The record menu from a card's right-click, which the ⋯ menus above the board don't cover.
  const [cardMenu, setCardMenu] = useState<{ key: string; id: string; anchor: HTMLElement } | null>(null);
  // Cards ticked with Shift and click, for a bulk edit or delete; null when not selecting.
  const [ticked, setTicked] = useState<Set<string> | null>(null);
  const [deleting, setDeleting] = useState<string[] | null>(null);
  const [drag, setDragState] = useState<Drag | null>(null);
  const dragRef = useRef<Drag | null>(null);
  const setDrag = (d: Drag | null) => {
    dragRef.current = d;
    setDragState(d);
  };
  const [colDrag, setColDragState] = useState<ColDrag | null>(null);
  const colDragRef = useRef<ColDrag | null>(null);
  const setColDrag = (c: ColDrag | null) => {
    colDragRef.current = c;
    setColDragState(c);
  };
  const [announcement, setAnnouncement] = useState('');
  // The board and the unassigned panel: drops and focus look in both.
  const area = useRef<HTMLDivElement>(null);
  const board = useRef<HTMLDivElement>(null);
  // The unassigned panel itself, so a press anywhere else can close it.
  const panelEl = useRef<HTMLElement>(null);
  // A card to focus after the next render: one moved with the keyboard, or whose title edit ended.
  const pendingFocus = useRef<string | null>(null);
  // A new card typed in place keeps the focus only when the keyboard started it, so a click on
  // New leaves no ring behind.
  const editByKeyboard = useRef(false);

  useEffect(() => {
    for (const [key, list] of lists) void list.ensure(Array.from({ length: pages[key] ?? 1 }, (_, i) => i));
  }, [lists, pages]);

  useEffect(() => {
    const id = pendingFocus.current;
    if (!id) return;
    pendingFocus.current = null;
    area.current?.querySelector<HTMLElement>(`[data-card="${id}"]`)?.focus();
  });

  // The sheet steps through the column of the card last opened; once the board goes, through nothing.
  useEffect(() => () => {
    const list = currentList.get();
    if (list && [...lists.values()].includes(list)) currentList.set(null);
  }, [lists]);

  // Records without a stack value ride in a tray, loaded even while it's closed for its count.
  const unassigned = specs.find((s) => s.key === 'empty') ?? null;
  const unassignedCount = unassigned ? (lists.get('empty')?.store.get().total ?? null) : null;
  const columns = specs.filter((s) => s.key !== 'empty');
  const dragging = drag !== null && !drag.keyboard;
  // The tray takes room only when it has records and the board still shows every column beside it.
  const tray = useSideTray({ wanted: config.unassigned, count: unassignedCount, columns: columns.length, columnWidth: 272 });
  // A card dragged back to "No status" needs somewhere to land, so the panel shows while it moves.
  const panelOpen = tray.mode !== 'closed' || (dragging && unassigned !== null);
  const overlay = tray.mode === 'overlay' || (dragging && !tray.open);
  const panel = panelOpen ? unassigned : null;

  // A press anywhere but the open panel puts it away. Popovers it opened are elsewhere in the document.
  useEffect(() => {
    if (!panel) return;
    function onPointerDown(e: globalThis.PointerEvent) {
      const target = e.target instanceof Element ? e.target : null;
      if (!target || panelEl.current?.contains(target)) return;
      // The toggle closes it with its own click; closing here too would reopen it on that click.
      if (target.closest('.tb-popover, dialog[open], [data-panel-toggle]')) return;
      tray.close();
    }
    document.addEventListener('pointerdown', onPointerDown, true);
    return () => document.removeEventListener('pointerdown', onPointerDown, true);
  }, [panel !== null]);

  // Esc leaves selection mode, unless a popover, dialog or field has it.
  useEffect(() => {
    if (!ticked) return;
    function onKeyDown(e: globalThis.KeyboardEvent) {
      if (e.key !== 'Escape' || e.defaultPrevented || document.querySelector('.tb-popover, dialog[open], .tb-sheet')) return;
      if ((e.target as HTMLElement).closest?.('input:not([type="checkbox"]), textarea, select')) return;
      setTicked(null);
    }
    document.addEventListener('keydown', onKeyDown);
    return () => document.removeEventListener('keydown', onKeyDown);
  }, [ticked !== null]);
  const setArea = useCallback((el: HTMLDivElement | null) => {
    area.current = el;
    tray.ref(el);
  }, [tray.ref]);
  // Keyboard moves go left to right, so the panel comes last.
  const shown = panel ? [...columns, panel] : columns;
  // While a header is dragged, its column shows where it would drop.
  let ordered = columns;
  if (colDrag) {
    const moving = columns.find((s) => s.key === colDrag.id);
    if (moving) {
      const rest = columns.filter((s) => s !== moving);
      rest.splice(colDrag.index, 0, moving);
      ordered = rest;
    }
  }
  const hiddenColumns: HiddenColumn[] = config.hiddenStacks.flatMap((key): HiddenColumn[] => {
    const choice = choices.find((c) => c.id === key);
    return choice ? [{ key, label: choice.name, color: choice.color }] : [];
  });

  /** A column's card IDs as shown, with a card being dragged taken out, or in its new place for the keyboard. */
  function idsOf(key: string): string[] {
    const ids = lists.get(key)?.loadedIds() ?? [];
    if (!drag) return ids;
    const rest = ids.filter((x) => x !== drag.id);
    if (drag.keyboard && key === drag.to) rest.splice(drag.index, 0, drag.id);
    return rest;
  }

  /** Cards in a column without the one being dragged. */
  const size = (key: string) => (lists.get(key)?.loadedIds() ?? []).filter((x) => x !== dragRef.current?.id).length;
  const title = (id: string) => cardTitle(primary, cache.get(id), ctx);
  const label = (key: string) => specs.find((s) => s.key === key)?.label ?? '';

  function announce(text: string) {
    setAnnouncement('');
    requestAnimationFrame(() => setAnnouncement(text));
  }

  function open(key: string, id: string) {
    const list = lists.get(key);
    if (list) currentList.set(list);
    navigate(withRecord(id));
  }

  async function newCard(spec: ColumnSpec, keyboard: boolean) {
    const list = lists.get(spec.key);
    if (!list) return;
    const values: Record<string, CellValue> = prefill(config.filter, schema.fields, me.id);
    if (stack) values[stack.id] = spec.choice?.name ?? null;
    const { total } = list.store.get();
    // With every card loaded, the new one goes at the end; otherwise the column refreshes.
    const whole = total !== null && list.loadedIds().length >= total;
    const created = await createRecords(tableId, [{ fields: values }], {}, {
      list,
      offset: () => (whole ? (list.store.get().total ?? undefined) : undefined),
    });
    const id = created?.[0]?.id;
    if (!id) return;
    if (whole && INLINE_TYPES.has(primary.type) && list.offsetOf(id) !== undefined) {
      editByKeyboard.current = keyboard;
      setEditing(id);
    } else open(spec.key, id);
  }

  function finishEdit(id: string, value: CellValue | undefined) {
    setEditing(null);
    if (editByKeyboard.current) pendingFocus.current = id;
    if (value !== undefined && !sameValue(cache.get(id)?.fields[primary.id], value)) {
      void updateRecords(tableId, [{ id, fields: { [primary.id]: value } }]);
    }
  }

  async function saveChoices(next: Choice[]) {
    await api('PATCH', `/fields/${stack!.id}`, { options: { ...stack!.options, choices: next } } satisfies UpdateFieldRequest);
    await loadTable(tableId);
  }

  async function askDelete(choice: Choice) {
    const without = choices.filter((c) => c.id !== choice.id);
    try {
      const body: UpdateFieldRequest = { options: { ...stack!.options, choices: without } };
      const { cleared } = await api<FieldChangePreview>('PATCH', `/fields/${stack!.id}?dryRun=1`, body);
      setPop({ kind: 'delete', choice, cleared });
    } catch (e) {
      showToast(asApiError(e).message);
    }
  }

  /** Drops a card where the drag left it. */
  function drop(d: Drag) {
    setDrag(null);
    const from = lists.get(d.from);
    const to = lists.get(d.to);
    if (!from || !to) return;
    if (d.keyboard) {
      announce(`Dropped ${title(d.id)} in ${label(d.to)}, position ${d.index + 1} of ${size(d.to) + 1}.`);
      pendingFocus.current = d.id;
    }
    if (d.from === d.to && from.offsetOf(d.id) === d.index) return;
    const ids = to.loadedIds().filter((x) => x !== d.id);
    const spec = specs.find((s) => s.key === d.to);
    const values = d.from !== d.to && stack ? { [stack.id]: spec?.choice?.name ?? null, ...ticksFor(spec?.choice?.id) } : undefined;
    void moveRecord(tableId, d.id, { from, to, offset: d.index, placement: placementAt(ids, d.index), fields: values });
  }

  /** The card's automations: the checkboxes the board ticks when it lands in this column. */
  function ticksFor(choiceId: string | undefined): Record<string, CellValue> {
    const fields: Record<string, CellValue> = {};
    if (!choiceId) return fields;
    for (const rule of config.automations) if (rule.column === choiceId) fields[rule.tick] = true;
    return fields;
  }

  /** Shift and click: ticks the card, or unticks it. */
  function toggleTick(id: string) {
    setTicked((prev) => {
      const next = new Set(prev ?? []);
      if (next.has(id)) next.delete(id);
      else if (next.size >= MAX_SELECTED) {
        showToast(`Select at most ${MAX_SELECTED.toLocaleString()} cards.`);
        return prev;
      } else next.add(id);
      return next.size === 0 ? null : next;
    });
  }

  async function bulkEdit(field: Field, value: CellValue) {
    const ids = [...(ticked ?? [])];
    if (ids.length === 0) return;
    await updateRecords(tableId, ids.map((id) => ({ id, fields: { [field.id]: value } })));
  }

  function cardPointerDown(e: PointerEvent<HTMLDivElement>, key: string, id: string) {
    // Only the primary button drags; the secondary one opens the card's menu.
    if (e.button !== 0) return;
    // Shift and click ticks the card; it never starts a drag.
    if (dragRef.current || e.shiftKey || (e.target as HTMLElement).closest('a, button, input')) return;
    const start = lists.get(key)?.offsetOf(id) ?? 0;
    startDrag(e.nativeEvent, e.currentTarget, {
      onStart: () => setDrag({ id, from: key, to: key, index: start, keyboard: false }),
      onMove: (x, y) => {
        const d = dragRef.current;
        const at = d && cardTarget(x, y, id);
        if (d && at && (at.to !== d.to || at.index !== d.index)) setDrag({ ...d, ...at });
      },
      onDrop: () => {
        if (dragRef.current) drop(dragRef.current);
      },
      onCancel: () => setDrag(null),
      scrollers: () => (area.current && board.current ? [...area.current.querySelectorAll<HTMLElement>('.tb-kanban__cards'), board.current] : []),
    });
  }

  /** The column under x, else the nearest, and the drop index by card middles. */
  function cardTarget(x: number, y: number, id: string): { to: string; index: number } | null {
    const cols = [...(area.current?.querySelectorAll<HTMLElement>('[data-column]') ?? [])];
    if (cols.length === 0) return null;
    const dist = (el: HTMLElement) => {
      const r = el.getBoundingClientRect();
      return x < r.left ? r.left - x : x > r.right ? x - r.right : 0;
    };
    const col = cols.reduce((best, el) => (dist(el) < dist(best) ? el : best));
    const centers = [...col.querySelectorAll<HTMLElement>('[data-card]')]
      .filter((el) => el.dataset.card !== id)
      .map((el) => {
        const r = el.getBoundingClientRect();
        return r.top + r.height / 2;
      });
    return { to: col.dataset.column!, index: indexAt(centers, y) };
  }

  function cardKeyDown(e: KeyboardEvent<HTMLDivElement>, key: string, id: string) {
    const d = dragRef.current;
    if (e.key === ' ') {
      e.preventDefault();
      if (!d) {
        const index = lists.get(key)?.offsetOf(id) ?? 0;
        setDrag({ id, from: key, to: key, index, keyboard: true });
        announce(`Picked up ${title(id)}. In ${label(key)}, position ${index + 1} of ${size(key) + 1}.`);
      } else if (d.keyboard) {
        drop(d);
      }
      return;
    }
    if (!d?.keyboard) return;
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      setDrag(null);
      pendingFocus.current = d.id;
      announce(`${title(d.id)} put back in ${label(d.from)}.`);
      return;
    }
    const keys = shown.map((s) => s.key);
    const next = keyTarget(keys.map(size), { col: keys.indexOf(d.to), index: d.index }, e.key);
    if (!next) return;
    e.preventDefault();
    const to = keys[next.col];
    setDrag({ ...d, to, index: next.index });
    pendingFocus.current = d.id;
    announce(`In ${label(to)}, position ${next.index + 1} of ${size(to) + 1}.`);
  }

  function headerPointerDown(e: PointerEvent<HTMLElement>, choiceId: string) {
    if (e.button !== 0 || dragRef.current || (e.target as HTMLElement).closest('button')) return;
    const section = e.currentTarget.closest<HTMLElement>('[data-column]');
    if (!section) return;
    const shownChoices = shown.filter((s) => s.choice).map((s) => s.key);
    const others = () => [...(board.current?.querySelectorAll<HTMLElement>('[data-choice]') ?? [])].filter((el) => el.dataset.choice !== choiceId);
    startDrag(e.nativeEvent, section, {
      onStart: () => setColDrag({ id: choiceId, index: shownChoices.indexOf(choiceId) }),
      onMove: (x) => {
        const centers = others().map((el) => {
          const r = el.getBoundingClientRect();
          return r.left + r.width / 2;
        });
        const index = indexAt(centers, x);
        if (index !== colDragRef.current?.index) setColDrag({ id: choiceId, index });
      },
      onDrop: () => {
        const c = colDragRef.current;
        setColDrag(null);
        if (c) void reorder(c.id, shownChoices.filter((k) => k !== c.id)[c.index] ?? null);
      },
      onCancel: () => setColDrag(null),
      scrollers: () => (board.current ? [board.current] : []),
    });
  }

  /** Moves a choice before another (or last), showing it at once. */
  async function reorder(id: string, before: string | null) {
    if (!stack) return;
    const next = moveChoice(choices, id, before);
    if (next.map((c) => c.id).join() === choices.map((c) => c.id).join()) return;
    setFieldLocally(tableId, { ...stack, options: { ...stack.options, choices: next } });
    try {
      await saveChoices(next);
    } catch (e) {
      showToast(asApiError(e).message);
      void loadTable(tableId).catch(() => {});
    }
  }

  function column(spec: ColumnSpec) {
    const list = lists.get(spec.key);
    if (!list) return null;
    return (
      <KanbanColumn
        key={spec.key}
        spec={spec}
        list={list}
        ids={idsOf(spec.key)}
        placeholder={drag && !drag.keyboard && drag.to === spec.key ? drag.index : null}
        lifted={colDrag?.id === spec.key}
        empty={stack ? `Drag a card here to clear its ${stack.name}.` : undefined}
        onMenu={spec.key === 'empty' ? undefined : (anchor) => setPop({ kind: 'menu', spec, anchor })}
        onHeaderContextMenu={spec.key === 'empty' ? undefined : (e) => { e.preventDefault(); setPop({ kind: 'menu', spec, anchor: e.currentTarget }); }}
        onMoveColumn={spec.choice ? (dir) => {
          const columns = ordered.filter((s) => s.choice && s.key !== 'empty');
          const at = columns.findIndex((s) => s.key === spec.key);
          if (at < 0 || (dir < 0 && at === 0) || (dir > 0 && at === columns.length - 1)) return;
          const target = columns[at + (dir > 0 ? 2 : -1)];
          void reorder(spec.key, target?.choice?.id ?? null);
        } : undefined}
        onNew={(keyboard) => void newCard(spec, keyboard)}
        onLoadMore={() => setPages((p) => ({ ...p, [spec.key]: (p[spec.key] ?? 1) + 1 }))}
        onHeaderPointerDown={spec.choice ? (e) => headerPointerDown(e, spec.key) : undefined}
      >
        {(id) => {
          const record = cache.get(id);
          if (!record) return null;
          return (
            <KanbanCard
              record={record}
              primary={primary}
              cardFields={cardFields}
              ctx={ctx}
              held={!!drag?.keyboard && drag.id === id}
              ticked={ticked?.has(id) ?? false}
              editing={editing === id}
              onOpen={() => open(spec.key, id)}
              onShiftSelect={() => toggleTick(id)}
              onKeyDown={(e) => cardKeyDown(e, spec.key, id)}
              onPointerDown={(e) => cardPointerDown(e, spec.key, id)}
              onContextMenu={(e) => {
                // The title editor keeps the browser's own menu, with its cut and paste.
                if ((e.target as HTMLElement).closest('input, textarea')) return;
                e.preventDefault();
                setCardMenu({ key: spec.key, id, anchor: e.currentTarget });
              }}
              onEditDone={(value) => finishEdit(id, value)}
            />
          );
        }}
      </KanbanColumn>
    );
  }

  return (
    <>
      <KanbanToolbar
        fields={schema.fields}
        users={workspace.users}
        config={config}
        stack={stack}
        hiddenColumns={hiddenColumns}
        unassigned={unassignedCount}
        panel={tray.open}
        onTogglePanel={tray.toggle}
        search={search}
        onSearch={setSearch}
        onNew={(keyboard) => ordered[0] && void newCard(ordered[0], keyboard)}
        onChange={save}
      />
      {warning && <div className="tb-grid__warning" role="status">{warning}</div>}
      {ticked && (
        <SelectionBar
          count={ticked.size}
          fields={schema.fields.filter(canEdit)}
          ctx={ctx}
          onApply={bulkEdit}
          onDelete={() => setDeleting([...ticked])}
          onCancel={() => setTicked(null)}
        />
      )}
      <div
        ref={setArea}
        className={['tb-side-wrap', overlay && 'tb-side-wrap--overlay', sheetOpen && 'tb-side-wrap--sheet'].filter(Boolean).join(' ')}
        // Room for the record sheet, so what's under it can scroll out from under it.
        onBlur={(e) => {
          // Focus left the board mid keyboard drag: put the card back.
          const to = e.relatedTarget as Node | null;
          if (dragRef.current?.keyboard && to && !area.current?.contains(to)) setDrag(null);
        }}
      >
        <div ref={board} className="tb-kanban">
          {ordered.map(column)}
          {stack && (
            <button type="button" className="tb-icon-btn tb-kanban__add" aria-label="Add column" title="Add column" aria-expanded={pop?.kind === 'add'} onClick={(e) => setPop({ kind: 'add', anchor: e.currentTarget })}>
              <Icon name="plus" size="md" />
              <span>Add column</span>
            </button>
          )}
        </div>
        {panel && (
          <aside ref={panelEl} className={drag?.to === 'empty' ? 'tb-side tb-side--target' : 'tb-side'} aria-label={panel.label}>
            <button type="button" className="tb-icon-btn tb-side__close" aria-label="Close panel" onClick={tray.close}>
              <Icon name="close" size="sm" />
            </button>
            {column(panel)}
          </aside>
        )}
      </div>
      <div className="tb-sr-only" aria-live="assertive">{announcement}</div>

      {cardMenu && (
        <Menu
          anchor={cardMenu.anchor}
          label="Card actions"
          onClose={() => setCardMenu(null)}
          items={[
            { label: 'Open record', onSelect: () => open(cardMenu.key, cardMenu.id) },
            { label: 'Select', onSelect: () => toggleTick(cardMenu.id) },
            { label: 'Delete record', danger: true, onSelect: () => setDeleting([cardMenu.id]) },
          ]}
        />
      )}

      {deleting && (
        <ConfirmDialog
          title={deleting.length === 1 ? 'Delete 1 card?' : `Delete ${deleting.length.toLocaleString()} cards?`}
          confirmLabel={deleting.length === 1 ? 'Delete record' : 'Delete records'}
          danger
          onClose={() => setDeleting(null)}
          onConfirm={async () => {
            if (await deleteRecords(tableId, deleting)) setTicked(null);
          }}
        >
          They're removed for everyone. This can't be undone.
        </ConfirmDialog>
      )}
      {pop?.kind === 'menu' && (
        <Menu
          anchor={pop.anchor}
          label={`${pop.spec.label} column actions`}
          onClose={() => setPop(null)}
          items={[
            ...(pop.spec.choice ? [{ label: 'Rename', onSelect: () => setPop({ kind: 'rename', choice: pop.spec.choice!, anchor: pop.anchor }) }] : []),
            { label: 'Hide column', onSelect: () => save({ hiddenStacks: [...config.hiddenStacks, pop.spec.key] }) },
            ...(pop.spec.choice ? [{ label: 'Delete', danger: true, onSelect: () => void askDelete(pop.spec.choice!) }] : []),
          ]}
        />
      )}
      {pop?.kind === 'rename' && (
        <NamePopover
          anchor={pop.anchor}
          label="Column name"
          initial={pop.choice.name}
          submitLabel="Rename"
          onClose={() => setPop(null)}
          onSubmit={(name) => saveChoices(choices.map((c) => (c.id === pop.choice.id ? { ...c, name } : c)))}
        />
      )}
      {pop?.kind === 'delete' && stack && (
        <ConfirmDialog
          title={`Delete ${pop.choice.name}?`}
          confirmLabel="Delete column"
          danger
          onClose={() => setPop(null)}
          onConfirm={async () => {
            await saveChoices(choices.filter((c) => c.id !== pop.choice.id));
            void cache.refreshNow();
          }}
        >
          {pop.cleared === 0
            ? 'No records use it.'
            : `${pop.cleared.toLocaleString()} ${pop.cleared === 1 ? 'record' : 'records'} will lose their ${stack.name}.`}
        </ConfirmDialog>
      )}
      {pop?.kind === 'add' && (
        <NamePopover
          anchor={pop.anchor}
          label="New column"
          submitLabel="Add column"
          onClose={() => setPop(null)}
          onSubmit={(name) => saveChoices([...choices, { name, color: nextColor(choices) }])}
        />
      )}
    </>
  );
}
