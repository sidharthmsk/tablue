import type { Field, SortItem } from '../../../shared/types.ts';
import { Icon } from '../../ui/Icon.tsx';
import { Popover } from '../../ui/Popover.tsx';
import { fieldOption, Select } from '../../ui/Select.tsx';
import { isSortable } from '../columns.ts';

export function SortPopover({ anchor, onClose, ...body }: SortBodyProps & { anchor: HTMLElement; onClose: () => void }) {
  return (
    <Popover anchor={anchor} label="Sort" className="tb-popover--sort" onClose={onClose}>
      <SortBody {...body} />
    </Popover>
  );
}

interface SortBodyProps {
  fields: Field[];
  sort: SortItem[];
  onChange: (sort: SortItem[]) => void;
}

export function SortBody({ fields, sort, onChange }: SortBodyProps) {
  const sortable = fields.filter(isSortable);
  const unused = sortable.find((f) => !sort.some((s) => s.field === f.id));
  const set = (i: number, item: SortItem) => onChange(sort.map((s, j) => (j === i ? item : s)));
  return (
    <div className="tb-stack tb-popover__body">
      {sort.length === 0 && <p className="tb-muted">Records are in the order they were added. Add a sort to order them by a field.</p>}
      {sort.map((s, i) => (
        <div key={i} className="tb-sort-row">
          <Select label="Sort by" value={s.field} options={sortable.map(fieldOption)} onChange={(field) => set(i, { ...s, field })} />
          <div className="tb-segmented" role="group" aria-label="Direction">
            <button type="button" aria-pressed={s.dir === 'asc'} onClick={() => set(i, { ...s, dir: 'asc' })}>{ascLabel(sortable.find((f) => f.id === s.field))}</button>
            <button type="button" aria-pressed={s.dir === 'desc'} onClick={() => set(i, { ...s, dir: 'desc' })}>{descLabel(sortable.find((f) => f.id === s.field))}</button>
          </div>
          <button type="button" className="tb-icon-btn" aria-label="Remove sort" onClick={() => onChange(sort.filter((_, j) => j !== i))}>
            <Icon name="close" size="sm" />
          </button>
        </div>
      ))}
      {unused && (
        <div>
          <button type="button" className="tb-btn tb-btn--sm tb-btn--ghost" onClick={() => onChange([...sort, { field: unused.id, dir: 'asc' }])}>
            <Icon name="plus" size="sm" />
            {sort.length ? 'Add another sort' : 'Add sort'}
          </button>
        </div>
      )}
    </div>
  );
}

/** Direction labels in the field's own terms: A → Z, 1 → 9, oldest → newest. */
/** Whether a field sorts oldest to newest. */
const isWhen = (f: Field | undefined) => f?.type === 'date' || f?.type === 'dateTime';

function ascLabel(f: Field | undefined): string {
  return f?.type === 'number' || f?.type === 'currency' ? '1 → 9' : isWhen(f) ? 'Oldest first' : f?.type === 'checkbox' ? 'Unchecked first' : 'A → Z';
}
function descLabel(f: Field | undefined): string {
  return f?.type === 'number' || f?.type === 'currency' ? '9 → 1' : isWhen(f) ? 'Newest first' : f?.type === 'checkbox' ? 'Checked first' : 'Z → A';
}
