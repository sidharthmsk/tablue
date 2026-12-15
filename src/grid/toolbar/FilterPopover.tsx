import { useEffect, useRef, useState } from 'react';
import type { Field, User, Where } from '../../../shared/types.ts';
import { useFetch } from '../../stores/useFetch.ts';
import { DateInput } from '../../ui/DatePicker.tsx';
import { Icon } from '../../ui/Icon.tsx';
import { Popover } from '../../ui/Popover.tsx';
import { fieldOption, Select } from '../../ui/Select.tsx';
import { fetchTitles } from '../editors/linkSearch.ts';
import { LinkPicker } from '../editors/LinkPicker.tsx';
import { OptionsPicker } from '../editors/OptionsPicker.tsx';
import { LinkChip, OptionChips } from '../Cell.tsx';
import { defaultRow, fromWhere, needsValue, opLabel, opsFor, toWhere, type FilterRow, type FlatFilter } from '../filterModel.ts';

const SAVE_DELAY = 400;

/**
 * Conditions joined by "and" or "or". Complete conditions save a moment
 * after each change, and when the popover closes.
 */
export function FilterPopover({ anchor, onClose, ...body }: FilterBodyProps & { anchor: HTMLElement; onClose: () => void }) {
  return (
    <Popover anchor={anchor} label="Filter" className="tb-popover--filter" onClose={onClose}>
      <FilterBody {...body} />
    </Popover>
  );
}

interface FilterBodyProps {
  fields: Field[];
  users: User[];
  filter: Where | null;
  /** Starts a new condition on this field. */
  addField?: string;
  onChange: (filter: Where | null) => void;
  /** The view control's version: a "Filters" heading with All/Any, and "N of M rows match" with Clear all. */
  matches?: { shown: number | null; total: number | null };
}

export function FilterBody({ fields, users, filter, addField, onChange, matches }: FilterBodyProps) {
  const usable = fields.filter((f) => !f.broken);
  const [flat, setFlat] = useState<FlatFilter | null>(() => {
    const current = fromWhere(filter, fields);
    const field = usable.find((f) => f.id === addField);
    return current && field ? { ...current, rows: [...current.rows, defaultRow(field)] } : current;
  });
  const saved = useRef(JSON.stringify(filter));
  const pending = useRef<{ where: Where | null } | null>(null);
  const change = useRef(onChange);
  change.current = onChange;

  function flush() {
    const p = pending.current;
    if (!p) return;
    pending.current = null;
    saved.current = JSON.stringify(p.where);
    change.current(p.where);
  }

  useEffect(() => {
    if (!flat) return;
    const where = toWhere(flat);
    if (JSON.stringify(where) === saved.current) {
      pending.current = null;
      return;
    }
    pending.current = { where };
    const timer = setTimeout(flush, SAVE_DELAY);
    return () => clearTimeout(timer);
  }, [flat]);
  useEffect(() => flush, []);

  if (!flat) {
    return (
      <div className="tb-stack tb-popover__body">
        <p className="tb-muted">This view's filter was set outside the grid and is too complex to edit here.</p>
        <button
          type="button"
          className="tb-btn tb-btn--sm"
          onClick={() => {
            saved.current = 'null';
            change.current(null);
            setFlat({ conjunction: 'and', rows: [] });
          }}
        >
          Clear filter
        </button>
      </div>
    );
  }

  const update = (i: number, row: FilterRow) => setFlat({ ...flat, rows: flat.rows.map((r, j) => (j === i ? row : r)) });
  const setConjunction = (conjunction: 'and' | 'or') => setFlat({ ...flat, conjunction });
  return (
    <div className="tb-stack tb-popover__body">
      {matches && (
        <div className="tb-filter-head">
          <span className="tb-filter-head__title">Filters</span>
          <div className="tb-segmented tb-segmented--sm" role="group" aria-label="Match">
            <button type="button" aria-pressed={flat.conjunction === 'and'} onClick={() => setConjunction('and')}>All match</button>
            <button type="button" aria-pressed={flat.conjunction === 'or'} onClick={() => setConjunction('or')}>Any</button>
          </div>
        </div>
      )}
      {flat.rows.length === 0 && <p className="tb-muted">Add a condition to show only the records that match it.</p>}
      {flat.rows.map((row, i) => {
        const field = usable.find((f) => f.id === row.field);
        if (!field) return null;
        return (
          <div key={i} className="tb-filter-row">
            <span className="tb-filter-row__lead">
              {i === 0 ? 'Where' : i === 1 && !matches ? (
                <Select
                  label="Match"
                  value={flat.conjunction}
                  options={[{ value: 'and', label: 'and' }, { value: 'or', label: 'or' }]}
                  onChange={setConjunction}
                />
              ) : flat.conjunction}
            </span>
            <Select
              label="Field"
              value={row.field}
              options={usable.map(fieldOption)}
              onChange={(id) => update(i, defaultRow(usable.find((f) => f.id === id)!))}
            />
            <Select
              label="Condition"
              value={row.op}
              options={opsFor(field.type).map((op) => ({ value: op, label: opLabel(op) }))}
              onChange={(op) => update(i, { ...row, op, value: needsValue(op) ? row.value : null })}
            />
            {needsValue(row.op) ? <ValueInput field={field} users={users} value={row.value} onChange={(value) => update(i, { ...row, value })} /> : <span />}
            <button type="button" className="tb-icon-btn" aria-label="Remove condition" onClick={() => setFlat({ ...flat, rows: flat.rows.filter((_, j) => j !== i) })}>
              <Icon name="close" size="sm" />
            </button>
            {flat.rows.length > 0 && (
              <button type="button" className="tb-btn tb-btn--sm tb-btn--ghost" onClick={() => setFlat({ ...flat, rows: [] })}>
                Clear all
              </button>
            )}
          </div>
        );
      })}
      {usable.length > 0 && (
        <div>
          <button type="button" className="tb-btn tb-btn--sm tb-btn--ghost" onClick={() => setFlat({ ...flat, rows: [...flat.rows, defaultRow(usable[0])] })}>
            <Icon name="plus" size="sm" />
            Add condition
          </button>
        </div>
      )}
      {matches && (
        <div className="tb-filter-foot">
          <span className="tb-muted">
            {matches.shown === null ? '' : matches.total === null || flat.rows.length === 0 ? `${matches.shown.toLocaleString()} rows` : `${matches.shown.toLocaleString()} of ${matches.total.toLocaleString()} rows match`}
          </span>
          {flat.rows.length > 0 && (
            <button type="button" className="tb-btn tb-btn--sm tb-btn--ghost" onClick={() => setFlat({ ...flat, rows: [] })}>Clear all</button>
          )}
        </div>
      )}
    </div>
  );
}

function ValueInput({ field, users, value, onChange }: {
  field: Field;
  users: User[];
  value: FilterRow['value'];
  onChange: (value: FilterRow['value']) => void;
}) {
  switch (field.type) {
    case 'number':
    case 'currency':
      // Uncontrolled, so a half-typed "1." isn't rewritten to "1".
      return (
        <input
          className="tb-input"
          type="number"
          aria-label="Value"
          placeholder="Enter a number"
          defaultValue={typeof value === 'number' ? value : ''}
          onChange={(e) => onChange(e.target.value === '' ? null : Number(e.target.value))}
        />
      );
    // A date and time field filters by day, in its zone.
    case 'date':
    case 'dateTime':
      return <DateInput label="Value" value={typeof value === 'string' ? value : null} onChange={onChange} />;
    case 'singleSelect':
      return (
        <Select
          label="Value"
          value={typeof value === 'string' ? value : ''}
          options={[{ value: '', label: 'Choose an option' }, ...(field.options.choices ?? []).map((c) => ({ value: c.name, label: c.name, color: c.color }))]}
          onChange={(v) => onChange(v || null)}
        />
      );
    case 'user':
      return (
        <Select
          label="Value"
          value={typeof value === 'string' ? value : ''}
          options={[{ value: '', label: 'Choose a person' }, { value: 'me', label: 'Me' }, ...users.filter((u) => u.active).map((u) => ({ value: u.id, label: u.name }))]}
          onChange={(v) => onChange(v || null)}
        />
      );
    case 'checkbox':
      return (
        <Select
          label="Value"
          value={value === false ? 'false' : 'true'}
          options={[{ value: 'true', label: 'checked' }, { value: 'false', label: 'unchecked' }]}
          onChange={(v) => onChange(v === 'true')}
        />
      );
    case 'link':
      return <LinkValue field={field} value={typeof value === 'string' ? value : null} onChange={onChange} />;
    case 'multiSelect':
      return <OptionsValue field={field} value={Array.isArray(value) ? value : []} onChange={onChange} />;
    default:
      return <input className="tb-input" aria-label="Value" placeholder="Enter a value" value={typeof value === 'string' ? value : ''} onChange={(e) => onChange(e.target.value)} />;
  }
}

/** The options a "has any / all / none of" condition looks for. Filters don't make new options. */
function OptionsValue({ field, value, onChange }: { field: Field; value: string[]; onChange: (value: string[] | null) => void }) {
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  return (
    <>
      <button type="button" className="tb-select tb-link-value" aria-label="Value" aria-expanded={anchor !== null} onClick={(e) => setAnchor(anchor ? null : e.currentTarget)}>
        {value.length > 0 ? <OptionChips field={field} names={value} /> : 'Choose options'}
      </button>
      {anchor && (
        <OptionsPicker
          anchor={anchor}
          field={field}
          value={value}
          creates={false}
          onCommit={(names, chose) => {
            onChange(names.length > 0 ? names : null);
            setAnchor(null);
            if (chose) anchor.focus();
          }}
          onCancel={() => setAnchor(null)}
        />
      )}
    </>
  );
}

/** The record a "has" condition looks for, chosen with the link picker. */
function LinkValue({ field, value, onChange }: { field: Field; value: string | null; onChange: (value: string | null) => void }) {
  const target = field.options.linkTableId ?? '';
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const [picked, setPicked] = useState<Record<string, string | null>>({});
  const titles = useFetch(value && !(value in picked) ? `${target}\u0000${value}` : null, () => fetchTitles(target, [value!]));
  const label =
    value === null ? 'Choose a record'
    : value in picked ? <LinkChip id={value} title={picked[value]} />
    : titles.data ? (value in titles.data ? <LinkChip id={value} title={titles.data[value]} /> : 'Deleted record')
    : '…';
  return (
    <>
      <button type="button" className="tb-select tb-link-value" aria-label="Value" aria-expanded={anchor !== null} onClick={(e) => setAnchor(anchor ? null : e.currentTarget)}>
        {label}
      </button>
      {anchor && (
        <LinkPicker
          anchor={anchor}
          tableId={target}
          label={field.name}
          single
          value={value ? [value] : []}
          titles={{ ...titles.data, ...picked }}
          onCommit={(ids, t, chose) => {
            setPicked({ ...picked, ...t });
            onChange(ids[0] ?? null);
            setAnchor(null);
            // The picker had focus; give it back to the button, as Esc does. A press outside keeps its own focus.
            if (chose) anchor.focus();
          }}
          onCancel={() => setAnchor(null)}
        />
      )}
    </>
  );
}
