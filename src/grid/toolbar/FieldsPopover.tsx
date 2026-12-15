import { useState } from 'react';
import type { Field } from '../../../shared/types.ts';
import { FIELD_ICONS, Icon } from '../../ui/Icon.tsx';
import { Popover } from '../../ui/Popover.tsx';

/** Which fields this view shows. The primary field always shows. */
export function FieldsPopover({ anchor, onClose, ...body }: FieldsBodyProps & { anchor: HTMLElement; onClose: () => void }) {
  return (
    <Popover anchor={anchor} label="Fields" onClose={onClose}>
      <FieldsBody {...body} />
    </Popover>
  );
}

interface FieldsBodyProps {
  fields: Field[];
  hidden: string[];
  onChange: (hidden: string[]) => void;
}

export function FieldsBody({ fields, hidden, onChange }: FieldsBodyProps) {
  const [query, setQuery] = useState('');
  const others = fields.filter((f) => !f.primary);
  const q = query.trim().toLowerCase();
  const shown = q ? others.filter((f) => f.name.toLowerCase().includes(q)) : others;
  const hiddenCount = others.filter((f) => hidden.includes(f.id)).length;
  return (
    <div className="tb-stack tb-popover__body tb-fields-pop">
      {others.length === 0 ? (
        <p className="tb-muted">This table only has its primary field, which always shows.</p>
      ) : (
        <>
          {others.length > 6 && (
            <label className="tb-search tb-fields-pop__search">
              <Icon name="search" size="sm" />
              <span className="tb-sr-only">Find a field</span>
              <input autoFocus placeholder="Find a field" value={query} onChange={(e) => setQuery(e.target.value)} />
            </label>
          )}
          <div className="tb-switch-list">
            {shown.map((f) => {
              const on = !hidden.includes(f.id);
              return (
                <label key={f.id} className="tb-switch-row">
                  <Icon name={f.broken ? 'warning' : FIELD_ICONS[f.type]} size="sm" />
                  <span className="tb-switch-row__name">{f.name}</span>
                  <input
                    type="checkbox"
                    role="switch"
                    className="tb-switch"
                    checked={on}
                    onChange={(e) => onChange(e.target.checked ? hidden.filter((h) => h !== f.id) : [...hidden, f.id])}
                  />
                </label>
              );
            })}
            {shown.length === 0 && <p className="tb-muted">No field called “{query.trim()}”.</p>}
          </div>
          <div className="tb-popover__foot">
            <span className="tb-muted">{hiddenCount === 0 ? 'All fields shown' : `${hiddenCount} hidden`}</span>
            <span className="tb-row">
              <button type="button" className="tb-btn tb-btn--sm tb-btn--ghost" disabled={hiddenCount === 0} onClick={() => onChange([])}>Show all</button>
              <button type="button" className="tb-btn tb-btn--sm tb-btn--ghost" disabled={hiddenCount === others.length} onClick={() => onChange(others.map((f) => f.id))}>Hide all</button>
            </span>
          </div>
        </>
      )}
    </div>
  );
}
