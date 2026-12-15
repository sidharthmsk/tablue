import { useEffect, useState } from 'react';
import { asApiError, type ApiError } from '../api.ts';

/**
 * Runs `load()` whenever `key` changes; a null key loads nothing. Only the
 * current key's result is returned, so stale data never shows.
 */
export function useFetch<T>(key: string | null, load: () => Promise<T>) {
  const [result, setResult] = useState<{ key: string; data?: T; error: ApiError | null } | null>(null);
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    if (key === null) return;
    let live = true;
    load().then(
      (data) => live && setResult({ key, data, error: null }),
      (e) => live && setResult({ key, error: asApiError(e) }),
    );
    return () => {
      live = false;
    };
  }, [key, attempt]);
  const current = result?.key === key ? result : null;
  return { data: current?.data, error: current?.error ?? null, reload: () => setAttempt((n) => n + 1) };
}
