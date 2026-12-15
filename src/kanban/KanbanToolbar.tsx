import { useEffect, useId, useState, type MouseEvent } from 'react';
import { createPortal } from 'react-dom';
import type { Field, TagColor, User, ViewConfig } from '../../shared/types.ts';
import { countConditions } from '../grid/filterModel.ts';
import { FilterPopover } from '../grid/toolbar/FilterPopover.tsx';
import { PanelButton, SearchBox, ToolButton, ToolbarMore } from '../grid/toolbar/Toolbar.tsx';
import { headerSlot } from '../table/headerSlot.ts';
import { useStore } from '../stores/store.ts';
import { CardFieldsPopover, countCardFields } from '../ui/CardFieldsPopover.tsx';
import { Icon } from '../ui/Icon.tsx';
import { Popover } from '../ui/Popover.tsx';
import { Select } from '../ui/Select.tsx';

type Kind = 'filter' | 'stack' | 'cards' | 'hidden' | 'automations';

/** A hidden column that still exists. */
export interface HiddenColumn {
  key: string;
  label: string;
  color: TagColor;
}

export function KanbanToolbar({ fields, users, config, stack, hiddenColumns, unassigned, panel, onTogglePanel, search, onSearch, onNew, onChange }: {
  fields: Field[];
  users: User[];
  config: ViewConfig;
  stack: Field | null;
  hiddenColumns: HiddenColumn[];
  /** Records with no stack value, or null while unknown. */
  unassigned: number | null;
  /** Whether the tray is open. */
  panel: boolean;
  onTogglePanel: () => void;
  search: string;
  onSearch: (search: string) => void;
  onNew: (keyboard: boolean) => void;
  onChange: (patch: Partial<ViewConfig>) => void;
}) {
  const id = useId();
  const [open, setOpen] = useState<{ kind: Kind; anchor: HTMLElement } | null>(null);
  const toggle = (kind: Kind) => (e: MouseEvent<HTMLButtonElement>) => setOpen(open?.kind === kind ? null : { kind, anchor: e.currentTarget });
  const close = () => setOpen(null);
  const selects = fields.filter((f) => f.type === 'singleSelect' && !f.broken);
  const shownOnCards = countCardFields(fields, config.cardFields);
  const choices = stack?.options.choices ?? [];
  const checkboxes = fields.filter((f) => f.type === 'checkbox' && !f.broken);
  const [rule, setRule] = useState({ column: '', tick: '' });
  const ruleReady = choices.some((c) => c.id === rule.column) && checkboxes.some((f) => f.id === rule.tick);
  const rules = config.automations;
  const choiceName = (id: string) => choices.find((c) => c.id === id)?.name ?? 'a deleted column';
  const fieldName = (id: string) => fields.find((f) => f.id === id)?.name ?? 'a deleted field';
  const slots = useStore(headerSlot);
  // The tray's chip reads better in the page header than at the end of a toolbar it can be cut from.
  const chip = stack && unassigned !== 0 ? <PanelButton label={`No ${stack.name}`} count={unassigned} open={panel} onToggle={onTogglePanel} /> : null;

  // The last hidden column was shown again.
  useEffect(() => {
    if (open?.kind === 'hidden' && hiddenColumns.length === 0) close();
  }, [open, hiddenColumns.length]);

  return (
    <div className="tb-toolbar">
      <ToolButton icon="filter" label="Filter" accent detail={countConditions(config.filter) || null} open={open?.kind === 'filter'} onClick={toggle('filter')} />
      <ToolButton icon="kanban" label="Stack by" detail={stack?.name ?? null} open={open?.kind === 'stack'} onClick={toggle('stack')} />
      <ToolButton icon="rows" label="Card fields" detail={shownOnCards || null} open={open?.kind === 'cards'} spare onClick={toggle('cards')} />
      {hiddenColumns.length > 0 && (
        <ToolButton icon="eye" label="Hidden" detail={hiddenColumns.length} open={open?.kind === 'hidden'} onClick={toggle('hidden')} />
      )}
      {stack && (
        <ToolButton icon="bolt" label="Automations" detail={rules.length || null} open={open?.kind === 'automations'} spare onClick={toggle('automations')} />
      )}
      <SearchBox search={search} onSearch={onSearch} />
      <button type="button" className="tb-icon-btn tb-icon-btn--accent" aria-label="New card" title="New card" onClick={(e) => onNew(e.detail === 0)}>
        <Icon name="plus" size="sm" />
      </button>
      <ToolbarMore
        label="More board controls"
        items={[
          { label: `Card fields · ${shownOnCards}`, onSelect: (anchor) => setOpen({ kind: 'cards', anchor }) },
          ...(stack ? [{ label: `Automations · ${rules.length}`, onSelect: (anchor: HTMLElement) => setOpen({ kind: 'automations' as const, anchor }) }] : []),
        ]}
      />
      {chip && (slots ? createPortal(chip, slots) : chip)}

      {open?.kind === 'filter' && (
        <FilterPopover anchor={open.anchor} fields={fields} users={users} filter={config.filter} onChange={(filter) => onChange({ filter })} onClose={close} />
      )}
      {open?.kind === 'stack' && (
        <Popover anchor={open.anchor} label="Stack by" onClose={close}>
          <div className="tb-stack tb-popover__body">
            {selects.length === 0 ? (
              <p className="tb-muted">Add a single select field to stack records by it.</p>
            ) : (
              <div className="tb-field">
                <label className="tb-field__label" htmlFor={id}>Stack records by</label>
                <Select
                  id={id}
                  label="Stack records by"
                  value={stack?.id ?? ''}
                  options={[{ value: '', label: 'None' }, ...selects.map((f) => ({ value: f.id, label: f.name }))]}
                  onChange={(v) => onChange({ stack: v || null, hiddenStacks: [] })}
                />
              </div>
            )}
          </div>
        </Popover>
      )}
      {open?.kind === 'automations' && (
        <Popover anchor={open.anchor} label="Automations" className="tb-popover--wide" onClose={close}>
          <div className="tb-stack tb-popover__body tb-rules">
            {rules.length === 0 ? (
              <p className="tb-muted">When a card moves into a column, tick a checkbox.</p>
            ) : (
              <ul className="tb-rules__list">
                {rules.map((r, i) => (
                  <li key={`${r.column}:${r.tick}:${i}`} className="tb-rules__item">
                    <span>
                      Moving a card to <strong>{choiceName(r.column)}</strong> ticks <strong>{fieldName(r.tick)}</strong>
                    </span>
                    <button
                      type="button"
                      className="tb-icon-btn"
                      aria-label={`Remove the automation for ${choiceName(r.column)}`}
                      onClick={() => onChange({ automations: rules.filter((_, j) => j !== i) })}
                    >
                      <Icon name="close" size="xs" />
                    </button>
                  </li>
                ))}
              </ul>
            )}
            {stack && choices.length > 0 && checkboxes.length > 0 ? (
              <div className="tb-field">
                <label className="tb-field__label" htmlFor={`${id}-when`}>When a card moves to</label>
                <Select
                  id={`${id}-when`}
                  label="When a card moves to"
                  value={rule.column}
                  options={[{ value: '', label: 'Choose a column' }, ...choices.filter((c) => !!c.id).map((c) => ({ value: c.id!, label: c.name }))]}
                  onChange={(column) => setRule({ ...rule, column })}
                />
                <label className="tb-field__label" htmlFor={`${id}-tick`}>tick</label>
                <Select
                  id={`${id}-tick`}
                  label="Tick"
                  value={rule.tick}
                  options={[{ value: '', label: 'Choose a checkbox' }, ...checkboxes.map((f) => ({ value: f.id, label: f.name }))]}
                  onChange={(tick) => setRule({ ...rule, tick })}
                />
                <button
                  type="button"
                  className="tb-btn tb-btn--sm"
                  disabled={!ruleReady || rules.some((r) => r.column === rule.column && r.tick === rule.tick)}
                  onClick={() => {
                    onChange({ automations: [...rules, { column: rule.column, tick: rule.tick }] });
                    setRule({ column: '', tick: '' });
                  }}
                >
                  Add automation
                </button>
              </div>
            ) : (
              <p className="tb-muted">Stack the board by a single select and add a checkbox field to automate.</p>
            )}
          </div>
        </Popover>
      )}
      {open?.kind === 'cards' && (
        <CardFieldsPopover anchor={open.anchor} fields={fields} value={config.cardFields} onChange={(cardFields) => onChange({ cardFields })} onClose={close} />
      )}
      {open?.kind === 'hidden' && (
        <Popover anchor={open.anchor} label="Hidden columns" onClose={close}>
          <div className="tb-stack tb-popover__body">
            <ul className="tb-kanban-hidden">
              {hiddenColumns.map((c) => (
                <li key={c.key}>
                  <span className={`tb-tag tb-color-${c.color}`}>{c.label}</span>
                  <button
                    type="button"
                    className="tb-btn tb-btn--sm tb-btn--ghost"
                    onClick={() => onChange({ hiddenStacks: config.hiddenStacks.filter((k) => k !== c.key) })}
                  >
                    Show
                  </button>
                </li>
              ))}
            </ul>
            <button type="button" className="tb-btn tb-btn--sm" onClick={() => onChange({ hiddenStacks: [] })}>Show all</button>
          </div>
        </Popover>
      )}
    </div>
  );
}
