import { useRef, useState, type DragEvent } from 'react';
import type { AppLang, CheckReport as Report } from '../../shared/types.ts';
import { Icon } from '../ui/Icon.tsx';
import { CheckReport } from './CheckReport.tsx';
import { ViewCode } from './ViewCode.tsx';

export type Code = { source: string; lang: AppLang; fileName: string };

const LANGS: Record<string, AppLang> = { ts: 'ts', tsx: 'tsx', js: 'js', jsx: 'js' };
const MAX_BYTES = 512 * 1024;

function langOf(name: string): AppLang | null {
  return LANGS[name.split('.').pop()?.toLowerCase() ?? ''] ?? null;
}

function size(bytes: number): string {
  return bytes < 1024 ? `${bytes} B` : `${(bytes / 1024).toFixed(1)} KB`;
}

/**
 * Step 3: drop or upload a .ts, .tsx, .js or .jsx file, or paste code
 * (treated as tsx). Shows the file and its check report (apps spec §7).
 */
export function UploadStep({ code, onCode, report, reportNote, keeping }: {
  code: Code | null;
  onCode: (code: Code | null) => void;
  report: Report | null;
  reportNote?: string;
  /** Edit app: what stays when no new code is added, e.g. "v3 · app.tsx". */
  keeping?: string;
}) {
  const [mode, setMode] = useState<'drop' | 'paste'>('drop');
  const [paste, setPaste] = useState('');
  const [over, setOver] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [viewing, setViewing] = useState(false);
  const input = useRef<HTMLInputElement>(null);

  async function take(file: File) {
    const lang = langOf(file.name);
    if (!lang) return setProblem('Use a .ts, .tsx, .js or .jsx file.');
    if (file.size > MAX_BYTES) return setProblem('An app can be at most 512 KB.');
    setProblem(null);
    onCode({ source: await file.text(), lang, fileName: file.name });
  }

  function onDrop(e: DragEvent) {
    e.preventDefault();
    setOver(false);
    const file = e.dataTransfer.files[0];
    if (file) void take(file);
  }

  const picker = (
    <input
      ref={input}
      type="file"
      accept=".ts,.tsx,.js,.jsx"
      hidden
      onChange={(e) => {
        const file = e.target.files?.[0];
        e.target.value = '';
        if (file) void take(file);
      }}
    />
  );

  if (code) {
    const lines = code.source.replace(/\n$/, '').split('\n').length;
    return (
      <div className="tb-stack" style={{ gap: 10 }}>
        <div className="tb-upload-file">
          <span className="tb-upload-file__lang">{code.lang.toUpperCase()}</span>
          <span className="tb-upload-file__name">
            <strong>{code.fileName}</strong>
            <span className="tb-meta">{lines} lines · {size(new Blob([code.source]).size)}</span>
          </span>
          <button type="button" className="tb-btn tb-btn--sm" onClick={() => setViewing(true)}>View code</button>
          <button type="button" className="tb-btn tb-btn--sm" onClick={() => { onCode(null); setPaste(''); }}>Replace</button>
        </div>
        {report && <CheckReport report={report} note={reportNote} />}
        {viewing && <ViewCode title={code.fileName} source={code.source} onClose={() => setViewing(false)} />}
      </div>
    );
  }

  return (
    <div className="tb-stack" style={{ gap: 10 }}>
      {keeping && <p className="tb-meta">Keeping {keeping}. Add new code to save a new version.</p>}
      <div className="tb-segmented" role="group" aria-label="Add code by">
        <button type="button" aria-pressed={mode === 'drop'} onClick={() => setMode('drop')}>Upload a file</button>
        <button type="button" aria-pressed={mode === 'paste'} onClick={() => setMode('paste')}>Paste code</button>
      </div>
      {mode === 'drop' ? (
        <div
          className={over ? 'tb-dropzone tb-dropzone--over' : 'tb-dropzone'}
          onDragOver={(e) => { e.preventDefault(); setOver(true); }}
          onDragLeave={() => setOver(false)}
          onDrop={onDrop}
        >
          <Icon name="code" />
          <span>Drop app.tsx here, or</span>
          <button type="button" className="tb-btn tb-btn--sm" onClick={() => input.current?.click()}>Choose a file</button>
          <span className="tb-meta">.ts, .tsx, .js or .jsx, up to 512 KB</span>
          {picker}
        </div>
      ) : (
        <div className="tb-stack" style={{ gap: 8 }}>
          <textarea
            className="tb-input tb-paste"
            aria-label="Code"
            placeholder="Paste the code the AI wrote"
            spellCheck={false}
            value={paste}
            onChange={(e) => setPaste(e.target.value)}
          />
          <button
            type="button"
            className="tb-btn tb-btn--sm"
            style={{ alignSelf: 'flex-start' }}
            disabled={!paste.trim()}
            onClick={() => onCode({ source: paste, lang: 'tsx', fileName: 'app.tsx' })}
          >
            Use this code
          </button>
        </div>
      )}
      {problem && <p className="tb-form-error" role="alert">{problem}</p>}
      {report && <CheckReport report={report} note={reportNote} />}
    </div>
  );
}
