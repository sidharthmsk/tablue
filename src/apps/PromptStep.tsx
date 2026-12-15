import { useRef, useState } from 'react';
import type { PromptRequest, PromptResponse } from '../../shared/types.ts';
import { api } from '../api.ts';
import { useFetch } from '../stores/useFetch.ts';
import { copyText } from '../ui/copyText.ts';
import { Icon } from '../ui/Icon.tsx';
import { useDebounced } from '../ui/useDebounced.ts';

function download(name: string, text: string) {
  const url = URL.createObjectURL(new Blob([text], { type: 'text/plain' }));
  const a = document.createElement('a');
  a.href = url;
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

/** Step 2: the prompt for any AI chat, refetched 300 ms after step 1 changes (apps spec §5, §7). */
export function PromptStep({ request }: { request: Omit<PromptRequest, 'samples'> }) {
  const [samples, setSamples] = useState(false);
  const [copied, setCopied] = useState(false);
  const key = useDebounced(JSON.stringify({ ...request, samples }), 300);
  const { data, error } = useFetch(key, () => api<PromptResponse>('POST', '/apps/prompt', JSON.parse(key)));
  // Keep showing the last prompt while the next one loads.
  const last = useRef<PromptResponse | null>(null);
  if (data) last.current = data;
  const shown = data ?? last.current;

  return (
    <div className="tb-stack" style={{ gap: 10 }}>
      <div className="tb-row" style={{ gap: 8 }}>
        <button
          type="button"
          className="tb-btn tb-btn--primary tb-btn--sm"
          disabled={!shown}
          onClick={async () => {
            if (shown && (await copyText(shown.prompt))) {
              setCopied(true);
              setTimeout(() => setCopied(false), 2000);
            }
          }}
        >
          <Icon name={copied ? 'check' : 'code'} size="sm" />
          {copied ? 'Copied' : 'Copy prompt'}
        </button>
        <button type="button" className="tb-btn tb-btn--sm" disabled={!shown} onClick={() => shown && download('tabula.d.ts', shown.dts)}>
          Download tabula.d.ts
        </button>
      </div>
      <pre className="tb-app-prompt" aria-label="Prompt" aria-busy={!data}>{shown?.prompt ?? ''}</pre>
      {error && <p className="tb-form-error" role="alert">{error.message}</p>}
      <label className="tb-row tb-app-dialog__check">
        <input type="checkbox" checked={samples} onChange={(e) => setSamples(e.target.checked)} />
        <span>Include 5 sample records per table</span>
      </label>
      {samples && <p className="tb-meta tb-app-dialog__warn">This puts real records in the prompt, and sends them to whichever AI you paste it into.</p>}
      {!samples && <p className="tb-meta">Updates as you change step 1. It never contains a token.</p>}
    </div>
  );
}
