import { ApiError, CLIENT_ID } from '../api.ts';
import type { Attachment, CellValue } from '../../shared/types.ts';

/** An attachment cell's files; anything else reads as none. */
export function attachmentsOf(value: CellValue | undefined): Attachment[] {
  return Array.isArray(value) ? value.filter((v): v is Attachment => typeof v === 'object' && v !== null && 'id' in v) : [];
}

/** Where a file opens, or downloads with `download`. */
export function fileUrl(file: Pick<Attachment, 'id'>, download = false): string {
  return `/api/files/${encodeURIComponent(file.id)}${download ? '?download=1' : ''}`;
}

/** A capped, same-origin text preview that also works with presigned S3 downloads. */
export function fileTextUrl(file: Pick<Attachment, 'id'>): string {
  return `/api/files/${encodeURIComponent(file.id)}/text`;
}

/** Images the browser can show as a thumbnail. SVG is left out: the server never shows it inline. */
export function isImage(file: Pick<Attachment, 'type'>): boolean {
  return ['image/png', 'image/jpeg', 'image/gif', 'image/webp', 'image/avif'].includes(file.type);
}

/** "2.4 MB", "830 KB", "12 bytes". */
export function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} ${bytes === 1 ? 'byte' : 'bytes'}`;
  const units = ['KB', 'MB', 'GB'];
  let n = bytes / 1024;
  let u = 0;
  while (n >= 1024 && u < units.length - 1) {
    n /= 1024;
    u++;
  }
  return `${n >= 10 ? Math.round(n) : n.toFixed(1).replace(/\.0$/, '')} ${units[u]}`;
}

/** The short label on a file without a thumbnail: its extension, such as "PDF". */
export function fileBadge(name: string): string {
  const dot = name.lastIndexOf('.');
  const ext = dot > 0 ? name.slice(dot + 1) : '';
  return /^[a-z0-9]{1,4}$/i.test(ext) ? ext.toUpperCase() : 'FILE';
}

/**
 * Sends one file's bytes. The body is the raw file and the name rides in a
 * header, which also satisfies the server's cross-site guard.
 */
export async function uploadFile(file: File, signal?: AbortSignal): Promise<Attachment> {
  const res = await fetch('/api/files', {
    method: 'POST',
    signal,
    credentials: 'same-origin',
    headers: {
      'Content-Type': file.type || 'application/octet-stream',
      'X-Tabula-File-Name': encodeURIComponent(file.name),
      'X-Tabula-Client': CLIENT_ID,
    },
    body: file,
  });
  const data = await res.json().catch(() => null);
  if (!res.ok) {
    const e = data?.error;
    throw new ApiError(res.status, e?.code ?? 'internal', e?.message ?? `Upload failed (${res.status})`);
  }
  return data as Attachment;
}
