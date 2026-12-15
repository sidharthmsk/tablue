import type { TagColor } from '../../shared/types.ts';

/** The colors new select options take, in order. Gray stays for "no color". */
const PALETTE: TagColor[] = ['blue', 'green', 'orange', 'purple', 'red', 'yellow'];

/**
 * A linked record's chip color: picked from its ID, so a record has the same
 * color in every field, view and table, and keeps it across renames.
 */
export function linkColor(recordId: string): TagColor {
  // FNV-1a: cheap, and spreads IDs that differ by one letter.
  let h = 0x811c9dc5;
  for (let i = 0; i < recordId.length; i++) {
    h ^= recordId.charCodeAt(i);
    h = Math.imul(h, 0x01000193);
  }
  return PALETTE[(h >>> 0) % PALETTE.length];
}
