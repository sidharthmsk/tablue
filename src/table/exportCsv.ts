import type { View } from '../../shared/types.ts';
import { currentList } from '../stores/records.ts';
import { showToast } from '../stores/toasts.ts';

/** The real name from `filename*=UTF-8''…`, else the plain `filename="…"`. */
export function downloadName(disposition: string | null, fallback: string): string {
  const star = disposition?.match(/filename\*=UTF-8''([^;]+)/i);
  if (star) {
    try {
      return decodeURIComponent(star[1]);
    } catch {
      // A malformed escape: fall through to the plain name.
    }
  }
  return disposition?.match(/filename="([^"]+)"/i)?.[1] ?? fallback;
}

/**
 * Downloads `view` as CSV (#82): its filter, sort and shown fields, plus the
 * open search box. The server streams it; the file starts with a byte order
 * mark so Excel reads accents and emoji right.
 */
export async function exportCsv(view: View): Promise<void> {
  const params = new URLSearchParams({ bom: 'true' });
  const search = currentList.get()?.scope.search?.trim();
  if (search) params.set('search', search);
  let res: Response;
  try {
    res = await fetch(`/api/views/${view.id}/export.csv?${params}`, { credentials: 'same-origin' });
  } catch {
    showToast("Couldn't export: can't reach the server.");
    return;
  }
  if (!res.ok) {
    const data = await res.json().catch(() => null);
    showToast(`Couldn't export: ${data?.error?.message ?? `the server answered ${res.status}`}`);
    return;
  }
  let blob: Blob;
  try {
    blob = await res.blob();
  } catch {
    showToast("Couldn't export: the download stopped partway.");
    return;
  }
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = downloadName(res.headers.get('Content-Disposition'), `${view.name}.csv`);
  document.body.append(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
}
