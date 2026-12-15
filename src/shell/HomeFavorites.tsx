import type { ItemIcon, ViewType, Workspace } from '../../shared/types.ts';
import { resolveFavorites, type Favorite } from '../stores/favorites.ts';
import { Glyph } from '../ui/glyph/Glyph.tsx';
import { VIEW_LABELS, viewGlyph } from '../ui/viewGlyph.ts';
import { ItemGlyph } from '../ui/ItemGlyph.tsx';
import { Link } from '../ui/Link.tsx';
/** A table's or app's own emoji or icon; views have none. */
function ownIcon(f: Favorite): ItemIcon | null {
  return f.kind === 'app' ? f.app.icon : f.kind === 'table' ? f.table.icon : null;
}

function kindLabel(f: Favorite): string {
  return f.kind === 'app' ? 'App' : f.kind === 'table' ? 'Table' : VIEW_LABELS[f.view.type].replace(' view', '');
}

/** The user's starred tables, views and apps as a row of cards under the search. Hidden when there are none. */
export function HomeFavorites({ workspace }: { workspace: Workspace }) {
  const favorites = resolveFavorites(workspace);
  if (favorites.length === 0) return null;
  return (
    <section className="tb-section" aria-labelledby="home-favorites">
      <div className="tb-row tb-home__section-head">
        <h2 className="tb-section__title" id="home-favorites">Favorites</h2>
      </div>
      <div className="tb-home-favs-wrap">
        <ul className="tb-home-favs">
        {favorites.map((f) => (
          <li key={f.id}>
            <Link href={f.href} className="tb-home-fav">
              {/* A table's or app's own emoji or icon fills the tile; a view, or one without, shows its kind. */}
              <span className={ownIcon(f) ? 'tb-home-fav__tile tb-home-fav__tile--own' : 'tb-home-fav__tile'} aria-hidden="true">
                {f.kind === 'view' ? <Glyph bits={viewGlyph(f.view)} size={20} neutral /> : <ItemGlyph icon={ownIcon(f)} fallback={f.kind} size={f.kind === 'app' && ownIcon(f)?.kind === 'emoji' ? 26 : 20} />}
              </span>
              <span className="tb-home-fav__name">{f.name}</span>
              <span className="tb-home-fav__meta">
                {f.kind === 'view' ? f.table.name : f.project?.name ?? kindLabel(f)}
              </span>
            </Link>
          </li>
        ))}
        </ul>
      </div>
    </section>
  );
}
