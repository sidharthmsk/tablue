import { useState } from 'react';
import type { CreateInviteRequest, InviteLink, Role } from '../../../shared/types.ts';
import { api } from '../../api.ts';
import { copyText } from '../../ui/copyText.ts';
import { Field } from '../../ui/Field.tsx';
import { Select } from '../../ui/Select.tsx';
import { fieldError, useAction } from '../../ui/useAction.ts';
import { ROLES } from './People.tsx';

export function InvitePeople() {
  const [email, setEmail] = useState('');
  const [role, setRole] = useState<Role>('member');
  const [link, setLink] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const { run, busy, error } = useAction(async () => {
    const body: CreateInviteRequest = { email, role };
    const res = await api<InviteLink>('POST', '/invites', body);
    const url = location.origin + res.link;
    setLink(url);
    setCopied(await copyText(url));
    setEmail('');
  });

  return (
    <div className="tb-section">
      <p className="tb-muted">Create a link and send it however you like. It works once and expires in 7 days.</p>
      <form className="tb-row" style={{ alignItems: 'flex-end' }} onSubmit={(e) => { e.preventDefault(); run(); }}>
        <div style={{ flex: 1 }}>
          <Field label="Email" type="email" required value={email} onChange={(e) => setEmail(e.target.value)} error={fieldError(error, 'email')} />
        </div>
        <div className="tb-field">
          <label className="tb-field__label" htmlFor="invite-role">Role</label>
          <Select id="invite-role" label="Role" value={role} options={ROLES} onChange={setRole} />
        </div>
        <button className="tb-btn tb-btn--primary" disabled={busy}>Create invite link</button>
      </form>
      {error && !error.path && <p className="tb-form-error" role="alert">{error.message}</p>}
      {link && (
        <div className="tb-row">
          <input className="tb-input" style={{ flex: 1 }} readOnly value={link} aria-label="Invite link" onFocus={(e) => e.target.select()} />
          <button className="tb-btn" onClick={async () => setCopied(await copyText(link))}>{copied ? 'Copied' : 'Copy'}</button>
        </div>
      )}
    </div>
  );
}
