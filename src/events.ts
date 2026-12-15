import type { ChangeEvent, TableSchema } from '../shared/types.ts';
import { CLIENT_ID } from './api.ts';
import { forgetSearches } from './search/search.ts';
import { allCaches, existingCache, type RecordCache } from './stores/records.ts';
import { createStore } from './stores/store.ts';
import { loadTable, tables } from './stores/tables.ts';
import { loadWorkspace } from './stores/workspace.ts';

export type Connection = 'connecting' | 'open' | 'reconnecting';

/** Whether live updates are flowing. "reconnecting" only after the stream has been open once. */
export const connection = createStore<Connection>('connecting');

/** The lock and channel name shared by this browser's tabs. */
const NAME = 'tabula-events';
/** How long to wait before reopening a stream the browser gave up on. */
const RETRY_MS = 5000;

/**
 * What the leader tab tells every tab, itself included, and the greeting a
 * joining tab sends so the leader tells it the connection state.
 */
type Message = { type: 'event'; event: ChangeEvent } | { type: 'connection'; state: Connection } | { type: 'hello' };

export interface EventDeps {
  clientId: string;
  cache(table: string): Pick<RecordCache, 'onRecordEvent' | 'scheduleRefresh'> | undefined;
  schemas(): Readonly<Record<string, TableSchema>>;
  loadTable(id: string): void;
  loadWorkspace(): void;
  resync(): void;
}

/** Loaded tables with a link field pointing at `target`; their lists show its titles. */
export function linkingTables(schemas: Readonly<Record<string, TableSchema>>, target: string): string[] {
  return Object.values(schemas)
    .filter((s) => s.fields.some((f) => f.type === 'link' && !f.broken && f.options.linkTableId === target))
    .map((s) => s.table.id);
}

/** What a table's stored values depend on: names, order and views leave it alone. */
export function fieldsSignature(schema: TableSchema): string {
  return schema.fields.map((f) => `${f.id}:${f.type}:${JSON.stringify(f.options)}`).join('|');
}

/**
 * Records each loaded table's fields signature in `seen` and returns the tables
 * whose signature changed since the last call: a field was added, removed,
 * converted or reconfigured, so cached values may have the wrong type.
 */
export function changedFields(seen: Map<string, string>, schemas: Readonly<Record<string, TableSchema>>): string[] {
  const changed: string[] = [];
  for (const [id, schema] of Object.entries(schemas)) {
    const sig = fieldsSignature(schema);
    const before = seen.get(id);
    if (before !== undefined && before !== sig) changed.push(id);
    seen.set(id, sig);
  }
  return changed;
}

/**
 * Applies one live event. The tab skips record events its own writes caused;
 * deletes arrive untagged, and applying one twice changes nothing.
 */
export function applyEvent(e: ChangeEvent, deps: EventDeps) {
  switch (e.kind) {
    case 'record':
      if (e.client === deps.clientId) return;
      deps.cache(e.table)?.onRecordEvent(e.op, e.ids);
      // A renamed or deleted linked record changes the chips of tables that link here.
      if (e.op !== 'insert') {
        for (const id of linkingTables(deps.schemas(), e.table)) if (id !== e.table) deps.cache(id)?.scheduleRefresh();
      }
      return;
    case 'schema':
      if (deps.schemas()[e.table]) deps.loadTable(e.table);
      return;
    case 'workspace':
      deps.loadWorkspace();
      return;
    case 'resync':
      deps.resync();
  }
}

const listeners = new Set<(e: ChangeEvent) => void>();

/**
 * Calls `fn` with every live event, including those this tab's own writes
 * caused (app frames are told about their own saves). Returns an unsubscribe.
 */
export function onEvent(fn: (e: ChangeEvent) => void): () => void {
  listeners.add(fn);
  return () => listeners.delete(fn);
}

/** Refetches everything on screen, after a reconnect or when the server dropped events for us. */
function resync() {
  void loadWorkspace().catch(() => {});
  for (const id of Object.keys(tables.get())) void loadTable(id).catch(() => {});
  for (const cache of allCaches()) cache.onRecordEvent('bulk', []);
}

const liveDeps: EventDeps = {
  clientId: CLIENT_ID,
  cache: existingCache,
  schemas: () => tables.get(),
  loadTable: (id) => void loadTable(id).catch(() => {}),
  loadWorkspace: () => void loadWorkspace().catch(() => {}),
  resync,
};

/**
 * Joins this browser's event stream. The tab holding the lock opens the
 * EventSource and rebroadcasts to the others. Returns a function that leaves.
 */
export function startEvents(): () => void {
  const leave = new AbortController();
  let stopStream: (() => void) | null = null;
  let release: (() => void) | null = null;
  // Without locks (an insecure context, such as plain HTTP on a LAN) every tab opens its
  // own stream and keeps it to itself, so the 6-connection limit still bites there.
  const channel = navigator.locks ? new BroadcastChannel(NAME) : null;

  // A field conversion only sends a schema event, so whenever a table's fields change,
  // whoever made the change, its cached records are refetched.
  const seen = new Map<string, string>();
  changedFields(seen, tables.get());
  const unwatch = tables.subscribe(() => {
    for (const id of changedFields(seen, tables.get())) existingCache(id)?.onRecordEvent('bulk', []);
  });

  const receive = (msg: Message) => {
    if (msg.type === 'event') {
      forgetSearches();
      for (const fn of listeners) fn(msg.event);
      applyEvent(msg.event, liveDeps);
    }
    else if (msg.type === 'connection') connection.set(msg.state);
    // A tab that joined after the stream opened learns it's open, so it resyncs if it takes over.
    else if (stopStream) channel?.postMessage({ type: 'connection', state: connection.get() } satisfies Message);
  };
  // BroadcastChannel doesn't deliver to the sender, so the leader applies its own messages too.
  const publish = (msg: Message) => {
    channel?.postMessage(msg);
    receive(msg);
  };
  if (channel) {
    channel.onmessage = (m: MessageEvent<Message>) => receive(m.data);
    channel.postMessage({ type: 'hello' } satisfies Message);
  }

  // A tab that was following when it took over may have missed events, so it resyncs everyone.
  const lead = () => {
    stopStream = openStream(publish, connection.get() !== 'connecting');
  };
  if (navigator.locks) {
    // Leaving aborts a request still waiting for the lock, so it doesn't queue behind the leader.
    navigator.locks
      .request(NAME, { signal: leave.signal }, () => new Promise<void>((resolve) => {
        // Granted just before leaving: the abort came too late to cancel, so let go at once.
        if (leave.signal.aborted) return resolve();
        release = resolve;
        lead();
      }))
      .catch(() => {});
  } else {
    lead();
  }

  return () => {
    leave.abort();
    stopStream?.();
    release?.();
    unwatch();
    channel?.close();
    connection.set('connecting');
  };
}

/** The leader's EventSource. A reopen, or a takeover, tells every tab to resync. */
function openStream(publish: (msg: Message) => void, takeover: boolean): () => void {
  let source: EventSource | null = null;
  let retry: ReturnType<typeof setTimeout> | null = null;
  let opened = false;

  function open() {
    const es = new EventSource('/api/events');
    source = es;
    es.onopen = () => {
      if (opened || takeover) publish({ type: 'event', event: { kind: 'resync' } });
      opened = true;
      publish({ type: 'connection', state: 'open' });
    };
    es.onmessage = (m: MessageEvent<string>) => {
      let event: ChangeEvent;
      try {
        event = JSON.parse(m.data) as ChangeEvent;
      } catch {
        return;
      }
      publish({ type: 'event', event });
    };
    es.onerror = () => {
      // A takeover follows an open stream, so the tabs were live until now.
      if (opened || takeover) publish({ type: 'connection', state: 'reconnecting' });
      // CONNECTING means the browser retries by itself; CLOSED means it gave up (a 401 or 5xx).
      if (es.readyState === EventSource.CLOSED) {
        es.close();
        retry = setTimeout(open, RETRY_MS);
      }
    };
  }

  open();
  return () => {
    if (retry) clearTimeout(retry);
    source?.close();
  };
}
