/** Reading CSV files for import (#60). */

/** Files bigger than this aren't read: 10 MB. */
export const MAX_FILE_BYTES = 10 * 1024 * 1024;
/** Rows after the header past this aren't imported: 50,000. */
export const MAX_ROWS = 50_000;

export type Delimiter = ',' | ';' | '\t' | '|';
export const DELIMITERS: { value: Delimiter; label: string }[] = [
  { value: ',', label: 'Comma' },
  { value: ';', label: 'Semicolon' },
  { value: '\t', label: 'Tab' },
  { value: '|', label: 'Pipe' },
];

/**
 * A file's bytes as text: UTF-8 (with or without a byte order mark), UTF-16
 * when it starts with a BOM, and Windows-1252 when it isn't valid UTF-8, as
 * older Excel exports aren't.
 */
export function decode(bytes: Uint8Array): string {
  if (bytes[0] === 0xff && bytes[1] === 0xfe) return new TextDecoder('utf-16le').decode(bytes.subarray(2));
  if (bytes[0] === 0xfe && bytes[1] === 0xff) return new TextDecoder('utf-16be').decode(bytes.subarray(2));
  const body = bytes[0] === 0xef && bytes[1] === 0xbb && bytes[2] === 0xbf ? bytes.subarray(3) : bytes;
  try {
    return new TextDecoder('utf-8', { fatal: true }).decode(body);
  } catch {
    return new TextDecoder('windows-1252').decode(body);
  }
}

/**
 * The delimiter the first lines use most consistently: the one that splits
 * the most lines into the same number of cells (more than one), counting
 * only outside quotes. Comma when nothing fits.
 */
export function sniffDelimiter(text: string): Delimiter {
  const sample = text.slice(0, 64 * 1024);
  let best: Delimiter = ',';
  let bestScore = 0;
  for (const { value } of DELIMITERS) {
    const rows = parseCsv(sample, value, 20).rows;
    // The sample's last line may be cut short.
    const counts = (rows.length > 1 ? rows.slice(0, -1) : rows).map((r) => r.length);
    if (counts.length === 0) continue;
    const tally = new Map<number, number>();
    for (const c of counts) tally.set(c, (tally.get(c) ?? 0) + 1);
    const [width, lines] = [...tally].sort((a, b) => b[1] - a[1] || b[0] - a[0])[0];
    if (width < 2) continue;
    const score = (lines / counts.length) * 1000 + width;
    if (score > bestScore) {
      best = value;
      bestScore = score;
    }
  }
  return best;
}

export interface ParsedCsv {
  rows: string[][];
  /** Stopped after `maxRows` rows; there are more. */
  truncated: boolean;
}

/**
 * RFC 4180 CSV, leniently: quoted cells may hold delimiters, line breaks and
 * doubled quotes; CRLF, LF and lone CR all end a row; a quote inside an
 * unquoted cell is kept as text, as is anything between a closing quote and
 * the next delimiter. A final line break doesn't make an empty row, and blank
 * lines are skipped.
 */
export function parseCsv(text: string, delimiter: Delimiter, maxRows = Infinity): ParsedCsv {
  const s = text.charCodeAt(0) === 0xfeff ? text.slice(1) : text;
  const rows: string[][] = [];
  let row: string[] = [];
  let cell = '';
  let quoted = false;
  /** The current cell started with a quote (and may still be inside it). */
  let started = false;
  const endRow = () => {
    row.push(cell);
    // A blank line is one empty cell; it isn't a record.
    if (!(row.length === 1 && row[0] === '' && !started)) rows.push(row);
    row = [];
    cell = '';
    started = false;
  };
  for (let i = 0; i < s.length; i++) {
    const ch = s[i];
    if (quoted) {
      if (ch === '"') {
        if (s[i + 1] === '"') {
          cell += '"';
          i++;
        } else quoted = false;
      } else cell += ch;
      continue;
    }
    if (ch === '"' && cell === '' && !started) {
      quoted = true;
      started = true;
    } else if (ch === delimiter) {
      row.push(cell);
      cell = '';
      started = false;
    } else if (ch === '\n' || ch === '\r') {
      if (ch === '\r' && s[i + 1] === '\n') i++;
      endRow();
      if (rows.length >= maxRows) return { rows, truncated: i + 1 < s.length };
    } else cell += ch;
  }
  if (cell !== '' || row.length > 0 || started) endRow();
  return { rows, truncated: false };
}

/** Cells as CSV, quoting those that need it: for downloading the rows that didn't import. */
export function toCsv(rows: string[][], delimiter: Delimiter = ','): string {
  const q = (c: string) => (c.includes(delimiter) || /["\r\n]/.test(c) || /^\s|\s$/.test(c) ? `"${c.replace(/"/g, '""')}"` : c);
  return rows.map((r) => r.map(q).join(delimiter)).join('\r\n') + '\r\n';
}
