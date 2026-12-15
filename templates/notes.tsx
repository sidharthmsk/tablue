import { useEffect, useMemo, useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { TaskItem, TaskList } from '@tiptap/extension-list';
import { Markdown } from '@tiptap/markdown';
import { EditorContent, useEditor } from '@tiptap/react';
import StarterKit from '@tiptap/starter-kit';
import { Button, choiceOptions, confirm, EmptyState, IconButton, Loading, markdownText, MenuButton, SearchInput, Select, toast } from '@tabula/ui';

/**
 * Notes: a rail of notes on the left, one as a page on the right (#138).
 *
 * The page is a tiptap editor over a Markdown `longText` field, saved 800 ms
 * after typing stops. The rail searches the server and groups by a single
 * select when the table has one. Nothing here names a table or a field ID: the
 * app reads `tabula.tables[0]` and finds its fields by name, then by type, so a
 * second install (on `Notes 2`) and a renamed field both keep working.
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

/** How long typing pauses before a field saves. */
const SAVE_DELAY = 800;
/** How many notes the rail holds at once. */
const LIMIT = 200;
/** How long the search box waits before asking the server. */
const SEARCH_DELAY = 200;

// ---- Pure helpers -----------------------------------------------------------

/** The first field with this name and type, else the first field of that type. */
function pickField(table: AppTable, name: string, type: string): AppField | undefined {
  const lower = name.trim().toLowerCase();
  const named = table.fields.find((f) => f.name.trim().toLowerCase() === lower);
  if (named && named.type === type) return named;
  return table.fields.find((f) => f.type === type);
}

/** Without the blank lines an empty first or last block leaves around the Markdown. */
function tidy(markdown: string): string {
  return markdown.replace(/^\n+/, '').trimEnd();
}

/** Markdown as one short line for the rail. */
function snippet(markdown: string): string {
  const text = markdownText(markdown);
  return text.length > 120 ? `${text.slice(0, 120).trimEnd()}…` : text;
}

function text(value: unknown): string {
  return typeof value === 'string' ? value : '';
}

function message(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

interface Group {
  key: string;
  name: string;
  records: Rec[];
}

/** Notes by folder, in the choices' order, with anything else after and the empty last. */
function group(records: Rec[], folder: AppField | undefined): Group[] {
  if (!folder) return [{ key: '', name: '', records }];
  const out: Group[] = (folder.choices ?? []).map((c) => ({ key: c.name, name: c.name, records: [] }));
  const none: Rec[] = [];
  for (const record of records) {
    const value = text(record.fields[folder.id]);
    if (!value) {
      none.push(record);
      continue;
    }
    let at = out.find((g) => g.key === value);
    if (!at) {
      at = { key: value, name: value, records: [] };
      out.push(at);
    }
    at.records.push(record);
  }
  if (none.length > 0) out.push({ key: '', name: 'No folder', records: none });
  return out.filter((g) => g.records.length > 0);
}

// ---- The page ---------------------------------------------------------------

/**
 * One note's page: the title, the folder and the editor. Mounted with a key of
 * the note's ID, so switching notes builds a new editor from the right body.
 */
function NotePage({ handle, note, fields, onClose, onDeleted }: {
  handle: Handle;
  note: Rec;
  fields: { title: AppField; body: AppField | undefined; folder: AppField | undefined };
  onClose: () => void;
  onDeleted: () => void;
}) {
  const { title, body, folder } = fields;
  const [titleValue, setTitleValue] = useState(text(note.fields[title.id]));
  const [status, setStatus] = useState<'saved' | 'unsaved' | 'saving' | 'error'>('saved');
  const titleRef = useRef<HTMLInputElement>(null);

  // The newest unsaved fields, the timer that will save them, and whether a save is on its way.
  const pending = useRef<Record<string, unknown> | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const inflight = useRef(false);

  async function flush() {
    timer.current = null;
    if (inflight.current || pending.current === null) return;
    const values = pending.current;
    pending.current = null;
    inflight.current = true;
    setStatus('saving');
    let failed = false;
    try {
      await handle.update(note.id, values);
    } catch (e) {
      failed = true;
      pending.current = { ...values, ...(pending.current ?? {}) };
      setStatus('error');
      toast(message(e));
    } finally {
      inflight.current = false;
    }
    if (failed) return;
    if (pending.current !== null) void flush();
    else setStatus('saved');
  }

  /** Saves `values` after a pause; a second call merges into the first. */
  function queue(values: Record<string, unknown>) {
    pending.current = { ...(pending.current ?? {}), ...values };
    setStatus('unsaved');
    if (timer.current) clearTimeout(timer.current);
    timer.current = setTimeout(() => void flush(), SAVE_DELAY);
  }

  function saveNow() {
    if (timer.current) clearTimeout(timer.current);
    void flush();
  }

  // Leaving the note or the app saves what is left without waiting.
  useEffect(() => () => {
    if (timer.current) clearTimeout(timer.current);
    if (pending.current !== null) {
      const values = pending.current;
      pending.current = null;
      void handle.update(note.id, values).catch(() => {});
    }
  }, []);

  async function remove() {
    if (!(await confirm({ title: 'Delete this note?', message: "It can't be brought back.", confirmLabel: 'Delete', danger: true }))) return;
    try {
      if (timer.current) clearTimeout(timer.current);
      pending.current = null;
      await handle.remove(note.id);
      onDeleted();
    } catch (e) {
      toast(message(e));
    }
  }

  return (
    <section className="nt-page" aria-label="Note">
      <header className="nt-bar">
        <span className="nt-back"><IconButton icon="chevronLeft" label="All notes" onClick={onClose} /></span>
        <input
          ref={titleRef}
          className="nt-title"
          aria-label="Title"
          placeholder="Untitled"
          value={titleValue}
          onChange={(e) => {
            setTitleValue(e.target.value);
            queue({ [title.id]: e.target.value });
          }}
          onBlur={saveNow}
        />
        {folder && (
          <Select
            label={folder.name}
            value={text(note.fields[folder.id]) || null}
            options={[{ value: '', label: 'No folder' }, ...choiceOptions(folder)]}
            placeholder="No folder"
            onChange={(v) => queue({ [folder.id]: v || null })}
          />
        )}
        <span className={`nt-status nt-status--${status}`} role="status">
          {status === 'saving' ? 'Saving…' : status === 'unsaved' ? 'Unsaved' : status === 'error' ? "Couldn't save" : 'Saved'}
        </span>
        <IconButton icon="trash" label="Delete note" onClick={() => void remove()} />
      </header>
      <div className="nt-scroll">
        <div className="nt-doc">
          {body ? (
            <NoteEditor key={note.id} field={body} content={text(note.fields[body.id])} onChange={(markdown) => queue({ [body.id]: markdown })} />
          ) : (
            <EmptyState icon="notes" title="Nowhere to write">This table has no Body field. Add a long text field called Body.</EmptyState>
          )}
        </div>
      </div>
    </section>
  );
}

/** The Markdown body: headings, lists, to-dos, quotes, code, rules and links. */
function NoteEditor({ field, content, onChange }: { field: AppField; content: string; onChange: (markdown: string) => void }) {
  const changed = useRef(onChange);
  changed.current = onChange;
  // Made once: the editor keeps its own content after mount, and a new note remounts it.
  const [extensions] = useState(() => [
    StarterKit.configure({ heading: { levels: [1, 2, 3] } }),
    TaskList,
    TaskItem.configure({ nested: true }),
    Markdown,
  ]);
  const editor = useEditor({
    extensions,
    content,
    contentType: 'markdown',
    editorProps: { attributes: { class: 'tb-markdown note-prose', spellcheck: 'true', 'aria-label': field.name } },
    onUpdate: ({ editor: e }) => changed.current(tidy(e.getMarkdown())),
    immediatelyRender: true,
  });
  return <EditorContent editor={editor} />;
}

// ---- The app ----------------------------------------------------------------

function App({ sdk }: { sdk: Sdk }) {
  const table = sdk.tables[0];
  const handle = table ? sdk.table(table.id) : null;
  const title = table?.fields.find((f) => f.primary) ?? table?.fields[0];
  const body = table ? pickField(table, 'Body', 'longText') : undefined;
  const folder = table ? pickField(table, 'Folder', 'singleSelect') : undefined;

  const [notes, setNotes] = useState<Rec[]>([]);
  const [open, setOpen] = useState<Rec | null>(null);
  const [query, setQuery] = useState('');
  const [search, setSearch] = useState('');
  const [loading, setLoading] = useState(true);
  const [problem, setProblem] = useState<string | null>(null);
  const searchRef = useRef('');
  searchRef.current = search;

  const fieldIds = useMemo(() => [title?.id, body?.id, folder?.id].filter(Boolean).join(','), [title?.id, body?.id, folder?.id]);

  async function reload(forQuery = searchRef.current) {
    if (!handle) return;
    const ids = fieldIds ? fieldIds.split(',') : [];
    try {
      const page = await handle.list({ fields: ids, search: forQuery || undefined, limit: LIMIT });
      setNotes(page.records);
      setProblem(null);
      setOpen((prev) => (prev ? (page.records.find((r) => r.id === prev.id) ?? prev) : prev));
    } catch (e) {
      setProblem(message(e));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    if (!handle) return;
    return handle.onChange(() => void reload(searchRef.current));
  }, [handle]);

  // The search waits for a pause before it asks the server.
  useEffect(() => {
    const t = setTimeout(() => setSearch(query.trim()), SEARCH_DELAY);
    return () => clearTimeout(t);
  }, [query]);

  useEffect(() => {
    if (handle) void reload(search);
  }, [search]);

  const groups = useMemo(() => group(notes, folder), [notes, folder]);
  const rowTitle = (record: Rec) => text(record.fields[title?.id ?? '']) || 'Untitled';

  async function create() {
    if (!handle || !title) return;
    try {
      const record = await handle.create({ [title.id]: 'Untitled' });
      await reload();
      setOpen(record);
      setQuery('');
    } catch (e) {
      toast(message(e));
    }
  }

  async function remove(record: Rec) {
    if (!handle) return;
    if (!(await confirm({ title: `Delete “${rowTitle(record)}”?`, message: "It can't be brought back.", confirmLabel: 'Delete', danger: true }))) return;
    try {
      await handle.remove(record.id);
      if (open?.id === record.id) setOpen(null);
      await reload();
    } catch (e) {
      toast(message(e));
    }
  }

  if (!table || !title) {
    return (
      <div className="nt-empty">
        <EmptyState icon="warning" title="This app has no table.">Grant it a table with a text field in Edit app.</EmptyState>
      </div>
    );
  }

  return (
    <div className={open ? 'nt nt--reading' : 'nt'}>
      <aside className="nt-rail" aria-label="Notes">
        <div className="nt-rail-hd">
          <SearchInput placeholder="Search notes" value={query} onChange={setQuery} />
          <Button variant="primary" icon="plus" onClick={() => void create()}>New note</Button>
        </div>
        <div className="nt-list">
          {problem && <p className="tb-meta nt-problem">{problem}</p>}
          {!problem && loading && <Loading />}
          {!problem && !loading && notes.length === 0 && (
            <p className="tb-meta nt-empty-list">
              {search ? `No notes match “${search}”.` : 'No notes yet. New note writes the first one.'}
            </p>
          )}
          {groups.map((g) => (
            <div key={g.key || 'none'} className="nt-group">
              {g.name && <h2 className="nt-group-hd">{g.name}</h2>}
              {g.records.map((record) => (
                <div key={record.id} className="nt-row-wrap">
                  <button
                    type="button"
                    className={open?.id === record.id ? 'nt-row nt-row--on' : 'nt-row'}
                    onClick={() => setOpen(record)}
                  >
                    <span className="nt-row-main">
                      <span className="nt-row-title">{rowTitle(record)}</span>
                      <span className="nt-row-snip">{snippet(text(record.fields[body?.id ?? ''])) || 'Empty'}</span>
                    </span>
                  </button>
                  <span className="nt-row-more">
                    <MenuButton label={`Actions for ${rowTitle(record)}`} items={[{ label: 'Delete', icon: 'trash', danger: true, onSelect: () => void remove(record) }]} />
                  </span>
                </div>
              ))}
            </div>
          ))}
        </div>
      </aside>
      {open ? (
        <NotePage
          key={open.id}
          handle={handle!}
          note={open}
          fields={{ title, body, folder }}
          onClose={() => setOpen(null)}
          onDeleted={() => setOpen(null)}
        />
      ) : (
        <section className="nt-page nt-page--empty" aria-label="Note">
          {body ? (
            <EmptyState icon="notes" title="No note open" action={<Button icon="plus" onClick={() => void create()}>New note</Button>}>Pick a note on the left, or write a new one.</EmptyState>
          ) : (
            <EmptyState icon="notes" title="Nowhere to write">This table has no Body field. Add a long text field called Body.</EmptyState>
          )}
        </section>
      )}
    </div>
  );
}

// ---- Styles -----------------------------------------------------------------

// The two-pane layout is this app's own; controls come from @tabula/ui and the page body uses its .tb-markdown styles.
const CSS = `
.nt { display: flex; height: 100vh; min-height: 0; background: var(--tb-bg); color: var(--tb-text); }
.nt-rail { flex: none; width: 280px; display: flex; flex-direction: column; min-height: 0; border-right: 1px solid var(--tb-line); background: var(--tb-bg-subtle); }
.nt-rail-hd { display: grid; gap: 8px; padding: 12px; border-bottom: 1px solid var(--tb-line-soft); }
.nt-rail-hd .tb-ui-search { min-width: 0; }
.nt-list { flex: 1; min-height: 0; overflow-y: auto; padding: 6px; }
.nt-group { margin-bottom: 10px; }
.nt-group-hd { margin: 8px 6px 4px; color: var(--tb-text-3); font-size: var(--tb-fs-xs); font-weight: 600; letter-spacing: .06em; text-transform: uppercase; }
.nt-row-wrap { position: relative; }
.nt-row { display: flex; align-items: center; gap: 8px; width: 100%; padding: 7px 34px 7px 8px; border: 0; border-radius: 8px; background: none; color: inherit; font: inherit; text-align: left; cursor: pointer; }
.nt-row:hover, .nt-row--on { background: var(--tb-bg-hover); }
.nt-row-main { flex: 1; min-width: 0; display: grid; gap: 1px; }
.nt-row-title { overflow: hidden; font-weight: 550; white-space: nowrap; text-overflow: ellipsis; }
.nt-row-snip { overflow: hidden; color: var(--tb-text-3); font-size: var(--tb-fs-sm); white-space: nowrap; text-overflow: ellipsis; }
.nt-row-more { position: absolute; top: 50%; right: 2px; transform: translateY(-50%); opacity: 0; }
.nt-row-wrap:hover .nt-row-more, .nt-row-more:focus-within, .nt-row-more:has([aria-expanded='true']) { opacity: 1; }
.nt-empty-list, .nt-problem { margin: 12px 8px; line-height: 1.5; }
.nt-page { flex: 1; min-width: 0; display: flex; flex-direction: column; background: var(--tb-bg); }
.nt-page--empty { align-items: center; justify-content: center; padding: 24px; }
.nt-bar { flex: none; display: flex; align-items: center; gap: 10px; min-height: 52px; padding: 8px 16px; border-bottom: 1px solid var(--tb-line-soft); }
.nt-title { flex: 1; min-width: 0; border: 0; outline: none; background: none; color: var(--tb-text); font: inherit; font-size: 22px; font-weight: 650; letter-spacing: -.01em; }
.nt-title::placeholder { color: var(--tb-text-3); }
.nt-bar .tb-select { max-width: 180px; }
.nt-status { flex: none; color: var(--tb-text-3); font-size: var(--tb-fs-sm); white-space: nowrap; }
.nt-status--error { color: var(--tb-tag-red-fg); }
.nt-back { display: none; }
.nt-scroll { flex: 1; min-height: 0; overflow-y: auto; }
.nt-doc { width: 100%; max-width: 760px; margin: 0 auto; padding: 28px 40px 120px; }
.nt-empty { display: grid; place-content: center; height: 100vh; padding: 24px; }
.note-prose { min-height: 320px; outline: none; font-size: 15px; line-height: 1.65; overflow-wrap: anywhere; }
.note-prose hr.ProseMirror-selectednode { outline: 2px solid var(--tb-cell-ring); outline-offset: 3px; }
.note-prose a { cursor: text; }

@media (max-width: 767px) {
  .nt-rail { width: 100%; border-right: 0; }
  .nt--reading .nt-rail { display: none; }
  .nt:not(.nt--reading) .nt-page { display: none; }
  .nt-doc { padding: 16px 16px 96px; }
  .nt-bar { flex-wrap: wrap; gap: 6px; padding: 8px 12px; }
  .nt-back { display: inline-flex; }
  .nt-title { flex: 1 1 100%; font-size: 20px; }
  .nt-status { margin-left: auto; }
  .note-prose { font-size: 16px; }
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
