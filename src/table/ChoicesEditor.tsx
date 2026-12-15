import { useEffect, useRef, useState, type KeyboardEvent } from 'react';
import type { Choice, TagColor } from '../../shared/types.ts';
import { Icon } from '../ui/Icon.tsx';
import { Select } from '../ui/Select.tsx';

const COLORS: TagColor[] = ['blue', 'green', 'orange', 'purple', 'red', 'yellow', 'gray'];
const COLOR_OPTIONS = COLORS.map((color) => ({ value: color, label: color[0].toUpperCase() + color.slice(1), color }));

/** A new option nobody named. Saving leaves it out, since the server refuses blank names. */
export const isBlankChoice = (c: Choice) => !c.id && c.name.trim() === '';

export function ChoicesEditor({ choices, onChange }: { choices: Choice[]; onChange: (choices: Choice[]) => void }) {
  const list = useRef<HTMLFieldSetElement>(null);
  // The option whose name to focus after the next render: one just added, or the next one down.
  const [focusAt, setFocusAt] = useState<number | null>(null);
  const update = (i: number, patch: Partial<Choice>) => onChange(choices.map((c, j) => (j === i ? { ...c, ...patch } : c)));
  const add = () => {
    onChange([...choices, { name: '', color: COLORS[choices.length % 6] }]);
    setFocusAt(choices.length);
  };

  useEffect(() => {
    if (focusAt === null) return;
    list.current?.querySelectorAll<HTMLInputElement>('.tb-choices__name')[focusAt]?.focus();
    setFocusAt(null);
  }, [focusAt]);

  // Enter finishes this option instead of saving the field, so more can be typed in a row (#135):
  // it moves to the next option, or starts a new one after the last. On a blank last one it just leaves it.
  function onKeyDown(e: KeyboardEvent<HTMLInputElement>, i: number) {
    if (e.key !== 'Enter' || e.nativeEvent.isComposing) return;
    e.preventDefault();
    if (i < choices.length - 1) setFocusAt(i + 1);
    else if (choices[i].name.trim()) add();
    else e.currentTarget.blur();
  }

  return (
    <fieldset ref={list} className="tb-field tb-choices">
      <legend className="tb-field__label">Options</legend>
      {choices.map((c, i) => {
        const label = c.name || `option ${i + 1}`;
        return (
          <div className="tb-row" key={c.id ?? `new-${i}`}>
            <Select label={`Color of ${label}`} value={c.color} options={COLOR_OPTIONS} onChange={(color) => update(i, { color })} />
            <input
              className="tb-input tb-choices__name"
              style={{ flex: 1 }}
              aria-label={`Option ${i + 1}`}
              value={c.name}
              onChange={(e) => update(i, { name: e.target.value })}
              onKeyDown={(e) => onKeyDown(e, i)}
            />
            <button type="button" className="tb-icon-btn" aria-label={`Remove ${label}`} onClick={() => onChange(choices.filter((_, j) => j !== i))}>
              <Icon name="close" size="sm" />
            </button>
          </div>
        );
      })}
      <button type="button" className="tb-btn tb-btn--sm tb-btn--ghost" style={{ alignSelf: 'flex-start' }} onClick={add}>
        Add option
      </button>
    </fieldset>
  );
}
