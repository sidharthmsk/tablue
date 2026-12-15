import { useEffect, useState } from 'react';
import type { AcceptInviteRequest, InviteInfo, User } from '../../shared/types.ts';
import { api, ApiError } from '../api.ts';
import { navigate } from '../router.ts';
import { signedIn } from '../stores/session.ts';
import { workspace } from '../stores/workspace.ts';
import { Field } from '../ui/Field.tsx';
import { Link } from '../ui/Link.tsx';
import { fieldError, useAction } from '../ui/useAction.ts';
import { AuthLayout } from './AuthLayout.tsx';

/** Accepts an invite (new account) or a password-reset link. */
export function Invite({ token }: { token: string }) {
  const [info, setInfo] = useState<InviteInfo | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [name, setName] = useState('');
  const [password, setPassword] = useState('');

  useEffect(() => {
    api<InviteInfo>('GET', `/invites/${encodeURIComponent(token)}`)
      .then(setInfo)
      .catch((e) => setLoadError(e instanceof ApiError ? e.message : "Can't reach the server. Check your connection."));
  }, [token]);

  const { run, busy, error } = useAction(async () => {
    const body: AcceptInviteRequest = info?.kind === 'invite' ? { name, password } : { password };
    const me = await api<User>('POST', `/invites/${encodeURIComponent(token)}`, body);
    workspace.set(null);
    signedIn(me);
    navigate('/', { replace: true });
  });

  if (loadError) {
    return (
      <AuthLayout title="This link doesn't work">
        <p className="tb-muted">{loadError}</p>
        <Link href="/login">Go to log in</Link>
      </AuthLayout>
    );
  }
  if (!info) return null;

  const joining = info.kind === 'invite';
  return (
    <AuthLayout title={joining ? 'Join Tablue' : 'Set a new password'}>
      <p className="tb-muted">{joining ? `You're joining as ${info.email}.` : `For ${info.name ?? info.email}.`}</p>
      <form className="tb-stack" onSubmit={(e) => { e.preventDefault(); run(); }}>
        {joining && (
          <Field label="Name" autoComplete="name" autoFocus required value={name} onChange={(e) => setName(e.target.value)} error={fieldError(error, 'name')} />
        )}
        <Field label={joining ? 'Password' : 'New password'} type="password" autoComplete="new-password" autoFocus={!joining} required minLength={8} value={password} onChange={(e) => setPassword(e.target.value)} error={fieldError(error, 'password')} />
        {error && !(joining ? ['name', 'password'] : ['password']).includes(error.path ?? '') && <p className="tb-form-error" role="alert">{error.message}</p>}
        <button className="tb-btn tb-btn--primary" disabled={busy}>{joining ? 'Join' : 'Set password'}</button>
      </form>
    </AuthLayout>
  );
}
