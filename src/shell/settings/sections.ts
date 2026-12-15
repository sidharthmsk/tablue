import { SETTINGS_SECTIONS, type SettingsSection } from '../../router.ts';
import type { IconName } from '../../ui/Icon.tsx';

export interface SectionInfo {
  key: SettingsSection;
  label: string;
  icon: IconName;
  /** The muted line under the pane's title. */
  description: string;
  adminOnly: boolean;
}

/** Settings' sections in sub-nav order. */
export const SECTIONS: readonly SectionInfo[] = [
  { key: 'account', label: 'Account', icon: 'typeUser', description: 'Who you are signed in as.', adminOnly: false },
  { key: 'appearance', label: 'Appearance', icon: 'palette', description: 'Theme, accent and text size, for this browser.', adminOnly: false },
  { key: 'agents', label: 'AI agents', icon: 'bot', description: 'Agents read and edit records over MCP. Each token can only do what you can.', adminOnly: false },
  { key: 'search', label: 'Search', icon: 'search', description: 'How Home and ⌘K find records.', adminOnly: true },
  { key: 'invite', label: 'Invite', icon: 'typeEmail', description: 'Bring someone into this workspace with a one-time link.', adminOnly: true },
  { key: 'people', label: 'People', icon: 'users', description: 'Everyone in this workspace, their roles and access.', adminOnly: true },
];
if (SECTIONS.length !== SETTINGS_SECTIONS.length) throw new Error('SECTIONS and SETTINGS_SECTIONS disagree');

/** What this person sees: admins get Search, Invite and People; Invite also needs password sign-in. */
export function visibleSections(isAdmin: boolean, passwords: boolean): SectionInfo[] {
  return SECTIONS.filter((s) => (!s.adminOnly || isAdmin) && (s.key !== 'invite' || passwords));
}

/** The section to show: the one asked for if this person sees it, else Account. */
export function sectionFor(section: SettingsSection | null, visible: readonly SectionInfo[]): SectionInfo {
  return visible.find((s) => s.key === section) ?? visible[0];
}
