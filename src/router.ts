import { useMemo, useSyncExternalStore } from 'react';

export const SETTINGS_SECTIONS = ['account', 'appearance', 'agents', 'search', 'invite', 'people'] as const;
export type SettingsSection = (typeof SETTINGS_SECTIONS)[number];

export type Route =
  | { name: 'home' }
  /** `section` is null at /settings itself: Account on a desktop, the section list on a phone. */
  | { name: 'settings'; section: SettingsSection | null }
  | { name: 'table'; tableId: string; viewId: string | null; recordId: string | null }
  | { name: 'diagram'; projectId: string }
  | { name: 'app'; appId: string; record: { table: string; id: string } | null }
  | { name: 'form'; token: string }
  | { name: 'login' }
  | { name: 'setup' }
  | { name: 'invite'; token: string }
  | { name: 'notFound' };

const routes: [RegExp, (m: string[], q: URLSearchParams) => Route][] = [
  [/^\/$/, () => ({ name: 'home' })],
  [/^\/settings(?:\/([^/]+))?$/, (m) => {
    const section = m[1] ?? null;
    if (section === null) return { name: 'settings', section: null };
    return (SETTINGS_SECTIONS as readonly string[]).includes(section) ? { name: 'settings', section: section as SettingsSection } : { name: 'notFound' };
  }],
  [/^\/t\/([^/]+)(?:\/([^/]+))?$/, (m, q) => ({ name: 'table', tableId: m[1], viewId: m[2] ?? null, recordId: q.get('record') })],
  [/^\/p\/([^/]+)\/diagram$/, (m) => ({ name: 'diagram', projectId: m[1] })],
  [/^\/a\/([^/]+)$/, (m, q) => {
    const table = q.get('table');
    const id = q.get('record');
    return { name: 'app', appId: m[1], record: table && id ? { table, id } : null };
  }],
  [/^\/f\/([^/]+)$/, (m) => ({ name: 'form', token: m[1] })],
  [/^\/login$/, () => ({ name: 'login' })],
  [/^\/setup$/, () => ({ name: 'setup' })],
  [/^\/invite\/([^/]+)$/, (m) => ({ name: 'invite', token: m[1] })],
];

export function matchRoute(pathname: string, search = ''): Route {
  const path = pathname.length > 1 ? pathname.replace(/\/+$/, '') : pathname;
  const query = new URLSearchParams(search);
  for (const [pattern, build] of routes) {
    const m = pattern.exec(path);
    if (!m) continue;
    try {
      // Decode only the capture groups; a malformed escape (e.g. "100%") is a bad link, not a crash.
      return build(m.map((s, i) => (i === 0 || s === undefined ? s : decodeURIComponent(s))), query);
    } catch {
      return { name: 'notFound' };
    }
  }
  return { name: 'notFound' };
}

const listeners = new Set<() => void>();

function subscribe(listener: () => void) {
  listeners.add(listener);
  window.addEventListener('popstate', listener);
  return () => {
    listeners.delete(listener);
    window.removeEventListener('popstate', listener);
  };
}

function currentUrl() {
  return location.pathname + location.search;
}

export function navigate(to: string, { replace = false } = {}) {
  if (to === currentUrl()) return;
  if (replace) history.replaceState(null, '', to);
  else history.pushState(null, '', to);
  listeners.forEach((l) => l());
}

export function useRoute(): Route {
  const url = useSyncExternalStore(subscribe, currentUrl);
  return useMemo(() => {
    const u = new URL(url, location.origin);
    return matchRoute(u.pathname, u.search);
  }, [url]);
}

/** The current page with the record sheet open on `recordId`, or closed when it's null. */
export function withRecord(recordId: string | null): string {
  return recordId ? `${location.pathname}?record=${encodeURIComponent(recordId)}` : location.pathname;
}
