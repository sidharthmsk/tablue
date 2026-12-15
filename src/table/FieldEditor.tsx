import { useId, useState } from 'react';
import { browserZone } from '../../shared/dateTime.ts';
import { FIELD_TYPES, PRIMARY_TYPES } from '../../shared/fieldTypes.ts';
import type { Choice, CreateFieldRequest, Field, FieldChangePreview, FieldOptions, FieldType, Table, UpdateFieldRequest } from '../../shared/types.ts';
import { api } from '../api.ts';
import { loadTable } from '../stores/tables.ts';
import { DateInput } from '../ui/DatePicker.tsx';
import { Field as TextField } from '../ui/Field.tsx';
import { Popover } from '../ui/Popover.tsx';
import { Select } from '../ui/Select.tsx';
import { useAction } from '../ui/useAction.ts';
import { ChoicesEditor, isBlankChoice } from './ChoicesEditor.tsx';
import type { Pending } from './FieldDialogs.tsx';

/** The options a field starts with when it becomes `type`. */
function defaultOptions(type: FieldType, current: Field | null, tables: Table[]): FieldOptions {
  if (current?.type === type) return current.options;
  switch (type) {
    case 'number': return { decimals: 0 };
    case 'currency': return { currency: 'INR', decimals: 2 };
    case 'singleSelect':
    case 'multiSelect':
      // Between the two selects, the options and their colors carry over.
      return { choices: current?.type === 'singleSelect' || current?.type === 'multiSelect' ? current.options.choices ?? [] : [] };
    case 'link': return { linkTableId: tables[0]?.id, single: false };
    case 'dateTime': return { timeZone: browserZone() };
    default: return {};
  }
}

export function FieldEditor({ anchor, field, tableId, tables, onConfirm, onClose }: {
  anchor: HTMLElement;
  /** null when adding a field. */
  field: Field | null;
  tableId: string;
  /** Tables in the same project, for links. */
  tables: Table[];
  onConfirm: (pending: Pending) => void;
  onClose: () => void;
}) {
  const typeId = useId();
  const [name, setName] = useState(field?.name ?? '');
  const [type, setType] = useState<FieldType>(field?.type ?? 'text');
  const [options, setOptions] = useState<FieldOptions>(field?.options ?? {});

  const save = useAction(async () => {
    // An option added but never named is left out rather than refused.
    const sent = options.choices ? { ...options, choices: options.choices.filter((c) => !isBlankChoice(c)) } : options;
    if (!field) {
      await api('POST', `/tables/${tableId}/fields`, { name, type, options: sent } satisfies CreateFieldRequest);
    } else {
      const body: UpdateFieldRequest = {
        name: name === field.name ? undefined : name,
        type: type === field.type ? undefined : type,
        options: sent,
        defaultChoiceId: defaultChoiceId(sent),
      };
      const { cleared } = await api<FieldChangePreview>('PATCH', `/fields/${field.id}?dryRun=1`, body);
      if (cleared > 0) {
        onClose();
        onConfirm({ kind: 'change', field, body, cleared });
        return;
      }
      await api('PATCH', `/fields/${field.id}`, body);
    }
    await loadTable(tableId);
    onClose();
  });
  const makePrimary = useAction(async () => {
    await api('PATCH', `/fields/${field!.id}`, { primary: true } satisfies UpdateFieldRequest);
    await loadTable(tableId);
    onClose();
  });
  const error = save.error ?? makePrimary.error;

  // Nothing converts into a link, attachments don't convert either way, and the primary field keeps a title-friendly type.
  const typeChoices = FIELD_TYPES.filter(({ type: t }) =>
    (!field?.primary || PRIMARY_TYPES.includes(t)) &&
    (t !== 'link' || !field || field.type === 'link') &&
    (!field || (t === 'attachment') === (field.type === 'attachment')));

  return (
    <Popover anchor={anchor} label={field ? `Edit ${field.name}` : 'New field'} className="tb-popover--wide" onClose={onClose}>
      <form className="tb-stack tb-popover__body" onSubmit={(e) => { e.preventDefault(); save.run(); }}>
        {field?.broken ? (
          <p className="tb-form-error">
            {field.primary
              ? 'Its column is missing from Postgres, so make another field primary before deleting it.'
              : "This field's column is missing from Postgres, so it can only be deleted."}
          </p>
        ) : (
          <>
            <TextField label="Name" required maxLength={100} value={name} onChange={(e) => setName(e.target.value)} error={error?.path === 'name' ? error.message : undefined} />
            <div className="tb-field">
              <label className="tb-field__label" htmlFor={typeId}>Type</label>
              <Select
                id={typeId}
                label="Type"
                value={type}
                options={typeChoices.map(({ type: t, label }) => ({ value: t, label }))}
                onChange={(t) => {
                  setType(t);
                  setOptions(defaultOptions(t, field, tables));
                }}
              />
            </div>
            {field && field.type !== type && <ConversionNote from={field.type} to={type} />}
            <TypeOptions
              type={type}
              options={options}
              onChange={setOptions}
              onType={(t) => {
                setType(t);
                setOptions(defaultOptions(t, field, tables));
              }}
              tables={tables}
              linkLocked={field?.type === 'link'}
            />
            {CAN_DEFAULT.includes(type) && <DefaultValue key={type} type={type} options={options} onChange={setOptions} />}
            {error && error.path !== 'name' && <p className="tb-form-error" role="alert">{error.message}</p>}
          </>
        )}
        <div className="tb-row">
          {field && !field.primary && (
            <button type="button" className="tb-btn tb-btn--sm tb-btn--ghost" onClick={() => { onClose(); onConfirm({ kind: 'delete', field }); }}>
              Delete
            </button>
          )}
          {field && !field.primary && !field.broken && PRIMARY_TYPES.includes(field.type) && (
            <button type="button" className="tb-btn tb-btn--sm tb-btn--ghost" disabled={makePrimary.busy} onClick={() => makePrimary.run()}>
              Make primary
            </button>
          )}
          <span style={{ flex: 1 }} />
          {!field?.broken && <button className="tb-btn tb-btn--sm tb-btn--primary" disabled={save.busy}>{field ? 'Save' : 'Add field'}</button>}
        </div>
      </form>
    </Popover>
  );
}

/** What a conversion between the selects and text does to values, said before Save. */
function ConversionNote({ from, to }: { from: FieldType; to: FieldType }) {
  let note: string | null = null;
  if (from === 'multiSelect' && to === 'singleSelect') note = 'Each record keeps only its first option.';
  else if (from === 'multiSelect') note = 'Options become text separated by commas.';
  else if (to === 'multiSelect' && from !== 'singleSelect') note = 'Text is split at commas into options.';
  return note && <p className="tb-muted tb-field-note">{note}</p>;
}

/** IANA zones this browser knows, with UTC and `current` always there. */
function zoneNames(current: string | undefined): string[] {
  let names: string[] = [];
  try {
    names = (Intl as { supportedValuesOf?: (key: string) => string[] }).supportedValuesOf?.('timeZone') ?? [];
  } catch {
    names = [];
  }
  const all = new Set(['UTC', ...names]);
  if (current) all.add(current);
  return [...all];
}

function TypeOptions({ type, options, onChange, onType, tables, linkLocked }: {
  type: FieldType;
  options: FieldOptions;
  onChange: (options: FieldOptions) => void;
  /** Switches between date and date and time. */
  onType: (type: FieldType) => void;
  tables: Table[];
  linkLocked: boolean;
}) {
  const id = useId();
  const decimals = (
    <div className="tb-field">
      <label className="tb-field__label" htmlFor={`${id}-decimals`}>Decimals</label>
      <Select
        id={`${id}-decimals`}
        label="Decimals"
        value={String(options.decimals ?? 0)}
        options={[0, 1, 2, 3, 4, 5, 6, 7, 8].map((n) => ({ value: String(n), label: String(n) }))}
        onChange={(n) => onChange({ ...options, decimals: Number(n) })}
      />
    </div>
  );
  switch (type) {
    case 'number':
      return decimals;
    case 'currency':
      return (
        <div className="tb-row" style={{ alignItems: 'flex-start' }}>
          <TextField label="Currency" maxLength={3} value={options.currency ?? ''} onChange={(e) => onChange({ ...options, currency: e.target.value.toUpperCase() })} />
          {decimals}
        </div>
      );
    case 'date':
    case 'dateTime':
      return (
        <>
          <label className="tb-row">
            <input type="checkbox" checked={type === 'dateTime'} onChange={(e) => onType(e.target.checked ? 'dateTime' : 'date')} />
            Include a time
          </label>
          {type === 'dateTime' && (
            <>
              <TextField
                label="Time zone"
                list={`${id}-zones`}
                autoComplete="off"
                spellCheck={false}
                value={options.timeZone ?? ''}
                placeholder="UTC"
                onChange={(e) => onChange({ ...options, timeZone: e.target.value.trim() || undefined })}
              />
              <datalist id={`${id}-zones`}>
                {zoneNames(options.timeZone).map((z) => <option key={z} value={z} />)}
              </datalist>
              <p className="tb-muted tb-field-note">Times show and are typed on this clock, for everyone.</p>
            </>
          )}
        </>
      );
    case 'singleSelect':
    case 'multiSelect':
      return (
        <ChoicesEditor
          choices={options.choices ?? []}
          onChange={(choices) => onChange({ ...options, choices, defaultValue: keptDefault(options, choices) })}
        />
      );
    case 'link':
      return (
        <>
          <div className="tb-field">
            <label className="tb-field__label" htmlFor={`${id}-target`}>Links to</label>
            <Select
              id={`${id}-target`}
              label="Links to"
              disabled={linkLocked}
              value={options.linkTableId ?? ''}
              options={tables.map((t) => ({ value: t.id, label: t.name }))}
              onChange={(linkTableId) => onChange({ ...options, linkTableId })}
            />
          </div>
          <label className="tb-row">
            <input type="checkbox" checked={!options.single} onChange={(e) => onChange({ ...options, single: !e.target.checked })} />
            Allow linking to more than one record
          </label>
        </>
      );
    default:
      return null;
  }
}

/** Types whose new records can start with a value. Links and users would
 * need the record to still exist, so the server keeps no default for them. */
const CAN_DEFAULT: FieldType[] = ['text', 'longText', 'number', 'currency', 'singleSelect', 'date', 'dateTime', 'checkbox', 'email', 'phone', 'url'];

/**
 * The default after the choices changed: it follows its own choice through a
 * rename, and goes away with a choice that is gone. A choice has an ID once
 * the field is saved; until then an edit is recognised by its place in the
 * list, while a removal changes the list's length. Names come last, since two
 * options can share one until the field is saved.
 */
function keptDefault(options: FieldOptions, choices: Choice[]): string | undefined {
  const value = options.defaultValue;
  if (typeof value !== 'string') return undefined;
  const was = options.choices ?? [];
  const at = was.findIndex((c) => c.name === value);
  if (at < 0) return undefined;
  // A saved choice is followed by ID alone, so a default whose choice is gone goes with it.
  if (was[at].id) return choices.find((c) => c.id === was[at].id)?.name;
  const byPlace = choices.length === was.length ? choices[at] : undefined;
  return (byPlace ?? choices.find((c) => c.name === value))?.name;
}

/** The choice the default belongs to, so the server follows a rename by ID. */
function defaultChoiceId(options: FieldOptions): string | undefined {
  const value = options.defaultValue;
  if (typeof value !== 'string') return undefined;
  return (options.choices ?? []).find((c) => c.name === value)?.id;
}

/** The value a new record starts with when nobody sets the field. */
function DefaultValue({ type, options, onChange }: {
  type: FieldType;
  options: FieldOptions;
  onChange: (options: FieldOptions) => void;
}) {
  const id = useId();
  const value = options.defaultValue;
  const set = (v: string | number | boolean | undefined) => onChange({ ...options, defaultValue: v });

  if (type === 'checkbox') {
    return (
      <label className="tb-row">
        <input type="checkbox" checked={value === true} onChange={(e) => set(e.target.checked || undefined)} />
        Checked on new records
      </label>
    );
  }
  if (type === 'singleSelect') {
    return (
      <div className="tb-field">
        <label className="tb-field__label" htmlFor={`${id}-default`}>Default value</label>
        <Select
          id={`${id}-default`}
          label="Default value"
          value={typeof value === 'string' ? value : ''}
          options={[{ value: '', label: 'No default' }, ...(options.choices ?? []).map((c) => ({ value: c.name, label: c.name }))]}
          onChange={(name) => set(name || undefined)}
        />
      </div>
    );
  }
  if (type === 'date' || type === 'dateTime') {
    // A date and time's picker shows the field's clock, so it needs the field.
    const picker = { id: `${id}-default`, tableId: '', name: 'Default value', type, options, primary: false, order: 0, broken: false };
    return (
      <div className="tb-field">
        <label className="tb-field__label" htmlFor={`${id}-default`}>Default value</label>
        <DateInput id={`${id}-default`} label="Default value" field={picker} value={typeof value === 'string' ? value : null} onChange={(day) => set(day ?? undefined)} />
      </div>
    );
  }
  const numeric = type === 'number' || type === 'currency';
  return (
    <TextField
      label="Default value"
      placeholder="Empty"
      type={numeric ? 'number' : 'text'}
      step={numeric ? (options.decimals ? 1 / 10 ** options.decimals : 1) : undefined}
      value={value === undefined ? '' : String(value)}
      onChange={(e) => {
        const text = e.target.value;
        set(text === '' ? undefined : numeric ? Number(text) : text);
      }}
    />
  );
}
