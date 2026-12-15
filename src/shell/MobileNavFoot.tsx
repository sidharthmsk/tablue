import type { User } from '../../shared/types.ts';
import type { Route } from '../router.ts';
import { Icon } from '../ui/Icon.tsx';
import { Link } from '../ui/Link.tsx';

/** The phone's three persistent destinations, shared by the navigation sheet and content shell. */
export function MobileNavFoot({ route, me, className = '' }: { route: Route; me: User; className?: string }) {
  return (
    <nav className={['tb-navsheet__foot', className].filter(Boolean).join(' ')} aria-label="Primary">
      <Link href="/" className="tb-navsheet__foot-btn" aria-current={route.name === 'home' || route.name === 'table' || route.name === 'app' || route.name === 'diagram' ? 'page' : undefined}>
        <Icon name="table" size="lg" />
        <span>Browse</span>
      </Link>
      <Link href="/settings" className="tb-navsheet__foot-btn" aria-current={route.name === 'settings' ? 'page' : undefined}>
        <Icon name="settings" size="lg" />
        <span>Settings</span>
      </Link>
      <Link href="/settings/account" className="tb-navsheet__foot-btn" aria-label={`${me.name}, account`} title={me.name}>
        <Icon name="user" size="lg" />
        <span>Account</span>
      </Link>
    </nav>
  );
}
