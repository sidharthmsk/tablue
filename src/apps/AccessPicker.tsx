import { useEffect, useState } from 'react';
import { fieldSummary } from '../../shared/fieldTypes.ts';
import type { GrantLevel, Project, Table, TableGrant } from '../../shared/types.ts';
import { loadTable, tables as schemas } from '../stores/tables.ts';
import { useStore } from '../stores/store.ts';

export type Access = Record<string, TableGrant>;

const LEVELS: { level: GrantLevel | null; label: string }[] = [
  { level: 'write', label: 'Read and write' },
  { level: 'read', label: 'Read only' },
  { level: null, label: 'No access' },
];

/** "2 tables, 9 fields. Writes allowed on Invoices only." */
export function accessSummary(access: Access, tables: Table[]): string {
  const granted = tables.filter((t) => access[t.id]);
  if (granted.length === 0) return 'No tables. The app can still run, but it has no data.';
  const fields = granted.reduce((n, t) => n + access[t.id].fields.length, 0);
  const writes = granted.filter((t) => access[t.id].level === 'write').map((t) => t.name);
  const head = `${granted.length} table${granted.length === 1 ? '' : 's'}, ${fields} field${fields === 1 ? '' : 's'}.`;
  if (writes.length === 0) return `${head} Read only.`;
  if (writes.length === granted.length) return `${head} Writes allowed on ${granted.length === 1 ? writes[0] : 'all of them'}.`;
  return `${head} Writes allowed on ${writes.join(', ')} only.`;
}

/**
 * Each table with Read and write / Read only / No access, and the fields it
 * may use. The primary field is always on (apps spec §1). In workspace mode
 * (`projects` given) every project's tables are grouped under headers.
 */
export function AccessPicker({ tables, projects, value, onChange }: {
  tables: Table[];
  /** Workspace mode: group tables under these projects, open where a grant exists. */
  projects?: Project[];
  value: Access;
  onChange: (access: Access) => void;
}) {
  const loaded = useStore(schemas);
  const [open, setOpen] = useState(() => new Set(
    projects ? tables.filter((t) => value[t.id]).map((t) => t.projectId) : [],
  ));
  useEffect(() => {
    for (const t of tables) if (!loaded[t.id]) void loadTable(t.id).catch(() => {});
    // Only the table list matters; loaded schemas stay in the store.
  }, [tables]);

  const fieldsOf = (id: string) => loaded[id]?.fields.filter((f) => !f.broken) ?? [];
  const primaryOf = (id: string) => fieldsOf(id).find((f) => f.primary)?.id;

  function setLevel(id: string, level: GrantLevel | null) {
    const next = { ...value };
    if (!level) delete next[id];
    // A table newly granted starts with all its fields.
    else next[id] = { level, fields: value[id]?.fields ?? fieldsOf(id).map((f) => f.id) };
    onChange(next);
  }

  function setFields(id: string, fields: string[]) {
    const primary = primaryOf(id);
    const order = fieldsOf(id).map((f) => f.id);
    const set = new Set(primary ? [primary, ...fields] : fields);
    onChange({ ...value, [id]: { ...value[id], fields: order.filter((f) => set.has(f)) } });
  }

  function tableSection(t: Table) {
    const grant = value[t.id];
    const fields = fieldsOf(t.id);
    const all = grant && fields.every((f) => f.primary || grant.fields.includes(f.id));
    return (
      <section key={t.id} className="tb-access__table" aria-label={t.name}>
        <div className="tb-access__head">
          <span className="tb-access__name">{t.name}</span>
          <span className="tb-access__id">{t.id}</span>
          <div className="tb-segmented" role="group" aria-label={`Access to ${t.name}`}>
            {LEVELS.map((l) => (
              <button
                key={l.label}
                type="button"
                aria-pressed={(grant?.level ?? null) === l.level}
                onClick={() => setLevel(t.id, l.level)}
              >
                {l.label}
              </button>
            ))}
          </div>
        </div>
        {grant && (
          <div className="tb-access__fields">
            <label className="tb-access__field tb-access__field--all">
              <input type="checkbox" checked={!!all} onChange={(e) => setFields(t.id, e.target.checked ? fields.map((f) => f.id) : [])} />
              <span>All fields</span>
            </label>
            {fields.map((f) => (
              <label key={f.id} className="tb-access__field" title={f.primary ? 'Records need their primary field, so it is always granted.' : undefined}>
                <input
                  type="checkbox"
                  checked={f.primary || grant.fields.includes(f.id)}
                  disabled={f.primary}
                  onChange={(e) => setFields(t.id, e.target.checked ? [...grant.fields, f.id] : grant.fields.filter((x) => x !== f.id))}
                />
                <span className="tb-access__field-name">{f.name}</span>
                <span className="tb-access__field-type">{fieldSummary(f, tables)}</span>
              </label>
            ))}
          </div>
        )}
      </section>
    );
  }

  if (projects) {
    return (
      <div className="tb-access">
        {tables.length === 0 && <p className="tb-muted">The workspace has no tables yet.</p>}
        {projects.map((p) => {
          const listed = tables.filter((t) => t.projectId === p.id);
          if (listed.length === 0) return null;
          return (
            <details
              key={p.id}
              className="tb-access__project"
              open={open.has(p.id)}
              onToggle={(e) => {
                const isOpen = e.currentTarget.open;
                setOpen((prev) => {
                  const next = new Set(prev);
                  if (isOpen) next.add(p.id);
                  else next.delete(p.id);
                  return next;
                });
              }}
            >
              <summary className="tb-access__project-name">
                {p.name}
                <span className="tb-meta">{listed.length === 1 ? '1 table' : `${listed.length} tables`}</span>
              </summary>
              {listed.map(tableSection)}
            </details>
          );
        })}
      </div>
    );
  }

  return (
    <div className="tb-access">
      {tables.length === 0 && <p className="tb-muted">This project has no tables yet.</p>}
      {tables.map(tableSection)}
    </div>
  );
}
