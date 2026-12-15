import { lazy, Suspense, useEffect } from 'react';
import { AuthLayout } from '../auth/AuthLayout.tsx';
import { Invite } from '../auth/Invite.tsx';
import { Login } from '../auth/Login.tsx';
import { Setup } from '../auth/Setup.tsx';
import { navigate, useRoute } from '../router.ts';
import { loadSession, session } from '../stores/session.ts';
import { useStore } from '../stores/store.ts';
import { GlyphLoader } from '../ui/glyph/GlyphLoader.tsx';
import { Shell } from './Shell.tsx';

// Public forms load on their own, so the workspace's first load doesn't carry them.
const PublicFormPage = lazy(() => import('../form/PublicFormPage.tsx'));

export function App() {
  const s = useStore(session);
  const route = useRoute();

  const isPublic = route.name === 'form';

  useEffect(() => {
    if (!isPublic) loadSession();
  }, [isPublic]);

  // Keep the URL in step with the session: /setup or /login when needed, home after.
  useEffect(() => {
    if (route.name === 'invite' || route.name === 'form') return;
    if (s.status === 'needsSetup' && route.name !== 'setup') navigate('/setup', { replace: true });
    if (s.status === 'signedOut' && route.name !== 'login') navigate('/login', { replace: true });
    if (s.status === 'signedIn' && (route.name === 'login' || route.name === 'setup')) navigate('/', { replace: true });
  }, [s.status, route.name]);

  if (route.name === 'invite') return <Invite token={route.token} />;
  if (route.name === 'form') {
    return (
      <Suspense fallback={null}>
        <PublicFormPage token={route.token} />
      </Suspense>
    );
  }
  switch (s.status) {
    case 'loading':
      return <GlyphLoader size={48} page />;
    case 'error':
      return (
        <AuthLayout title="Can't reach Tablue">
          <p className="tb-muted">The server didn't respond. Check that it's running, then try again.</p>
          <button className="tb-btn" onClick={() => { session.set({ status: 'loading' }); loadSession(); }}>Try again</button>
        </AuthLayout>
      );
    case 'needsSetup':
      return <Setup />;
    case 'signedOut':
      return <Login />;
    case 'signedIn':
      return <Shell route={route} me={s.me} />;
  }
}
