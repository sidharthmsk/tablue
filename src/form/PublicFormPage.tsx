import { useEffect, useState } from 'react';
import type { Field, PublicForm, SubmitFormRequest } from '../../shared/types.ts';
import { api, asApiError } from '../api.ts';
import type { CellContext } from '../grid/format.ts';
import { FormFill, type Question } from './FormFill.tsx';

const ctx: CellContext = { users: [], titles: {} };

/** Adds a head tag for as long as the page is open. */
function useMeta(name: string, content: string) {
  useEffect(() => {
    const meta = document.createElement('meta');
    meta.name = name;
    meta.content = content;
    document.head.append(meta);
    return () => meta.remove();
  }, [name, content]);
}

/** `/f/:token`: a public form, outside the shell, with no sign-in. */
export default function PublicFormPage({ token }: { token: string }) {
  const [form, setForm] = useState<PublicForm | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  // The token is the only key to the form: keep it out of Referer headers and search engines.
  useMeta('referrer', 'no-referrer');
  useMeta('robots', 'noindex, nofollow');

  useEffect(() => {
    api<PublicForm>('GET', `/forms/${encodeURIComponent(token)}`).then(
      (res) => {
        setForm(res);
        document.title = res.title;
      },
      (e) => setProblem(asApiError(e).message),
    );
  }, [token]);

  const questions: Question[] = (form?.questions ?? []).map((q) => {
    const field: Field = {
      id: q.field,
      tableId: '',
      name: q.label,
      type: q.type,
      options: { choices: q.choices, decimals: q.decimals, currency: q.currency, defaultValue: q.defaultValue },
      primary: false,
      order: 0,
      broken: false,
    };
    return { field, label: q.label, help: q.help, required: q.required };
  });

  return (
    <div className="tb-public-form">
      <div className="tb-form-card">
        {problem ? (
          <p className="tb-form__thanks">{problem}</p>
        ) : form ? (
          <FormFill
            texts={form}
            questions={questions}
            ctx={ctx}
            onSubmit={async (values) => {
              try {
                await api('POST', `/forms/${encodeURIComponent(token)}/submit`, { fields: values } as SubmitFormRequest);
                return null;
              } catch (e) {
                const error = asApiError(e);
                return { message: error.message, field: error.path?.replace(/^fields\./, '') };
              }
            }}
          />
        ) : null}
      </div>
      <p className="tb-public-form__foot">Made with Tablue</p>
    </div>
  );
}
