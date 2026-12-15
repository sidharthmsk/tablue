import { useEffect, useId, useRef, useState, type MouseEvent } from 'react';
import type { CellValue, Field, TableRecord, TableSchema, User, View, ViewConfig, Workspace } from '../../shared/types.ts';
import { countConditions } from '../grid/filterModel.ts';
import type { CellContext } from '../grid/format.ts';
import { CellContent } from '../grid/Cell.tsx';
import { FileThumb } from '../files/AttachmentEditor.tsx';
import { attachmentsOf, fileUrl, isImage } from '../files/files.ts';
import { isDocumentLibrary } from '../documents/library.ts';
import { prefill } from '../grid/prefill.ts';
import { FilterPopover } from '../grid/toolbar/FilterPopover.tsx';
import { SortPopover } from '../grid/toolbar/SortPopover.tsx';
import { SearchBox, ToolButton, ToolbarMore } from '../grid/toolbar/Toolbar.tsx';
import { cardTitle } from '../kanban/KanbanCard.tsx';
import { navigate, withRecord } from '../router.ts';
import { currentList, useRecordList } from '../stores/records.ts';
import { updateViewConfig } from '../stores/tables.ts';
import { createRecords, deleteRecords } from '../stores/writes.ts';
import { CardFieldsPopover, countCardFields } from '../ui/CardFieldsPopover.tsx';
import { EmptyState } from '../ui/glyph/EmptyState.tsx';
import { VIEW_GLYPHS } from '../ui/glyph/bits.ts';
import { ConfirmDialog } from '../ui/Dialog.tsx';
import { Icon } from '../ui/Icon.tsx';
import { Menu } from '../ui/Menu.tsx';
import { Popover } from '../ui/Popover.tsx';
import { Select } from '../ui/Select.tsx';
import { useDebounced } from '../ui/useDebounced.ts';

/** Cards a gallery loads at a time. */
const PAGE = 50;

type Kind = 'filter' | 'sort' | 'cards' | 'cover';

/** Records as cards in a grid, each with an optional cover image from a URL field. */
export function Gallery({ schema, view, workspace, me, sheetOpen }: { schema: TableSchema; view: View; workspace: Workspace; me: User; sheetOpen: boolean }) {
  const tableId = schema.table.id;
  const documentLibrary = isDocumentLibrary(schema, workspace);
  const { config } = view;
  const save = (patch: Partial<ViewConfig>) => updateViewConfig(tableId, view.id, patch);
  const [search, setSearch] = useState('');
  const searched = useDebounced(search.trim(), 200) || undefined;
  const primary = schema.fields.find((f) => f.primary)!;
  const cover = schema.fields.find((f) => f.id === config.cover && (f.type === 'url' || f.type === 'attachment') && !f.broken) ?? null;
  const cardFields = config.cardFields
    .map((id) => schema.fields.find((f) => f.id === id))
    .filter((f): f is Field => !!f && !f.broken && !f.primary);
  const fields = [...new Set([primary.id, ...(cover ? [cover.id] : []), ...cardFields.map((f) => f.id)])];
  const { list, cache, state } = useRecordList(tableId, { where: config.filter ?? undefined, search: searched, sort: config.sort, fields }, PAGE);
  const ctx: CellContext = { users: workspace.users, titles: cache.titles };
  const [pages, setPages] = useState(1);
  // A card's right-click menu, and the record it would delete.
  const [cardMenu, setCardMenu] = useState<{ id: string; anchor: HTMLElement } | null>(null);
  const [deleting, setDeleting] = useState<string | null>(null);
  const end = useRef<HTMLDivElement>(null);
  const ids = list.loadedIds();
  const more = state.total !== null && ids.length < state.total;

  useEffect(() => setPages(1), [list]);
  useEffect(() => {
    void list.ensure(Array.from({ length: pages }, (_, i) => i));
  }, [list, pages]);

  // Load the next page as the end of the gallery scrolls into view.
  useEffect(() => {
    const el = end.current;
    if (!el || !more) return;
    const observer = new IntersectionObserver((entries) => {
      if (entries.some((e) => e.isIntersecting)) setPages((p) => Math.max(p, Math.floor(ids.length / PAGE) + 1));
    }, { rootMargin: '400px' });
    observer.observe(el);
    return () => observer.disconnect();
  }, [more, ids.length]);

  // The sheet steps through this gallery's order; once it goes, through nothing.
  useEffect(() => () => {
    if (currentList.get() === list) currentList.set(null);
  }, [list]);

  function open(id: string) {
    currentList.set(list);
    navigate(withRecord(id));
  }

  async function newRecord() {
    const values: Record<string, CellValue> = prefill(config.filter, schema.fields, me.id);
    const { total } = list.store.get();
    // Unsorted and fully loaded, the new card goes last; otherwise the gallery refreshes.
    const last = config.sort.length === 0 && total !== null && list.loadedIds().length >= total;
    const created = await createRecords(tableId, [{ fields: values }], {}, {
      list,
      offset: () => (last ? (list.store.get().total ?? undefined) : undefined),
    });
    const id = created?.[0]?.id;
    if (id) open(id);
  }

  return (
    <>
      <GalleryToolbar document={documentLibrary} fields={schema.fields} users={workspace.users} config={config} cover={cover} search={search} onSearch={setSearch} onChange={save} onNewRecord={() => void newRecord()} />
      <div className={sheetOpen ? 'tb-gallery tb-gallery--sheet' : 'tb-gallery'}>
        {state.warning && <div className="tb-grid__warning" role="status">{state.warning}</div>}
        {state.error ? (
          <div className="tb-kanban__note">
            <span>{state.error.message}</span>
            <button type="button" className="tb-btn tb-btn--sm" onClick={() => list.retry()}>Try again</button>
          </div>
        ) : state.total === 0 ? (
          searched ? (
            <EmptyState glyph="000010000" title={`No records match “${searched}”`} action={{ label: 'Clear search', onClick: () => setSearch('') }} />
          ) : config.filter ? (
            <EmptyState glyph="101010101" title="No records match these filters" action={{ label: 'Clear filters', onClick: () => save({ filter: null }) }} />
          ) : (
            <EmptyState glyph={VIEW_GLYPHS.gallery} title="No records yet" body="Add one with the + button." />
          )
        ) : (
          <div className="tb-gallery__grid" role="list" aria-label="Records">
            {ids.map((id) => {
              const record = cache.get(id);
              return record ? <GalleryCard key={id} record={record} primary={primary} cover={cover} cardFields={cardFields} ctx={ctx} document={documentLibrary} onOpen={() => open(id)} onContextMenu={(e) => { e.preventDefault(); setCardMenu({ id, anchor: e.currentTarget }); }} /> : null;
            })}
          </div>
        )}
        <div ref={end} className="tb-gallery__end">
          {more && <button type="button" className="tb-btn tb-btn--sm tb-btn--ghost" onClick={() => setPages((p) => p + 1)}>Load more</button>}
        </div>
      </div>
      {cardMenu && (
        <Menu
          anchor={cardMenu.anchor}
          label="Card actions"
          onClose={() => setCardMenu(null)}
          items={[
            { label: 'Open record', onSelect: () => open(cardMenu.id) },
            { label: 'Delete record', danger: true, onSelect: () => setDeleting(cardMenu.id) },
          ]}
        />
      )}
      {deleting && (
        <ConfirmDialog
          title="Delete 1 record?"
          confirmLabel="Delete record"
          danger
          onClose={() => setDeleting(null)}
          onConfirm={async () => { await deleteRecords(tableId, [deleting]); }}
        >
          It's removed for everyone. This can't be undone.
        </ConfirmDialog>
      )}
    </>
  );
}

/** A URL field's value as an image source, only for http and https. */
export function imageSource(value: CellValue | undefined): string | null {
  if (typeof value !== 'string' || !value.trim()) return null;
  const href = /^[a-z][a-z0-9+.-]*:/i.test(value) ? value : `https://${value}`;
  try {
    const url = new URL(href);
    return url.protocol === 'https:' || url.protocol === 'http:' ? url.href : null;
  } catch {
    return null;
  }
}

function hasValue(value: CellValue | undefined): boolean {
  return value !== null && value !== undefined && value !== '' && value !== false && !(Array.isArray(value) && value.length === 0);
}

function GalleryCard({ record, primary, cover, cardFields, ctx, document, onOpen, onContextMenu }: {
  record: TableRecord;
  primary: Field;
  cover: Field | null;
  cardFields: Field[];
  ctx: CellContext;
  document: boolean;
  onOpen: () => void;
  onContextMenu: (e: MouseEvent<HTMLButtonElement>) => void;
}) {
  const file = cover?.type === 'attachment' ? attachmentsOf(record.fields[cover.id])[0] : undefined;
  const src = cover?.type === 'attachment'
    ? (file && isImage(file) ? fileUrl(file) : null)
    : cover ? imageSource(record.fields[cover.id]) : null;
  const [broken, setBroken] = useState<string | null>(null);
  const title = cardTitle(primary, record, ctx);
  const empty = record.fields[primary.id] === null || record.fields[primary.id] === undefined || record.fields[primary.id] === '';
  const typeField = document ? cardFields.find((f) => f.name === 'Document type') : undefined;
  const correspondent = document ? cardFields.find((f) => f.name === 'Correspondent') : undefined;
  const dateField = document ? cardFields.find((f) => f.name === 'Document date') : undefined;
  const otherFields = cardFields.filter((f) => f !== typeField && f !== correspondent && f !== dateField && hasValue(record.fields[f.id]));
  return (
    <div role="listitem">
      <button type="button" className="tb-card tb-gallery__card" onClick={onOpen} onContextMenu={onContextMenu} aria-label={title}>
        {cover && (
          <div className={`tb-gallery__cover${document ? ' tb-gallery__cover--document' : ''}`} aria-hidden="true">
            {src && broken !== src ? (
              <img src={src} alt="" loading="lazy" referrerPolicy="no-referrer" onError={() => setBroken(src)} />
            ) : file ? (
              <FileThumb file={file} size="md" />
            ) : (
              <Icon name="gallery" size="lg" />
            )}
          </div>
        )}
        <span className={empty ? 'tb-card__title tb-card__title--empty' : 'tb-card__title'}>{title}</span>
        {document ? (
          <>
            {typeField && hasValue(record.fields[typeField.id]) && (
              <span className="tb-gallery__type"><CellContent field={typeField} value={record.fields[typeField.id]} ctx={ctx} /></span>
            )}
            {(correspondent && hasValue(record.fields[correspondent.id]) || dateField && hasValue(record.fields[dateField.id])) && (
              <span className="tb-gallery__meta">
                {correspondent && hasValue(record.fields[correspondent.id]) && <CellContent field={correspondent} value={record.fields[correspondent.id]} ctx={ctx} />}
                {dateField && hasValue(record.fields[dateField.id]) && (
                  <span className="tb-gallery__meta__date">
                    {correspondent && hasValue(record.fields[correspondent.id]) && <span aria-hidden="true">·</span>}
                    <CellContent field={dateField} value={record.fields[dateField.id]} ctx={ctx} />
                  </span>
                )}
              </span>
            )}
            {otherFields.map((f) => (
              <span key={f.id} className="tb-gallery__field">
                <span className="tb-gallery__label">{f.name}</span>
                <span className="tb-card__field"><CellContent field={f} value={record.fields[f.id]} ctx={ctx} /></span>
              </span>
            ))}
          </>
        ) : cardFields.filter((f) => hasValue(record.fields[f.id])).map((f) => (
          <span key={f.id} className="tb-gallery__field">
            <span className="tb-gallery__label">{f.name}</span>
            <span className="tb-card__field"><CellContent field={f} value={record.fields[f.id]} ctx={ctx} /></span>
          </span>
        ))}
      </button>
    </div>
  );
}

function GalleryToolbar({ document, fields, users, config, cover, search, onSearch, onChange, onNewRecord }: {
  document: boolean;
  fields: Field[];
  users: User[];
  config: ViewConfig;
  cover: Field | null;
  search: string;
  onSearch: (search: string) => void;
  onChange: (patch: Partial<ViewConfig>) => void;
  onNewRecord: () => void;
}) {
  const id = useId();
  const [open, setOpen] = useState<{ kind: Kind; anchor: HTMLElement } | null>(null);
  const toggle = (kind: Kind) => (e: MouseEvent<HTMLButtonElement>) => setOpen(open?.kind === kind ? null : { kind, anchor: e.currentTarget });
  const close = () => setOpen(null);
  const covers = fields.filter((f) => (f.type === 'url' || f.type === 'attachment') && !f.broken);
  const shown = countCardFields(fields, config.cardFields);

  return (
    <div className="tb-toolbar">
      <button type="button" className={`tb-btn tb-btn--sm tb-toolbar__new${document ? '' : ' tb-btn--primary'}`} onClick={onNewRecord}>
        <Icon name="plus" size="sm" />
        Record
      </button>
      <ToolButton icon="filter" label="Filter" accent detail={countConditions(config.filter) || null} open={open?.kind === 'filter'} onClick={toggle('filter')} />
      <ToolButton icon="sort" label="Sort" detail={config.sort.length || null} open={open?.kind === 'sort'} onClick={toggle('sort')} />
      <ToolButton icon="rows" label="Card fields" detail={shown || null} open={open?.kind === 'cards'} spare onClick={toggle('cards')} />
      <ToolButton icon="gallery" label="Cover" detail={cover?.name ?? null} open={open?.kind === 'cover'} spare onClick={toggle('cover')} />
      <SearchBox search={search} onSearch={onSearch} />
      <ToolbarMore
        label="More gallery controls"
        items={[
          { label: `Card fields · ${shown}`, onSelect: (anchor) => setOpen({ kind: 'cards', anchor }) },
          { label: cover ? `Cover · ${cover.name}` : 'Cover', onSelect: (anchor) => setOpen({ kind: 'cover', anchor }) },
        ]}
      />

      {open?.kind === 'filter' && (
        <FilterPopover anchor={open.anchor} fields={fields} users={users} filter={config.filter} onChange={(filter) => onChange({ filter })} onClose={close} />
      )}
      {open?.kind === 'sort' && <SortPopover anchor={open.anchor} fields={fields} sort={config.sort} onChange={(sort) => onChange({ sort })} onClose={close} />}
      {open?.kind === 'cards' && (
        <CardFieldsPopover anchor={open.anchor} fields={fields} value={config.cardFields} onChange={(cardFields) => onChange({ cardFields })} onClose={close} />
      )}
      {open?.kind === 'cover' && (
        <Popover anchor={open.anchor} label="Cover" onClose={close}>
          <div className="tb-stack tb-popover__body">
            {covers.length === 0 ? (
              <p className="tb-muted">Add a URL or attachment field with images to show covers on cards.</p>
            ) : (
              <div className="tb-field">
                <label className="tb-field__label" htmlFor={id}>Cover image from</label>
                <Select
                  id={id}
                  label="Cover image from"
                  value={cover?.id ?? ''}
                  options={[{ value: '', label: 'None' }, ...covers.map((f) => ({ value: f.id, label: f.name }))]}
                  onChange={(v) => onChange({ cover: v || null })}
                />
              </div>
            )}
          </div>
        </Popover>
      )}
    </div>
  );
}
