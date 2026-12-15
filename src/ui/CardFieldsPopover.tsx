import type { Field } from '../../shared/types.ts';
import { FIELD_ICONS, Icon } from './Icon.tsx';
import { Popover } from './Popover.tsx';

/** Checkboxes for the fields cards show below their title, kept in field order. */
export function CardFieldsPopover({ anchor, fields, value, onChange, onClose }: {
  anchor: HTMLElement;
  fields: Field[];
  value: string[];
  onChange: (cardFields: string[]) => void;
  onClose: () => void;
}) {
  const others = fields.filter((f) => !f.primary && !f.broken);
  return (
    <Popover anchor={anchor} label="Card fields" onClose={onClose}>
      <div className="tb-stack tb-popover__body">
        {others.length === 0 ? (
          <p className="tb-muted">This table only has its primary field, which always shows.</p>
        ) : (
          <div className="tb-check-list">
            {others.map((f) => (
              <label key={f.id}>
                <input
                  type="checkbox"
                  checked={value.includes(f.id)}
                  onChange={(e) => onChange(others.filter((o) => (o.id === f.id ? e.target.checked : value.includes(o.id))).map((o) => o.id))}
                />
                <Icon name={FIELD_ICONS[f.type]} size="sm" />
                <span>{f.name}</span>
              </label>
            ))}
          </div>
        )}
      </div>
    </Popover>
  );
}

/** How many of `cardFields` a card can show. */
export function countCardFields(fields: Field[], cardFields: string[]): number {
  return fields.filter((f) => !f.primary && !f.broken && cardFields.includes(f.id)).length;
}
