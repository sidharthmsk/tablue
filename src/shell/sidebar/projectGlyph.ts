import type { Project, Workspace } from '../../../shared/types.ts';
import { type Bits, glyphOf, PRESETS } from '../../ui/glyph/bits.ts';

/**
 * A project's glyph: its own, or the next preset among projects without one, so a
 * custom glyph never shifts the defaults of the others.
 */
export function projectGlyph(p: Project, ws: Pick<Workspace, 'projects'>): Bits {
  let k = 0;
  for (const q of ws.projects) {
    if (q.id === p.id) break;
    if (!glyphOf(q.icon, '')) k++;
  }
  return glyphOf(p.icon, PRESETS[k % PRESETS.length]);
}
