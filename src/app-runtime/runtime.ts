/**
 * The runtime every app frame loads (apps spec §3): it reports errors, waits for
 * the workspace's `init`, and hands the app its SDK client. All data goes over
 * a MessagePort to the workspace page, which makes the real requests.
 */
import { watchPointerModality } from '../ui/pointerModality.ts';
import { session } from './session.ts';
import { isDark, type AppField, type AppMember, type AppTableSchema, type AppUser, type CallMethod, type FrameHello, type FrameInit, type ThemeName, type ToFrame, type ToParent, type WireError } from './protocol.ts';

// An app's own buttons behave like the workspace's: no focus bar after a click, rings for the keyboard.
watchPointerModality();

export class TabulaError extends Error {
  readonly code: string;
  readonly path?: string;
  constructor(code: string, message: string, path?: string) {
    super(message);
    this.name = 'TabulaError';
    this.code = code;
    this.path = path;
  }
}

type Values = Record<string, unknown>;
type Unsubscribe = () => void;

export interface TableHandle {
  /** The granted table's name. */
  readonly name: string;
  /** 'write' when create, update and remove work. */
  readonly level: 'read' | 'write';
  /** The granted fields, in the table's field order. */
  readonly fields: AppField[];
  /** A granted field by its name (case-insensitive) or ID. */
  field(nameOrId: string): AppField | undefined;
  list(query?: Values): Promise<unknown>;
  get(recordId: string): Promise<unknown>;
  create(fields: Values | Values[]): Promise<unknown>;
  update(recordId: string, fields: Values): Promise<unknown>;
  updateMany(updates: { id: string; fields: Values }[]): Promise<unknown>;
  remove(ids: string | string[]): Promise<void>;
  groups(query: Values): Promise<unknown>;
  aggregate(query: Values): Promise<unknown>;
  /** Stores a file for an attachment field and returns it, ready to put in that field with create or update. */
  upload(fieldId: string, file: Blob, name?: string): Promise<unknown>;
  onChange(fn: () => void): Unsubscribe;
}

export interface Tabula {
  /** The granted tables' schemas, in grant order. */
  readonly tables: AppTableSchema[];
  table(tableId: string): TableHandle;
  openRecord(tableId: string, recordId: string): void;
  toast(text: string): void;
  /** Opens a web, mailto or tel link in a new tab. Call it from a click. */
  openUrl(url: string): void;
  readonly theme: 'light' | 'dark';
  onThemeChange(fn: (theme: 'light' | 'dark') => void): Unsubscribe;
  readonly user: AppUser;
  /** Everyone in the workspace: user field values are their IDs. */
  readonly users: readonly AppMember[];
  readonly app: { id: string; version: number };
  /** True on Home, where the frame grows to fit the app; false on its own page. */
  readonly fit: boolean;
}

type Mount = (root: HTMLElement, tabula: Tabula) => void | (() => void) | Promise<void | (() => void)>;

function hello(msg: FrameHello) {
  window.parent.postMessage(msg, '*');
}

// ---- Errors, with lines from the app's source --------------------------------

const script = document.querySelector<HTMLScriptElement>('script[data-line]');
const firstLine = Number(script?.dataset.line ?? 1);
let sourceLines: number[][] | null | undefined;

/** Decodes the inline source map's mappings: for each generated line, `[col, sourceLine]` pairs. */
function mappings(): number[][] | null {
  if (sourceLines !== undefined) return sourceLines;
  sourceLines = null;
  const m = script?.textContent?.match(/\/\/# sourceMappingURL=data:application\/json;(?:charset=utf-8;)?base64,([A-Za-z0-9+/=]+)/);
  if (!m) return null;
  try {
    const map = JSON.parse(new TextDecoder().decode(Uint8Array.from(atob(m[1]), (c) => c.charCodeAt(0)))) as { mappings: string };
    const chars = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
    const state = [0, 0, 0, 0];
    sourceLines = map.mappings.split(';').map((line) => {
      state[0] = 0;
      const out: number[] = [];
      for (const seg of line.split(',')) {
        if (!seg) continue;
        const vals: number[] = [];
        let shift = 0, value = 0;
        for (const ch of seg) {
          const digit = chars.indexOf(ch);
          value += (digit & 31) << shift;
          if (digit & 32) shift += 5;
          else {
            vals.push(value & 1 ? -(value >>> 1) : value >>> 1);
            shift = 0;
            value = 0;
          }
        }
        for (let i = 0; i < Math.min(vals.length, 4); i++) state[i] += vals[i];
        if (vals.length >= 4) out.push(state[0], state[2]);
      }
      return out;
    });
  } catch {
    sourceLines = null;
  }
  return sourceLines;
}

/** The source line for a line and column of the page, or undefined outside the app's module. */
function sourceLine(pageLine: number, col: number): number | undefined {
  const generated = pageLine - firstLine;
  if (generated < 0) return undefined;
  const lines = mappings();
  const segs = lines?.[generated];
  if (!segs || segs.length === 0) return lines ? undefined : generated + 1;
  let best = segs[1];
  for (let i = 0; i < segs.length; i += 2) if (segs[i] <= col) best = segs[i + 1];
  return best + 1;
}

/** The first stack frame in the app's own module (the page's URL). */
function lineFromStack(stack: string | undefined): number | undefined {
  if (!stack) return undefined;
  const page = location.href.split('#')[0];
  for (const l of stack.split('\n')) {
    const at = l.lastIndexOf(page);
    if (at < 0) continue;
    const m = l.slice(at + page.length).match(/^:(\d+):(\d+)/);
    if (m) return sourceLine(Number(m[1]), Number(m[2]) - 1);
  }
  return undefined;
}

function report(error: unknown, line?: number) {
  const message = error instanceof Error ? error.message : String(error);
  hello({ type: 'tabula:error', message, line: line ?? (error instanceof Error ? lineFromStack(error.stack) : undefined) });
}

window.addEventListener('error', (e) => {
  const page = location.href.split('#')[0];
  const line = e.filename === page ? sourceLine(e.lineno, e.colno - 1) : undefined;
  report(e.error ?? e.message, line);
});
window.addEventListener('unhandledrejection', (e) => report(e.reason));

// ---- Boot ---------------------------------------------------------------------

const init = new Promise<{ init: FrameInit; port: MessagePort }>((resolve) => {
  function onMessage(e: MessageEvent) {
    if (e.source !== window.parent || (e.data as FrameInit)?.type !== 'tabula:init' || !e.ports[0]) return;
    window.removeEventListener('message', onMessage);
    resolve({ init: e.data as FrameInit, port: e.ports[0] });
  }
  window.addEventListener('message', onMessage);
});
hello({ type: 'tabula:ready' });

/** The page's colors follow the workspace; `data-theme` has the exact theme. */
function applyTheme(theme: ThemeName) {
  document.documentElement.dataset.theme = theme;
  document.documentElement.style.colorScheme = isDark(theme) ? 'dark' : 'light';
}

/** In fit mode, the frame's height follows `#root`'s border box, once per animation frame. */
function reportSize(port: MessagePort) {
  const root = document.getElementById('root');
  if (!root) return;
  let frame = 0;
  let last = -1;
  const send = () => {
    frame = 0;
    const height = root.getBoundingClientRect().height;
    // Before the app mounts, #root has no height; leave the frame at its default.
    if (height <= 0 || height === last) return;
    last = height;
    port.postMessage({ type: 'size', height } satisfies ToParent);
  };
  const observer = new ResizeObserver(() => {
    if (!frame) frame = requestAnimationFrame(send);
  });
  observer.observe(root);
  send();
}

function client(init: FrameInit, port: MessagePort): Tabula {
  let nextId = 1;
  const pending = new Map<number, { resolve: (v: unknown) => void; reject: (e: TabulaError) => void }>();
  const watchers = new Map<string, Set<() => void>>();
  const themeWatchers = new Set<(t: 'light' | 'dark') => void>();
  let theme: ThemeName = init.theme;
  // The theme may have changed between the page loading and `init`.
  applyTheme(theme);
  if (init.fit) {
    document.documentElement.dataset.fit = 'true';
    reportSize(port);
  }
  const send = (msg: ToParent) => port.postMessage(msg);

  port.onmessage = (e: MessageEvent<ToFrame>) => {
    const msg = e.data;
    if (msg.type === 'result') {
      const p = pending.get(msg.id);
      pending.delete(msg.id);
      if (!p) return;
      if (msg.ok) p.resolve(msg.value);
      else p.reject(toError(msg.error));
    } else if (msg.type === 'change') {
      for (const fn of watchers.get(msg.table) ?? []) fn();
    } else if (msg.type === 'theme') {
      theme = msg.theme;
      applyTheme(theme);
      for (const fn of themeWatchers) fn(isDark(theme) ? 'dark' : 'light');
    }
  };

  function call(table: string, method: CallMethod, args: unknown[]): Promise<unknown> {
    const id = nextId++;
    return new Promise((resolve, reject) => {
      pending.set(id, { resolve, reject });
      send({ type: 'call', id, table, method, args });
    });
  }

  function upload(table: string, field: string, file: unknown, name: unknown): Promise<unknown> {
    if (!(file instanceof Blob)) return Promise.reject(new TabulaError('invalid_request', 'upload needs a File or Blob'));
    const fileName = typeof name === 'string' && name.trim() ? name : file instanceof File && file.name ? file.name : 'file';
    const id = nextId++;
    return new Promise((resolve, reject) => {
      pending.set(id, { resolve, reject });
      send({ type: 'upload', id, table, field: String(field), file, name: fileName });
    });
  }

  const granted = new Set(init.tables);
  const handles = new Map<string, TableHandle>();
  const schemas = init.tables.map((id) => init.schema[id]).filter((s): s is AppTableSchema => !!s);

  return {
    tables: schemas,
    table(tableId) {
      if (!granted.has(tableId)) throw new TabulaError('app_forbidden', `This app can't use table ${tableId}. Grant it in Edit app.`);
      let handle = handles.get(tableId);
      if (handle) return handle;
      const c = (method: CallMethod, ...args: unknown[]) => call(tableId, method, args);
      const schema = init.schema[tableId] ?? { id: tableId, name: tableId, level: 'read' as const, fields: [] };
      handle = {
        name: schema.name,
        level: schema.level,
        fields: schema.fields,
        field: (nameOrId) => {
          const name = nameOrId.trim().toLowerCase();
          return schema.fields.find((f) => f.id === nameOrId || f.name.trim().toLowerCase() === name);
        },
        list: (query = {}) => c('list', query),
        get: (recordId) => c('get', recordId),
        create: (fields) => c('create', fields),
        update: (recordId, fields) => c('update', recordId, fields),
        updateMany: (updates) => c('updateMany', updates),
        remove: (ids) => c('remove', ids).then(() => undefined),
        groups: (query) => c('groups', query),
        aggregate: (query) => c('aggregate', query),
        upload: (fieldId, file, name) => upload(tableId, fieldId, file, name),
        onChange(fn) {
          let set = watchers.get(tableId);
          if (!set) {
            set = new Set();
            watchers.set(tableId, set);
            send({ type: 'watch', table: tableId, on: true });
          }
          set.add(fn);
          return () => {
            set.delete(fn);
            if (set.size === 0 && watchers.get(tableId) === set) {
              watchers.delete(tableId);
              send({ type: 'watch', table: tableId, on: false });
            }
          };
        },
      };
      handles.set(tableId, handle);
      return handle;
    },
    openRecord: (table, record) => send({ type: 'openRecord', table, record }),
    toast: (text) => send({ type: 'toast', text: String(text) }),
    openUrl: (url) => send({ type: 'openUrl', url: String(url) }),
    get theme() {
      return isDark(theme) ? 'dark' : 'light';
    },
    onThemeChange(fn) {
      themeWatchers.add(fn);
      return () => themeWatchers.delete(fn);
    },
    user: Object.freeze({ ...init.user }),
    users: Object.freeze((init.users ?? []).map((u) => Object.freeze({ ...u }))),
    app: Object.freeze({ ...init.app }),
    fit: init.fit,
  };
}

function toError(e: WireError): TabulaError {
  return new TabulaError(e.code, e.message, e.path);
}

/** Called by the line the server appends to the app's module, with its default export. */
export async function start(mount: unknown) {
  if (typeof mount !== 'function') {
    report(new Error('The app has no default export. Export a function: export default function mount(root, tabula) { … }'));
    return;
  }
  const { init: data, port } = await init;
  const root = document.getElementById('root')!;
  try {
    const tabula = client(data, port);
    session.tabula = tabula;
    const cleanup = await (mount as Mount)(root, tabula);
    if (typeof cleanup === 'function') window.addEventListener('pagehide', () => cleanup(), { once: true });
  } catch (e) {
    report(e);
  }
}
