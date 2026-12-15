import { describe, expect, it } from 'vitest';
import { decode, parseCsv, sniffDelimiter, toCsv } from './csv.ts';

const rows = (text: string, d: ',' | ';' | '\t' = ',') => parseCsv(text, d).rows;

describe('parseCsv', () => {
  it('splits rows and cells, with any line ending', () => {
    expect(rows('a,b\nc,d')).toEqual([['a', 'b'], ['c', 'd']]);
    expect(rows('a,b\r\nc,d\r\n')).toEqual([['a', 'b'], ['c', 'd']]);
    expect(rows('a,b\rc,d\r')).toEqual([['a', 'b'], ['c', 'd']]);
    expect(rows('a,,c\n,,')).toEqual([['a', '', 'c'], ['', '', '']]);
  });

  it('reads quoted cells with delimiters, line breaks and doubled quotes', () => {
    expect(rows('"a,b","say ""hi""","line\r\none"\nx,y,z')).toEqual([['a,b', 'say "hi"', 'line\r\none'], ['x', 'y', 'z']]);
    expect(rows('"",x')).toEqual([['', 'x']]);
    expect(rows('""')).toEqual([['']]);
  });

  it('keeps stray quotes as text', () => {
    expect(rows('5" screen,x')).toEqual([['5" screen', 'x']]);
    expect(rows('"a"b,c')).toEqual([['ab', 'c']]);
  });

  it('takes the rest of the file into an unclosed quote', () => {
    expect(rows('a,"open\nb,c')).toEqual([['a', 'open\nb,c']]);
  });

  it('skips blank lines but keeps rows of empty cells', () => {
    expect(rows('a\n\n\nb\n')).toEqual([['a'], ['b']]);
    expect(rows('')).toEqual([]);
  });

  it('drops a leading byte order mark', () => {
    expect(rows('\ufeffname,age\nAda,36')).toEqual([['name', 'age'], ['Ada', '36']]);
  });

  it('uses the given delimiter', () => {
    expect(rows('a;b,c\n1;2', ';')).toEqual([['a', 'b,c'], ['1', '2']]);
    expect(rows('a\tb\n1\t2', '\t')).toEqual([['a', 'b'], ['1', '2']]);
  });

  it('stops at maxRows and says there were more', () => {
    expect(parseCsv('a\nb\nc\n', ',', 2)).toEqual({ rows: [['a'], ['b']], truncated: true });
    expect(parseCsv('a\nb\n', ',', 2)).toEqual({ rows: [['a'], ['b']], truncated: false });
  });

  it('reads back what toCsv writes', () => {
    const data = [['a,b', 'q"', ' pad'], ['multi\nline', '', 'plain']];
    expect(rows(toCsv(data))).toEqual(data);
    expect(parseCsv(toCsv(data, ';'), ';').rows).toEqual(data);
  });
});

describe('sniffDelimiter', () => {
  it('picks the delimiter that splits lines consistently', () => {
    expect(sniffDelimiter('a,b,c\n1,2,3')).toBe(',');
    expect(sniffDelimiter('name;price\nTea;1,50\nCake;2,75')).toBe(';');
    expect(sniffDelimiter('a\tb\n1\t2')).toBe('\t');
    expect(sniffDelimiter('a|b|c\n1|2|3')).toBe('|');
  });

  it('ignores delimiters inside quotes', () => {
    expect(sniffDelimiter('"x;y;z",b\n"p;q;r",c\n"1;2",d')).toBe(',');
  });

  it('falls back to comma for one column', () => {
    expect(sniffDelimiter('just\none\ncolumn')).toBe(',');
  });
});

describe('decode', () => {
  const utf8 = (s: string) => new TextEncoder().encode(s);
  it('reads UTF-8 with or without a BOM', () => {
    expect(decode(utf8('café'))).toBe('café');
    expect(decode(new Uint8Array([0xef, 0xbb, 0xbf, ...utf8('naïve')]))).toBe('naïve');
  });

  it('reads UTF-16 with a BOM', () => {
    expect(decode(new Uint8Array([0xff, 0xfe, 0x68, 0x00, 0x69, 0x00]))).toBe('hi');
    expect(decode(new Uint8Array([0xfe, 0xff, 0x00, 0x68, 0x00, 0x69]))).toBe('hi');
  });

  it('falls back to Windows-1252 for bytes that are not UTF-8', () => {
    expect(decode(new Uint8Array([0x63, 0x61, 0x66, 0xe9, 0x20, 0x80]))).toBe('café €');
  });
});
