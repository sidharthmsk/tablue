import { useEffect, useMemo, useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { Button, EmptyState, Field, FieldInput, Grid, IconButton, Input, Loading, Page, ProgressBar, Section, Stat, toast } from '@tabula/ui';

/**
 * Habits: a week of check cells per habit, and a year heatmap behind each one
 * (#138). Two tables: habits (a name, a group, a priority) and check-ins (one
 * row per habit and day, its name written as "Read · 12 Nov" so a grid reads).
 *
 * Nothing here names a table or a field ID: the table with a link field is the
 * check-ins, the other is the habits, and fields are found by name then by
 * type. A second install (on `Habits 2`) and a renamed field both keep working.
 */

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

interface Rec {
  id: string;
  fields: Record<string, unknown>;
}

interface Page {
  records: Rec[];
  cursor: string | null;
  total: number;
}

interface Handle {
  readonly level: 'read' | 'write';
  list(query?: Record<string, unknown>): Promise<Page>;
  create(fields: Record<string, unknown>): Promise<Rec>;
  update(id: string, fields: Record<string, unknown>): Promise<Rec>;
  remove(ids: string | string[]): Promise<void>;
  onChange(fn: () => void): () => void;
}

interface Sdk {
  readonly tables: AppTable[];
  table(id: string): Handle;
}

/** How many check-ins a page holds, and how many pages are loaded at most. */
const PAGE = 500;
const MAX_PAGES = 10;
/** How many weeks the year heatmap shows. */
const WEEKS = 53;
/** How many days the completion rate covers. */
const RATE_DAYS = 90;

// ---- Dates ------------------------------------------------------------------

const pad = (n: number) => String(n).padStart(2, '0');

/** A local day as `YYYY-MM-DD`: local, so a cell is the day the person is in. */
function iso(date: Date): string {
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
}

function parseDay(day: string): Date {
  const [y, m, d] = day.split('-').map(Number);
  return new Date(y, (m ?? 1) - 1, d ?? 1);
}

function addDays(date: Date, n: number): Date {
  const out = new Date(date.getFullYear(), date.getMonth(), date.getDate());
  out.setDate(out.getDate() + n);
  return out;
}

/** The Monday of the week containing `date`, `back` weeks earlier. */
function mondayOf(date: Date, back = 0): Date {
  const day = new Date(date.getFullYear(), date.getMonth(), date.getDate());
  return addDays(day, -((day.getDay() + 6) % 7) - back * 7);
}

// ---- Pure helpers -----------------------------------------------------------

/** The first field with this name and type, else the first field of that type. */
function pickField(table: AppTable, name: string, type: string): AppField | undefined {
  const lower = name.trim().toLowerCase();
  const named = table.fields.find((f) => f.name.trim().toLowerCase() === lower);
  if (named && named.type === type) return named;
  return table.fields.find((f) => f.type === type);
}

/** A named single select, else the first one that isn't `skip`. */
function pickSelect(fields: AppField[], name: string, skip?: string): AppField | undefined {
  const lower = name.trim().toLowerCase();
  const named = fields.find((f) => f.type === 'singleSelect' && f.name.trim().toLowerCase() === lower);
  if (named && named.id !== skip) return named;
  return fields.find((f) => f.type === 'singleSelect' && f.id !== skip);
}

function text(value: unknown): string {
  return typeof value === 'string' ? value : '';
}

/** A link field's first record ID: reads are lists, even for one record. */
function linked(value: unknown): string {
  if (Array.isArray(value)) return typeof value[0] === 'string' ? value[0] : '';
  return typeof value === 'string' ? value : '';
}

function message(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

const SHORT_DAY = new Intl.DateTimeFormat(undefined, { day: 'numeric', month: 'short' });
const LONG_DAY = new Intl.DateTimeFormat(undefined, { weekday: 'short', day: 'numeric', month: 'short', year: 'numeric' });

/**
 * A week (Mon–Sun) counts when it has at least one check-in; a streak breaks
 * only after a full week with none; the current week never breaks it.
 */
function streak(days: Set<string>, today: Date): number {
  let n = 0;
  for (let w = 0; ; w++) {
    const start = mondayOf(today, w);
    const end = addDays(start, 6);
    const hit = [...days].some((d) => d >= iso(start) && d <= iso(end));
    if (hit) n++;
    else if (w > 0) break;
  }
  return n;
}

interface Group {
  key: string;
  name: string;
  habits: Rec[];
}

/** Habits by group, in the choices' order, with ungrouped habits last. */
function groupHabits(habits: Rec[], group: AppField | undefined): Group[] {
  if (!group) return [{ key: '', name: '', habits }];
  const out: Group[] = (group.choices ?? []).map((c) => ({ key: c.name, name: c.name, habits: [] }));
  const none: Rec[] = [];
  for (const habit of habits) {
    const value = text(habit.fields[group.id]);
    if (!value) {
      none.push(habit);
      continue;
    }
    let at = out.find((g) => g.key === value);
    if (!at) {
      at = { key: value, name: value, habits: [] };
      out.push(at);
    }
    at.habits.push(habit);
  }
  if (none.length > 0) out.push({ key: '', name: 'Ungrouped', habits: none });
  return out;
}

/** The choice behind a field's current value. */
function choiceOf(field: AppField | undefined, value: unknown): Choice | undefined {
  const name = text(value);
  return name ? field?.choices?.find((c) => c.name === name) : undefined;
}

// ---- The pieces -------------------------------------------------------------

/** Not a <form>: the app frame's sandbox blocks form submission, so Enter and Add are handled here. */
function AddHabit({ onAdd, onCancel }: { onAdd: (name: string) => void; onCancel: () => void }) {
  const [name, setName] = useState('');
  const row = useRef<HTMLDivElement>(null);
  useEffect(() => row.current?.querySelector('input')?.focus(), []);
  function add() {
    const value = name.trim();
    if (!value) return;
    onAdd(value);
    setName('');
  }
  return (
    <div ref={row} className="hb-add">
      <Input
        aria-label="New habit"
        placeholder="New habit"
        value={name}
        onChange={(e) => setName(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === 'Enter' && !e.nativeEvent.isComposing) add();
          else if (e.key === 'Escape') onCancel();
        }}
      />
      <Button variant="primary" size="sm" disabled={!name.trim()} onMouseDown={(e) => e.preventDefault()} onClick={add}>Add</Button>
      <Button variant="ghost" size="sm" onClick={onCancel}>Cancel</Button>
    </div>
  );
}

/** The week containing today, Monday first, as check cells. */
function Week({ habit, days, today, checks, onToggle, writable }: {
  habit: Rec;
  days: string[];
  today: string;
  checks: Map<string, Rec>;
  onToggle: (habit: Rec, day: string) => void;
  writable: boolean;
}) {
  return (
    <div className="hb-week" role="group" aria-label="This week">
      {days.map((day) => {
        const on = checks.has(`${habit.id}|${day}`);
        const future = day > today;
        const label = `${LONG_DAY.format(parseDay(day))}${on ? ', checked' : ''}`;
        return (
          <button
            key={day}
            type="button"
            className={`hb-cell${on ? ' hb-cell--on' : ''}${day === today ? ' hb-cell--today' : ''}`}
            title={label}
            aria-label={label}
            aria-pressed={on}
            disabled={future || !writable}
            onClick={() => onToggle(habit, day)}
          >
            {parseDay(day).getDate()}
          </button>
        );
      })}
    </div>
  );
}

function HabitDetail({ habit, fields, days, today, onBack }: {
  habit: Rec;
  fields: { habits: Handle; title: AppField; group: AppField | undefined; priority: AppField | undefined };
  days: Set<string>;
  today: Date;
  onBack: () => void;
}) {
  const { habits, title, group, priority } = fields;
  const name = text(habit.fields[title.id]) || 'Untitled habit';

  const weeks = useMemo(() => {
    const start = mondayOf(today, WEEKS - 1);
    const out: string[][] = [];
    for (let w = 0; w < WEEKS; w++) {
      const week: string[] = [];
      for (let d = 0; d < 7; d++) week.push(iso(addDays(start, w * 7 + d)));
      out.push(week);
    }
    return out;
  }, [today]);

  const checked = useMemo(() => {
    const from = iso(addDays(today, -(RATE_DAYS - 1)));
    const to = iso(today);
    return [...days].filter((d) => d >= from && d <= to).length;
  }, [days, today]);

  const rate = ((checked / RATE_DAYS) * 100).toFixed(1);
  const current = streak(days, today);

  function save(field: AppField, value: unknown) {
    habits.update(habit.id, { [field.id]: value }).catch((e) => toast(message(e)));
  }

  return (
    <Page title={name} actions={<Button icon="chevronLeft" onClick={onBack}>Back</Button>}>
      {(group || priority) && (
        <div className="hb-selects">
          {[group, priority].map((f) => f && (
            <Field key={f.id} label={f.name}>
              <FieldInput field={f} value={habit.fields[f.id] ?? null} onChange={(v) => save(f, v)} disabled={habits.level !== 'write'} />
            </Field>
          ))}
        </div>
      )}

      <Grid min={160} gap={3}>
        <Stat label={current === 1 ? 'Week streak' : 'Weeks streak'} value={current} />
        <Stat label={`Last ${RATE_DAYS} days`} value={`${rate}%`} hint={<ProgressBar value={checked} max={RATE_DAYS} label={`Last ${RATE_DAYS} days`} color="green" />} />
        <Stat label={days.size === 1 ? 'Check-in' : 'Check-ins'} value={days.size} />
      </Grid>

      <Section title="The year">
        <div className="hb-heat" role="img" aria-label={`${name}: ${days.size} check-ins over the last year`}>
          {weeks.map((week) => (
            <div key={week[0]} className="hb-wk">
              {week.map((day) => (
                <span
                  key={day}
                  className={`hb-hc${days.has(day) ? ' hb-hc--on' : ''}`}
                  title={LONG_DAY.format(parseDay(day))}
                />
              ))}
            </div>
          ))}
        </div>
      </Section>
    </Page>
  );
}

// ---- The app ----------------------------------------------------------------

function App({ sdk }: { sdk: Sdk }) {
  // Two granted tables: the one with a link field is the check-ins.
  const checkinsTable = sdk.tables.find((t) => t.fields.some((f) => f.type === 'link'));
  const habitsTable = sdk.tables.find((t) => t.id !== checkinsTable?.id) ?? sdk.tables[0];
  const checkins = checkinsTable ? sdk.table(checkinsTable.id) : null;
  const habits = habitsTable ? sdk.table(habitsTable.id) : null;

  const title = habitsTable?.fields.find((f) => f.primary) ?? habitsTable?.fields[0];
  const group = habitsTable ? pickSelect(habitsTable.fields, 'Group') : undefined;
  const priority = habitsTable ? pickSelect(habitsTable.fields, 'Priority', group?.id) : undefined;

  const checkinName = checkinsTable?.fields.find((f) => f.primary) ?? checkinsTable?.fields[0];
  const habitLink = checkinsTable ? pickField(checkinsTable, 'Habit', 'link') : undefined;
  const dayField = checkinsTable ? pickField(checkinsTable, 'Day', 'date') : undefined;
  const trackable = Boolean(checkins && habitLink && dayField);
  const writable = checkins?.level === 'write';

  const [habitList, setHabitList] = useState<Rec[]>([]);
  const [checkList, setCheckList] = useState<Rec[]>([]);
  const [openId, setOpenId] = useState<string | null>(null);
  const [adding, setAdding] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [problem, setProblem] = useState<string | null>(null);

  const today = useMemo(() => new Date(), []);
  const todayIso = iso(today);
  const week = useMemo(() => Array.from({ length: 7 }, (_, i) => iso(addDays(mondayOf(today), i))), [today]);

  /** habit|day → the check-in, so a cell knows both its state and what to delete. */
  const checks = useMemo(() => {
    const map = new Map<string, Rec>();
    if (!habitLink || !dayField) return map;
    for (const check of checkList) {
      const habit = linked(check.fields[habitLink.id]);
      const day = text(check.fields[dayField.id]);
      if (habit && day) map.set(`${habit}|${day}`, check);
    }
    return map;
  }, [checkList, habitLink?.id, dayField?.id]);

  async function reload() {
    if (!habits) return;
    try {
      const habitPage = await habits.list({ limit: 500 });
      setHabitList(habitPage.records);
      let all: Rec[] = [];
      if (checkins && habitLink && dayField) {
        let cursor: string | null = null;
        do {
          const page = await checkins.list({
            fields: [checkinName?.id, habitLink.id, dayField.id].filter(Boolean),
            sort: [{ field: dayField.id, dir: 'asc' }],
            limit: PAGE,
            cursor: cursor ?? undefined,
          });
          all = all.concat(page.records);
          cursor = page.cursor;
        } while (cursor && all.length < PAGE * MAX_PAGES);
      }
      setCheckList(all);
      setProblem(null);
    } catch (e) {
      setProblem(message(e));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    void reload();
  }, [habits, checkins, habitLink?.id, dayField?.id]);

  useEffect(() => {
    if (!habits) return;
    const offs = [habits.onChange(() => void reload())];
    if (checkins) offs.push(checkins.onChange(() => void reload()));
    return () => offs.forEach((off) => off());
  }, [habits, checkins, habitLink?.id, dayField?.id]);

  const groups = useMemo(() => groupHabits(habitList, group), [habitList, group]);
  const open = habitList.find((h) => h.id === openId);
  const openDays = useMemo(() => {
    const days = new Set<string>();
    if (!open) return days;
    for (const key of checks.keys()) {
      const [habit, day] = key.split('|');
      if (habit === open.id) days.add(day);
    }
    return days;
  }, [checks, open?.id]);

  const doneToday = habitList.filter((h) => checks.has(`${h.id}|${todayIso}`)).length;

  async function toggle(habit: Rec, day: string) {
    if (!trackable || !checkins || !habitLink || !dayField || !writable) return;
    const at = checks.get(`${habit.id}|${day}`);
    try {
      if (at) {
        await checkins.remove(at.id);
      } else {
        const name = text(habit.fields[title?.id ?? '']) || 'Habit';
        await checkins.create({
          ...(checkinName ? { [checkinName.id]: `${name} · ${SHORT_DAY.format(parseDay(day))}` } : {}),
          [habitLink.id]: [habit.id],
          [dayField.id]: day,
        });
      }
    } catch (e) {
      toast(message(e));
    }
  }

  async function addHabit(name: string, key: string) {
    if (!habits || !title) return;
    try {
      await habits.create({ [title.id]: name, ...(group && key ? { [group.id]: key } : {}) });
      await reload();
      setAdding(null);
    } catch (e) {
      toast(message(e));
    }
  }

  if (!habitsTable || !title) {
    return (
      <Page width="narrow">
        <EmptyState icon="warning" title="This app has no habit table.">Grant it a table with a text field in Edit app.</EmptyState>
      </Page>
    );
  }

  if (open) {
    return (
      <HabitDetail
        habit={open}
        fields={{ habits: habits!, title, group, priority }}
        days={openDays}
        today={today}
        onBack={() => setOpenId(null)}
      />
    );
  }

  return (
    <Page title="Habits" subtitle={loading ? undefined : `${doneToday} of ${habitList.length} done today`}>
      {loading && <Loading />}
      {problem && <EmptyState icon="warning" title="Couldn't load habits">{problem}</EmptyState>}
      {!problem && !loading && habitList.length === 0 && !group && (
        <EmptyState icon="check" title="No habits yet" action={<Button variant="primary" icon="plus" onClick={() => setAdding('')}>Add a habit</Button>}>
          Add something you want to do every week.
        </EmptyState>
      )}
      {!loading && !problem && groups.map((g) => {
        const canAdd = g.key !== '' || !group;
        if (!group && habitList.length === 0 && adding === null) return null;
        return (
          <Section
            key={g.key || 'none'}
            title={g.name || undefined}
            actions={g.name && canAdd ? <IconButton icon="plus" label={`Add a habit to ${g.name}`} onClick={() => setAdding(g.key)} /> : undefined}
          >
            <div className="hb-rows">
              {g.habits.map((habit) => {
                const mark = choiceOf(priority, habit.fields[priority?.id ?? '']);
                return (
                  <div key={habit.id} className="hb-row">
                    <button type="button" className="hb-name" onClick={() => setOpenId(habit.id)}>
                      {mark && <span className={`hb-dot hb-dot--${mark.color}`} title={mark.name} aria-hidden="true" />}
                      <span>{text(habit.fields[title.id]) || 'Untitled habit'}</span>
                    </button>
                    {trackable ? (
                      <Week habit={habit} days={week} today={todayIso} checks={checks} onToggle={(h, d) => void toggle(h, d)} writable={writable} />
                    ) : (
                      <span className="tb-meta">Needs a check-ins table</span>
                    )}
                  </div>
                );
              })}
              {adding === g.key || (!group && adding === '') ? (
                <AddHabit onAdd={(name) => void addHabit(name, g.key)} onCancel={() => setAdding(null)} />
              ) : (
                canAdd && <div className="hb-add-row"><Button variant="ghost" size="sm" icon="plus" onClick={() => setAdding(g.key)}>Add a habit</Button></div>
              )}
            </div>
          </Section>
        );
      })}
    </Page>
  );
}

// ---- Styles -----------------------------------------------------------------

// The week cells and the year heatmap are this app's own; the rest is @tabula/ui.
const CSS = `
.hb-rows { display: flex; flex-direction: column; }
.hb-row { display: flex; align-items: center; gap: 12px; min-height: 44px; border-bottom: 1px solid var(--tb-line-soft); }
.hb-name { flex: 1; min-width: 0; display: flex; align-items: center; gap: 8px; padding: 0; border: 0; background: none; color: inherit; font: inherit; text-align: left; cursor: pointer; }
.hb-name > span:last-child { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
.hb-name:hover > span:last-child { text-decoration: underline; text-underline-offset: 3px; }
.hb-dot { flex: none; width: 8px; height: 8px; border-radius: 50%; background: var(--tb-tag-gray-fg); }
${['blue', 'green', 'orange', 'purple', 'red', 'yellow'].map((c) => `.hb-dot--${c} { background: var(--tb-tag-${c}-fg); }`).join('\n')}
.hb-week { flex: none; display: grid; grid-template-columns: repeat(7, 28px); gap: 4px; }
.hb-cell { width: 28px; height: 28px; padding: 0; border: 1px solid var(--tb-line); border-radius: 7px; background: var(--tb-bg); color: var(--tb-text-3); font: inherit; font-size: 11px; cursor: pointer; }
.hb-cell:hover:not(:disabled) { border-color: var(--tb-line-strong); background: var(--tb-bg-muted); }
.hb-cell--on { border-color: var(--tb-tag-green-fg); background: var(--tb-tag-green); color: var(--tb-tag-green-fg); font-weight: 650; }
.hb-cell--today { box-shadow: 0 0 0 2px var(--tb-accent-soft); border-color: var(--tb-accent); color: var(--tb-text); }
.hb-cell--on.hb-cell--today { color: var(--tb-tag-green-fg); }
.hb-cell:disabled { opacity: .4; cursor: default; }
.hb-add { display: flex; align-items: center; gap: 6px; min-height: 44px; }
.hb-add > .tb-input { flex: 1; min-width: 0; }
.hb-add-row { padding-top: 4px; }
.hb-selects { display: flex; flex-wrap: wrap; gap: 16px; }
.hb-selects > .tb-ui-field { width: auto; min-width: 180px; }
.hb-heat { display: flex; gap: 3px; overflow-x: auto; padding-bottom: 6px; }
.hb-wk { display: grid; grid-template-rows: repeat(7, 11px); gap: 3px; }
.hb-hc { width: 11px; height: 11px; border-radius: 2px; background: var(--tb-bg-active); box-shadow: inset 0 0 0 1px var(--tb-line-soft); }
.hb-hc--on { background: var(--tb-tag-green); box-shadow: inset 0 0 0 1px var(--tb-tag-green-fg); }

@media (max-width: 640px) {
  .hb-week { grid-template-columns: repeat(7, minmax(0, 1fr)); gap: 3px; }
  .hb-cell { width: 100%; height: 32px; border-radius: 6px; }
  .hb-row { gap: 8px; }
  .hb-heat { padding-bottom: 10px; }
}
`;

// ---- Entry ------------------------------------------------------------------

export default function mount(root: HTMLElement, tabula: Sdk) {
  const react = createRoot(root);
  react.render(
    <>
      <style>{CSS}</style>
      <App sdk={tabula} />
    </>,
  );
  return () => react.unmount();
}
