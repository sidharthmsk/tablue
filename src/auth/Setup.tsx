import { useState } from 'react';
import type { SetupRequest, User } from '../../shared/types.ts';
import { api } from '../api.ts';
import { navigate } from '../router.ts';
import { authMethods, signedIn } from '../stores/session.ts';
import { useStore } from '../stores/store.ts';
import { Field } from '../ui/Field.tsx';
import { fieldError, useAction } from '../ui/useAction.ts';
import { AuthLayout } from './AuthLayout.tsx';
import { OidcSignIn } from './OidcSignIn.tsx';

export function Setup() {
  const { password: passwords, oidc } = useStore(authMethods);
  const [name, setName] = useState('');
  const [email, setEmail] = useState('');
  const [password, setPassword] = useState('');
  const { run, busy, error } = useAction(async () => {
    const body: SetupRequest = { name, email, password };
    signedIn(await api<User>('POST', '/setup', body));
    navigate('/', { replace: true });
  });

  return (
    <AuthLayout title="Set up Tablue">
      <p className="tb-muted">
        {oidc ? `The first person to continue with ${oidc} becomes the admin.` : 'Create the admin account. You can invite your team afterwards.'}
      </p>
      <OidcSignIn />
      {passwords && (
        <form className="tb-stack" onSubmit={(e) => { e.preventDefault(); run(); }}>
          <Field label="Name" autoComplete="name" autoFocus required value={name} onChange={(e) => setName(e.target.value)} error={fieldError(error, 'name')} />
          <Field label="Email" type="email" autoComplete="email" required value={email} onChange={(e) => setEmail(e.target.value)} error={fieldError(error, 'email')} />
          <Field label="Password" type="password" autoComplete="new-password" required minLength={8} value={password} onChange={(e) => setPassword(e.target.value)} error={fieldError(error, 'password')} />
          {error && !['name', 'email', 'password'].includes(error.path ?? '') && <p className="tb-form-error" role="alert">{error.message}</p>}
          <button className="tb-btn tb-btn--primary" disabled={busy}>Create admin account</button>
        </form>
      )}
    </AuthLayout>
  );
}
