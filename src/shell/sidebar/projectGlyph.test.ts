import { describe, expect, it } from 'vitest';
import type { Workspace } from '../../../shared/types.ts';
import { PRESETS } from '../../ui/glyph/bits.ts';
import { projectGlyph } from './projectGlyph.ts';

const ws = (icons: (string | null)[]) => ({
  projects: icons.map((bits, i) => ({ id: `p${i}`, name: `P${i}`, color: 'gray', order: i, icon: bits ? { kind: 'glyph', bits } : null })),
}) as unknown as Workspace;

describe('projectGlyph', () => {
  it('gives projects without icons the presets in order', () => {
    const w = ws([null, null, null]);
    expect(w.projects.map((p) => projectGlyph(p, w))).toEqual([PRESETS[0], PRESETS[1], PRESETS[2]]);
  });
  it('keeps a project’s own glyph, and the next default skips nothing', () => {
    const w = ws(['101010101', null]);
    expect(projectGlyph(w.projects[0], w)).toBe('101010101');
    expect(projectGlyph(w.projects[1], w)).toBe(PRESETS[0]);
  });
});
