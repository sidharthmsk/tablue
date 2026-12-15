import type { ItemIcon } from '../../shared/types.ts';
import { glyphOf, TABLE_GLYPH } from './glyph/bits.ts';
import { Glyph } from './glyph/Glyph.tsx';
import { Icon, isIconName, type IconName, type IconSize } from './Icon.tsx';

/**
 * A table is always a 3×3 glyph: its own, or the default table glyph. An app
 * shows its emoji or named icon, or `fallback`.
 */
export function ItemGlyph({ icon, fallback, size = 16 }: { icon: ItemIcon | null | undefined; fallback: IconName; size?: number }) {
  const iconSize: IconSize = size <= 12 ? 'xs' : size <= 14 ? 'sm' : size <= 16 ? 'md' : 'lg';
  if (fallback === 'table') return <Glyph bits={glyphOf(icon, TABLE_GLYPH)} size={size} />;
  if (icon?.kind === 'emoji') {
    return (
      <span className="tb-glyph-emoji" style={{ width: size, height: size, fontSize: Math.round(size * 0.9) }} aria-hidden="true">
        {icon.value}
      </span>
    );
  }
  if (icon?.kind === 'icon' && isIconName(icon.name)) return <Icon name={icon.name} size={size} />;
  return <Icon name={fallback} size={size} />;
}
