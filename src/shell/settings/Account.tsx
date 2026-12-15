import type { User } from '../../../shared/types.ts';
import { navigate } from '../../router.ts';
import { logout } from '../../stores/session.ts';

export function Account({ me }: { me: User }) {
  return (
    <div className="tb-section">
      <div className="tb-row">
        <span className={`tb-avatar tb-avatar--lg tb-color-${me.color}`} aria-hidden="true">{me.initials}</span>
        <div className="tb-list__main">
          <span style={{ fontWeight: 500 }}>{me.name}</span>
          <span className="tb-list__sub">{me.email}</span>
        </div>
        <button className="tb-btn" onClick={async () => { await logout(); navigate('/login', { replace: true }); }}>Log out</button>
      </div>
    </div>
  );
}
