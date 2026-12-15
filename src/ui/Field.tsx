import { useId, type InputHTMLAttributes } from 'react';

type Props = { label: string; error?: string } & InputHTMLAttributes<HTMLInputElement>;

export function Field({ label, error, ...input }: Props) {
  const id = useId();
  return (
    <div className="tb-field">
      <label className="tb-field__label" htmlFor={id}>
        {label}
      </label>
      <input
        id={id}
        className="tb-input"
        aria-invalid={error ? true : undefined}
        aria-describedby={error ? `${id}-error` : undefined}
        {...input}
      />
      {error && (
        <span id={`${id}-error`} className="tb-field__error">
          {error}
        </span>
      )}
    </div>
  );
}
