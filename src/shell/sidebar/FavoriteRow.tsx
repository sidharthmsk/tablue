import type { Favorite } from '../../stores/favorites.ts';
import { Glyph } from '../../ui/glyph/Glyph.tsx';
import { ItemGlyph } from '../../ui/ItemGlyph.tsx';
import { Link } from '../../ui/Link.tsx';
import { viewGlyph } from '../../ui/viewGlyph.ts';

/** One favorite: views lead with their own name, then the table they belong to. */
export function FavoriteRow({ favorite }: { favorite: Favorite }) {
  return (
    <Link href={favorite.href} className="tb-nav-item tb-fav" title={[favorite.kind === 'view' ? favorite.table.name : favorite.name, favorite.project?.name].filter(Boolean).join(' · ')}>
      <span className="tb-nav-item__icon">
        {favorite.kind === 'view' ? <Glyph bits={viewGlyph(favorite.view)} size={16} neutral /> : <ItemGlyph icon={favorite.kind === 'table' ? favorite.table.icon : favorite.app.icon} fallback={favorite.kind} size={16} />}
      </span>
      <span className="tb-fav__text">
        <span className="tb-nav-item__label">{favorite.name}</span>
        <span className="tb-fav__context">{favorite.kind === 'view' ? favorite.table.name : favorite.project?.name}</span>
      </span>
    </Link>
  );
}
