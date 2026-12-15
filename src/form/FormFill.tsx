import { useId, useRef, useState, type FormEvent } from 'react';
import type { CellValue, Field } from '../../shared/types.ts';
import { FieldInput } from '../grid/editors/FieldInput.tsx';
import type { CellContext } from '../grid/format.ts';

/** One question as it is asked. */
export interface Question {
  field: Field;
  label: string;
  help: string | null;
  required: boolean;
}

export interface FormTexts {
  title: string;
  description: string | null;
  submitLabel: string;
  thanks: string;
}

/** Why a submission failed: a message, and the field it is about when there is one. */
export interface SubmitError {
  message: string;
  field?: string;
}

/** No answer: what a required question refuses. */
export function unanswered(value: CellValue | undefined): boolean {
  return value === null || value === undefined || value === false || (typeof value === 'string' && !value.trim()) || (Array.isArray(value) && value.length === 0);
}

/** The answers a fresh form starts with: each question's field default. */
function startingValues(questions: Question[]): Record<string, CellValue> {
  const out: Record<string, CellValue> = {};
  for (const q of questions) {
    const value = q.field.options.defaultValue;
    if (value !== undefined) out[q.field.id] = value;
  }
  return out;
}

/**
 * A working form: the questions with the record sheet's editors, required
 * answers checked here first, then the thanks message and "Submit another".
 */
export function FormFill({ texts, questions, ctx, onSubmit, anotherLabel = 'Submit another response' }: {
  texts: FormTexts;
  questions: Question[];
  ctx: CellContext;
  /** Resolves to null once the response is saved. */
  onSubmit: (values: Record<string, CellValue>) => Promise<SubmitError | null>;
  anotherLabel?: string;
}) {
  const id = useId();
  const [values, setValues] = useState<Record<string, CellValue>>(() => startingValues(questions));
  // Titles of records picked in link questions.
  const [titles, setTitles] = useState<Record<string, string | null>>({});
  const shown: CellContext = { ...ctx, titles: { ...ctx.titles, ...titles } };
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [formError, setFormError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState(false);
  // Bumped by "Submit another", so the editors start empty again.
  const [round, setRound] = useState(0);
  const form = useRef<HTMLFormElement>(null);

  async function submit(e: FormEvent) {
    e.preventDefault();
    if (busy) return;
    const missing: Record<string, string> = {};
    for (const q of questions) if (q.required && unanswered(values[q.field.id])) missing[q.field.id] = 'Required';
    setErrors(missing);
    setFormError(null);
    // An editor still holding text that didn't fit its field.
    const invalid = form.current?.querySelector<HTMLElement>('[aria-invalid="true"]');
    const first = Object.keys(missing)[0];
    if (first || invalid) {
      (invalid ?? form.current?.querySelector<HTMLElement>(`[data-question="${first}"] input, [data-question="${first}"] button, [data-question="${first}"] textarea`))?.focus();
      return;
    }
    setBusy(true);
    try {
      const error = await onSubmit(values);
      if (!error) {
        setDone(true);
        return;
      }
      if (error.field && questions.some((q) => q.field.id === error.field)) setErrors({ [error.field]: error.message });
      else setFormError(error.message);
    } finally {
      setBusy(false);
    }
  }

  if (done) {
    return (
      <div className="tb-form tb-form--done">
        <p className="tb-form__thanks">{texts.thanks}</p>
        <button
          type="button"
          className="tb-btn"
          onClick={() => {
            setValues(startingValues(questions));
            setErrors({});
            setRound((r) => r + 1);
            setDone(false);
          }}
        >
          {anotherLabel}
        </button>
      </div>
    );
  }

  return (
    <form ref={form} className="tb-form" noValidate onSubmit={submit} aria-labelledby={`${id}-title`}>
      <header className="tb-form__header">
        <h1 id={`${id}-title`} className="tb-form__title">{texts.title}</h1>
        {texts.description && <p className="tb-form__description">{texts.description}</p>}
      </header>
      {questions.length === 0 && <p className="tb-muted">This form has no questions yet.</p>}
      {questions.map((q) => {
        const inputId = `${id}-${q.field.id}`;
        return (
          <div key={`${round}-${q.field.id}`} className="tb-field tb-form__question" data-question={q.field.id}>
            <label className="tb-form__label" htmlFor={inputId}>
              {q.label}
              {q.required && (
                <>
                  <span className="tb-form__required" aria-hidden="true"> *</span>
                  <span className="tb-sr-only"> (required)</span>
                </>
              )}
            </label>
            {q.help && <p className="tb-form__help">{q.help}</p>}
            <FieldInput
              id={inputId}
              field={q.field}
              value={values[q.field.id] ?? null}
              ctx={shown}
              onCommit={(value, picked) => {
                if (picked) setTitles((t) => ({ ...t, ...picked }));
                setValues((v) => ({ ...v, [q.field.id]: value }));
                setErrors(({ [q.field.id]: _, ...rest }) => rest);
              }}
            />
            {errors[q.field.id] && <span className="tb-field__error" role="alert">{errors[q.field.id]}</span>}
          </div>
        );
      })}
      {formError && <p className="tb-form-error" role="alert">{formError}</p>}
      <div>
        <button type="submit" className="tb-btn tb-btn--primary" disabled={busy}>{texts.submitLabel}</button>
      </div>
    </form>
  );
}
