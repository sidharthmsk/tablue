import { useState } from 'react';
import { Popover } from '../Popover.tsx';
import { cells, cycleCell, PRESETS, type Bits } from './bits.ts';
import { Glyph } from './Glyph.tsx';

const CELL_LABEL = ['off', 'on', 'accent'] as const;

/**
 * Draws a 3×3 icon: click a cell to cycle it off, on, accent, or pick a preset.
 * Every change calls `onPick` at once so the sidebar and Home follow live;
 * `onPick(null)` goes back to `defaultBits`.
 */
export function GlyphPicker({ anchor, title, current, defaultBits, defaultLabel, presets = PRESETS, onPick, onClose }: {
  anchor: HTMLElement;
  title: string;
  current: Bits;
  defaultBits: Bits;
  /** "Table default", "Grid view default", … */
  defaultLabel: string;
  presets?: readonly Bits[];
  onPick: (bits: Bits | null) => void;
  onClose: () => void;
}) {
  const [bits, setBits] = useState(current);
  const pick = (next: Bits | null) => {
    setBits(next ?? defaultBits);
    onPick(next);
  };
  return (
    <Popover anchor={anchor} label={`Icon for ${title}`} className="tb-glyph-picker" onClose={onClose}>
      <div className="tb-glyph-picker__head">
        <div className="tb-glyph-picker__editor" role="group" aria-label="Draw the icon">
          {cells(bits).map((c, i) => (
            <button
              key={i}
              type="button"
              className={`tb-glyph-picker__cell tb-glyph-picker__cell--${c}`}
              aria-label={`Row ${Math.floor(i / 3) + 1}, column ${(i % 3) + 1}: ${CELL_LABEL[c]}`}
              data-autofocus={i === 0 ? true : undefined}
              onClick={() => pick(cycleCell(bits, i))}
            />
          ))}
        </div>
        <div className="tb-glyph-picker__preview">
          <span className="tb-glyph-picker__row"><Glyph bits={bits} size={16} /><span>{title}</span></span>
          <p className="tb-muted">Click a cell: off, on, accent.</p>
        </div>
      </div>
      <div className="tb-glyph-picker__label">Presets</div>
      <div className="tb-glyph-picker__presets" role="group" aria-label="Presets">
        {presets.map((p) => (
          <button key={p} type="button" className="tb-glyph-picker__preset" aria-pressed={p === bits} aria-label={`Preset ${p.match(/.../g)!.join(' ')}`} onClick={() => pick(p)}>
            <Glyph bits={p} size={20} />
          </button>
        ))}
      </div>
      <div className="tb-glyph-picker__foot">
        <span className="tb-glyph-picker__default"><Glyph bits={defaultBits} size={14} />{defaultLabel}</span>
        {bits !== defaultBits && <button type="button" className="tb-btn tb-btn--ghost" onClick={() => pick(null)}>Reset</button>}
        <button type="button" className="tb-btn tb-btn--primary" onClick={onClose}>Done</button>
      </div>
    </Popover>
  );
}
