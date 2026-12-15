import { useEffect, useId, useMemo, useRef, useState, type ChangeEvent, type DragEvent } from 'react';
import { createPortal } from 'react-dom';
import { typeLabel } from '../../shared/fieldTypes.ts';
import { PLAIN_SEPARATORS, splitTitles } from '../../shared/paste.ts';
import type { Field, FieldType, ImportRecordsRequest, ImportRecordsResponse, RecordInput, TableSchema, Workspace } from '../../shared/types.ts';
import { api, asApiError } from '../api.ts';
import { findByTitles } from '../grid/editors/linkSearch.ts';
import { existingCache } from '../stores/records.ts';
import { loadTable } from '../stores/tables.ts';
import { Select } from '../ui/Select.tsx';
import { DELIMITERS, decode, MAX_FILE_BYTES, MAX_ROWS, parseCsv, sniffDelimiter, toCsv, type Delimiter } from './csv.ts';
import {
  autoMap, batches, columnValues, COMMA_DECIMAL, convertRow, headersOf, mappingProblem, NEW_FIELD_TYPES, newFieldRequest, type CellError, type ConvertContext, type Target,
} from './plan.ts';

const PREVIEW_ROWS = 5;
/** Titles per link lookup, the most one query matches. */
const TITLE_CHUNK = 500;

type Step =
  | { kind: 'pick'; error?: string }
  | { kind: 'map' }
  | { kind: 'run'; phase: string; done: number; total: number }
  | { kind: 'done'; created: number; failed: Failure[]; stopped: boolean; error?: string };

interface Failure {
  /** Index into the body rows. */
  row: number;
  message: string;
}

interface Loaded {
  name: string;
  text: string;
}

/** A target as a field, for converting cells: the real field, or a stand-in for one not made yet. */
function targetField(t: Target, col: number, fields: Field[], values: () => string[]): Field | null {
  if (t.kind === 'skip') return null;
  if (t.kind === 'field') return fields.find((f) => f.id === t.fieldId) ?? null;
  const req = newFieldRequest(t, values());
  return { id: `new:${col}`, tableId: '', name: req.name, type: req.type, options: req.options ?? {}, primary: false, order: 0, broken: false };
}

/**
 * Imports a CSV file into a table (#60): pick a file, check how its columns
 * map to fields (or new fields) and how the first rows convert, then import
 * in batches with progress and a summary of rows that didn't make it.
 */
export function ImportDialog({ schema, workspace, onClose }: { schema: TableSchema; workspace: Workspace; onClose: () => void }) {
  const ref = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  const tableId = schema.table.id;
  const [step, setStep] = useState<Step>({ kind: 'pick' });
  const [file, setFile] = useState<Loaded | null>(null);
  const [delimiter, setDelimiter] = useState<Delimiter>(',');
  const [hasHeader, setHasHeader] = useState(true);
  const [decimalComma, setDecimalComma] = useState(false);
  const [dayFirst, setDayFirst] = useState(true);
  const [skipBad, setSkipBad] = useState(true);
  const [targets, setTargets] = useState<Target[]>([]);
  const stop = useRef(false);

  useEffect(() => {
    ref.current?.showModal();
  }, []);

  // Files can't come from a CSV.
  const fields = schema.fields.filter((f) => !f.broken && f.type !== 'attachment');
  const separators = decimalComma ? COMMA_DECIMAL : PLAIN_SEPARATORS;

  const parsed = useMemo(() => (file ? parseCsv(file.text, delimiter, MAX_ROWS + 1) : null), [file, delimiter]);
  const rows = parsed?.rows ?? [];
  const body = useMemo(() => (hasHeader ? rows.slice(1) : rows), [rows, hasHeader]);
  const headers = useMemo(() => headersOf(rows, hasHeader), [rows, hasHeader]);
  const tooMany = !!parsed && (parsed.truncated || body.length > MAX_ROWS);

  // A new delimiter or header setting starts the mapping over.
  const headerKey = headers.join('\u0000');
  useEffect(() => {
    if (file) setTargets(autoMap(headers, body, fields, separators));
  }, [headerKey, file]);

  const targetFields = useMemo(
    () => targets.map((t, col) => targetField(t, col, fields, () => columnValues(body, col))),
    [targets, schema, body],
  );
  const ctx: ConvertContext = { users: workspace.users, linkIds: new Map(), separators, dayFirst };
  // Link cells are matched to records on import, so the preview leaves them unchecked.
  const checkable = targetFields.map((f) => (f && f.type !== 'link' ? f : null));
  const converted = useMemo(() => body.map((r) => convertRow(r, checkable, ctx)), [body, targetFields, separators, dayFirst, workspace.users]);
  const badRows = converted.filter((c) => c.errors.length > 0).length;
  const problem = targets.length ? mappingProblem(targets, fields) : null;

  async function pick(f: File | undefined) {
    if (!f) return;
    if (f.size > MAX_FILE_BYTES) {
      setStep({ kind: 'pick', error: `${f.name} is ${(f.size / 1024 / 1024).toFixed(1)} MB. Files can be at most 10 MB.` });
      return;
    }
    const text = decode(new Uint8Array(await f.arrayBuffer()));
    if (text.trim() === '') {
      setStep({ kind: 'pick', error: `${f.name} is empty.` });
      return;
    }
    const d = sniffDelimiter(text);
    setDelimiter(d);
    setDecimalComma(d === ';');
    setFile({ name: f.name, text });
    setStep({ kind: 'map' });
  }

  async function run() {
    stop.current = false;
    const failures: Failure[] = [];
    let created = 0;
    try {
      // 1. New fields, in column order.
      setStep({ kind: 'run', phase: 'Adding fields', done: 0, total: body.length });
      const real: (Field | null)[] = [...targetFields];
      for (const [col, t] of targets.entries()) {
        if (t.kind !== 'new') continue;
        real[col] = await api<Field>('POST', `/tables/${tableId}/fields`, newFieldRequest(t, columnValues(body, col)));
      }
      if (targets.some((t) => t.kind === 'new')) await loadTable(tableId);

      // 2. Link titles to record IDs.
      setStep({ kind: 'run', phase: 'Matching linked records', done: 0, total: body.length });
      const linkIds = new Map<string, Map<string, string>>();
      for (const [col, f] of real.entries()) {
        if (!f || f.type !== 'link' || !f.options.linkTableId) continue;
        const titles = [...new Set(body.flatMap((r) => splitTitles(r[col] ?? '')))];
        const found = new Map<string, string>();
        for (let i = 0; i < titles.length; i += TITLE_CHUNK) {
          for (const [k, v] of await findByTitles(f.options.linkTableId, titles.slice(i, i + TITLE_CHUNK))) found.set(k, v);
        }
        linkIds.set(f.id, found);
      }

      // 3. Convert, then send in batches.
      const full: ConvertContext = { ...ctx, linkIds };
      const pending: { row: number; record: RecordInput }[] = [];
      body.forEach((cells, row) => {
        const c = convertRow(cells, real, full);
        if (c.errors.length > 0 && skipBad) failures.push({ row, message: describe(c.errors, headers) });
        else pending.push({ row, record: { fields: c.fields } });
      });
      let done = failures.length;
      for (const batch of batches(pending)) {
        if (stop.current) break;
        setStep({ kind: 'run', phase: 'Importing', done, total: body.length });
        const res = await api<ImportRecordsResponse>('POST', `/tables/${tableId}/records/import`, { records: batch.map((b) => b.record) } satisfies ImportRecordsRequest);
        created += res.created.length;
        const byField = new Map(real.filter((f): f is Field => !!f).map((f) => [f.id, f.name]));
        for (const f of res.failed) {
          const name = f.fieldId ? byField.get(f.fieldId) : undefined;
          failures.push({ row: batch[f.index].row, message: name ? `${name}: ${f.message}` : f.message });
        }
        done += batch.length;
      }
      failures.sort((a, b) => a.row - b.row);
      setStep({ kind: 'done', created, failed: failures, stopped: stop.current });
    } catch (e) {
      failures.sort((a, b) => a.row - b.row);
      setStep({ kind: 'done', created, failed: failures, stopped: false, error: asApiError(e).message });
    } finally {
      existingCache(tableId)?.onRecordEvent('bulk', []);
      void loadTable(tableId).catch(() => {});
    }
  }

  function downloadFailed(failed: Failure[]) {
    const head = hasHeader ? [...(rows[0] ?? []), 'Import error'] : [...headers, 'Import error'];
    const csv = toCsv([head, ...failed.map((f) => [...body[f.row], f.message])]);
    const url = URL.createObjectURL(new Blob(['\ufeff', csv], { type: 'text/csv;charset=utf-8' }));
    const a = document.createElement('a');
    a.href = url;
    a.download = `${(file?.name ?? 'import').replace(/\.[^.]+$/, '')} - not imported.csv`;
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  }

  const lineOf = (row: number) => row + (hasHeader ? 2 : 1);
  const busy = step.kind === 'run';

  return createPortal(
    <dialog
      ref={ref}
      className="tb-dialog tb-import"
      aria-labelledby={titleId}
      onClose={onClose}
      onCancel={(e) => {
        if (busy) e.preventDefault();
      }}
    >
      <div className="tb-stack">
        <h2 id={titleId} className="tb-dialog__title">Import CSV into {schema.table.name}</h2>

        {step.kind === 'pick' && (
          <>
            <DropZone onFile={pick} />
            <p className="tb-muted tb-import__hint">
              Comma, semicolon or tab separated, UTF-8 or Excel's Windows encoding. Up to 10 MB and {MAX_ROWS.toLocaleString()} rows. Records are added at the end of the table.
            </p>
            {step.error && <p className="tb-form-error" role="alert">{step.error}</p>}
            <div className="tb-row tb-dialog__actions">
              <button type="button" className="tb-btn" onClick={onClose}>Cancel</button>
            </div>
          </>
        )}

        {step.kind === 'map' && file && (
          <>
            <div className="tb-import__options">
              <span className="tb-import__file" title={file.name}>{file.name} · {body.length.toLocaleString()} {body.length === 1 ? 'row' : 'rows'}</span>
              <div className="tb-import__option">
                <span>Separator</span>
                <Select label="Separator" value={delimiter} options={DELIMITERS.map((d) => ({ value: d.value, label: d.label }))} onChange={setDelimiter} />
              </div>
              <div className="tb-import__option">
                <span>Numbers</span>
                <Select
                  label="Decimal separator"
                  value={decimalComma ? 'comma' : 'point'}
                  options={[{ value: 'point', label: '1,234.5' }, { value: 'comma', label: '1.234,5' }]}
                  onChange={(v) => setDecimalComma(v === 'comma')}
                />
              </div>
              <div className="tb-import__option">
                <span>Dates like 03/04/2025</span>
                <Select
                  label="Date order"
                  value={dayFirst ? 'dmy' : 'mdy'}
                  options={[{ value: 'dmy', label: '3 April' }, { value: 'mdy', label: 'March 4' }]}
                  onChange={(v) => setDayFirst(v === 'dmy')}
                />
              </div>
              <label className="tb-import__check">
                <input type="checkbox" className="tb-checkbox" checked={hasHeader} onChange={(e) => setHasHeader(e.target.checked)} />
                First row is column names
              </label>
            </div>

            {tooMany ? (
              <p className="tb-form-error" role="alert">This file has more than {MAX_ROWS.toLocaleString()} rows. Split it and import the parts one at a time.</p>
            ) : (
              <>
                <div className="tb-import__scroll">
                  <table className="tb-import__table">
                    <thead>
                      <tr>
                        {headers.map((h, col) => (
                          <th key={col} scope="col">
                            <div className="tb-import__col">{h}</div>
                            <TargetPicker
                              target={targets[col] ?? { kind: 'skip' }}
                              header={h}
                              fields={fields}
                              onChange={(t) => setTargets(targets.map((x, i) => (i === col ? t : x)))}
                            />
                          </th>
                        ))}
                      </tr>
                    </thead>
                    <tbody>
                      {body.slice(0, PREVIEW_ROWS).map((cells, row) => (
                        <tr key={row}>
                          {headers.map((_, col) => {
                            const error = converted[row]?.errors.find((e) => e.col === col);
                            const skipped = targets[col]?.kind === 'skip';
                            return (
                              <td key={col} className={error ? 'tb-import__bad' : skipped ? 'tb-import__skipped' : undefined} title={error?.message}>
                                {cells[col] ?? ''}
                                {error && <span className="tb-import__err">{error.message}</span>}
                              </td>
                            );
                          })}
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
                {body.length > PREVIEW_ROWS && <p className="tb-muted tb-import__hint">Showing the first {PREVIEW_ROWS} of {body.length.toLocaleString()} rows.</p>}
                {badRows > 0 && (
                  <fieldset className="tb-import__policy">
                    <legend>{badRows.toLocaleString()} {badRows === 1 ? 'row has' : 'rows have'} cells that don't fit their field</legend>
                    <label><input type="radio" name="policy" checked={skipBad} onChange={() => setSkipBad(true)} /> Skip those rows (you can download them afterwards)</label>
                    <label><input type="radio" name="policy" checked={!skipBad} onChange={() => setSkipBad(false)} /> Import them, leaving those cells empty</label>
                  </fieldset>
                )}
                {problem && <p className="tb-form-error" role="alert">{problem}</p>}
              </>
            )}
            <div className="tb-row tb-dialog__actions">
              <button type="button" className="tb-btn" onClick={() => { setFile(null); setStep({ kind: 'pick' }); }}>Choose another file</button>
              <button type="button" className="tb-btn" onClick={onClose}>Cancel</button>
              <button type="button" className="tb-btn tb-btn--primary" disabled={tooMany || !!problem || body.length === 0} onClick={() => void run()}>
                Import {body.length.toLocaleString()} {body.length === 1 ? 'row' : 'rows'}
              </button>
            </div>
          </>
        )}

        {step.kind === 'run' && (
          <>
            <p>{step.phase}… {step.phase === 'Importing' && `${step.done.toLocaleString()} of ${step.total.toLocaleString()} rows`}</p>
            <progress className="tb-import__progress" max={step.total || 1} value={step.phase === 'Importing' ? step.done : undefined} />
            <div className="tb-row tb-dialog__actions">
              <button type="button" className="tb-btn" onClick={() => (stop.current = true)}>Stop after this batch</button>
            </div>
          </>
        )}

        {step.kind === 'done' && (
          <>
            <p role="status">
              Imported {step.created.toLocaleString()} {step.created === 1 ? 'record' : 'records'}.
              {step.failed.length > 0 && ` ${step.failed.length.toLocaleString()} ${step.failed.length === 1 ? 'row' : 'rows'} didn't import.`}
              {step.stopped && ' You stopped the import; the rest of the file was left out.'}
            </p>
            {step.error && <p className="tb-form-error" role="alert">The import stopped: {step.error}</p>}
            {step.failed.length > 0 && (
              <ul className="tb-import__failures">
                {step.failed.slice(0, 20).map((f) => <li key={f.row}><strong>Row {lineOf(f.row)}</strong> {f.message}</li>)}
                {step.failed.length > 20 && <li className="tb-muted">and {(step.failed.length - 20).toLocaleString()} more</li>}
              </ul>
            )}
            <div className="tb-row tb-dialog__actions">
              {step.failed.length > 0 && <button type="button" className="tb-btn" onClick={() => downloadFailed(step.failed)}>Download rows that didn't import</button>}
              <button type="button" className="tb-btn tb-btn--primary" autoFocus onClick={onClose}>Done</button>
            </div>
          </>
        )}
      </div>
    </dialog>,
    document.body,
  );
}

function describe(errors: CellError[], headers: string[]): string {
  return errors.map((e) => `${headers[e.col]}: ${e.message}`).join('; ');
}

function DropZone({ onFile }: { onFile: (f: File | undefined) => void }) {
  const [over, setOver] = useState(false);
  const inputId = useId();
  const drop = (e: DragEvent<HTMLLabelElement>) => {
    e.preventDefault();
    setOver(false);
    onFile(e.dataTransfer.files[0]);
  };
  return (
    <label
      htmlFor={inputId}
      className={over ? 'tb-import__drop tb-import__drop--over' : 'tb-import__drop'}
      onDragOver={(e) => { e.preventDefault(); setOver(true); }}
      onDragLeave={() => setOver(false)}
      onDrop={drop}
    >
      <strong>Choose a CSV file</strong>
      <span className="tb-muted">or drop it here</span>
      <input
        id={inputId}
        type="file"
        accept=".csv,.tsv,.txt,text/csv,text/tab-separated-values"
        className="tb-import__input"
        onChange={(e: ChangeEvent<HTMLInputElement>) => onFile(e.target.files?.[0])}
      />
    </label>
  );
}

const SKIP = 'skip';
const NEW = 'new:';

function TargetPicker({ target, header, fields, onChange }: { target: Target; header: string; fields: Field[]; onChange: (t: Target) => void }) {
  const value = target.kind === 'skip' ? SKIP : target.kind === 'field' ? target.fieldId : `${NEW}${target.type}`;
  return (
    <div className="tb-import__target">
      <Select
        label={`Import ${header} into`}
        value={value}
        options={[
          { value: SKIP, label: "Don't import" },
          ...fields.map((f) => ({ value: f.id, label: `${f.name} (${typeLabel(f.type)})` })),
          ...NEW_FIELD_TYPES.map((t) => ({ value: `${NEW}${t}`, label: `New: ${typeLabel(t)}` })),
        ]}
        onChange={(v) => {
          if (v === SKIP) onChange({ kind: 'skip' });
          else if (v.startsWith(NEW)) onChange({ kind: 'new', name: target.kind === 'new' ? target.name : header, type: v.slice(NEW.length) as FieldType });
          else onChange({ kind: 'field', fieldId: v });
        }}
      />
      {target.kind === 'new' && (
        <input
          className="tb-input"
          aria-label={`Name of the new field for ${header}`}
          value={target.name}
          maxLength={100}
          onChange={(e) => onChange({ ...target, name: e.target.value })}
        />
      )}
    </div>
  );
}
