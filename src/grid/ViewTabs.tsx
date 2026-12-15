import { useLayoutEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from 'react';
import type { TableSchema, UpdateViewRequest, View, ViewType } from '../../shared/types.ts';
import { api } from '../api.ts';
import { navigate } from '../router.ts';
import { indexAt } from '../kanban/drop.ts';
import { showToast } from '../stores/toasts.ts';
import { loadTable, moveInTable, setViewIcon } from '../stores/tables.ts';
import { glyphIcon, loadWorkspace, moveTo, setFavorite } from '../stores/workspace.ts';
import { startDrag } from '../ui/drag.ts';
import { step } from '../ui/reorder.ts';
import { ConfirmDialog } from '../ui/Dialog.tsx';
import { Icon } from '../ui/Icon.tsx';
import { Glyph } from '../ui/glyph/Glyph.tsx';
import { VIEW_GLYPHS } from '../ui/glyph/bits.ts';
import { GlyphPicker } from '../ui/glyph/GlyphPicker.tsx';
import { VIEW_LABELS, viewGlyph } from '../ui/viewGlyph.ts';
import { Link } from '../ui/Link.tsx';
import { Menu } from '../ui/Menu.tsx';
import { useMedia } from '../ui/useMedia.ts';
import { exportCsv } from '../table/exportCsv.ts';
import { NamePopover } from '../ui/NamePopover.tsx';
import { NewViewFlow } from './NewViewFlow.tsx';

type Pop =
  | { kind: 'newMenu'; anchor: HTMLElement }
  | { kind: 'more'; anchor: HTMLElement }
  | { kind: 'menu' | 'rename' | 'icon'; anchor: HTMLElement; viewId: string }
  | { kind: 'delete'; viewId: string }
  | null;

/**
 * The table's views. Clicking the current one opens its menu. `favorites` are the starred table and view IDs.
 * Dragging a tab, or Alt+Left and Alt+Right on it, reorders the views for everyone (#27).
 */
export function ViewTabs({ schema, view, favorites, hideAdd = false }: { schema: TableSchema; view: View; favorites: string[]; hideAdd?: boolean }) {
  const [pop, setPop] = useState<Pop>(null);
  const [room, setRoom] = useState(0);
  const compact = useMedia('(max-width: 767px)');
  // The tab being dragged, and where it would land among the others.
  const [drag, setDrag] = useState<{ id: string; index: number } | null>(null);
  const nav = useRef<HTMLElement>(null);
  useLayoutEffect(() => {
    const node = nav.current;
    if (!node) return;
    const measure = () => setRoom(node.clientWidth);
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(node);
    return () => observer.disconnect();
  }, []);
  const tableId = schema.table.id;
  const close = () => setPop(null);
  const ids = schema.views.map((v) => v.id);
  const byId = new Map(schema.views.map((v) => [v.id, v]));
  const shown = drag ? moveTo(ids, drag.id, drag.index).order.map((x) => byId.get(x)!) : schema.views;
  // Estimate whole tabs from their labels, then let ResizeObserver replace the estimate with real room.
  // The current view swaps into the last visible slot, so More can never hide where the user is.
  const widths = shown.map((v) => 42 + Math.ceil(v.name.length * 7.2));
  const tabsWidth = widths.reduce((sum, width) => sum + width, 0) + Math.max(0, widths.length - 1) * 4;
  const contentRoom = Math.max(0, room - 32);
  const allFit = hideAdd && tabsWidth + 32 <= contentRoom;
  const fittingCount = () => {
    let fit = 1;
    for (let count = 1; count <= shown.length; count++) {
      const candidate = shown.slice(0, count);
      if (!candidate.some((v) => v.id === view.id)) candidate[count - 1] = view;
      const width = candidate.reduce((sum, v) => sum + 42 + Math.ceil(v.name.length * 7.2), 0) + (count - 1) * 4;
      const overflow = count < shown.length ? 36 : 0;
      if (width + overflow > contentRoom) break;
      fit = count;
    }
    return fit;
  };
  const count = compact ? Math.min(2, shown.length) : hideAdd ? (allFit ? shown.length : fittingCount()) : shown.length;
  let visible = shown.slice(0, count);
  if (!visible.some((v) => v.id === view.id)) visible[visible.length - 1] = view;
  const visibleIds = new Set(visible.map((v) => v.id));
  const hidden = hideAdd || compact ? shown.filter((v) => !visibleIds.has(v.id)) : [];
  const showAdd = (!hideAdd && !compact) || allFit;
  const showOverflow = (hideAdd || compact) && !allFit;
  // A tab's menu acts on the tab it was opened from, which needn't be the view on screen.
  const menuView = pop && 'viewId' in pop ? (byId.get(pop.viewId) ?? view) : view;

  function move(id: string, body: ReturnType<typeof moveTo>['body']) {
    moveInTable(tableId, 'view', id, body).catch((e) => showToast(String(e)));
  }

  function beginDrag(e: PointerEvent<HTMLAnchorElement>, id: string) {
    if (e.button !== 0 || schema.views.length < 2) return;
    const index = ids.indexOf(id);
    // Measured once: the tabs rearrange as the pointer moves.
    const mids = [...(nav.current?.querySelectorAll<HTMLElement>('[data-view]') ?? [])]
      .filter((el) => el.dataset.view !== id)
      .map((el) => {
        const r = el.getBoundingClientRect();
        return r.left + r.width / 2;
      });
    let cur = { id, index };
    startDrag(e.nativeEvent, e.currentTarget, {
      onStart: () => setDrag(cur),
      onMove: (x) => {
        const at = indexAt(mids, x);
        if (at === cur.index) return;
        cur = { id, index: at };
        setDrag(cur);
      },
      onDrop: () => {
        setDrag(null);
        if (cur.index !== index) move(id, moveTo(ids, id, cur.index).body);
      },
      onCancel: () => setDrag(null),
      scrollers: () => (nav.current ? [nav.current] : []),
    });
  }

  function onKeyDown(e: KeyboardEvent<HTMLAnchorElement>, id: string) {
    if (!e.altKey || (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight')) return;
    e.preventDefault();
    const body = step(ids, id, e.key === 'ArrowLeft' ? -1 : 1);
    if (body) move(id, body);
  }

  return (
    <nav ref={nav} className="tb-view-tabs" aria-label="Views">
      {visible.map((v) => (
        <Link
          key={v.id}
          href={`/t/${tableId}/${v.id}`}
          data-view={v.id}
          draggable={false}
          title={schema.views.length > 1 ? 'Drag, or Alt+arrow keys, to reorder' : undefined}
          className={drag?.id === v.id ? 'tb-view-tab tb-view-tab--lifted' : 'tb-view-tab'}
          onPointerDown={(e) => beginDrag(e, v.id)}
          onKeyDown={(e) => onKeyDown(e, v.id)}
          onContextMenu={(e) => {
            e.preventDefault();
            setPop({ kind: 'menu', anchor: e.currentTarget, viewId: v.id });
          }}
          aria-current={v.id === view.id ? 'true' : undefined}
          aria-haspopup="menu"
          onClick={(e) => {
            if (v.id !== view.id) return;
            e.preventDefault();
            setPop({ kind: 'menu', anchor: e.currentTarget, viewId: v.id });
          }}
        >
          <Glyph bits={viewGlyph(v)} size={14} neutral={v.id !== view.id} />
          <span>{v.name}</span>
        </Link>
      ))}
      {showAdd && (
        <button type="button" className={`tb-view-tab tb-view-tab--add${allFit ? ' tb-view-tab--compact' : ''}`} aria-label={allFit ? 'New view' : undefined} aria-haspopup="menu" aria-expanded={pop?.kind === 'newMenu'} onClick={(e) => setPop({ kind: 'newMenu', anchor: e.currentTarget })}>
          <Icon name="plus" size="sm" />
          {!allFit && 'View'}
        </button>
      )}
      {showOverflow && (
        <button type="button" className="tb-view-tab tb-view-tab--add tb-view-tab--overflow" aria-label="More views" title="More views" aria-haspopup="menu" aria-expanded={pop?.kind === 'more'} onClick={(e) => setPop({ kind: 'more', anchor: e.currentTarget })}>
          <Icon name="more" size="sm" />
          {hideAdd && !compact && 'Views'}
        </button>
      )}

      {pop?.kind === 'more' && (
        <Menu
          anchor={pop.anchor}
          label="More views"
          onClose={close}
          items={[
            ...hidden.map((v) => ({
              label: v.name,
              glyph: viewGlyph(v),
              checked: v.id === view.id,
              onSelect: () => navigate(`/t/${tableId}/${v.id}`),
            })),
            { label: 'New view…', icon: 'plus' as const, divider: hidden.length > 0, onSelect: () => setPop({ kind: 'newMenu', anchor: pop.anchor }) },
          ]}
        />
      )}
      {pop?.kind === 'newMenu' && <NewViewFlow tableId={tableId} anchor={pop.anchor} onClose={close} />}
      {pop?.kind === 'menu' && (
        <Menu
          anchor={pop.anchor}
          label={`${menuView.name} actions`}
          onClose={close}
          items={[
            { label: 'Rename view', icon: 'pencil', onSelect: () => setPop({ kind: 'rename', anchor: pop.anchor, viewId: menuView.id }) },
            { label: 'Change icon…', onSelect: () => setPop({ kind: 'icon', anchor: pop.anchor, viewId: menuView.id }) },
            { label: 'Export as CSV', icon: 'download', onSelect: () => void exportCsv(menuView) },
            favorites.includes(menuView.id)
              ? { label: 'Remove from favorites', icon: 'star', onSelect: () => void setFavorite(menuView.id, false) }
              : { label: 'Add to favorites', icon: 'star', onSelect: () => void setFavorite(menuView.id, true) },
            ...(schema.views.length > 1 ? [{ label: 'Delete view', icon: 'trash' as const, danger: true, onSelect: () => setPop({ kind: 'delete', viewId: menuView.id }) }] : []),
          ]}
        />
      )}
      {pop?.kind === 'icon' && (
        <GlyphPicker
          anchor={pop.anchor}
          title={menuView.name}
          current={viewGlyph(menuView)}
          defaultBits={VIEW_GLYPHS[menuView.type]}
          defaultLabel={`${VIEW_LABELS[menuView.type]} default`}
          onPick={(bits) => void setViewIcon(tableId, menuView.id, glyphIcon(bits))}
          onClose={close}
        />
      )}
      {pop?.kind === 'rename' && (
        <NamePopover
          anchor={pop.anchor}
          label="View name"
          initial={menuView.name}
          submitLabel="Rename"
          onClose={close}
          onSubmit={async (name) => {
            await api('PATCH', `/views/${menuView.id}`, { name } satisfies UpdateViewRequest);
            // The workspace carries view names too, for the sidebar's favorites and ⌘K.
            await Promise.all([loadTable(tableId), loadWorkspace()]);
          }}
        />
      )}
      {pop?.kind === 'delete' && (
        <ConfirmDialog
          title={`Delete ${menuView.name}?`}
          confirmLabel="Delete view"
          danger
          onClose={close}
          onConfirm={async () => {
            await api('DELETE', `/views/${menuView.id}`);
            const wasCurrent = menuView.id === view.id;
            const next = schema.views.find((v) => v.id !== menuView.id);
            await Promise.all([loadTable(tableId), loadWorkspace()]);
            if (wasCurrent) navigate(next ? `/t/${tableId}/${next.id}` : `/t/${tableId}`, { replace: true });
          }}
        >
          Its filter, sort, grouping and other settings go with it. The records stay.
        </ConfirmDialog>
      )}
    </nav>
  );
}
