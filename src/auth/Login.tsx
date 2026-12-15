import { useState } from 'react';
import type { LoginRequest, User } from '../../shared/types.ts';
import { api } from '../api.ts';
import { navigate } from '../router.ts';
import { authMethods, signedIn } from '../stores/session.ts';
import { useStore } from '../stores/store.ts';
import { Field } from '../ui/Field.tsx';
import { useAction } from '../ui/useAction.ts';
import { AuthLayout } from './AuthLayout.tsx';
import { OidcSignIn } from './OidcSignIn.tsx';

export function Login() {
  const { password: passwords } = useStore(authMethods);
  const [email, setEmail] = useState('');
  const [password, setPassword] = useState('');
  const { run, busy, error } = useAction(async () => {
    const body: LoginRequest = { email, password };
    signedIn(await api<User>('POST', '/auth/login', body));
    navigate('/', { replace: true });
  });

  return (
    <AuthLayout title="Log in to Tablue">
      <OidcSignIn />
      {passwords && (
        <>
          <form className="tb-stack" onSubmit={(e) => { e.preventDefault(); run(); }}>
            <Field label="Email" type="email" autoComplete="email" autoFocus required value={email} onChange={(e) => setEmail(e.target.value)} />
            <Field label="Password" type="password" autoComplete="current-password" required value={password} onChange={(e) => setPassword(e.target.value)} />
            {error && <p className="tb-form-error" role="alert">{error.message}</p>}
            <button className="tb-btn tb-btn--primary" disabled={busy}>Log in</button>
          </form>
          <p className="tb-auth__hint">Forgot your password? Ask an admin for a reset link.</p>
        </>
      )}
    </AuthLayout>
  );
}
