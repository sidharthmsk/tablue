import type { ReactNode } from 'react';
import type { CellValue, Field } from '../../shared/types.ts';
import { FileThumb } from '../files/AttachmentEditor.tsx';
import { attachmentsOf } from '../files/files.ts';
import { Icon } from '../ui/Icon.tsx';
import { MOD } from '../ui/keys.ts';
import { linkColor } from './linkColor.ts';
import { namesOf } from './editors/options.ts';
import { cellText, formatFullDate, formatMoney, formatDateTimeValue, formatRelativeDate, type CellContext } from './format.ts';

/** What a read-only cell shows. */
export function CellContent({ field, value, ctx }: { field: Field; value: CellValue | undefined; ctx: CellContext }) {
  // An unchecked box still shows, so the column reads as checkboxes.
  if (field.type === 'checkbox' && value !== true) return <span className="tb-check tb-check--off" role="img" aria-label="Unchecked" />;
  if (value === null || value === undefined || value === '') return null;
  switch (field.type) {
    case 'singleSelect': {
      const choice = field.options.choices?.find((c) => c.name === value);
      return <span className={`tb-tag tb-color-${choice?.color ?? 'gray'}`}>{String(value)}</span>;
    }
    case 'multiSelect':
      return <OptionChips field={field} names={namesOf(value)} />;
    case 'checkbox':
      return value === true ? (
        <span className="tb-check" role="img" aria-label="Checked">
          <Icon name="check" size="xs" />
        </span>
      ) : (
        <span className="tb-check tb-check--off" role="img" aria-label="Unchecked" />
      );
    case 'user': {
      const user = ctx.users.find((u) => u.id === value);
      if (!user) return null;
      return (
        <span className={user.active ? 'tb-person' : 'tb-person tb-inactive'}>
          <span className={`tb-avatar tb-avatar--sm tb-color-${user.color}`} aria-hidden="true">{user.initials}</span>
          <span className="tb-cell__text">{user.name}</span>
        </span>
      );
    }
    case 'link':
      return (
        <span className="tb-chips">
          {(Array.isArray(value) ? value : []).flatMap((id) => (typeof id === 'string' ? [id] : [])).map((id) => (
            <LinkChip key={id} id={id} title={ctx.titles[id] ?? null} />
          ))}
        </span>
      );
    case 'attachment':
      return (
        <span className="tb-chips">
          {attachmentsOf(value).map((f) => (
            <span key={f.id} className="tb-chip tb-chip--file" title={f.name}>
              <FileThumb file={f} />
              <span className="tb-chip__text">{f.name}</span>
            </span>
          ))}
        </span>
      );
    case 'url': {
      const href = /^https?:\/\//i.test(String(value)) ? String(value) : `https://${value}`;
      return <a className="tb-cell__text tb-cell__link" href={href} target="_blank" rel="noreferrer" tabIndex={-1} title={`${MOD}click to open`}><Marked text={String(value)} search={ctx.search} /></a>;
    }
    case 'number':
    case 'currency':
      return <span className="tb-cell__text">{typeof value === 'number' ? formatMoney(field, value) : ''}</span>;
    case 'date':
      return <span className="tb-cell__text">{typeof value === 'string' ? (field.name === 'Document date' ? formatFullDate(value) : formatRelativeDate(value, new Date())) : ''}</span>;
    case 'dateTime':
      return <span className="tb-cell__text">{typeof value === 'string' ? formatDateTimeValue(field, value, { relative: new Date() }) : ''}</span>;
    case 'email':
      return <a className="tb-cell__text tb-cell__link" href={`mailto:${value}`} tabIndex={-1} title={`${MOD}click to email`}><Marked text={String(value)} search={ctx.search} /></a>;
    default:
      return <span className="tb-cell__text"><Marked text={cellText(field, value, ctx)} search={ctx.search} /></span>;
  }
}

/** A multiple select's options as tags, each in its option's color. */
export function OptionChips({ field, names }: { field: Field; names: string[] }) {
  return (
    <span className="tb-chips">
      {names.map((name) => {
        const choice = field.options.choices?.find((c) => c.name === name);
        return (
          <span key={name} className={`tb-tag tb-color-${choice?.color ?? 'gray'}`}>
            {name}
          </span>
        );
      })}
    </span>
  );
}

/** `text` with the search's matches highlighted. */
function Marked({ text, search }: { text: string; search?: string }) {
  const q = search?.trim().toLowerCase();
  if (!q) return text;
  const lower = text.toLowerCase();
  const parts = [];
  let at = 0;
  for (let i = lower.indexOf(q); i >= 0 && parts.length < 20; i = lower.indexOf(q, at)) {
    if (i > at) parts.push(text.slice(at, i));
    parts.push(<mark key={i} className="tb-mark">{text.slice(i, i + q.length)}</mark>);
    at = i + q.length;
  }
  if (parts.length === 0) return text;
  parts.push(text.slice(at));
  return <>{parts}</>;
}

/** A linked record as a tag, colored like a select option and the same color wherever it shows. */
export function LinkChip({ id, title, children }: { id: string; title: string | null; children?: ReactNode }) {
  return (
    <span className={`tb-tag tb-link-chip tb-color-${linkColor(id)}`} title={title ?? 'Untitled'}>
      <span className={title === null ? 'tb-link-chip__text tb-link-chip__text--untitled' : 'tb-link-chip__text'}>{title ?? 'Untitled'}</span>
      {children}
    </span>
  );
}
