/** Messages between an app frame's runtime and the workspace page hosting it (apps spec §3). */
import type { Field, FieldType, TableGrant, TableSchema, TagColor } from '../../shared/types.ts';

export type ThemeName = 'light' | 'white' | 'dark' | 'black';

/** A select choice as an app sees it. */
export interface AppFieldChoice {
  name: string;
  color: string;
}

/** A granted field, with just what an app needs to find and use it. */
export interface AppField {
  id: string;
  name: string;
  type: FieldType;
  primary: boolean;
  /** Present on single and multiple select fields only. */
  choices?: AppFieldChoice[];
  /** Number and currency: digits after the decimal point. */
  decimals?: number;
  /** Currency: an ISO 4217 code such as "INR". */
  currency?: string;
  /** Link: the table it points at. */
  linkTableId?: string;
  /** Link: true when it holds one record. */
  single?: boolean;
  /** Date and time: the IANA time zone its times are shown and entered in. */
  timeZone?: string;
}

/** One granted table, narrowed to the fields the app may use. */
export interface AppTableSchema {
  id: string;
  name: string;
  level: 'read' | 'write';
  /** The granted fields, in the table's field order. Always includes the primary. */
  fields: AppField[];
}

/**
 * Narrows a table's schema to one grant, in table field order. The primary
 * field is always included, even when the grant didn't list it. A draft
 * (Preview) session is always read-only.
 */
export function appSchema(table: TableSchema, grant: TableGrant, draft: boolean): AppTableSchema {
  return {
    id: table.table.id,
    name: table.table.name,
    level: draft ? 'read' : grant.level,
    fields: table.fields
      .filter((f) => !f.broken && (f.primary || grant.fields.includes(f.id)))
      .map((f) => ({
        id: f.id,
        name: f.name,
        type: f.type,
        primary: f.primary,
        ...fieldOptions(f),
      })),
  };
}

function fieldOptions(f: Field): Partial<AppField> {
  const o = f.options;
  switch (f.type) {
    case 'singleSelect':
    case 'multiSelect':
      return { choices: (o.choices ?? []).map((c) => ({ name: c.name, color: c.color })) };
    case 'number':
      return { decimals: o.decimals ?? 0 };
    case 'currency':
      return { decimals: o.decimals ?? 2, currency: o.currency ?? 'INR' };
    case 'link':
      return { linkTableId: o.linkTableId ?? '', single: o.single === true };
    case 'dateTime':
      return { timeZone: o.timeZone ?? 'UTC' };
    default:
      return {};
  }
}

export interface AppUser {
  id: string;
  name: string;
  email: string;
}

/** A workspace member, for showing and picking user field values. */
export interface AppMember {
  id: string;
  name: string;
  initials: string;
  color: TagColor;
  /** false for someone who has left the workspace. */
  active: boolean;
}

/** The SDK calls the relay turns into record requests. */
export type CallMethod = 'list' | 'get' | 'create' | 'update' | 'updateMany' | 'remove' | 'groups' | 'aggregate';

export interface WireError {
  code: string;
  message: string;
  path?: string;
}

/** Sent with `window.parent.postMessage`: the parent checks `event.source`. */
export type FrameHello =
  | { type: 'tabula:ready' }
  | { type: 'tabula:error'; message: string; line?: number };

/** The parent's answer to `ready`, with a `MessagePort` transferred alongside. */
export interface FrameInit {
  type: 'tabula:init';
  theme: ThemeName;
  user: AppUser;
  /** Everyone in the workspace. */
  users: AppMember[];
  app: { id: string; version: number };
  /** True on Home, where the frame's height follows the app's content. */
  fit: boolean;
  /** Granted table IDs. */
  tables: string[];
  /** The granted tables' schemas, by table ID. */
  schema: Record<string, AppTableSchema>;
}

/** Frame → parent, over the port. */
export type ToParent =
  | { type: 'call'; id: number; table: string; method: CallMethod; args: unknown[] }
  /** A file for an attachment field; answered with a `result` holding the attachment. */
  | { type: 'upload'; id: number; table: string; field: string; file: Blob; name: string }
  | { type: 'watch'; table: string; on: boolean }
  | { type: 'openRecord'; table: string; record: string }
  | { type: 'toast'; text: string }
  /** Opened in a new tab, only right after a click: http(s), mailto and tel. */
  | { type: 'openUrl'; url: string }
  /** The app's content height in fit mode, in CSS pixels. */
  | { type: 'size'; height: number };

/** Parent → frame, over the port. */
export type ToFrame =
  | { type: 'result'; id: number; ok: true; value: unknown }
  | { type: 'result'; id: number; ok: false; error: WireError }
  | { type: 'change'; table: string }
  | { type: 'theme'; theme: ThemeName };

/**
 * Why an app may not upload to `field` of a table, or null when it may: the
 * table must be granted for writing (never in a draft) and the field must be
 * one of its granted attachment fields.
 */
export function uploadRefusal(schema: AppTableSchema | undefined, field: string): WireError | null {
  if (!schema) return { code: 'app_forbidden', message: 'This app has no access to that table' };
  if (schema.level !== 'write') return { code: 'app_forbidden', message: 'This app can only read that table' };
  const f = schema.fields.find((x) => x.id === field);
  if (!f) return { code: 'app_forbidden', message: 'This app has no access to that field' };
  if (f.type !== 'attachment') return { code: 'invalid_request', message: `${f.name} isn't an attachment field` };
  return null;
}

/**
 * The height a frame's `size` message reports, or null when the message
 * isn't one or the height isn't a finite number.
 */
export function sizeMessage(msg: unknown): number | null {
  if (typeof msg !== 'object' || msg === null) return null;
  const { type, height } = msg as { type?: unknown; height?: unknown };
  return type === 'size' && typeof height === 'number' && Number.isFinite(height) ? height : null;
}

export function isDark(theme: ThemeName): boolean {
  return theme === 'dark' || theme === 'black';
}

/**
 * The URL `openUrl` may open, or null: http(s), mailto and tel only. A bare
 * "example.com", as a url field often holds, becomes https.
 */
export function openableUrl(raw: string): string | null {
  const s = raw.trim();
  if (!s || /[\s<>"]/.test(s)) return null;
  const withScheme = /^[a-z][a-z0-9+.-]*:/i.test(s) ? s : `https://${s}`;
  try {
    const u = new URL(withScheme);
    return ['http:', 'https:', 'mailto:', 'tel:'].includes(u.protocol) ? u.href : null;
  } catch {
    return null;
  }
}
