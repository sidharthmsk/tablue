import {
  Fragment,
  useCallback,
  useEffect,
  useRef,
  useState,
  type MouseEvent as ReactMouseEvent,
  type PointerEvent as ReactPointerEvent,
  type ReactNode,
} from 'react';
import { createRoot } from 'react-dom/client';
import { Badge, Button, Checkbox, confirm, EmptyState, Icon as UiIcon, IconButton, Loading, MenuButton, toast, type IconName as UiIconName } from '@tabula/ui';

/** The field names this board looks for, tried before falling back by type. */
const CONFIG = { list: 'List', done: 'Done', due: 'Due' };

const PAGE = 200;
const DAY = 86_400_000;

type CoreKey = 'today' | 'now' | 'later';
/** Three glyphs @tabula/ui doesn't have; the rest are its icons. */
type Glyph = 'sun' | 'moon' | 'drag';
type IconName = Glyph | UiIconName;

const CORE: { key: CoreKey; name: string; icon: IconName; hint: string }[] = [
  { key: 'today', name: 'Today', icon: 'sun', hint: '1' },
  { key: 'now', name: 'Now', icon: 'bolt', hint: '2' },
  { key: 'later', name: 'Later', icon: 'moon', hint: '3' },
];

type Values = Record<string, unknown>;

interface Rec {
  id: string;
  fields: Values;
}

interface Page {
  records: Rec[];
  cursor: string | null;
  total: number;
}

interface Meta {
  createdAt: string;
  createdBy: string | null;
  updatedAt: string;
}

interface Choice {
  name: string;
  color: string;
}

interface AppField {
  id: string;
  name: string;
  type: string;
  primary: boolean;
  choices?: Choice[];
}

interface AppTable {
  id: string;
  name: string;
  level: 'read' | 'write';
  fields: AppField[];
}

interface Handle {
  readonly name: string;
  readonly level: 'read' | 'write';
  readonly fields: AppField[];
  field(nameOrId: string): AppField | undefined;
  list(query?: Record<string, unknown>): Promise<Page>;
  get(id: string): Promise<{ record: Rec; meta: Meta }>;
  create(fields: Values): Promise<Rec>;
  update(id: string, fields: Values): Promise<Rec>;
  updateMany(updates: { id: string; fields: Values }[]): Promise<Rec[]>;
  remove(ids: string | string[]): Promise<void>;
  onChange(fn: () => void): () => void;
}

interface Sdk {
  readonly tables: AppTable[];
  table(id: string): Handle;
  openRecord(tableId: string, recordId: string): void;
  readonly theme: 'light' | 'dark';
  onThemeChange(fn: (theme: 'light' | 'dark') => void): () => void;
}

interface Sections {
  core: Record<CoreKey, Choice | undefined>;
  custom: Choice[];
}

interface Drag {
  id: string;
  from: string;
  to: string;
  index: number;
}

// ---- Pure helpers -----------------------------------------------------------

/** The first field with this name and type, else the first field of that type. */
function pickField(table: AppTable, name: string, type: string): AppField | undefined {
  const lower = name.trim().toLowerCase();
  const named = table.fields.find((f) => f.name.trim().toLowerCase() === lower);
  if (named && named.type === type) return named;
  return table.fields.find((f) => f.type === type);
}

function readSections(list: AppField | undefined): Sections {
  const core: Sections['core'] = { today: undefined, now: undefined, later: undefined };
  const custom: Choice[] = [];
  for (const choice of list?.choices ?? []) {
    const key = choice.name.trim().toLowerCase();
    if (key === 'today' || key === 'now' || key === 'later') {
      if (!core[key]) core[key] = choice;
    } else {
      custom.push(choice);
    }
  }
  return { core, custom };
}

/** A due date on the reader's local calendar day: "due today", "due in N days", "overdue N days". */
function dueText(iso: string, now = new Date()): string {
  const date = new Date(`${iso.slice(0, 10)}T00:00:00Z`);
  if (Number.isNaN(date.getTime())) return iso;
  const today = Date.UTC(now.getFullYear(), now.getMonth(), now.getDate());
  const days = Math.round((date.getTime() - today) / DAY);
  if (days === 0) return 'due today';
  if (days === 1) return 'due in 1 day';
  if (days > 1) return `due in ${days} days`;
  if (days === -1) return 'overdue 1 day';
  return `overdue ${-days} days`;
}

function titleOf(rec: Rec, primary: AppField): string {
  const value = rec.fields[primary.id];
  return value === null || value === undefined || value === '' ? 'Untitled' : String(value);
}

function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** Every record, following the cursor. */
async function loadAll(handle: Handle): Promise<Rec[]> {
  const out: Rec[] = [];
  let cursor: string | null = null;
  for (let i = 0; i < 100; i += 1) {
    const page = await handle.list({ limit: PAGE, ...(cursor ? { cursor } : {}) });
    out.push(...page.records);
    if (!page.cursor || page.cursor === cursor) break;
    cursor = page.cursor;
  }
  return out;
}

function matchesFilter(rec: Rec, fields: AppField[], filter: Record<string, string[]>): boolean {
  for (const field of fields) {
    const wanted = filter[field.id] ?? [];
    if (wanted.length === 0) continue;
    const value = rec.fields[field.id];
    if (typeof value !== 'string' || !wanted.includes(value)) return false;
  }
  return true;
}

// ---- Icons ------------------------------------------------------------------

function Icon({ name, size = 16 }: { name: IconName; size?: number }) {
  if (name !== 'sun' && name !== 'moon' && name !== 'drag') return <UiIcon name={name} size={size} />;
  const body =
    name === 'sun' ? <><circle cx="12" cy="12" r="4" /><path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4" /></>
    : name === 'moon' ? <path d="M20 14.5A8 8 0 1 1 9.5 4a6.5 6.5 0 0 0 10.5 10.5z" />
    : <><circle cx="9" cy="6" r="1" /><circle cx="15" cy="6" r="1" /><circle cx="9" cy="12" r="1" /><circle cx="15" cy="12" r="1" /><circle cx="9" cy="18" r="1" /><circle cx="15" cy="18" r="1" /></>;
  return (
    <svg className="lb-i" width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      {body}
    </svg>
  );
}

// ---- The app ----------------------------------------------------------------

function App({ sdk }: { sdk: Sdk }) {
  const table = sdk.tables[0];
  const handle = table ? sdk.table(table.id) : null;
  const list = table ? pickField(table, CONFIG.list, 'singleSelect') : undefined;
  const done = table ? pickField(table, CONFIG.done, 'checkbox') : undefined;
  const due = table ? pickField(table, CONFIG.due, 'date') : undefined;
  const primary = table?.fields.find((f) => f.primary) ?? table?.fields[0];
  const labels = table ? table.fields.filter((f) => f.type === 'singleSelect' && f.id !== list?.id) : [];
  const sections = readSections(list);
  const writable = table?.level === 'write';

  const [records, setRecords] = useState<Rec[]>([]);
  const [loading, setLoading] = useState(true);
  const [theme, setTheme] = useState<'light' | 'dark'>(sdk.theme);
  const [mode, setMode] = useState<'home' | 'triage'>('home');
  const [openList, setOpenList] = useState<string | null>(null);
  const [expandedNow, setExpandedNow] = useState(false);
  const [filter, setFilter] = useState<Record<string, string[]>>({});
  const [selected, setSelected] = useState<ReadonlySet<string>>(() => new Set<string>());
  const [editing, setEditing] = useState<{ id: string; value: string } | null>(null);
  const [orders, setOrders] = useState<Record<string, string[]>>({});
  const [drag, setDragState] = useState<Drag | null>(null);
  const [mobileLists, setMobileLists] = useState(false);
  const [listsOpen, setListsOpen] = useState(true);
  const [leaving, setLeaving] = useState<ReadonlySet<string>>(() => new Set<string>());
  const dragRef = useRef<Drag | null>(null);
  const bodyRef = useRef<HTMLDivElement>(null);
  const seq = useRef(0);

  const setDrag = (next: Drag | null) => {
    dragRef.current = next;
    setDragState(next);
  };

  const reload = useCallback(async () => {
    if (!handle) return;
    const run = ++seq.current;
    try {
      const all = await loadAll(handle);
      if (run === seq.current) setRecords(all);
    } catch (e) {
      toast(errorText(e));
    } finally {
      if (run === seq.current) setLoading(false);
    }
  }, [handle]);

  useEffect(() => {
    if (!handle) return;
    void reload();
    return handle.onChange(() => void reload());
  }, [handle, reload]);

  useEffect(() => sdk.onThemeChange(setTheme), [sdk]);

  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (e.key !== 'Escape') return;
      const target = e.target as HTMLElement | null;
      if (target?.closest('input, textarea, select, [contenteditable=true]')) return;
      if (mobileLists) {
        setMobileLists(false);
        return;
      }
      if (selected.size > 0) setSelected(new Set<string>());
    }
    document.addEventListener('keydown', onKey);
    return () => document.removeEventListener('keydown', onKey);
  }, [mobileLists, selected]);

  const write = useCallback(
    async (action: () => Promise<unknown>): Promise<boolean> => {
      if (!handle || !writable) return false;
      let ok = true;
      try {
        await action();
      } catch (e) {
        ok = false;
        toast(errorText(e));
      }
      await reload();
      return ok;
    },
    [handle, reload, writable],
  );

  const isDone = (rec: Rec) => (done ? rec.fields[done.id] === true : false);
  const valueOf = (rec: Rec) => (list && typeof rec.fields[list.id] === 'string' ? (rec.fields[list.id] as string) : '');
  const filtered = records.filter((rec) => matchesFilter(rec, labels, filter));
  const open = filtered.filter((rec) => !isDone(rec) && !leaving.has(rec.id));
  const triage = filtered.filter((rec) => !isDone(rec) && !valueOf(rec));

  function rowsFor(name: string): Rec[] {
    const base = open.filter((rec) => valueOf(rec) === name);
    const order = orders[name];
    if (!order) return base;
    const byId = new Map(base.map((rec) => [rec.id, rec]));
    const out: Rec[] = [];
    for (const id of order) {
      const rec = byId.get(id);
      if (rec) {
        out.push(rec);
        byId.delete(id);
      }
    }
    return [...out, ...byId.values()];
  }

  const todayRows = sections.core.today ? rowsFor(sections.core.today.name) : [];
  const nowRows = sections.core.now ? rowsFor(sections.core.now.name) : [];
  const laterRows = sections.core.later ? rowsFor(sections.core.later.name) : [];
  const todayAll = sections.core.today ? filtered.filter((rec) => valueOf(rec) === sections.core.today!.name) : [];
  const doneToday = todayAll.filter(isDone).length;

  function pick(name: string | null) {
    setMode('home');
    setOpenList(name);
    setMobileLists(false);
    setExpandedNow(false);
  }

  function openTriage() {
    setMode('triage');
    setMobileLists(false);
    setSelected(new Set<string>());
  }

  async function toggleDone(rec: Rec) {
    if (!handle || !done) return;
    const next = rec.fields[done.id] !== true;
    if (next) {
      setLeaving((prev) => new Set(prev).add(rec.id));
      await new Promise((resolve) => setTimeout(resolve, 160));
    }
    await write(() => handle.update(rec.id, { [done.id]: next }));
    setLeaving((prev) => {
      if (!prev.has(rec.id)) return prev;
      const out = new Set(prev);
      out.delete(rec.id);
      return out;
    });
  }

  function addTask(name: string, title: string) {
    if (!handle || !list || !primary) return;
    const fields: Values = { [primary.id]: title, [list.id]: name };
    if (done) fields[done.id] = false;
    void write(() => handle.create(fields));
  }

  async function saveEdit() {
    const edit = editing;
    if (!edit) return;
    setEditing(null);
    if (!handle || !primary) return;
    const value = edit.value.trim();
    if (!value) return;
    const rec = records.find((r) => r.id === edit.id);
    if (rec && String(rec.fields[primary.id] ?? '') === value) return;
    await write(() => handle.update(edit.id, { [primary.id]: value }));
  }

  function togglePick(id: string) {
    setSelected((prev) => {
      const next = new Set(prev);
      if (!next.delete(id)) next.add(id);
      return next;
    });
  }

  async function bulkMove(name: string) {
    if (!handle || !list) return;
    const ids = [...selected];
    if (ids.length === 0) return;
    const ok = await write(() => handle.updateMany(ids.map((id) => ({ id, fields: { [list.id]: name } }))));
    if (ok) setSelected(new Set<string>());
  }

  async function bulkDone() {
    if (!handle || !done) return;
    const ids = [...selected];
    if (ids.length === 0) return;
    const ok = await write(() => handle.updateMany(ids.map((id) => ({ id, fields: { [done.id]: true } }))));
    if (ok) setSelected(new Set<string>());
  }

  async function bulkDelete() {
    if (!handle) return;
    const ids = [...selected];
    if (ids.length === 0) return;
    const title = ids.length === 1 ? 'Delete this task?' : `Delete ${ids.length} tasks?`;
    const message = ids.length === 1 ? "It can't be brought back." : "They can't be brought back.";
    if (!(await confirm({ title, message, confirmLabel: 'Delete', danger: true }))) return;
    const ok = await write(() => handle.remove(ids));
    if (ok) setSelected(new Set<string>());
  }

  function bulkRename() {
    if (!primary) return;
    const id = [...selected][0];
    if (!id) return;
    const rec = records.find((r) => r.id === id);
    if (!rec) return;
    setSelected(new Set<string>());
    setEditing({ id, value: String(rec.fields[primary.id] ?? '') });
  }

  function targetAt(y: number, id: string): { to: string; index: number } | null {
    const body = bodyRef.current;
    if (!body) return null;
    const all = [...body.querySelectorAll<HTMLElement>('[data-section]')];
    if (all.length === 0) return null;
    const distance = (el: HTMLElement) => {
      const r = el.getBoundingClientRect();
      return y < r.top ? r.top - y : y > r.bottom ? y - r.bottom : 0;
    };
    const section = all.reduce((best, el) => (distance(el) < distance(best) ? el : best));
    const centers = [...section.querySelectorAll<HTMLElement>('[data-row]')]
      .filter((el) => el.dataset.row !== id)
      .map((el) => {
        const r = el.getBoundingClientRect();
        return r.top + r.height / 2;
      });
    let index = 0;
    while (index < centers.length && y > centers[index]) index += 1;
    return { to: section.dataset.section!, index };
  }

  function startDrag(e: ReactPointerEvent<HTMLButtonElement>, rec: Rec, section: string) {
    if (!writable) return;
    e.preventDefault();
    e.stopPropagation();
    e.currentTarget.setPointerCapture(e.pointerId);
    const from = rowsFor(section);
    const d: Drag = { id: rec.id, from: section, to: section, index: from.findIndex((r) => r.id === rec.id) };
    setDrag(d);
  }

  function moveDrag(e: ReactPointerEvent<HTMLButtonElement>) {
    const d = dragRef.current;
    if (!d) return;
    const at = targetAt(e.clientY, d.id);
    if (at && (at.to !== d.to || at.index !== d.index)) setDrag({ ...d, ...at });
  }

  function endDrag() {
    const d = dragRef.current;
    if (!d) return;
    setDrag(null);
    if (!handle || !list) return;
    if (d.from === d.to) {
      const ids = rowsFor(d.from).map((r) => r.id);
      const from = ids.indexOf(d.id);
      if (from === d.index) return;
      ids.splice(from, 1);
      ids.splice(Math.min(d.index, ids.length), 0, d.id);
      setOrders((prev) => ({ ...prev, [d.from]: ids }));
      return;
    }
    // The record API has no move, so only a different section is written (List).
    void write(() => handle.update(d.id, { [list.id]: d.to }));
  }

  const rowProps = {
    primary: primary!,
    doneField: done!,
    dueField: due,
    labelFields: labels,
    selected,
    leaving,
    editing,
    writable,
    onOpen: (rec: Rec) => sdk.openRecord(table!.id, rec.id),
    onPick: togglePick,
    onDone: (rec: Rec) => void toggleDone(rec),
    onEdit: (rec: Rec) => setEditing({ id: rec.id, value: String(rec.fields[primary!.id] ?? '') }),
    onDraft: (value: string) => setEditing((prev) => (prev ? { ...prev, value } : prev)),
    onSave: () => void saveEdit(),
    onCancel: () => setEditing(null),
    onDragStart: startDrag,
    onDragMove: moveDrag,
    onDragEnd: endDrag,
    onDragCancel: () => setDrag(null),
  };

  const nav = (
    <Sidebar
      sections={sections}
      openList={openList}
      home={mode === 'home' && openList === null}
      triageCount={triage.length}
      countOf={(name) => open.filter((rec) => valueOf(rec) === name).length}
      onPick={pick}
      onTriage={openTriage}
      listsOpen={listsOpen}
      setListsOpen={setListsOpen}
    />
  );

  if (!table) {
    return (
      <div className="lb" data-theme={theme}>
        <style>{CSS}</style>
        <Missing
          title="Grant this board a task table"
          body="This app needs one table of tasks. In Edit app, grant a table with write access to all its fields."
        />
      </div>
    );
  }
  if (!list || !done || !primary) {
    const missing = [
      !list && 'a single select field for lists (a field named List, or any single select)',
      !done && 'a checkbox field for done (a field named Done, or any checkbox)',
      !primary && 'a primary field for titles',
    ].filter(Boolean);
    return (
      <div className="lb" data-theme={theme}>
        <style>{CSS}</style>
        <Missing
          title="This board is missing a field"
          body="Grant the fields this board needs, then reload it."
          items={missing as string[]}
        />
      </div>
    );
  }

  const home = mode === 'home' && openList === null;
  const openName = openList;
  const openRows = openName ? rowsFor(openName) : [];
  const heading = home ? 'Today' : (openName ?? 'List');
  const date = new Date().toLocaleDateString('en-GB', { weekday: 'long', day: 'numeric', month: 'long' });

  return (
    <div className={selected.size > 0 ? 'lb lb--selecting' : 'lb'} data-theme={theme}>
      <style>{CSS}</style>
      {mode !== 'triage' && <aside className="lb-nav" aria-label="Life lists">{nav}</aside>}
      <div className="lb-main" ref={bodyRef}>
        {mode === 'triage' ? (
          <Triage
            rows={triage}
            primary={primary}
            list={list}
            sections={sections}
            writable={writable}
            handle={handle!}
            onMove={(id, name) => write(() => handle!.update(id, { [list.id]: name }))}
            onExit={() => {
              setMode('home');
              setOpenList(null);
            }}
          />
        ) : (
          <div className="lb-doc">
            <div className="lb-hd">
              <h1>{heading}</h1>
              {home && <Progress done={doneToday} total={todayAll.length} />}
              <span className="lb-grow" />
              <FilterButton fields={labels} value={filter} onChange={setFilter} />
              <span className="lb-lists-btn"><IconButton icon="layers" label="Lists" onClick={() => setMobileLists(true)} /></span>
              <Button icon="inbox" onClick={openTriage}>
                Triage <Badge tone={triage.length > 0 ? 'accent' : 'default'}>{triage.length}</Badge>
              </Button>
            </div>
            <p className="lb-date">
              {home ? date : `${openRows.length} ${openRows.length === 1 ? 'task' : 'tasks'}`}
              {!writable && <span className="lb-ro"><Icon name="lock" size={12} /> Read only</span>}
            </p>

            {loading && home ? (
              <Loading label="Loading tasks…" />
            ) : home ? (
              <>
                {sections.core.today && (
                  <Section
                    name={sections.core.today.name}
                    rows={todayRows}
                    gap={drag?.to === sections.core.today.name ? drag.index : null}
                    empty="Nothing in Today."
                    rowProps={rowProps}
                    add={writable && <AddRow name={sections.core.today.name} onAdd={addTask} />}
                  />
                )}

                <svg className="lb-sep" viewBox="0 0 600 10" preserveAspectRatio="none" aria-hidden="true">
                  <path d="M0 5 Q 7.5 0 15 5 T 30 5 T 45 5 T 60 5 T 75 5 T 90 5 T 105 5 T 120 5 T 135 5 T 150 5 T 165 5 T 180 5 T 195 5 T 210 5 T 225 5 T 240 5 T 255 5 T 270 5 T 285 5 T 300 5 T 315 5 T 330 5 T 345 5 T 360 5 T 375 5 T 390 5 T 405 5 T 420 5 T 435 5 T 450 5 T 465 5 T 480 5 T 495 5 T 510 5 T 525 5 T 540 5 T 555 5 T 570 5 T 585 5 T 600 5" />
                </svg>

                {sections.core.now && (
                  <>
                    <h2 className="lb-h2">
                      <span className="lb-ic lb-ic--now"><Icon name="bolt" size={20} /></span>
                      Now <span className="lb-count">{nowRows.length}</span>
                    </h2>
                    <Section
                      name={sections.core.now.name}
                      rows={expandedNow ? nowRows : nowRows.slice(0, 3)}
                      gap={drag?.to === sections.core.now.name ? drag.index : null}
                      empty="Nothing in Now."
                      footer={!expandedNow && nowRows.length > 3 ? (
                        <span className="lb-more"><Button variant="ghost" size="sm" onClick={() => setExpandedNow(true)}>{nowRows.length - 3} more</Button></span>
                      ) : null}
                      rowProps={rowProps}
                      add={writable && <AddRow name={sections.core.now.name} onAdd={addTask} />}
                    />
                  </>
                )}

                {sections.core.later && (
                  <>
                    <h2 className="lb-h2 lb-h2--later">
                      <span className="lb-ic lb-ic--later"><Icon name="moon" size={20} /></span>
                      Later <span className="lb-count">{laterRows.length}</span>
                    </h2>
                    <Section
                      name={sections.core.later.name}
                      rows={laterRows}
                      gap={drag?.to === sections.core.later.name ? drag.index : null}
                      empty="Nothing in Later."
                      rowProps={rowProps}
                      add={writable && <AddRow name={sections.core.later.name} onAdd={addTask} />}
                    />
                  </>
                )}
              </>
            ) : openName ? (
              <Section
                name={openName}
                rows={openRows}
                gap={drag?.to === openName ? drag.index : null}
                empty="Nothing here yet."
                rowProps={rowProps}
                add={writable && <AddRow name={openName} onAdd={addTask} />}
              />
            ) : null}

            {selected.size > 0 && (
              <SelectionBar
                count={selected.size}
                sections={sections}
                done={Boolean(done)}
                writable={writable}
                onMove={(name) => void bulkMove(name)}
                onDone={() => void bulkDone()}
                onDelete={() => void bulkDelete()}
                onRename={bulkRename}
                onClear={() => setSelected(new Set<string>())}
              />
            )}
          </div>
        )}
      </div>

      {mobileLists && mode !== 'triage' && (
        <>
          <div className="lb-scrim" aria-hidden="true" onClick={() => setMobileLists(false)} />
          <div className="lb-sheet" role="dialog" aria-label="Life lists">
            <div className="lb-sheet-grab" aria-hidden="true" />
            {nav}
          </div>
        </>
      )}
    </div>
  );
}

// ---- Sidebar, filter and selection -----------------------------------------

function Sidebar({ sections, openList, home, triageCount, countOf, onPick, onTriage, listsOpen, setListsOpen }: {
  sections: Sections;
  openList: string | null;
  home: boolean;
  triageCount: number;
  countOf: (name: string) => number;
  onPick: (name: string | null) => void;
  onTriage: () => void;
  listsOpen: boolean;
  setListsOpen: (open: boolean) => void;
}) {
  const core = sections.core;
  const item = (active: boolean) => (active ? 'lb-nav-item lb-nav-item--on' : 'lb-nav-item');
  return (
    <>
      <button type="button" className={item(home)} onClick={() => onPick(null)}>
        <span className="lb-ic lb-ic--today"><Icon name="sun" /></span> Today
      </button>
      <button type="button" className={item(openList === core.now?.name)} disabled={!core.now} onClick={() => core.now && onPick(core.now.name)}>
        <span className="lb-ic lb-ic--now"><Icon name="bolt" /></span> Now
      </button>
      <button type="button" className={item(openList === core.later?.name)} disabled={!core.later} onClick={() => core.later && onPick(core.later.name)}>
        <span className="lb-ic lb-ic--later"><Icon name="moon" /></span> Later
      </button>
      <button type="button" className="lb-nav-label" aria-expanded={listsOpen} onClick={() => setListsOpen(!listsOpen)}>
        <Icon name="chevron" size={14} /> Lists
      </button>
      {listsOpen && sections.custom.map((choice) => (
        <button key={choice.name} type="button" className={item(openList === choice.name)} onClick={() => onPick(choice.name)}>
          <span className="lb-dot" style={{ background: `var(--tb-tag-${choice.color})` }} aria-hidden="true" />
          {choice.name}
          <span className="lb-count">{countOf(choice.name)}</span>
        </button>
      ))}
      <button type="button" className="lb-nav-item lb-nav-item--triage" onClick={onTriage}>
        <span className="lb-ic lb-ic--triage"><Icon name="inbox" /></span> Triage
        <span className="lb-count">{triageCount}</span>
      </button>
    </>
  );
}

function FilterButton({ fields, value, onChange }: {
  fields: AppField[];
  value: Record<string, string[]>;
  onChange: (value: Record<string, string[]>) => void;
}) {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const count = Object.values(value).reduce((n, names) => n + names.length, 0);
  const groups = fields.filter((f) => (f.choices ?? []).length > 0);

  useEffect(() => {
    if (!open) return;
    function onKey(e: KeyboardEvent) {
      if (e.key !== 'Escape') return;
      e.preventDefault();
      setOpen(false);
    }
    function onDown(e: PointerEvent) {
      if (!root.current?.contains(e.target as Node)) setOpen(false);
    }
    document.addEventListener('keydown', onKey);
    document.addEventListener('pointerdown', onDown, true);
    return () => {
      document.removeEventListener('keydown', onKey);
      document.removeEventListener('pointerdown', onDown, true);
    };
  }, [open]);

  function toggle(field: AppField, name: string) {
    const current = value[field.id] ?? [];
    const next = current.includes(name) ? current.filter((n) => n !== name) : [...current, name];
    const out = { ...value };
    if (next.length === 0) delete out[field.id];
    else out[field.id] = next;
    onChange(out);
  }
  return (
    <div className="lb-filter" ref={root}>
      <Button icon="filter" aria-expanded={open} onClick={() => setOpen(!open)}>
        <span className="lb-filter-text">Filter</span>
        {count > 0 && <Badge tone="accent">{count}</Badge>}
      </Button>
      {open && (
        <div className="lb-fpanel" role="dialog" aria-label="Filter by labels">
          {groups.length === 0 ? (
            <p className="lb-empty">There are no labels to filter by.</p>
          ) : groups.map((field) => (
            <div key={field.id}>
              <div className="lb-fgroup">{field.name}</div>
              {(field.choices ?? []).map((choice) => (
                <div key={choice.name} className="lb-fopt">
                  <Checkbox
                    label={choice.name}
                    checked={(value[field.id] ?? []).includes(choice.name)}
                    onChange={() => toggle(field, choice.name)}
                  />
                </div>
              ))}
            </div>
          ))}
          <div className="lb-filter-clear">
            <Button variant="ghost" size="sm" disabled={count === 0} onClick={() => onChange({})}>Clear</Button>
          </div>
        </div>
      )}
    </div>
  );
}

function SelectionBar({ count, sections, done, writable, onMove, onDone, onDelete, onRename, onClear }: {
  count: number;
  sections: Sections;
  done: boolean;
  writable: boolean;
  onMove: (name: string) => void;
  onDone: () => void;
  onDelete: () => void;
  onRename: () => void;
  onClear: () => void;
}) {
  const custom = sections.custom;
  return (
    <div className="lb-selbar" role="toolbar" aria-label={`${count} selected`}>
      <span className="lb-selbar-n"><b>{count}</b> selected</span>
      {count === 1 && writable && <Button size="sm" onClick={onRename}>Rename</Button>}
      {CORE.map((core) => sections.core[core.key] && (
        <Button key={core.key} size="sm" disabled={!writable} onClick={() => onMove(sections.core[core.key]!.name)}>
          {core.name}
        </Button>
      ))}
      {custom.length > 0 && writable && (
        <MenuButton
          label="Move to list"
          variant="default"
          items={custom.map((choice) => ({ label: choice.name, onSelect: () => onMove(choice.name) }))}
        >
          More lists…
        </MenuButton>
      )}
      {done && <Button size="sm" icon="check" disabled={!writable} onClick={onDone}>Mark done</Button>}
      <Button size="sm" variant="danger" icon="trash" disabled={!writable} onClick={onDelete}>Delete</Button>
      <Button size="sm" variant="ghost" onClick={onClear}>Clear</Button>
    </div>
  );
}

// ---- Rows -------------------------------------------------------------------

interface RowProps {
  primary: AppField;
  doneField: AppField;
  dueField?: AppField;
  labelFields: AppField[];
  selected: ReadonlySet<string>;
  leaving: ReadonlySet<string>;
  editing: { id: string; value: string } | null;
  writable: boolean;
  onOpen: (rec: Rec) => void;
  onPick: (id: string) => void;
  onDone: (rec: Rec) => void;
  onEdit: (rec: Rec) => void;
  onDraft: (value: string) => void;
  onSave: () => void;
  onCancel: () => void;
  onDragStart: (e: ReactPointerEvent<HTMLButtonElement>, rec: Rec, section: string) => void;
  onDragMove: (e: ReactPointerEvent<HTMLButtonElement>) => void;
  onDragEnd: (e: ReactPointerEvent<HTMLButtonElement>) => void;
  onDragCancel: () => void;
}

function Section({ name, rows, gap, empty, footer, add, rowProps }: {
  name: string;
  rows: Rec[];
  gap: number | null;
  empty?: string;
  footer?: ReactNode;
  add?: ReactNode;
  rowProps: RowProps;
}) {
  return (
    <div className="lb-section" data-section={name}>
      <Rows rows={rows} gap={gap} section={name} rowProps={rowProps} />
      {rows.length === 0 && empty && <p className="lb-empty">{empty}</p>}
      {footer}
      {add}
    </div>
  );
}

function Rows({ rows, gap, section, rowProps }: {
  rows: Rec[];
  gap: number | null;
  section: string;
  rowProps: RowProps;
}) {
  return (
    <>
      {rows.map((rec, i) => (
        <Fragment key={rec.id}>
          {gap === i && <div className="lb-gap" aria-hidden="true" />}
          <Row rec={rec} section={section} rowProps={rowProps} />
        </Fragment>
      ))}
      {gap !== null && gap >= rows.length && <div className="lb-gap" aria-hidden="true" />}
    </>
  );
}

function Row({ rec, section, rowProps }: { rec: Rec; section: string; rowProps: RowProps }) {
  const {
    primary, doneField, dueField, labelFields, selected, leaving, editing, writable,
    onOpen, onPick, onDone, onEdit, onDraft, onSave, onCancel, onDragStart, onDragMove, onDragEnd, onDragCancel,
  } = rowProps;
  const title = titleOf(rec, primary);
  const ticked = rec.fields[doneField.id] === true;
  const isSelected = selected.has(rec.id);
  const isEditing = editing?.id === rec.id;
  const press = useRef<{ timer: number; x: number; y: number } | null>(null);
  const longFired = useRef(false);
  const openTimer = useRef<number | null>(null);

  useEffect(() => () => {
    if (openTimer.current) window.clearTimeout(openTimer.current);
  }, []);

  function startLong(e: ReactPointerEvent<HTMLDivElement>) {
    if (e.pointerType === 'mouse') return;
    if ((e.target as HTMLElement).closest('[data-drag-handle], [data-done], [data-edit], [data-pick]')) return;
    longFired.current = false;
    press.current = {
      timer: window.setTimeout(() => {
        longFired.current = true;
        onPick(rec.id);
      }, 450),
      x: e.clientX,
      y: e.clientY,
    };
  }

  function moveLong(e: ReactPointerEvent<HTMLDivElement>) {
    const p = press.current;
    if (!p) return;
    if (Math.hypot(e.clientX - p.x, e.clientY - p.y) > 8) {
      window.clearTimeout(p.timer);
      press.current = null;
    }
  }

  function endLong() {
    const p = press.current;
    press.current = null;
    if (p) window.clearTimeout(p.timer);
    // A long press that didn't end on the title still swallows the click shortly after it.
    if (longFired.current) {
      window.setTimeout(() => {
        longFired.current = false;
      }, 400);
    }
  }

  function titleClick(e: ReactMouseEvent<HTMLButtonElement>) {
    if (longFired.current) {
      longFired.current = false;
      e.preventDefault();
      return;
    }
    if (selected.size > 0 || e.metaKey || e.ctrlKey || e.shiftKey) {
      e.preventDefault();
      onPick(rec.id);
      return;
    }
    // Wait a moment so a double-click edits instead of opening the record first.
    if (openTimer.current) window.clearTimeout(openTimer.current);
    openTimer.current = window.setTimeout(() => {
      openTimer.current = null;
      onOpen(rec);
    }, 220);
  }

  function titleDouble(e: ReactMouseEvent<HTMLButtonElement>) {
    if (!writable) return;
    e.preventDefault();
    if (openTimer.current) window.clearTimeout(openTimer.current);
    openTimer.current = null;
    onEdit(rec);
  }

  function rowClick(e: ReactMouseEvent<HTMLDivElement>) {
    if (longFired.current) {
      longFired.current = false;
      e.preventDefault();
      return;
    }
    if (selected.size === 0) return;
    if ((e.target as HTMLElement).closest('button, input')) return;
    onPick(rec.id);
  }

  return (
    <div
      className={[
        'lb-row',
        ticked ? 'lb-row--done' : '',
        isSelected ? 'lb-row--selected' : '',
        leaving.has(rec.id) ? 'lb-row--leaving' : '',
      ].filter(Boolean).join(' ')}
      data-row={rec.id}
      onClick={rowClick}
      onContextMenu={(e) => e.preventDefault()}
      onPointerDown={startLong}
      onPointerMove={moveLong}
      onPointerUp={endLong}
      onPointerCancel={endLong}
    >
      <button
        type="button"
        data-done
        role="checkbox"
        aria-checked={ticked}
        aria-label={`${doneField.name}: ${title}`}
        className="lb-check"
        disabled={!writable}
        onClick={() => onDone(rec)}
      >
        <span>{ticked && <Icon name="check" size={12} />}</span>
      </button>

      <div className="lb-body">
        {isEditing ? (
          <input
            className="lb-title-input"
            autoFocus
            value={editing.value}
            onChange={(e) => onDraft(e.target.value)}
            onBlur={onCancel}
            onKeyDown={(e) => {
              e.stopPropagation();
              if (e.key === 'Enter' && !e.nativeEvent.isComposing) {
                e.preventDefault();
                onSave();
              } else if (e.key === 'Escape') {
                e.preventDefault();
                onCancel();
              }
            }}
          />
        ) : (
          <button
            type="button"
            className="lb-title"
            title={title}
            onClick={titleClick}
            onDoubleClick={titleDouble}
          >
            {title}
          </button>
        )}
        <MetaLine rec={rec} dueField={dueField} labelFields={labelFields} />
      </div>

      <button
        type="button"
        data-pick
        role="checkbox"
        aria-checked={isSelected}
        aria-label={`Select ${title}`}
        className="lb-pick"
        onClick={() => onPick(rec.id)}
      >
        <span>{isSelected && <Icon name="check" size={11} />}</span>
      </button>

      {writable && (
        <button type="button" data-edit className="lb-edit" aria-label={`Edit ${title}`} onClick={() => onEdit(rec)}>
          <Icon name="pencil" size={14} />
        </button>
      )}

      <button
        type="button"
        data-drag-handle
        className="lb-handle"
        aria-label={`Drag ${title}`}
        title="Drag to reorder or move"
        disabled={!writable}
        onPointerDown={(e) => onDragStart(e, rec, section)}
        onPointerMove={onDragMove}
        onPointerUp={onDragEnd}
        onPointerCancel={onDragCancel}
      >
        <Icon name="drag" size={14} />
      </button>
    </div>
  );
}

function MetaLine({ rec, dueField, labelFields }: {
  rec: Rec;
  dueField?: AppField;
  labelFields: AppField[];
}) {
  const bits: ReactNode[] = [];
  if (dueField) {
    const value = rec.fields[dueField.id];
    if (typeof value === 'string' && value) {
      const text = dueText(value);
      bits.push(
        <span key={dueField.id} className={text.startsWith('overdue') ? 'lb-overdue' : undefined}>
          {text}
        </span>,
      );
    }
  }
  for (const field of labelFields) {
    const value = rec.fields[field.id];
    if (typeof value !== 'string' || !value) continue;
    const choice = field.choices?.find((c) => c.name === value);
    bits.push(
      <span
        key={field.id}
        className="lb-tag"
        style={choice ? { background: `var(--tb-tag-${choice.color})`, color: `var(--tb-tag-${choice.color}-fg)` } : undefined}
      >
        {value}
      </span>,
    );
  }
  return bits.length > 0 ? <div className="lb-meta">{bits}</div> : null;
}

function AddRow({ name, onAdd }: { name: string; onAdd: (name: string, title: string) => void }) {
  const [open, setOpen] = useState(false);
  const [draft, setDraft] = useState('');
  const input = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (open) input.current?.focus();
  }, [open]);

  if (!open) {
    return (
      <button type="button" className="lb-add" onClick={() => setOpen(true)}>
        <Icon name="plus" size={20} />
        <span>New task</span>
      </button>
    );
  }
  return (
    <label className="lb-add lb-add--input">
      <Icon name="plus" size={20} />
      <span className="lb-sr">New task</span>
      <input
        ref={input}
        value={draft}
        placeholder="New task, press Enter to save"
        onChange={(e) => setDraft(e.target.value)}
        onBlur={() => {
          setOpen(false);
          setDraft('');
        }}
        onKeyDown={(e) => {
          if (e.key === 'Escape') {
            e.stopPropagation();
            setOpen(false);
            setDraft('');
          }
          if (e.key !== 'Enter' || e.nativeEvent.isComposing || !draft.trim()) return;
          e.preventDefault();
          const title = draft.trim();
          setDraft('');
          setOpen(false);
          onAdd(name, title);
        }}
      />
    </label>
  );
}

// ---- Triage -----------------------------------------------------------------

function Triage({ rows, primary, list, sections, writable, handle, onMove, onExit }: {
  rows: Rec[];
  primary: AppField;
  list: AppField;
  sections: Sections;
  writable: boolean;
  handle: Handle;
  onMove: (id: string, name: string) => Promise<boolean>;
  onExit: () => void;
}) {
  const [handled, setHandled] = useState<ReadonlySet<string>>(() => new Set<string>());
  const [skipped, setSkipped] = useState<ReadonlySet<string>>(() => new Set<string>());
  const [created, setCreated] = useState<string | null>(null);
  const [working, setWorking] = useState(false);
  const [more, setMore] = useState(false);
  const base = useRef(rows.length).current;

  const queue = rows.filter((rec) => !handled.has(rec.id));
  const current = queue[0];
  const index = base - queue.length + 1;

  useEffect(() => {
    if (!current) {
      setCreated(null);
      return;
    }
    let live = true;
    setCreated(null);
    handle.get(current.id).then(
      (res) => {
        if (live) setCreated(res.meta?.createdAt ?? null);
      },
      () => {},
    );
    return () => {
      live = false;
    };
  }, [current?.id, handle]);

  function mark(id: string, skip: boolean) {
    setHandled((prev) => new Set(prev).add(id));
    if (skip) setSkipped((prev) => new Set(prev).add(id));
  }

  async function move(name: string) {
    if (!current || !writable || working) return;
    setWorking(true);
    const ok = await onMove(current.id, name);
    if (ok) mark(current.id, false);
    setWorking(false);
  }

  function skip() {
    if (!current) return;
    mark(current.id, true);
  }

  function restart() {
    setHandled((prev) => {
      const next = new Set(prev);
      for (const id of skipped) next.delete(id);
      return next;
    });
    setSkipped(new Set<string>());
  }

  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (e.metaKey || e.ctrlKey || e.altKey) return;
      const target = e.target as HTMLElement | null;
      if (target?.closest?.('input, textarea, select, [contenteditable=true]')) return;
      if (e.key === 'Escape') {
        e.preventDefault();
        onExit();
        return;
      }
      if (!current) return;
      const key = e.key.toLowerCase();
      const choice = key === '1' ? sections.core.today : key === '2' ? sections.core.now : key === '3' ? sections.core.later : undefined;
      if (choice) {
        e.preventDefault();
        void move(choice.name);
      } else if (key === 's') {
        e.preventDefault();
        skip();
      }
    }
    document.addEventListener('keydown', onKey);
    return () => document.removeEventListener('keydown', onKey);
  });

  const createdDate = created
    ? new Date(created).toLocaleDateString('en-GB', { day: 'numeric', month: 'short' })
    : '';
  const custom = sections.custom;

  return (
    <section className="lb-tri" aria-label="Triage">
      <header className="lb-tri-top">
        <span className="lb-cap">Triage</span>
        {current && <span className="lb-mono">{index} of {base}</span>}
        {!writable && <span className="lb-ro"><Icon name="lock" size={12} /> Read only</span>}
        <span className="lb-grow" />
        <IconButton icon="close" label="Close triage (Esc)" onClick={onExit} />
      </header>

      {current ? (
        <>
          <div className="lb-tri-body">
            <h1 className="lb-tri-title">{titleOf(current, primary)}</h1>
            {createdDate && <div className="lb-tri-meta">Created {createdDate}</div>}
          </div>

          <div className="lb-big3">
            {CORE.map((core) => {
              const choice = sections.core[core.key];
              return (
                <button
                  key={core.key}
                  type="button"
                  className={`lb-big lb-big--${core.key}`}
                  disabled={!choice || !writable || working}
                  onClick={() => choice && void move(choice.name)}
                >
                  <span className="lb-ic"><Icon name={core.icon} size={20} /></span>
                  <span>{core.name}</span>
                  <span className="lb-grow" />
                  <span className="lb-key">{core.hint}</span>
                </button>
              );
            })}
          </div>

          {custom.length > 0 && (
            <>
              <button type="button" className="lb-more-lists" aria-expanded={more} onClick={() => setMore(!more)}>
                <Icon name="chevron" size={14} /> More lists
              </button>
              {more && (
                <div className="lb-other">
                  {custom.map((choice) => (
                    <button
                      key={choice.name}
                      type="button"
                      className="lb-other-btn"
                      disabled={!writable || working}
                      onClick={() => void move(choice.name)}
                    >
                      <span className="lb-dot" style={{ background: `var(--tb-tag-${choice.color})` }} aria-hidden="true" />
                      {choice.name}
                    </button>
                  ))}
                </div>
              )}
            </>
          )}

          <footer className="lb-tri-foot">
            <span className="lb-cap">{list.name}</span>
            <span className="lb-grow" />
            <Button disabled={working} onClick={skip}>
              Skip <span className="lb-key">s</span>
            </Button>
          </footer>
        </>
      ) : skipped.size > 0 ? (
        <div className="lb-tri-done">
          <EmptyState
            icon="inbox"
            title={`${skipped.size} skipped`}
            action={<div className="lb-tri-actions"><Button variant="primary" onClick={restart}>Go through them again</Button><Button onClick={onExit}>Back to the board</Button></div>}
          >
            They are still waiting in Triage.
          </EmptyState>
        </div>
      ) : (
        <div className="lb-tri-done">
          <EmptyState icon="check" title="All sorted." action={<Button onClick={onExit}>Back to the board</Button>}>
            Nothing is waiting in Triage.
          </EmptyState>
        </div>
      )}
    </section>
  );
}

function Progress({ done, total }: { done: number; total: number }) {
  const radius = 22;
  const circumference = 2 * Math.PI * radius;
  const offset = total > 0 ? circumference * (1 - done / total) : circumference;
  return (
    <span className="lb-ring" aria-label={`${done} of ${total} done`}>
      <svg width="48" height="48" viewBox="0 0 48 48" aria-hidden="true">
        <circle className="lb-ring-bg" cx="24" cy="24" r={radius} strokeWidth="4" />
        <circle className="lb-ring-fg" cx="24" cy="24" r={radius} strokeWidth="4" strokeDasharray={circumference} strokeDashoffset={offset} />
      </svg>
      <span className="lb-ring-lbl">{done}/{total}</span>
    </span>
  );
}

function Missing({ title, body, items }: { title: string; body: string; items?: string[] }) {
  return (
    <div className="lb-missing">
      <EmptyState
        icon="warning"
        title={title}
        action={items && items.length > 0 ? <ul>{items.map((item) => <li key={item}>{item}</li>)}</ul> : undefined}
      >
        {body}
      </EmptyState>
    </div>
  );
}

// ---- Styles -----------------------------------------------------------------

const CSS = `
.lb {
  display: flex; height: 100vh; min-height: 100vh; overflow: hidden;
  background: var(--tb-bg); color: var(--tb-text);
  font-family: 'Geist Variable', 'Geist', ui-sans-serif, system-ui, -apple-system, sans-serif;
  font-size: var(--tb-fs-md); line-height: 1.5; -webkit-font-smoothing: antialiased;
}
/* :where() keeps these resets weaker than @tabula/ui's own classes. */
:where(.lb) *, :where(.lb) *::before, :where(.lb) *::after { box-sizing: border-box; }
:where(.lb) :where(button, input) { font: inherit; color: inherit; }
:where(.lb) button { padding: 0; border: 0; background: none; cursor: pointer; }
:where(.lb) :where(h1, h2, p) { margin: 0; }
.lb .lb-sr { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); white-space: nowrap; }
.lb-grow { flex: 1 1 auto; min-width: 0; }
.lb-i { flex: none; }
.lb-ic { display: inline-grid; place-items: center; flex: none; width: 16px; color: var(--tb-text-3); }
.lb-ic--today { color: var(--tb-star); }
.lb-ic--now { color: var(--tb-tag-green-fg); }
.lb-ic--later { color: var(--tb-tag-purple-fg); }
.lb-ic--triage { color: var(--tb-text-3); }
.lb-dot { flex: none; width: 8px; height: 8px; margin: 0 4px; border-radius: 50%; background: var(--tb-tag-gray); }
.lb-count { color: var(--tb-text-3); font: 400 var(--tb-fs-sm) 'Geist Mono Variable', 'Geist Mono', ui-monospace, monospace; }
.lb-mono { color: var(--tb-text-3); font: 400 var(--tb-fs-sm) 'Geist Mono Variable', 'Geist Mono', ui-monospace, monospace; }
.lb-cap { color: var(--tb-text-2); font-size: var(--tb-fs-sm); font-weight: 500; letter-spacing: .08em; text-transform: uppercase; }

.lb-nav { flex: none; width: 220px; display: flex; flex-direction: column; gap: 2px; align-content: start; padding: 20px 12px; border-right: 1px solid var(--tb-line); background: var(--tb-bg-subtle); overflow-y: auto; }
.lb-nav-item { display: flex; align-items: center; gap: 8px; width: 100%; height: 36px; padding: 0 8px; border-radius: 8px; color: var(--tb-text-2); font-size: var(--tb-fs-md); text-align: left; white-space: nowrap; }
.lb-nav-item:hover, .lb-nav-item--on { background: var(--tb-bg-muted); color: var(--tb-text); }
.lb-nav-item:disabled { opacity: .45; cursor: default; }
.lb-nav-item .lb-count { margin-left: auto; }
.lb-nav-label { display: flex; align-items: center; gap: 4px; width: 100%; height: 34px; margin-top: 8px; padding: 0 8px; color: var(--tb-text-2); font-size: var(--tb-fs-md); text-align: left; }
.lb-nav-label:hover { color: var(--tb-text); }
.lb-nav-label svg { transition: transform .18s; }
.lb-nav-label[aria-expanded='false'] svg { transform: rotate(-90deg); }
.lb-nav-item--triage { margin-top: 12px; border-top: 1px solid var(--tb-line-soft); border-radius: 0; height: 40px; }

.lb-main { flex: 1; min-width: 0; min-height: 0; overflow-x: hidden; overflow-y: auto; overscroll-behavior: contain; background: var(--tb-bg); }
.lb-doc { width: 100%; max-width: 860px; padding: 32px 40px 64px; }
.lb-hd { display: flex; align-items: center; gap: 16px; min-width: 0; }
.lb-hd h1 { min-width: 0; font-size: 44px; line-height: 1.1; letter-spacing: -.025em; font-weight: 700; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.lb-date { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; margin: 8px 0 48px; color: var(--tb-text-2); font-size: var(--tb-fs-lg); }
.lb-ro { display: inline-flex; align-items: center; gap: 4px; padding: 1px 8px; border: 1px solid var(--tb-line); border-radius: 999px; color: var(--tb-text-3); font-size: var(--tb-fs-xs); font-weight: 500; }

.lb-ring { position: relative; display: inline-grid; place-items: center; flex: none; }
.lb-ring svg { transform: rotate(-90deg); }
.lb-ring-bg { fill: none; stroke: var(--tb-bg-active); }
.lb-ring-fg { fill: none; stroke: var(--tb-accent); stroke-linecap: round; transition: stroke-dashoffset .4s ease; }
.lb-ring-lbl { position: absolute; color: var(--tb-text-2); font: 600 var(--tb-fs-sm) 'Geist Mono Variable', 'Geist Mono', ui-monospace, monospace; }


.lb-section { display: flex; flex-direction: column; margin-left: -8px; }
.lb-row { position: relative; display: flex; align-items: flex-start; gap: 12px; min-height: 40px; padding: 8px; border-radius: 8px; user-select: none; -webkit-user-select: none; -webkit-touch-callout: none; transition: opacity .18s, background-color .15s; }
.lb-row:hover { background: var(--tb-bg-subtle); }
.lb-row--selected, .lb-row--selected:hover { background: color-mix(in srgb, var(--tb-accent) 12%, transparent); }
.lb-row--leaving { opacity: 0; }
.lb-row--done .lb-title { color: var(--tb-text-3); text-decoration: line-through; }
.lb-check { display: grid; place-items: center; flex: none; width: 24px; height: 24px; margin-top: 1px; }
.lb-check > span { display: grid; place-items: center; width: 20px; height: 20px; border: 1.7px solid var(--tb-line-strong); border-radius: 50%; color: transparent; transition: background-color .15s, border-color .15s; }
.lb-check:hover:not(:disabled) > span { border-color: var(--tb-accent); }
.lb-check[aria-checked='true'] > span { border-color: var(--tb-accent); background: var(--tb-accent); color: var(--tb-on-accent); }
.lb-check:disabled { opacity: .55; cursor: default; }
.lb-body { flex: 1; min-width: 0; display: flex; flex-direction: column; }
.lb-title { display: inline; align-self: flex-start; max-width: 100%; color: var(--tb-text); font-size: 15px; line-height: 1.5; text-align: left; overflow-wrap: anywhere; cursor: pointer; }
.lb-title:hover { color: var(--tb-accent); }
.lb-title-input { width: 100%; height: 28px; padding: 0 8px; border: 1px solid var(--tb-line-strong); border-radius: 4px; background: var(--tb-bg); color: var(--tb-text); font-size: 15px; outline: none; }
.lb-meta { display: flex; align-items: center; flex-wrap: wrap; gap: 2px 12px; margin-top: 2px; color: var(--tb-text-3); font-size: 12px; }
.lb-meta > span { display: inline-flex; align-items: center; gap: 4px; min-width: 0; }
.lb-overdue { color: var(--tb-warn-text); }
.lb-tag { padding: 0 6px; border-radius: 999px; background: var(--tb-tag-gray); color: var(--tb-tag-gray-fg); font-size: var(--tb-fs-xs); line-height: 18px; }
.lb-pick, .lb-edit, .lb-handle { display: grid; place-items: center; flex: none; height: 32px; color: var(--tb-text-3); opacity: 0; }
.lb-pick { width: 24px; }
.lb-pick > span { display: grid; place-items: center; width: 18px; height: 18px; border: 1.5px solid var(--tb-line-strong); border-radius: 4px; color: transparent; }
.lb-pick[aria-checked='true'] { opacity: 1; }
.lb-pick[aria-checked='true'] > span { border-color: var(--tb-accent); background: var(--tb-accent); color: var(--tb-on-accent); }
.lb-edit { width: 28px; }
.lb-handle { width: 28px; cursor: grab; touch-action: none; }
.lb-handle:active { cursor: grabbing; }
.lb-handle:disabled { display: none; }
.lb-row:hover .lb-pick, .lb-row:hover .lb-edit, .lb-row:hover .lb-handle,
.lb-row--selected .lb-pick, .lb-pick:focus-visible, .lb-edit:focus-visible, .lb-handle:focus-visible { opacity: 1; }

.lb-sep { display: block; width: 100%; height: 10px; margin: 24px 0 16px; fill: none; stroke: var(--tb-line-strong); stroke-width: 1.5; }
.lb-h2 { display: flex; align-items: center; gap: 8px; margin: 0 0 8px; font-size: calc(20px * var(--tb-scale)); line-height: 1.2; letter-spacing: -.015em; font-weight: 700; }
.lb-h2--later { margin-top: 48px; }
.lb-empty { margin: 0; padding: 8px; color: var(--tb-text-3); font-size: var(--tb-fs-md); }
.lb-more { align-self: flex-start; min-height: 32px; margin: 0 0 4px 36px; padding: 0 4px; color: var(--tb-text-2); font-size: var(--tb-fs-md); }
.lb-more:hover { color: var(--tb-text); }
.lb-gap { flex: none; height: 36px; margin: 2px 0; border: 1px dashed var(--tb-line-dash); border-radius: 8px; background: var(--tb-bg-subtle); }

.lb-add { display: flex; align-items: center; gap: 12px; width: 100%; min-height: 40px; padding: 8px; border-radius: 8px; color: var(--tb-text-3); font-size: var(--tb-fs-lg); text-align: left; }
.lb-add:hover { color: var(--tb-text); }
.lb-add svg { color: var(--tb-accent); }
.lb-add--input { box-shadow: inset 0 0 0 1px var(--tb-line-strong); background: var(--tb-bg); color: var(--tb-text-2); }
.lb-add input { flex: 1; min-width: 0; height: 28px; border: 0; outline: none; background: transparent; color: var(--tb-text); }

.lb-filter { position: relative; flex: none; }
.lb-fopt { display: flex; align-items: center; min-height: 32px; padding: 0 8px; border-radius: 4px; }
.lb-fopt:hover { background: var(--tb-bg-muted); }
.lb-fopt .tb-ui-check { flex: 1; min-height: 32px; }
.lb-filter-clear { margin-top: 4px; padding-top: 4px; border-top: 1px solid var(--tb-line-soft); }
.lb-lists-btn { display: none; }
.lb-fpanel { position: absolute; right: 0; top: calc(100% + 6px); z-index: 21; width: 260px; max-width: calc(100vw - 24px); max-height: 330px; overflow: auto; padding: 4px; border: 1px solid var(--tb-line); border-radius: 10px; background: var(--tb-bg); box-shadow: var(--tb-shadow); }
.lb-fgroup { padding: 8px 8px 4px; color: var(--tb-text-3); font-size: var(--tb-fs-xs); font-weight: 600; letter-spacing: .06em; text-transform: uppercase; }

.lb-selbar { position: sticky; bottom: 12px; z-index: 5; display: flex; align-items: center; flex-wrap: wrap; gap: 8px; width: max-content; max-width: 100%; margin-top: 24px; padding: 8px; border: 1px solid var(--tb-line-strong); border-radius: 12px; background: var(--tb-bg); box-shadow: var(--tb-shadow); }
.lb-selbar-n { padding: 0 8px; color: var(--tb-text-2); font-size: var(--tb-fs-md); }
.lb-selbar-n b { color: var(--tb-text); }

.lb-tri { display: flex; flex-direction: column; min-height: 100%; max-width: 760px; margin: 0 auto; padding: 32px 24px 80px; }
.lb-tri-top { display: flex; align-items: center; gap: 12px; min-height: 40px; }
.lb-tri-body { margin-top: 40px; }
.lb-tri-title { font-size: 44px; line-height: 1.05; letter-spacing: -.03em; font-weight: 700; overflow-wrap: anywhere; }
.lb-tri-meta { margin-top: 12px; color: var(--tb-text-3); font-size: var(--tb-fs-sm); }
.lb-big3 { display: flex; gap: 8px; margin-top: 32px; }
.lb-big { display: flex; align-items: center; gap: 8px; flex: 1; min-width: 0; height: 48px; padding: 0 12px; border: 1px solid var(--tb-line); border-radius: 12px; background: var(--tb-bg-subtle); color: var(--tb-text); font-size: var(--tb-fs-xl); font-weight: 500; text-align: left; }
.lb-big:hover:not(:disabled) { border-color: var(--tb-line-strong); background: var(--tb-bg-muted); }
.lb-big:disabled { opacity: .5; cursor: default; }
.lb-big--today .lb-ic { color: var(--tb-star); }
.lb-big--now .lb-ic { color: var(--tb-tag-green-fg); }
.lb-big--later .lb-ic { color: var(--tb-tag-purple-fg); }
.lb-key { flex: none; padding: 0 5px; border: 1px solid var(--tb-line); border-radius: 4px; color: var(--tb-text-3); font: 400 var(--tb-fs-xs) 'Geist Mono Variable', 'Geist Mono', ui-monospace, monospace; line-height: 18px; }
.lb-more-lists { display: inline-flex; align-items: center; gap: 4px; align-self: flex-start; height: 34px; margin-top: 12px; padding: 0 4px; color: var(--tb-text-2); font-size: var(--tb-fs-md); }
.lb-more-lists:hover { color: var(--tb-text); }
.lb-more-lists svg { transition: transform .18s; }
.lb-more-lists[aria-expanded='true'] svg { transform: rotate(180deg); }
.lb-other { display: flex; flex-wrap: wrap; gap: 4px; margin-top: 8px; }
.lb-other-btn { display: inline-flex; align-items: center; gap: 8px; height: 36px; padding: 0 12px 0 8px; border: 1px solid var(--tb-line); border-radius: 8px; background: var(--tb-bg-subtle); color: var(--tb-text); font-size: var(--tb-fs-md); }
.lb-other-btn:hover:not(:disabled) { border-color: var(--tb-line-strong); }
.lb-other-btn:disabled { opacity: .5; cursor: default; }
.lb-tri-foot { display: flex; align-items: center; gap: 16px; margin-top: auto; padding-top: 16px; border-top: 1px solid var(--tb-line); }
.lb-tri-done .tb-ui-empty { border: 0; }
.lb-tri-done { display: grid; justify-items: center; gap: 12px; margin: auto; padding: 40px 0; text-align: center; }
.lb-tri-actions { display: flex; flex-wrap: wrap; justify-content: center; gap: 8px; margin-top: 8px; }

.lb-missing { display: grid; justify-items: center; gap: 12px; max-width: 520px; margin: 12vh auto 0; padding: 24px; text-align: center; }
.lb-missing ul { margin: 0; padding-left: 20px; color: var(--tb-text-2); text-align: left; }

.lb-scrim { position: fixed; inset: 0; z-index: 60; background: var(--tb-scrim-strong); }
.lb-sheet { position: fixed; left: 0; right: 0; bottom: 0; z-index: 61; display: grid; gap: 2px; max-height: 70dvh; padding: 12px 16px calc(24px + env(safe-area-inset-bottom, 0px)); border-radius: 16px 16px 0 0; background: var(--tb-bg); box-shadow: var(--tb-shadow); overflow-y: auto; }
.lb-sheet-grab { width: 42px; height: 4px; margin: 0 auto 8px; border-radius: 2px; background: var(--tb-line-strong); }
.lb-sheet .lb-nav-item { height: 46px; border-top: 1px solid var(--tb-line-soft); border-radius: 0; font-size: var(--tb-fs-lg); }
.lb-sheet .lb-nav-item:first-of-type { border-top: 0; }
.lb-sheet .lb-nav-label { height: 46px; font-size: var(--tb-fs-lg); }

@media (max-width: 767px) {
  .lb-nav { display: none; }
  .lb-lists-btn { display: inline-flex; }
  .lb-filter-text { display: none; }
  .lb-doc { padding: 12px 16px 96px; }
  .lb-hd { gap: 8px; }
  .lb-hd h1 { font-size: 34px; }
  .lb-ring svg { width: 40px; height: 40px; }
  .lb-date { margin: 4px 0 16px; font-size: var(--tb-fs-md); }
  .lb-check { width: 44px; height: 44px; margin-top: -8px; }
  .lb-title { font-size: var(--tb-fs-lg); }
  .lb-pick, .lb-edit, .lb-handle { opacity: .55; }
  .lb-pick, .lb-edit { width: 40px; height: 44px; }
  .lb-handle { width: 44px; height: 44px; }
  .lb-add { min-height: 44px; }
  .lb-more { min-height: 44px; }
  .lb-tri { min-height: 100%; padding: 16px 16px 48px; }
  .lb-tri-body { margin-top: 32px; }
  .lb-tri-title { font-size: 34px; }
  .lb-big3 { gap: 6px; }
  .lb-big { flex-direction: column; justify-content: center; gap: 4px; height: 80px; padding: 0 4px; font-size: var(--tb-fs-lg); }
  .lb-big .lb-grow, .lb-big .lb-key { display: none; }
  .lb-more-lists, .lb-other-btn { min-height: 44px; }
  .lb-selbar { width: 100%; bottom: 8px; }
}

@media (max-width: 600px) {
  /* The row's controls give way to selection mode: long-press to start, tap to toggle. */
  .lb-pick, .lb-edit, .lb-handle { display: none; }
  .lb--selecting .lb-pick { display: grid; opacity: 1; }
  .lb-row { min-height: 44px; }
  .lb-title { font-size: 16px; }
  .lb-selbar { gap: 6px; }
}
`;

// ---- Entry ------------------------------------------------------------------

export default function mount(root: HTMLElement, tabula: Sdk) {
  const react = createRoot(root);
  react.render(<App sdk={tabula} />);
  return () => react.unmount();
}
