import { useId } from 'react';
import type { Field } from '../../../shared/types.ts';
import { Popover } from '../../ui/Popover.tsx';
import { fieldOption, Select } from '../../ui/Select.tsx';
import { isSortable } from '../columns.ts';

export function GroupPopover({ anchor, onClose, ...body }: GroupBodyProps & { anchor: HTMLElement; onClose: () => void }) {
  return (
    <Popover anchor={anchor} label="Group" onClose={onClose}>
      <GroupBody {...body} />
    </Popover>
  );
}

interface GroupBodyProps {
  fields: Field[];
  group: string | null;
  onChange: (group: string | null) => void;
}

export function GroupBody({ fields, group, onChange }: GroupBodyProps) {
  const id = useId();
  return (
    <div className="tb-stack tb-popover__body">
      <div className="tb-field">
        <label className="tb-field__label" htmlFor={id}>Group records by</label>
        <Select
          id={id}
          label="Group records by"
          value={group ?? ''}
          options={[{ value: '', label: 'Nothing' }, ...fields.filter(isSortable).map(fieldOption)]}
          onChange={(v) => onChange(v || null)}
        />
      </div>
    </div>
  );
}
