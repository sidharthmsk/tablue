import { useState, type ReactNode } from 'react';
import type { Table, UpdateAppRequest, UpdateTableRequest } from '../../../shared/types.ts';
import { api } from '../../api.ts';
import { navigate } from '../../router.ts';
import { loadTable, tables as schemas } from '../../stores/tables.ts';
import { glyphIcon, loadWorkspace, setAppIcon, setFavorite, setTableIcon } from '../../stores/workspace.ts';
import { glyphOf, TABLE_GLYPH } from '../../ui/glyph/bits.ts';
import { GlyphPicker } from '../../ui/glyph/GlyphPicker.tsx';
import { Icon } from '../../ui/Icon.tsx';
import { IconPicker } from '../../ui/IconPicker.tsx';
import { ItemGlyph } from '../../ui/ItemGlyph.tsx';
import { Link } from '../../ui/Link.tsx';
import { ConfirmDialog } from '../../ui/Dialog.tsx';
import { Menu } from '../../ui/Menu.tsx';
import { NamePopover } from '../../ui/NamePopover.tsx';
import { Highlight } from './Highlight.tsx';

type RowPop = { kind: 'menu' | 'rename' | 'icon'; anchor: HTMLElement } | { kind: 'delete' } | null;

/** A table or app in the project panel, with a menu to rename it, change its icon, star it or delete it. */
export function ItemRow({ item, favorite, active, parent, lead, query }: {
  item: { kind: 'table' | 'app'; id: string; name: string; icon: Table['icon'] };
  favorite: boolean;
  active: boolean;
  /** Holds the open view, so its label carries the weight the view row would. */
  parent?: boolean;
  /** Before the link: a table's expand chevron. */
  lead?: ReactNode;
  /** The sidebar filter's text, marked in the name. */
  query?: string;
}) {
  const [pop, setPop] = useState<RowPop>(null);
  const close = () => setPop(null);
  const fallback = item.kind === 'table' ? 'table' : 'app';
  const noun = item.kind === 'table' ? 'table' : 'app';
  return (
    <div className={pop ? 'tb-nav-row tb-nav-row--open' : 'tb-nav-row'} onContextMenu={(e) => { e.preventDefault(); setPop({ kind: 'menu', anchor: e.currentTarget }); }}>
      {lead}
      <Link
        href={item.kind === 'table' ? `/t/${item.id}` : `/a/${item.id}`}
        className={parent ? 'tb-nav-item tb-nav-item--parent' : 'tb-nav-item'}
        aria-current={active ? 'page' : undefined}
        data-nav-row=""
        data-filter-target=""
        // Start loading a table's fields as the pointer heads for it, so the switch is instant.
        onPointerEnter={item.kind === 'table' && !schemas.get()[item.id] ? () => void loadTable(item.id).catch(() => {}) : undefined}
        onDoubleClick={(e) => {
          e.preventDefault();
          setPop({ kind: 'rename', anchor: e.currentTarget });
        }}
      >
        <span className={item.kind === 'app' ? 'tb-nav-item__icon tb-nav-item__icon--app' : 'tb-nav-item__icon'}>
          <ItemGlyph icon={item.icon} fallback={fallback} />
        </span>
        <span className="tb-nav-item__label">{query ? <Highlight text={item.name} query={query} /> : item.name}</span>
      </Link>
      <span className="tb-nav-row__actions">
        <button type="button" className="tb-icon-btn" aria-label={`More for ${item.name}`} aria-haspopup="menu" onClick={(e) => setPop({ kind: 'menu', anchor: e.currentTarget })}>
          <Icon name="more" size="sm" />
        </button>
      </span>
      {pop?.kind === 'menu' && (
        <Menu
          anchor={pop.anchor}
          label={`${item.name} actions`}
          onClose={close}
          items={[
            { label: 'Change icon…', onSelect: () => setPop({ kind: 'icon', anchor: pop.anchor }) },
            { label: `Rename ${noun}`, onSelect: () => setPop({ kind: 'rename', anchor: pop.anchor }) },
            { label: favorite ? 'Remove from favorites' : 'Add to favorites', onSelect: () => void setFavorite(item.id, !favorite) },
            { label: `Delete ${noun}`, danger: true, onSelect: () => setPop({ kind: 'delete' }) },
          ]}
        />
      )}
      {pop?.kind === 'icon' && item.kind === 'table' && (
        <GlyphPicker
          anchor={pop.anchor}
          title={item.name}
          current={glyphOf(item.icon, TABLE_GLYPH)}
          defaultBits={TABLE_GLYPH}
          defaultLabel="Table default"
          onPick={(bits) => void setTableIcon(item.id, glyphIcon(bits))}
          onClose={close}
        />
      )}
      {pop?.kind === 'icon' && item.kind === 'app' && (
        <IconPicker anchor={pop.anchor} name={item.name} current={item.icon} fallback="app" onPick={(icon) => setAppIcon(item.id, icon)} onClose={close} />
      )}
      {pop?.kind === 'rename' && (
        <NamePopover
          anchor={pop.anchor}
          label={item.kind === 'table' ? 'Table name' : 'App name'}
          initial={item.name}
          submitLabel="Rename"
          onClose={close}
          onSubmit={async (name) => {
            if (item.kind === 'table') await api('PATCH', `/tables/${item.id}`, { name } satisfies UpdateTableRequest);
            else await api('PATCH', `/apps/${item.id}`, { name } satisfies UpdateAppRequest);
            await loadWorkspace();
          }}
        />
      )}
      {pop?.kind === 'delete' && (
        <ConfirmDialog
          title={`Delete ${item.name}?`}
          confirmLabel={`Delete ${noun}`}
          danger
          onClose={close}
          onConfirm={async () => {
            await api('DELETE', item.kind === 'table' ? `/tables/${item.id}` : `/apps/${item.id}`);
            // Leave the page if it was showing what just went.
            if (location.pathname.startsWith(item.kind === 'table' ? `/t/${item.id}` : `/a/${item.id}`)) navigate('/', { replace: true });
            await loadWorkspace();
          }}
        >
          {item.kind === 'table'
            ? "This drops the table and every record in it. Link fields in other tables that point to it are deleted too. This can't be undone."
            : "This deletes the app and all its versions. Its tables and records stay. This can't be undone."}
        </ConfirmDialog>
      )}
    </div>
  );
}
