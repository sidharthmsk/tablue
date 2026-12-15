import { authMethods, oidcError } from '../stores/session.ts';
import { useStore } from '../stores/store.ts';

/** "Continue with …" for single sign-on, plus the error from a failed attempt. Renders nothing when OIDC is off. */
export function OidcSignIn() {
  const { oidc, password } = useStore(authMethods);
  if (!oidc) return null;
  return (
    <>
      {oidcError && <p className="tb-form-error" role="alert">{oidcError}</p>}
      {/* A full-page navigation: the server redirects to the provider. */}
      <a className={`tb-btn${password ? '' : ' tb-btn--primary'}`} href="/api/auth/oidc/start">Continue with {oidc}</a>
      {password && <p className="tb-auth__or">or</p>}
    </>
  );
}
