import type { Bits } from './bits.ts';
import { Glyph } from './Glyph.tsx';

/** A big faint glyph, one line, at most one action. `compact` for the sidebar. */
export function EmptyState({ glyph, title, body, action, compact = false }: {
  glyph: Bits;
  title: string;
  body?: string;
  action?: { label: string; onClick: () => void };
  compact?: boolean;
}) {
  return (
    <div className={compact ? 'tb-emptystate tb-emptystate--compact' : 'tb-emptystate'}>
      <Glyph bits={glyph} size={compact ? 20 : 56} dim={0.12} className="tb-emptystate__glyph" />
      <p className="tb-emptystate__title">{title}</p>
      {body && <p className="tb-emptystate__body">{body}</p>}
      {action && <button type="button" className="tb-btn tb-btn--sm" onClick={action.onClick}>{action.label}</button>}
    </div>
  );
}
