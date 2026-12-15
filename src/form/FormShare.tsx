import { useState } from 'react';
import type { Field, FormLink } from '../../shared/types.ts';
import { api, asApiError } from '../api.ts';
import { copyText } from '../ui/copyText.ts';
import { ConfirmDialog } from '../ui/Dialog.tsx';
import { Popover } from '../ui/Popover.tsx';

/** The public link: on or off, the URL with Copy, and Regenerate, which revokes the old URL. */
export function FormShare({ anchor, viewId, token, privateField, onToken, onClose }: {
  anchor: HTMLElement;
  viewId: string;
  token: string | null;
  /** A question a public form can't ask, which keeps the link from turning on. */
  privateField: Field | null;
  onToken: (token: string | null) => void;
  onClose: () => void;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [copy, setCopy] = useState<'idle' | 'copied' | 'failed'>('idle');
  const [confirm, setConfirm] = useState(false);
  const url = token ? `${location.origin}/f/${token}` : null;

  async function run(fn: () => Promise<void>) {
    setBusy(true);
    setError(null);
    try {
      await fn();
    } catch (e) {
      setError(asApiError(e).message);
    } finally {
      setBusy(false);
    }
  }
  const turnOn = () => api<FormLink>('POST', `/views/${viewId}/form-link`).then((res) => {
    onToken(res.token);
    setCopy('idle');
  });

  return (
    <>
      <Popover anchor={anchor} label="Share form" className="tb-popover--share" onClose={confirm ? () => {} : onClose}>
        <div className="tb-stack tb-popover__body">
          <label className="tb-row tb-form-share__toggle">
            <input
              type="checkbox"
              role="switch"
              checked={token !== null}
              disabled={busy || (token === null && privateField !== null)}
              onChange={(e) => void run(e.target.checked ? turnOn : () => api('DELETE', `/views/${viewId}/form-link`).then(() => onToken(null)))}
            />
            <span>Anyone with the link can submit responses</span>
          </label>
          <p className="tb-muted">
            {token
              ? "People with the link only see this form's questions. They can't see records, other fields or your team."
              : 'Turn on a public link to collect responses from people outside the workspace.'}
          </p>
          {token === null && privateField && (
            <p className="tb-form-error">{privateField.name} can't be on a public form, because answering it would show your {privateField.type === 'user' ? "team's names" : 'records'}. Remove it from the form first.</p>
          )}
          {url && (
            <>
              <div className="tb-row">
                <input className="tb-input tb-form-share__url" readOnly value={url} aria-label="Public form link" onFocus={(e) => e.target.select()} />
                <button type="button" className="tb-btn tb-btn--primary" onClick={async () => setCopy((await copyText(url)) ? 'copied' : 'failed')}>
                  {copy === 'copied' ? 'Copied' : 'Copy'}
                </button>
              </div>
              {copy === 'failed' && <p className="tb-muted">Couldn't copy. Select the link and copy it yourself.</p>}
              <div className="tb-row">
                <a className="tb-btn tb-btn--sm tb-btn--ghost" href={url} target="_blank" rel="noreferrer">Open form</a>
                <button type="button" className="tb-btn tb-btn--sm tb-btn--ghost" disabled={busy} onClick={() => setConfirm(true)}>Regenerate link</button>
              </div>
            </>
          )}
          {error && <p className="tb-form-error" role="alert">{error}</p>}
        </div>
      </Popover>
      {confirm && (
        <ConfirmDialog title="Regenerate the link?" confirmLabel="Regenerate link" onClose={() => setConfirm(false)} onConfirm={turnOn}>
          The current link stops working at once. Anyone using it will need the new one.
        </ConfirmDialog>
      )}
    </>
  );
}
