import { useState } from 'react';
import type { InviteLink, Role, UpdateUserRequest, User } from '../../../shared/types.ts';
import { api } from '../../api.ts';
import { loadWorkspace } from '../../stores/workspace.ts';
import { copyText } from '../../ui/copyText.ts';
import { Select, type SelectOption } from '../../ui/Select.tsx';
import { useAction } from '../../ui/useAction.ts';

export const ROLES: SelectOption<Role>[] = [{ value: 'member', label: 'Member' }, { value: 'admin', label: 'Admin' }];

export function People({ me, users, canManage, passwords }: { me: User; users: User[]; canManage: boolean; passwords: boolean }) {
  return (
    <div className="tb-section">
      <ul className="tb-list">
        {users.map((u) => (
          <PersonRow key={u.id} user={u} isMe={u.id === me.id} canManage={canManage && u.id !== me.id} passwords={passwords} />
        ))}
      </ul>
    </div>
  );
}

function PersonRow({ user, isMe, canManage, passwords }: { user: User; isMe: boolean; canManage: boolean; passwords: boolean }) {
  const [resetLink, setResetLink] = useState<string | null>(null);
  const update = useAction(async (body: UpdateUserRequest) => {
    await api<User>('PATCH', `/users/${user.id}`, body);
    await loadWorkspace();
  });
  const reset = useAction(async () => {
    const res = await api<InviteLink>('POST', `/users/${user.id}/reset-link`);
    const url = location.origin + res.link;
    setResetLink((await copyText(url)) ? 'copied' : url);
  });
  const error = update.error ?? reset.error;

  return (
    <li className={user.active ? undefined : 'tb-inactive'}>
      <span className={`tb-avatar tb-color-${user.active ? user.color : 'gray'}`} aria-hidden="true">{user.initials}</span>
      <div className="tb-list__main">
        <span>{user.name}{isMe && <span className="tb-muted"> (you)</span>}</span>
        <span className="tb-list__sub">
          {user.email}
          {!user.active && ' · Deactivated'}
          {resetLink && resetLink !== 'copied' && <> · Reset link: <code>{resetLink}</code></>}
          {error && <span className="tb-form-error"> · {error.message}</span>}
        </span>
      </div>
      {canManage ? (
        <>
          <Select
            label={`Role for ${user.name}`}
            value={user.role}
            options={ROLES}
            disabled={update.busy}
            onChange={(role) => update.run({ role })}
          />
          {passwords && (
            <button className="tb-btn tb-btn--sm tb-btn--ghost" disabled={reset.busy} onClick={() => reset.run()}>
              {resetLink === 'copied' ? 'Reset link copied' : 'Reset link'}
            </button>
          )}
          <button className="tb-btn tb-btn--sm tb-btn--ghost" disabled={update.busy} onClick={() => update.run({ active: !user.active })}>
            {user.active ? 'Deactivate' : 'Reactivate'}
          </button>
        </>
      ) : (
        user.role === 'admin' && <span className="tb-tag">Admin</span>
      )}
    </li>
  );
}
