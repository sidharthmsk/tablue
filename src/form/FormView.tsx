import { useEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from 'react';
import type { Field, FormConfig, FormField, FormLink, TableSchema, View, Workspace } from '../../shared/types.ts';
import { api } from '../api.ts';
import { FieldInput } from '../grid/editors/FieldInput.tsx';
import type { CellContext } from '../grid/format.ts';
import { indexAt } from '../kanban/drop.ts';
import { recordCache } from '../stores/records.ts';
import { updateViewConfig } from '../stores/tables.ts';
import { createRecords } from '../stores/writes.ts';
import { startDrag } from '../ui/drag.ts';
import { FIELD_ICONS, Icon } from '../ui/Icon.tsx';
import { FormFill, type FormTexts, type Question } from './FormFill.tsx';
import { FormShare } from './FormShare.tsx';

export const DEFAULT_SUBMIT = 'Submit';
export const DEFAULT_THANKS = 'Thanks, your response was recorded.';

/** User and link answers would show the team or the records to anyone with a public link. */
export const isPrivate = (f: Field) => f.type === 'user' || f.type === 'link' || f.type === 'attachment';

const EMPTY_FORM: FormConfig = { title: null, description: null, fields: [], submitLabel: null, thanks: null };

/** A form view: the form itself is the canvas, edited in place, with "Fill in" and sharing. */
export function FormView({ schema, view, workspace }: { schema: TableSchema; view: View; workspace: Workspace }) {
  const tableId = schema.table.id;
  const form = view.config.form ?? EMPTY_FORM;
  const save = (patch: Partial<FormConfig>) => updateViewConfig(tableId, view.id, { form: { ...form, ...patch } });
  const [mode, setMode] = useState<'build' | 'fill'>('build');
  const [share, setShare] = useState<HTMLElement | null>(null);
  // Undefined while loading.
  const [link, setLink] = useState<string | null | undefined>(undefined);
  const usable = schema.fields.filter((f) => !f.broken);
  const questions: Question[] = form.fields.flatMap((q) => {
    const field = usable.find((f) => f.id === q.field);
    return field ? [{ field, label: q.label || field.name, help: q.help, required: q.required }] : [];
  });
  const texts: FormTexts = {
    title: form.title || view.name,
    description: form.description,
    submitLabel: form.submitLabel || DEFAULT_SUBMIT,
    thanks: form.thanks || DEFAULT_THANKS,
  };
  const cache = recordCache(tableId);
  const ctx: CellContext = { users: workspace.users, titles: cache.titles };

  useEffect(() => {
    let live = true;
    api<FormLink>('GET', `/views/${view.id}/form-link`).then(
      (res) => live && setLink(res.token),
      () => live && setLink(null),
    );
    return () => {
      live = false;
    };
  }, [view.id]);

  return (
    <>
      <div className="tb-toolbar">
        <div className="tb-segmented" role="group" aria-label="Form mode">
          <button type="button" aria-pressed={mode === 'build'} onClick={() => setMode('build')}>Edit form</button>
          <button type="button" aria-pressed={mode === 'fill'} onClick={() => setMode('fill')}>Fill in</button>
        </div>
        <div className="tb-header__spacer" />
        <button
          type="button"
          className={link ? 'tb-toolbar__btn tb-form__share tb-toolbar__btn--active' : 'tb-toolbar__btn tb-form__share'}
          aria-label={link ? 'Share form · On' : 'Share form'}
          aria-expanded={share !== null}
          onClick={(e) => setShare(share ? null : e.currentTarget)}
        >
          <Icon name="globe" size="sm" />
          <span>{link ? 'Share form · On' : 'Share form'}</span>
        </button>
      </div>
      <div className="tb-form-page">
        {mode === 'fill' ? (
          <div className="tb-form-card">
            <FormFill
              key={view.id}
              texts={texts}
              questions={questions}
              ctx={ctx}
              anotherLabel="Submit another"
              onSubmit={async (values) => {
                const created = await createRecords(tableId, [{ fields: values }]);
                return created ? null : { message: "The response wasn't saved." };
              }}
            />
          </div>
        ) : (
          <FormBuilder form={form} texts={texts} viewName={view.name} fields={usable} ctx={ctx} publicLink={!!link} onSave={save} />
        )}
      </div>
      {share && link !== undefined && (
        <FormShare
          anchor={share}
          viewId={view.id}
          token={link}
          privateField={questions.find((q) => isPrivate(q.field))?.field ?? null}
          onToken={setLink}
          onClose={() => setShare(null)}
        />
      )}
    </>
  );
}

function FormBuilder({ form, texts, viewName, fields, ctx, publicLink, onSave }: {
  form: FormConfig;
  texts: FormTexts;
  viewName: string;
  fields: Field[];
  ctx: CellContext;
  publicLink: boolean;
  onSave: (patch: Partial<FormConfig>) => void;
}) {
  const asked = form.fields.filter((q) => fields.some((f) => f.id === q.field));
  const off = fields.filter((f) => !asked.some((q) => q.field === f.id));
  const [dragging, setDraggingState] = useState<{ id: string; index: number } | null>(null);
  const draggingRef = useRef(dragging);
  const setDragging = (d: typeof dragging) => {
    draggingRef.current = d;
    setDraggingState(d);
  };
  const list = useRef<HTMLOListElement>(null);
  const fieldOf = (id: string) => fields.find((f) => f.id === id)!;
  const setQuestion = (id: string, patch: Partial<FormField>) => onSave({ fields: form.fields.map((q) => (q.field === id ? { ...q, ...patch } : q)) });

  // While dragging, the list shows the question at its drop spot.
  let ordered = asked;
  if (dragging) {
    const moving = asked.find((q) => q.field === dragging.id);
    if (moving) {
      ordered = asked.filter((q) => q !== moving);
      ordered.splice(dragging.index, 0, moving);
    }
  }

  function move(id: string, to: number) {
    const moving = asked.find((q) => q.field === id);
    if (!moving) return;
    const rest = asked.filter((q) => q !== moving);
    rest.splice(to, 0, moving);
    if (rest.map((q) => q.field).join() !== asked.map((q) => q.field).join()) onSave({ fields: rest });
  }

  function handlePointerDown(e: PointerEvent<HTMLElement>, id: string) {
    const item = e.currentTarget.closest<HTMLElement>('li');
    if (!item) return;
    const others = () => [...(list.current?.querySelectorAll<HTMLElement>('[data-question]') ?? [])].filter((el) => el.dataset.question !== id);
    startDrag(e.nativeEvent, item, {
      onStart: () => setDragging({ id, index: asked.findIndex((q) => q.field === id) }),
      onMove: (_, y) => {
        const centers = others().map((el) => {
          const r = el.getBoundingClientRect();
          return r.top + r.height / 2;
        });
        const index = indexAt(centers, y);
        if (draggingRef.current && index !== draggingRef.current.index) setDragging({ id, index });
      },
      onDrop: () => {
        const d = draggingRef.current;
        setDragging(null);
        if (d) move(d.id, d.index);
      },
      onCancel: () => setDragging(null),
      scrollers: () => (list.current?.parentElement ? [list.current.parentElement] : []),
    });
  }

  return (
    <div className="tb-form-builder">
      <aside className="tb-form-builder__fields" aria-label="Fields">
        <p className="tb-field__label">On the form</p>
        {asked.length === 0 && <p className="tb-muted">No questions yet. Add fields below.</p>}
        <ol ref={list} className="tb-form-builder__list">
          {ordered.map((q, i) => {
            const f = fieldOf(q.field);
            return (
              <li key={q.field} data-question={q.field} className={dragging?.id === q.field ? 'tb-form-builder__item tb-form-builder__item--lifted' : 'tb-form-builder__item'}>
                <span className="tb-form-builder__handle" aria-hidden="true" onPointerDown={(e) => handlePointerDown(e, q.field)}>
                  <Icon name="drag" size="sm" />
                </span>
                <label>
                  <input type="checkbox" checked onChange={() => onSave({ fields: form.fields.filter((o) => o.field !== q.field) })} />
                  <Icon name={FIELD_ICONS[f.type]} size="sm" />
                  <span>{f.name}</span>
                </label>
                <span className="tb-form-builder__keys">
                  <button type="button" className="tb-icon-btn" aria-label={`Move ${f.name} up`} disabled={i === 0} onClick={() => move(q.field, i - 1)}>
                    <Icon name="arrowUp" size="xs" />
                  </button>
                  <button type="button" className="tb-icon-btn" aria-label={`Move ${f.name} down`} disabled={i === asked.length - 1} onClick={() => move(q.field, i + 1)}>
                    <Icon name="arrowDown" size="xs" />
                  </button>
                </span>
              </li>
            );
          })}
        </ol>
        {off.length > 0 && <p className="tb-field__label">Not on the form</p>}
        <ul className="tb-form-builder__list">
          {off.map((f) => {
            const blocked = publicLink && isPrivate(f);
            return (
              <li key={f.id} className="tb-form-builder__item">
                <label title={blocked ? `${f.name} can't be on a form with a public link` : undefined}>
                  <input
                    type="checkbox"
                    checked={false}
                    disabled={blocked}
                    onChange={() => onSave({ fields: [...form.fields, { field: f.id, label: null, help: null, required: false }] })}
                  />
                  <Icon name={FIELD_ICONS[f.type]} size="sm" />
                  <span className={blocked ? 'tb-muted' : undefined}>{f.name}</span>
                </label>
              </li>
            );
          })}
        </ul>
        {publicLink && off.some(isPrivate) && <p className="tb-muted tb-form-builder__note">People and link fields can't be asked while the form has a public link.</p>}
      </aside>

      <div className="tb-form-card tb-form tb-form--edit">
        <header className="tb-form__header">
          <EditableText className="tb-form__title" label="Form title" value={form.title} placeholder={viewName} onSave={(title) => onSave({ title })} />
          <EditableText className="tb-form__description" label="Description" multiline value={form.description} placeholder="Add a description" onSave={(description) => onSave({ description })} />
        </header>
        {asked.map((q) => {
          const f = fieldOf(q.field);
          // The caption above is editable text, not a label: give the preview's control a real one.
          const previewId = `fail-${q.field}-preview`;
          const labelled = f.type !== 'singleSelect' && f.type !== 'user' && f.type !== 'link';
          return (
            <section key={q.field} className="tb-form__question tb-form-edit__question" aria-label={q.label || f.name}>
              <EditableText className="tb-form__label" label={`Question for ${f.name}`} value={q.label} placeholder={f.name} onSave={(label) => setQuestion(q.field, { label })} />
              <EditableText className="tb-form__help" label={`Help text for ${f.name}`} value={q.help} placeholder="Add help text" onSave={(help) => setQuestion(q.field, { help })} />
              {labelled && <label className="tb-sr-only" htmlFor={previewId}>{q.label || f.name}</label>}
              <fieldset className="tb-form-edit__preview" disabled aria-label="Preview">
                <FieldInput id={labelled ? previewId : undefined} field={f} value={null} ctx={ctx} onCommit={() => {}} />
              </fieldset>
              <div className="tb-row tb-form-edit__actions">
                <label className="tb-row">
                  <input type="checkbox" checked={q.required} onChange={(e) => setQuestion(q.field, { required: e.target.checked })} />
                  Required
                </label>
                <button type="button" className="tb-btn tb-btn--sm tb-btn--ghost" onClick={() => onSave({ fields: form.fields.filter((o) => o.field !== q.field) })}>
                  Remove
                </button>
              </div>
            </section>
          );
        })}
        <div className="tb-form-edit__submit">
          <span className="tb-btn tb-btn--primary">
            <EditableText className="tb-form-edit__submit-label" label="Submit button label" value={form.submitLabel} placeholder={DEFAULT_SUBMIT} onSave={(submitLabel) => onSave({ submitLabel })} />
          </span>
        </div>
        <div className="tb-field">
          <span className="tb-field__label">After submitting</span>
          <EditableText className="tb-form__thanks" label="Thanks message" multiline value={form.thanks} placeholder={texts.thanks} onSave={(thanks) => onSave({ thanks })} />
        </div>
      </div>
    </div>
  );
}

/** Text edited in place, saved on blur or Enter (⌘/Ctrl+Enter when multiline); Esc puts it back. Empty saves null. */
function EditableText({ value, placeholder, label, multiline = false, className, onSave }: {
  value: string | null;
  placeholder: string;
  label: string;
  multiline?: boolean;
  className: string;
  onSave: (value: string | null) => void;
}) {
  const [text, setText] = useState(value ?? '');
  const focused = useRef(false);

  useEffect(() => {
    if (!focused.current) setText(value ?? '');
  }, [value]);

  const commit = () => {
    const next = text.trim() || null;
    if (next !== value) onSave(next);
  };
  const props = {
    className: `tb-form-edit__text ${className}`,
    'aria-label': label,
    placeholder,
    value: text,
    onFocus: () => {
      focused.current = true;
    },
    onBlur: () => {
      focused.current = false;
      commit();
    },
    onChange: (e: { target: { value: string } }) => setText(e.target.value),
    onKeyDown: (e: KeyboardEvent<HTMLInputElement | HTMLTextAreaElement>) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        setText(value ?? '');
        focused.current = false;
        requestAnimationFrame(() => (e.target as HTMLElement).blur());
      } else if (e.key === 'Enter' && (!multiline || e.metaKey || e.ctrlKey)) {
        e.preventDefault();
        (e.target as HTMLElement).blur();
      }
    },
  };
  return multiline ? <textarea rows={2} {...props} /> : <input {...props} />;
}
