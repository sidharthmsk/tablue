import { useEffect } from 'react';
import type { User, Workspace } from '../../shared/types.ts';
import { navigate, type SettingsSection } from '../router.ts';
import { authMethods } from '../stores/session.ts';
import { useStore } from '../stores/store.ts';
import { Icon } from '../ui/Icon.tsx';
import { Link } from '../ui/Link.tsx';
import { AccessTokens } from './AccessTokens.tsx';
import { SearchSettings } from './SearchSettings.tsx';
import { Account } from './settings/Account.tsx';
import { Appearance } from './settings/Appearance.tsx';
import { InvitePeople } from './settings/InvitePeople.tsx';
import { People } from './settings/People.tsx';
import { sectionFor, visibleSections, type SectionInfo } from './settings/sections.ts';

/**
 * Settings: a sub-nav of sections beside one pane. At /settings itself a desktop
 * shows Account and a phone shows the section list; a section on a phone is a
 * pushed pane with a back arrow.
 */
export function Settings({ me, workspace, section }: { me: User; workspace: Workspace | null; section: SettingsSection | null }) {
  const isAdmin = me.role === 'admin';
  const { password: passwords } = useStore(authMethods);
  const visible = visibleSections(isAdmin, passwords);
  const hidden = section !== null && !visible.some((s) => s.key === section);
  useEffect(() => {
    if (hidden) navigate('/settings', { replace: true });
  }, [hidden]);
  const current = sectionFor(section, visible);

  return (
    <div className={section === null ? 'tb-settings tb-settings--index' : 'tb-settings'}>
      <nav className="tb-settings__nav" aria-label="Settings">
        {visible.map((s) => (
          <Link
            key={s.key}
            href={`/settings/${s.key}`}
            className="tb-settings__item"
            aria-current={s.key === current.key ? 'page' : undefined}
          >
            <Icon name={s.icon} size="md" />
            <span className="tb-settings__item-label">{s.label}</span>
            <span className="tb-settings__chevron"><Icon name="chevronRight" size="sm" /></span>
          </Link>
        ))}
      </nav>
      <section className="tb-settings__pane" aria-labelledby="tb-settings-title">
        <Link href="/settings" className="tb-settings__back" aria-label="All settings">
          <Icon name="chevronLeft" size="md" /> Settings
        </Link>
        <h2 id="tb-settings-title" className="tb-settings__title">{current.label}</h2>
        <p className="tb-settings__description">{current.description}</p>
        <hr className="tb-settings__divider" />
        <Pane section={current} me={me} workspace={workspace} isAdmin={isAdmin} passwords={passwords} />
      </section>
    </div>
  );
}

function Pane({ section, me, workspace, isAdmin, passwords }: { section: SectionInfo; me: User; workspace: Workspace | null; isAdmin: boolean; passwords: boolean }) {
  switch (section.key) {
    case 'account': return <Account me={me} />;
    case 'appearance': return <Appearance />;
    case 'agents': return <AccessTokens workspace={workspace} />;
    case 'search': return <SearchSettings />;
    case 'invite': return <InvitePeople />;
    case 'people': return workspace && <People me={me} users={workspace.users} canManage={isAdmin} passwords={passwords} />;
  }
}
