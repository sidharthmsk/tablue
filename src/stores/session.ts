import type { AuthMethods, SetupStatus, User } from '../../shared/types.ts';
import { api, ApiError } from '../api.ts';
import { createStore } from './store.ts';
import { workspace } from './workspace.ts';

export type Session =
  | { status: 'loading' }
  | { status: 'error' }
  | { status: 'needsSetup' }
  | { status: 'signedOut' }
  | { status: 'signedIn'; me: User };

export const session = createStore<Session>({ status: 'loading' });

export const authMethods = createStore<AuthMethods>({ password: true, oidc: null });

/** A failed single sign-on comes back as /login?oidc_error=…; read it before the router rewrites the URL. */
export const oidcError = new URLSearchParams(location.search).get('oidc_error');

async function loadAuthMethods() {
  authMethods.set(await api<AuthMethods>('GET', '/auth/methods'));
}

export async function loadSession() {
  try {
    session.set({ status: 'signedIn', me: await api<User>('GET', '/me') });
    // Settings hides invites and reset links when passwords are off.
    loadAuthMethods().catch(() => {});
  } catch (e) {
    if (!(e instanceof ApiError) || e.status !== 401) {
      session.set({ status: 'error' });
      return;
    }
    try {
      const [{ needed }] = await Promise.all([api<SetupStatus>('GET', '/setup'), loadAuthMethods()]);
      session.set({ status: needed ? 'needsSetup' : 'signedOut' });
    } catch {
      session.set({ status: 'error' });
    }
  }
}

export function signedIn(me: User) {
  session.set({ status: 'signedIn', me });
}

export async function logout() {
  try {
    await api('POST', '/auth/logout');
  } catch {
    // Expired or unreachable session: still end up signed out locally.
  } finally {
    workspace.set(null);
    session.set({ status: 'signedOut' });
  }
}
