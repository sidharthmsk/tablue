import { cells, type Bits } from './bits.ts';

/** A 3×3 glyph: dim cells faint, lit cells in the text colour, accent cells in the accent. */
export function Glyph({ bits, size = 16, tile = false, dim = 0.18, className, label, neutral = false }: {
  bits: Bits;
  size?: number;
  tile?: boolean;
  dim?: number;
  className?: string;
  label?: string;
  /** Accent cells use the current text colour, for quiet icons beside a separate favorite star. */
  neutral?: boolean;
}) {
  // Bare: 24-unit box, 6.67-unit cells with 2-unit gaps. Tile: 64-unit box, 11-unit cells at 13/26.5/40, like the logo.
  const [box, cell, start, step, r] = tile ? [64, 11, 13, 13.5, 2.5] : [24, 6.67, 0, 8.67, 1.5];
  return (
    <svg
      className={className ? `tb-glyph ${className}` : 'tb-glyph'}
      width={size}
      height={size}
      viewBox={`0 0 ${box} ${box}`}
      role={label ? 'img' : undefined}
      aria-label={label}
      aria-hidden={label ? undefined : true}
    >
      {tile && <rect width="64" height="64" rx="14" className="tb-glyph__tile" />}
      {cells(bits).map((c, i) => (
        <rect
          key={i}
          x={start + (i % 3) * step}
          y={start + Math.floor(i / 3) * step}
          width={cell}
          height={cell}
          rx={r}
          fill={c === 2 && !neutral ? 'var(--tb-accent)' : 'currentColor'}
          opacity={c === 0 ? dim : 1}
        />
      ))}
    </svg>
  );
}
