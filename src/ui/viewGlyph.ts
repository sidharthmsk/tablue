import type { ItemIcon, ViewType } from '../../shared/types.ts';
import { glyphOf, VIEW_GLYPHS, type Bits } from './glyph/bits.ts';

export const VIEW_LABELS: Record<ViewType, string> = {
  grid: 'Grid view', kanban: 'Kanban view', gallery: 'Gallery view', calendar: 'Calendar view', list: 'List view', form: 'Form view',
};

/** A view's own glyph, or its type's default. */
export function viewGlyph(view: { type: ViewType; icon?: ItemIcon | null }): Bits {
  return glyphOf(view.icon ?? null, VIEW_GLYPHS[view.type]);
}
