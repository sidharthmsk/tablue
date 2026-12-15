export class ApiError extends Error {
  constructor(
    readonly status: number,
    readonly code: string,
    message: string,
    readonly path?: string,
  ) {
    super(message);
  }
}

/** This tab's ID. Writes carry it, so the tab can skip the live events its own writes cause. */
export const CLIENT_ID = newClientId();

function newClientId(): string {
  const chars = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789';
  return Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) => chars[b % 62]).join('');
}

type Method = 'GET' | 'POST' | 'PATCH' | 'PUT' | 'DELETE';

/** Calls `/api{path}`. Every request is JSON, which the server requires for writes. */
export async function api<T>(method: Method, path: string, body?: unknown, signal?: AbortSignal, headers?: Record<string, string>): Promise<T> {
  const res = await fetch(`/api${path}`, {
    method,
    signal,
    headers: { 'Content-Type': 'application/json', 'X-Tabula-Client': CLIENT_ID, ...headers },
    credentials: 'same-origin',
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  if (res.status === 204) return undefined as T;
  const data = await res.json().catch(() => null);
  if (!res.ok) {
    const e = data?.error;
    // A proxy answers for a server that is down or restarting.
    if (!e && res.status >= 502 && res.status <= 504) throw new ApiError(res.status, 'internal', UNREACHABLE);
    throw new ApiError(res.status, e?.code ?? 'internal', e?.message ?? `Request failed (${res.status})`, e?.path);
  }
  return data as T;
}

/** Anything thrown as an ApiError; network failures get a friendly message. */
export function asApiError(e: unknown): ApiError {
  return e instanceof ApiError ? e : new ApiError(0, 'internal', UNREACHABLE);
}

const UNREACHABLE = "Can't reach the server. Check your connection.";
