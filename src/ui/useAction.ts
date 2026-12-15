import { useState } from 'react';
import { ApiError, asApiError } from '../api.ts';

/** Runs an async action, tracking whether it's in flight and its last error. */
export function useAction<A extends unknown[]>(fn: (...args: A) => Promise<void>) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<ApiError | null>(null);
  async function run(...args: A) {
    setBusy(true);
    setError(null);
    try {
      await fn(...args);
    } catch (e) {
      setError(asApiError(e));
    } finally {
      setBusy(false);
    }
  }
  return { run, busy, error };
}

/** The error's message if it points at `field`. */
export function fieldError(error: ApiError | null, field: string): string | undefined {
  return error?.path === field ? error.message : undefined;
}
