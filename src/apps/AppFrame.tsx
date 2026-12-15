import { useEffect, useMemo, useRef, useState } from 'react';
import type { AppSession, ChangeEvent, TableGrant, User } from '../../shared/types.ts';
import { appSchema, openableUrl, sizeMessage, uploadRefusal, type AppTableSchema, type CallMethod, type FrameHello, type FrameInit, type ToFrame, type ToParent, type WireError } from '../app-runtime/protocol.ts';
import { api, asApiError } from '../api.ts';
import { onEvent } from '../events.ts';
import { uploadFile } from '../files/files.ts';
import { loadTable, tables } from '../stores/tables.ts';
import { workspace } from '../stores/workspace.ts';
import { GlyphLoader } from '../ui/glyph/GlyphLoader.tsx';
import { exactTheme, onThemeChange } from '../ui/theme.ts';

/** Why the app isn't running, shown in a bar above it. */
export type FrameProblem = { kind: 'error'; message: string; line?: number } | { kind: 'left' } | { kind: 'timeout' };

/** At most this many SDK calls are in flight per app; the rest wait. */
const MAX_IN_FLIGHT = 8;
/** `onChange` fires this long after the last change to a table. */
const CHANGE_DEBOUNCE_MS = 150;
const READY_TIMEOUT_MS = 10_000;

type Request = { method: 'GET' | 'POST' | 'PATCH' | 'DELETE'; path: string; body?: unknown; pick: (res: never) => unknown };

/** The record request behind each SDK call (apps spec §3), and the part of the response the app gets. */
function request(table: string, method: CallMethod, args: unknown[]): Request {
  const t = `/tables/${encodeURIComponent(table)}/records`;
  const [a, b] = args as [never, never];
  switch (method) {
    case 'list':
      return { method: 'POST', path: `${t}/query`, body: a ?? {}, pick: (r) => r };
    case 'get':
      return {
        method: 'GET',
        path: `${t}/${encodeURIComponent(String(a))}`,
        pick: (r: { records: unknown[]; titles: unknown; meta: unknown }) => ({ record: r.records[0], titles: r.titles, meta: r.meta }),
      };
    case 'create': {
      const many = Array.isArray(a);
      const records = (many ? (a as unknown[]) : [a]).map((fields) => ({ fields }));
      return { method: 'POST', path: t, body: { records }, pick: (r: { records: unknown[] }) => (many ? r.records : r.records[0]) };
    }
    case 'update':
      return { method: 'PATCH', path: t, body: { records: [{ id: a, fields: b }] }, pick: (r: { records: unknown[] }) => r.records[0] };
    case 'updateMany':
      return { method: 'PATCH', path: t, body: { records: a }, pick: (r: { records: unknown[] }) => r.records };
    case 'remove':
      return { method: 'DELETE', path: t, body: { ids: Array.isArray(a) ? a : [a] }, pick: () => undefined };
    case 'groups':
      return { method: 'POST', path: `${t}/groups`, body: a, pick: (r: { groups: unknown }) => r.groups };
    case 'aggregate':
      return { method: 'POST', path: `${t}/aggregate`, body: a, pick: (r: { values: unknown }) => r.values };
  }
}

/** The granted tables' schemas for `tabula:init`, loading every table the workspace hasn't cached. */
async function initSchema(
  access: Record<string, TableGrant>,
  draft: boolean,
  onFailed: (tables: string[]) => void,
): Promise<Record<string, AppTableSchema>> {
  const ids = Object.keys(access);
  const missing = ids.filter((id) => !tables.get()[id]);
  const failed: string[] = [];
  await Promise.all(missing.map(async (id) => {
    try {
      await loadTable(id);
    } catch {
      failed.push(id);
    }
  }));
  if (failed.length > 0) onFailed(failed);
  const loaded = tables.get();
  const schema: Record<string, AppTableSchema> = {};
  for (const id of ids) {
    const table = loaded[id];
    if (table) schema[id] = appSchema(table, access[id], draft);
  }
  return schema;
}

/**
 * Hosts an app in a sandboxed iframe and relays its SDK calls to the record
 * API with the app's session, so the server limits them to the app's grants.
 */
export function AppFrame({ appId, draftId, access, me, fit = false, onProblem, onStarted, onOpenRecord, onToast }: {
  appId: string;
  /** A Preview draft to run instead of the app's saved version; its session only reads. */
  draftId?: string;
  access: Record<string, TableGrant>;
  me: User;
  /** On Home: the frame's height follows the app's `size` reports. */
  fit?: boolean;
  onProblem: (p: FrameProblem) => void;
  /** The version the frame loaded. */
  onStarted: (version: number) => void;
  onOpenRecord: (table: string, record: string) => void;
  onToast: (text: string) => void;
}) {
  const [session, setSession] = useState<AppSession | null>(null);
  const [gone, setGone] = useState(false);
  const [height, setHeight] = useState<number | null>(null);
  const iframe = useRef<HTMLIFrameElement>(null);
  // Callbacks change every render; the relay set up once reads the latest.
  const props = useRef({ access, onProblem, onOpenRecord, onToast });
  props.current = { access, onProblem, onOpenRecord, onToast };

  const sessionPath = draftId ? `/apps/drafts/${draftId}/session` : `/apps/${appId}/session`;

  useEffect(() => {
    let cancelled = false;
    api<AppSession>('POST', sessionPath)
      .then((s) => {
        if (cancelled) return;
        setSession(s);
        onStarted(s.version);
      })
      .catch((e) => !cancelled && props.current.onProblem({ kind: 'error', message: asApiError(e).message }));
    return () => {
      cancelled = true;
    };
  }, [sessionPath]);

  useEffect(() => {
    if (!session) return;
    let token = session.token;
    let port: MessagePort | null = null;
    let ready = false;
    let initSent = false;
    let closed = false;
    let loads = 0;
    const cleanups: (() => void)[] = [];
    const frame = iframe.current!;
    // What the frame was told it may use; uploads are checked against it.
    let schema: Record<string, AppTableSchema> = {};

    const timeout = setTimeout(() => !initSent && props.current.onProblem({ kind: 'timeout' }), READY_TIMEOUT_MS);
    cleanups.push(() => clearTimeout(timeout));

    // A sandboxed frame can still navigate itself; the second load is that.
    const onLoad = () => {
      loads += 1;
      if (loads > 1) {
        setGone(true);
        props.current.onProblem({ kind: 'left' });
      }
    };
    frame.addEventListener('load', onLoad);
    cleanups.push(() => frame.removeEventListener('load', onLoad));

    // ---- Calls, at most MAX_IN_FLIGHT at a time, retried once on an expired session.
    const queue: (() => Promise<void>)[] = [];
    let inFlight = 0;
    const pump = () => {
      while (inFlight < MAX_IN_FLIGHT && queue.length > 0) {
        inFlight += 1;
        void queue.shift()!().finally(() => {
          inFlight -= 1;
          pump();
        });
      }
    };
    const post = (msg: ToFrame) => port?.postMessage(msg);

    async function send(req: Request, retried = false): Promise<unknown> {
      try {
        return await api(req.method, req.path, req.body, undefined, { 'X-Tabula-App': token });
      } catch (e) {
        const err = asApiError(e);
        if (err.code !== 'app_session_expired' || retried) throw err;
        token = (await api<AppSession>('POST', sessionPath)).token;
        return send(req, true);
      }
    }

    function call(id: number, table: string, method: CallMethod, args: unknown[]) {
      queue.push(async () => {
        try {
          const req = request(table, method, args);
          const res = await send(req);
          post({ type: 'result', id, ok: true, value: (req.pick as (r: unknown) => unknown)(res) });
        } catch (e) {
          const err = asApiError(e);
          const error: WireError = { code: err.code, message: err.message, ...(err.path ? { path: err.path } : {}) };
          post({ type: 'result', id, ok: false, error });
        }
      });
      pump();
    }

    // Uploads use the user's cookie; the app's grant is checked here, and the
    // cell write that follows goes through the record API with the app's session.
    function upload(id: number, table: string, field: string, file: unknown, name: unknown) {
      const fail = (error: WireError) => post({ type: 'result', id, ok: false, error });
      const refused = uploadRefusal(schema[table], field);
      if (refused) return fail(refused);
      if (!(file instanceof Blob)) return fail({ code: 'invalid_request', message: 'upload needs a File or Blob' });
      queue.push(async () => {
        try {
          const a = await uploadFile(new File([file], typeof name === 'string' && name ? name : 'file', { type: file.type }));
          post({ type: 'result', id, ok: true, value: { id: a.id, name: a.name, size: a.size, type: a.type } });
        } catch (e) {
          const err = asApiError(e);
          fail({ code: err.code, message: err.message });
        }
      });
      pump();
    }

    // ---- Changes to watched tables, debounced, including the app's own writes.
    const watched = new Set<string>();
    const timers = new Map<string, ReturnType<typeof setTimeout>>();
    const changed = (table: string) => {
      if (!watched.has(table) || !props.current.access[table]) return;
      clearTimeout(timers.get(table));
      timers.set(table, setTimeout(() => {
        timers.delete(table);
        post({ type: 'change', table });
      }, CHANGE_DEBOUNCE_MS));
    };
    cleanups.push(onEvent((e: ChangeEvent) => {
      if (e.kind === 'record' || e.kind === 'schema') changed(e.table);
      else if (e.kind === 'resync') for (const t of watched) changed(t);
    }));
    cleanups.push(() => timers.forEach((t) => clearTimeout(t)));

    cleanups.push(onThemeChange(() => post({ type: 'theme', theme: exactTheme() })));

    function onPortMessage(e: MessageEvent<ToParent>) {
      const msg = e.data;
      switch (msg.type) {
        case 'call':
          call(msg.id, msg.table, msg.method, msg.args);
          return;
        case 'upload':
          upload(msg.id, msg.table, msg.field, msg.file, msg.name);
          return;
        case 'watch':
          if (msg.on) watched.add(msg.table);
          else watched.delete(msg.table);
          return;
        case 'openRecord':
          if (props.current.access[msg.table]) props.current.onOpenRecord(msg.table, msg.record);
          return;
        case 'toast':
          props.current.onToast(msg.text.slice(0, 300));
          return;
        case 'openUrl': {
          // Only on a click in the frame, so an app can't send data out by opening pages on its own.
          const url = typeof msg.url === 'string' ? openableUrl(msg.url) : null;
          if (url && navigator.userActivation?.isActive !== false) window.open(url, '_blank', 'noopener,noreferrer');
          return;
        }
        case 'size': {
          const h = sizeMessage(msg);
          if (fit && h !== null) setHeight(Math.min(2400, Math.max(120, Math.round(h))));
          return;
        }
      }
    }

    function onMessage(e: MessageEvent<FrameHello>) {
      if (e.source !== frame.contentWindow) return;
      const msg = e.data;
      if (msg?.type === 'tabula:error') {
        props.current.onProblem({ kind: 'error', message: String(msg.message), line: typeof msg.line === 'number' ? msg.line : undefined });
      } else if (msg?.type === 'tabula:ready' && !ready) {
        ready = true;
        const channel = new MessageChannel();
        port = channel.port1;
        port.onmessage = onPortMessage;
        const frameWindow = frame.contentWindow!;
        const grants = props.current.access;
        void initSchema(grants, Boolean(draftId), (failed) => {
          const names = failed.map((id) => workspace.get()?.tables.find((t) => t.id === id)?.name ?? id);
          props.current.onProblem({ kind: 'error', message: `Couldn't load ${names.join(', ')}` });
        }).then((loaded) => {
          if (closed) return;
          schema = loaded;
          const init: FrameInit = {
            type: 'tabula:init',
            theme: exactTheme(),
            user: { id: me.id, name: me.name, email: me.email },
            users: (workspace.get()?.users ?? []).map((u) => ({ id: u.id, name: u.name, initials: u.initials, color: u.color, active: u.active })),
            app: { id: appId, version: session!.version },
            fit,
            tables: Object.keys(grants),
            schema: loaded,
          };
          // The frame's origin is opaque, so '*' is the only target that reaches it.
          frameWindow.postMessage(init, '*', [channel.port2]);
          initSent = true;
          clearTimeout(timeout);
        });
      }
    }
    window.addEventListener('message', onMessage);
    cleanups.push(() => window.removeEventListener('message', onMessage));
    cleanups.push(() => {
      closed = true;
      port?.close();
    });

    return () => cleanups.forEach((fn) => fn());
  }, [session, appId, sessionPath, me, fit]);

  // Fixed per session: a theme change is posted to the running app, not a reload.
  const src = useMemo(
    () => session && `${draftId ? `/app-frame/draft/${draftId}` : `/app-frame/${appId}/${session.version}`}?theme=${exactTheme()}`,
    [appId, draftId, session],
  );
  if (!src || gone) {
    if (!fit) return <div className="tb-app-frame" />;
    return (
      <div className="tb-app-frame tb-app-frame--fit tb-app-frame__loading" style={{ height: 240 }}>
        {!gone && <GlyphLoader size={20} />}
      </div>
    );
  }
  return (
    <iframe
      ref={iframe}
      className={fit ? 'tb-app-frame tb-app-frame--fit' : 'tb-app-frame'}
      style={fit ? { height: height ?? 240 } : undefined}
      title="App"
      sandbox="allow-scripts"
      src={src}
    />
  );
}
