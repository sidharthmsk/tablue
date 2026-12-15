import { useEffect, useRef, useState } from 'react';
import type { Field, User, ViewConfig } from '../../../shared/types.ts';
import { Icon } from '../../ui/Icon.tsx';
import { Popover } from '../../ui/Popover.tsx';
import { countConditions } from '../filterModel.ts';
import { FieldsBody } from './FieldsPopover.tsx';
import { FilterBody } from './FilterPopover.tsx';
import { GroupBody } from './GroupPopover.tsx';
import { RowHeightBody } from './RowHeightPopover.tsx';
import { SortBody } from './SortPopover.tsx';

export type Section = 'filter' | 'sort' | 'group' | 'fields' | 'density';

const SECTIONS: { value: Section; label: string }[] = [
  { value: 'filter', label: 'Filter' },
  { value: 'sort', label: 'Sort' },
  { value: 'group', label: 'Group' },
  { value: 'fields', label: 'Fields' },
  { value: 'density', label: 'Density' },
];

/** Opens the control from elsewhere: a column's "Filter by this field", or a chip. */
export interface ControlRequest {
  section: Section;
  /** Starts a filter condition on this field. */
  field?: string;
  nonce: number;
}

/** Quick Filter / Sort / Group buttons; they share ViewControl's popover. */
function ViewQuick({ config, open, onOpen }: {
  config: ViewConfig;
  open: Section | null;
  onOpen: (section: 'filter' | 'sort' | 'group', anchor: HTMLElement) => void;
}) {
  const conditions = countConditions(config.filter);
  const quick: { section: 'filter' | 'sort' | 'group'; label: string; icon: 'filter' | 'sort' | 'group'; on: boolean }[] = [
    { section: 'filter', label: conditions > 0 ? `Filter · ${conditions}` : 'Filter', icon: 'filter', on: conditions > 0 },
    { section: 'sort', label: config.sort.length > 1 ? `Sort · ${config.sort.length}` : 'Sort', icon: 'sort', on: config.sort.length > 0 },
    { section: 'group', label: 'Group', icon: 'group', on: !!config.group },
  ];
  return <>
    {quick.map((q) => (
      <button
        key={q.section}
        type="button"
        className={['tb-view-quick', `tb-view-quick--${q.section}`, q.on && 'tb-view-quick--on'].filter(Boolean).join(' ')}
        title={q.label}
        aria-haspopup="dialog"
        aria-expanded={open === q.section}
        aria-pressed={open === q.section}
        onClick={(e) => onOpen(q.section, e.currentTarget)}
      >
        <Icon name={q.icon} size="md" />
        {q.label}
      </button>
    ))}
  </>;
}

/**
 * One button for how a view shows its records: "Date ↓ · Filtered ③". Its
 * popover holds filter, sort, group, fields and density.
 */
export function ViewControl({ fields, users, config, onChange, request, matches }: {
  fields: Field[];
  users: User[];
  config: ViewConfig;
  onChange: (patch: Partial<ViewConfig>) => void;
  request: ControlRequest | null;
  matches: { shown: number | null; total: number | null };
}) {
  const button = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState<(ControlRequest & { anchor: HTMLElement }) | null>(null);

  useEffect(() => {
    if (!request || !button.current) return;
    setOpen({ ...request, anchor: button.current });
  }, [request]);

  const sort = config.sort[0];
  const sortField = sort && fields.find((f) => f.id === sort.field);
  const conditions = countConditions(config.filter);
  // The label already says "Name ↑": the badge counts settings the label can't show.
  const badge = conditions + (config.group ? 1 : 0);
  const label = sortField ? `${sortField.name} ${sort.dir === 'asc' ? '↑' : '↓'}` : 'Display';
  // The button's label is what it opens on: a sort when the view is sorted, else the filters.
  const first: Section = sortField ? 'sort' : 'filter';
  // On a phone the control is an icon: its name has to say what the icon can't.
  const name = [
    'View settings',
    ...(sortField ? [`sorted by ${sortField.name}, ${sort.dir === 'asc' ? 'ascending' : 'descending'}`] : []),
    ...(conditions > 0 ? [`${conditions} ${conditions === 1 ? 'filter' : 'filters'}`] : []),
    ...(config.group ? ['grouped'] : []),
  ].join(', ');

  return (
    <>
      <ViewQuick
        config={config}
        open={open?.section ?? null}
        onOpen={(section, anchor) => setOpen(open?.section === section && open.anchor === anchor ? null : { section, nonce: Date.now(), anchor })}
      />
      <button
        ref={button}
        type="button"
        className={badge ? 'tb-view-control tb-view-control--set' : 'tb-view-control'}
        aria-label={name}
        aria-expanded={open?.anchor === button.current}
        aria-haspopup="dialog"
        onClick={(e) => setOpen(open ? null : { section: first, nonce: Date.now(), anchor: e.currentTarget })}
      >
        <Icon name={conditions > 0 ? 'filter' : 'eye'} size="sm" />
        <span className="tb-view-control__label">
          {label}
          {conditions > 0 && <span className="tb-view-control__filtered"> · Filtered</span>}
        </span>
        {badge > 0 && <span className="tb-badge" aria-label={`${badge} settings`}>{badge}</span>}
      </button>
      {open && (
        <Popover key={open.nonce} anchor={open.anchor} label="View settings" className="tb-popover--view" onClose={() => setOpen(null)}>
          <div className="tb-view-control__tabs">
            <div className="tb-segmented tb-segmented--sm" role="tablist" aria-label="View settings">
              {SECTIONS.map((s) => (
                <button key={s.value} type="button" role="tab" aria-selected={open.section === s.value} aria-pressed={open.section === s.value} onClick={() => setOpen({ section: s.value, nonce: open.nonce, anchor: open.anchor })}>
                  {s.label}
                </button>
              ))}
            </div>
          </div>
          {open.section === 'filter' && (
            <FilterBody key={open.nonce} fields={fields} users={users} filter={config.filter} addField={open.field} matches={matches} onChange={(filter) => onChange({ filter })} />
          )}
          {open.section === 'sort' && <SortBody fields={fields} sort={config.sort} onChange={(s) => onChange({ sort: s })} />}
          {open.section === 'group' && <GroupBody fields={fields} group={config.group} onChange={(group) => onChange({ group })} />}
          {open.section === 'fields' && <FieldsBody fields={fields} hidden={config.hidden} onChange={(hidden) => onChange({ hidden })} />}
          {open.section === 'density' && <RowHeightBody value={config.rowHeight} onChange={(rowHeight) => onChange({ rowHeight })} />}
        </Popover>
      )}
    </>
  );
}
