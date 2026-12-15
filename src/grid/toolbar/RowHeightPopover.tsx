import type { RowHeight } from '../../../shared/types.ts';
import { Popover } from '../../ui/Popover.tsx';

const OPTIONS: { value: RowHeight; label: string }[] = [
  { value: 'short', label: 'Short' },
  { value: 'medium', label: 'Medium' },
  { value: 'tall', label: 'Tall' },
];

export function RowHeightPopover({ anchor, onClose, ...body }: RowHeightBodyProps & { anchor: HTMLElement; onClose: () => void }) {
  return (
    <Popover anchor={anchor} label="Row height" onClose={onClose}>
      <RowHeightBody {...body} />
    </Popover>
  );
}

interface RowHeightBodyProps {
  value: RowHeight;
  onChange: (value: RowHeight) => void;
}

export function RowHeightBody({ value, onChange }: RowHeightBodyProps) {
  return (
    <div className="tb-popover__body">
      <div className="tb-segmented" role="group" aria-label="Row height">
        {OPTIONS.map((o) => (
          <button key={o.value} type="button" aria-pressed={value === o.value} onClick={() => onChange(o.value)}>{o.label}</button>
        ))}
      </div>
    </div>
  );
}
