import { describe, expect, it } from 'vitest';
import type { Field, FieldType, User } from './types.ts';
import {
  localeSeparators, numberFormat, numberStyle, parseDate, parseNumber, parseTsv, parseValue, PLAIN_SEPARATORS, toTsv, type ParseContext,
} from './paste.ts';

function field(type: FieldType, options: Field['options'] = {}): Field {
  return { id: `fld_${type}`, tableId: 'tbl_1', name: type, type, options, primary: false, order: 0, broken: false };
}

const users: User[] = [
  { id: 'usr_a', name: 'Asha Rao', email: 'asha@studio.dev', role: 'admin', active: true, initials: 'AR', color: 'blue' },
  { id: 'usr_b', name: 'Ben Ito', email: 'ben@studio.dev', role: 'member', active: false, initials: 'BI', color: 'green' },
];
const ctx: ParseContext = { users, linkIds: new Map([['acme', 'rec_acme'], ['globex', 'rec_globex']]), year: 2026, separators: PLAIN_SEPARATORS };
const value = (f: Field, text: string) => parseValue(f, text, ctx);

describe('parseTsv', () => {
  it('splits rows and cells', () => {
    expect(parseTsv('a\tb\nc\td\n')).toEqual([['a', 'b'], ['c', 'd']]);
    expect(parseTsv('a\r\nb')).toEqual([['a'], ['b']]);
    expect(parseTsv('a\t\tb')).toEqual([['a', '', 'b']]);
    expect(parseTsv('one')).toEqual([['one']]);
    expect(parseTsv('')).toEqual([]);
  });

  it('reads quoted cells as spreadsheets write them', () => {
    expect(parseTsv('"x\ty"\t"he said ""hi"""\n"line\nbreak"\tz')).toEqual([['x\ty', 'he said "hi"'], ['line\nbreak', 'z']]);
  });

  it('keeps a quote as text unless it closes the cell', () => {
    expect(parseTsv('"To be" - Hamlet\tx')).toEqual([['"To be" - Hamlet', 'x']]);
    expect(parseTsv('"draft\tb\nc\td')).toEqual([['"draft', 'b'], ['c', 'd']]);
    expect(parseTsv('""\tx')).toEqual([['', 'x']]);
  });

  it('reads back what toTsv writes', () => {
    const rows = [['a\tb', '"q"', 'plain'], ['multi\nline', '', 'x']];
    expect(parseTsv(toTsv(rows))).toEqual(rows);
    expect(toTsv([['a', 'b'], ['c', 'd']])).toBe('a\tb\nc\td');
  });
});

describe('parseNumber', () => {
  const plain = (text: string, currency?: string) => parseNumber(text, { ...PLAIN_SEPARATORS, currency });

  it.each([
    ['1,200', 1200], ['₹1,200.50', 1200.5], ['$ 3', 3], ['-$5', -5], ['$-5', -5], ['(42)', -42],
    ['12 USD', 12], ['12 €', 12], ['Rs. 1,200', 1200], ['US$5', 5], ['INR 4,500.00', 4500],
    ['.5', 0.5], ['1e3', 1000], ['1 2 3', 123],
    ['usd 7', 7], ['A$5', 5], ['CA$5', 5], ['5 Rs', 5], ['\u22125', -5], ['\u20135', -5], ['\u200e-5\u200f', -5],
  ])('reads %s', (text, n) => expect(plain(text)).toBe(n));

  it.each([
    'abc', '12abcd', '-', '1.2.3', '', '1.5k', '2M', '12 kg', '5 pcs', 'Q3', 'v2', 'x5', 'No 5', '5%', '%5', 'AB$C5', '5 kg$', 'ZZ$5',
  ])('rejects %j', (text) => expect(plain(text)).toBeUndefined());

  it("accepts the field's own currency code", () => {
    expect(plain('5 XYZ')).toBeUndefined();
    expect(plain('5 xyz', 'XYZ')).toBe(5);
  });

  it('takes "." only as a thousands separator where that is the group', () => {
    const de = numberStyle(null, 'de-DE');
    expect(de).toMatchObject({ group: '.', decimal: ',' });
    for (const t of ['1.5', '3.14', '0.5', '1200.5', '1,234.56', '1.23,5', '1234.567', '0.500', '-0.250', '00.123']) expect(parseNumber(t, de)).toBeUndefined();
    expect(parseNumber('1.234', de)).toBe(1234);
    expect(parseNumber('1.234.567,25', de)).toBe(1234567.25);
    expect(parseNumber('1,5', de)).toBe(1.5);
  });

  it('takes "." as the decimal point where neither mark is "."', () => {
    const fr = numberStyle(null, 'fr-FR');
    expect(parseNumber('1.5', fr)).toBe(1.5);
    expect(parseNumber('1,5', fr)).toBe(1.5);
    expect(parseNumber('1.234,5', fr)).toBeUndefined();
  });

  it('reads plain separators in en-US', () => {
    expect(localeSeparators('en-US')).toEqual(PLAIN_SEPARATORS);
  });
});

describe('number round trips', () => {
  const currency = (code: string) => field('currency', { currency: code, decimals: 2 });
  const values = [1234567.5, -1234.25, 0.5, -7];

  it.each([
    ['de-DE', 'EUR'], ['sv-SE', 'SEK'], ['pl-PL', 'PLN'], ['fr-CH', 'CHF'], ['de-AT', 'EUR'], ['en-IN', 'INR'],
    ['da-DK', 'DKK'], ['fr-FR', 'USD'], ['es-PE', 'PEN'], ['en-ZA', 'ZAR'], ['de-CH', 'CHF'], ['ar-EG', 'EGP'], ['fa-IR', 'IRR'],
  ])('reads back what %s shows for %s', (locale, code) => {
    const f = currency(code);
    for (const v of values) {
      const text = numberFormat(f, locale).format(v);
      expect([text, parseValue(f, text, { users, locale })]).toEqual([text, { ok: true, value: v }]);
    }
  });

  it.each(['de-DE', 'fr-CH', 'sv-SE', 'ar-EG', 'bn-IN', 'en-US'])('reads back plain numbers in %s', (locale) => {
    const f = field('number', { decimals: 2 });
    for (const v of values) {
      const text = numberFormat(f, locale).format(v);
      expect([text, parseValue(f, text, { users, locale })]).toEqual([text, { ok: true, value: v }]);
    }
  });

  it('reads sv-SE negatives written with a minus sign', () => {
    expect(parseValue(currency('SEK'), '\u22121\u00a0234,50\u00a0kr', { users, locale: 'sv-SE' })).toEqual({ ok: true, value: -1234.5 });
  });
});

describe('parseDate', () => {
  it.each([
    ['2025-09-01', '2025-09-01'], ['2024-02-29', '2024-02-29'], ['Sep 1, 2025', '2025-09-01'], ['1 Sep 2025', '2025-09-01'],
    ['September 1 2025', '2025-09-01'], ['1st Sept 2025', '2025-09-01'], ['Sep. 1, 2025', '2025-09-01'],
    ['01 Sep', '2026-09-01'], ['Sep 01', '2026-09-01'],
  ])('reads %s', (text, iso) => expect(parseDate(text, 2026)).toBe(iso));

  it.each(['2025-02-30', 'Foo 1 2025', '1/9/2025', 'soon'])('rejects %s', (text) => expect(parseDate(text, 2026)).toBeUndefined());
});

describe('parseValue', () => {
  it('clears with empty text, except checkboxes', () => {
    expect(value(field('number'), '  ')).toEqual({ ok: true, value: null });
    expect(value(field('link'), '')).toEqual({ ok: true, value: null });
    // The server rejects "" as an unknown user.
    expect(value(field('user'), ' ')).toEqual({ ok: true, value: null });
    expect(value(field('checkbox'), '')).toEqual({ ok: true, value: false });
  });

  it('keeps text, trimmed', () => {
    expect(value(field('text'), '  Invoice 12 ')).toEqual({ ok: true, value: 'Invoice 12' });
    expect(value(field('longText'), 'two\nlines')).toEqual({ ok: true, value: 'two\nlines' });
  });

  it('checks email, URL and phone the way the server does', () => {
    expect(value(field('email'), 'a@b.co')).toEqual({ ok: true, value: 'a@b.co' });
    expect(value(field('email'), 'a@b')).toEqual({ ok: false });
    expect(value(field('email'), 'a@b@c.co')).toEqual({ ok: false });
    expect(value(field('url'), 'tabula.dev/x')).toEqual({ ok: true, value: 'tabula.dev/x' });
    expect(value(field('url'), 'not a url.com')).toEqual({ ok: false });
    expect(value(field('url'), 'tabula.dev\u0085x')).toEqual({ ok: false });
    expect(value(field('phone'), '+91 (80) 1234-5678')).toEqual({ ok: true, value: '+91 (80) 1234-5678' });
    expect(value(field('phone'), 'call me')).toEqual({ ok: false });
    for (const t of ['-', '()', '+', '.']) expect(value(field('phone'), t)).toEqual({ ok: false });
    expect(value(field('phone'), '+1\n555')).toEqual({ ok: false });
    expect(value(field('phone'), '+1\t555')).toEqual({ ok: false });
    expect(value(field('phone'), '+1 555')).toEqual({ ok: false });
    expect(value(field('phone'), '+1 (555) 010-2000')).toEqual({ ok: true, value: '+1 (555) 010-2000' });
    // The server's rule has no minimum length, so this is accepted too.
    expect(value(field('phone'), '+91 80')).toEqual({ ok: true, value: '+91 80' });
  });

  it('reads numbers and dates', () => {
    expect(value(field('currency'), '₹42,000.00')).toEqual({ ok: true, value: 42000 });
    expect(value(field('number'), 'lots')).toEqual({ ok: false });
    expect(value(field('date'), '01 Sep')).toEqual({ ok: true, value: '2026-09-01' });
    expect(value(field('date'), 'someday')).toEqual({ ok: false });
  });

  it('reads checkboxes', () => {
    for (const t of ['true', 'YES', 'x', '1', '✓', 'Checked']) expect(value(field('checkbox'), t)).toEqual({ ok: true, value: true });
    for (const t of ['no', '0', 'false', 'maybe']) expect(value(field('checkbox'), t)).toEqual({ ok: true, value: false });
  });

  it('matches choices and people ignoring case', () => {
    const status = field('singleSelect', { choices: [{ name: 'Paid', color: 'green' }, { name: 'Sent', color: 'blue' }] });
    expect(value(status, 'paid')).toEqual({ ok: true, value: 'Paid' });
    expect(value(status, 'Lost')).toEqual({ ok: false });
    const twins = field('singleSelect', { choices: [{ name: 'Paid', color: 'green' }, { name: 'paid', color: 'blue' }] });
    expect(value(twins, 'paid')).toEqual({ ok: true, value: 'paid' });
    expect(value(twins, 'PAID')).toEqual({ ok: true, value: 'Paid' });
    expect(value(field('user'), 'asha rao')).toEqual({ ok: true, value: 'usr_a' });
    expect(value(field('user'), 'BEN@studio.dev')).toEqual({ ok: true, value: 'usr_b' });
    expect(value(field('user'), 'Carol')).toEqual({ ok: false });
  });

  it('splits a multiple select at commas into its options', () => {
    const tags = field('multiSelect', { choices: [{ name: 'Urgent', color: 'red' }, { name: 'Travel', color: 'blue' }] });
    expect(value(tags, 'travel, URGENT ,Travel')).toEqual({ ok: true, value: ['Travel', 'Urgent'] });
    expect(value(tags, ' , ')).toEqual({ ok: true, value: null });
    expect(value(tags, '')).toEqual({ ok: true, value: null });
    expect(value(tags, 'Urgent, Lost')).toEqual({ ok: false });
  });

  it('looks link titles up, keeping order and dropping repeats', () => {
    const many = field('link', { linkTableId: 'tbl_c', single: false });
    const one = field('link', { linkTableId: 'tbl_c', single: true });
    expect(value(many, 'Globex, ACME, globex')).toEqual({ ok: true, value: ['rec_globex', 'rec_acme'] });
    expect(value(many, 'Acme, Initech')).toEqual({ ok: false });
    expect(value(one, 'Acme')).toEqual({ ok: true, value: ['rec_acme'] });
    expect(value(one, 'Acme, Globex')).toEqual({ ok: false });
    expect(value(one, 'Acme, acme')).toEqual({ ok: true, value: ['rec_acme'] });
    expect(parseValue(many, 'Acme', { users })).toEqual({ ok: false });
  });
});
