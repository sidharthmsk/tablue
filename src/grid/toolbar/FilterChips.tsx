import type { Field, ViewConfig } from '../../../shared/types.ts';
import { Icon } from '../../ui/Icon.tsx';
import { chipsOf, chipText, removeChip } from '../chips.ts';
import type { CellContext } from '../format.ts';

/** The view's filter as chips under the tabs: click one to edit it, × to drop it. */
export function FilterChips({ fields, config, ctx, onChange, onEdit }: {
  fields: Field[];
  config: ViewConfig;
  ctx: CellContext;
  onChange: (patch: Partial<ViewConfig>) => void;
  onEdit: () => void;
}) {
  const chips = chipsOf(config.filter, fields, ctx);
  if (chips === null || chips.length === 0) return null;
  return (
    <div className="tb-filter-chips" role="list" aria-label="Filters">
      {chips === 'custom' ? (
        <span className="tb-filter-chip" role="listitem">
          <button type="button" className="tb-filter-chip__body" onClick={onEdit}>Custom filter</button>
        </span>
      ) : (
        chips.map((c) => (
          <span key={c.index} className="tb-filter-chip" role="listitem">
            <button type="button" className="tb-filter-chip__body" onClick={onEdit}>
              <span className="tb-filter-chip__name">{c.name}</span> {c.op}
              {c.value !== null && <> <strong>{c.value}</strong></>}
            </button>
            <button
              type="button"
              className="tb-filter-chip__remove"
              aria-label={`Remove filter ${chipText(c)}`}
              onClick={() => onChange({ filter: removeChip(config.filter!, fields, c.index) })}
            >
              <Icon name="close" size="xs" />
            </button>
          </span>
        ))
      )}
      <button type="button" className="tb-btn tb-btn--sm tb-btn--ghost tb-filter-chips__clear" onClick={() => onChange({ filter: null })}>Clear all</button>
    </div>
  );
}
