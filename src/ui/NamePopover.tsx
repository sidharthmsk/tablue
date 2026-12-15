import { useState } from 'react';
import { Field } from './Field.tsx';
import { Popover } from './Popover.tsx';
import { useAction } from './useAction.ts';

type Props = {
  anchor: HTMLElement;
  label: string;
  submitLabel: string;
  initial?: string;
  onSubmit: (name: string) => Promise<void>;
  onClose: () => void;
};

/** One name field and a button: creating and renaming projects and tables. */
export function NamePopover({ anchor, label, submitLabel, initial = '', onSubmit, onClose }: Props) {
  const [name, setName] = useState(initial);
  const { run, busy, error } = useAction(async () => {
    await onSubmit(name.trim());
    onClose();
  });
  return (
    <Popover anchor={anchor} label={label} onClose={onClose}>
      <form className="tb-stack tb-popover__body" onSubmit={(e) => { e.preventDefault(); run(); }}>
        <Field
          label={label}
          required
          maxLength={100}
          value={name}
          onChange={(e) => setName(e.target.value)}
          onFocus={(e) => e.target.select()}
          error={error?.message}
        />
        <button className="tb-btn tb-btn--primary" disabled={busy || !name.trim()}>{submitLabel}</button>
      </form>
    </Popover>
  );
}
