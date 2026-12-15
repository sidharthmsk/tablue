import { useEffect, useRef, useState, type KeyboardEvent } from 'react';
import { fromLocal, parseTime, toLocal, zoneLabel } from '../../shared/dateTime.ts';
import { parseDate, parseDateTime } from '../../shared/paste.ts';
import type { Field } from '../../shared/types.ts';
import { formatDateTimeValue, formatFullDate } from '../grid/format.ts';
import { addDays, monthDays, monthOf, shiftMonth, today, type Month } from '../calendar/month.ts';
import { Icon } from './Icon.tsx';
import { Popover } from './Popover.tsx';

const monthName = new Intl.DateTimeFormat(undefined, { month: 'long', year: 'numeric', timeZone: 'UTC' });
const weekday = new Intl.DateTimeFormat(undefined, { weekday: 'narrow', timeZone: 'UTC' });
const fullDay = new Intl.DateTimeFormat(undefined, { weekday: 'long', day: 'numeric', month: 'long', year: 'numeric', timeZone: 'UTC' });
const date = (iso: string) => new Date(`${iso}T00:00:00Z`);

const STEPS: Record<string, number> = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -7, ArrowDown: 7 };

/**
 * A month of days in a popover, with a box to type a date into. A click or
 * Enter on a day picks it; Enter in the box picks what's typed. A press outside
 * saves what was typed, if anything; Esc cancels. Arrow keys move through the
 * days, Page Up and Page Down through months, and typing jumps to the box.
 */
export function DatePicker({ anchor, label, value: given, zone, typed = null, onPick: pick, onCancel, onDismiss }: {
  anchor: HTMLElement;
  label: string;
  /** "YYYY-MM-DD"; with `zone`, an instant like 2025-09-01T09:30:00Z. */
  value: string | null;
  /** A date and time field's zone: the picker shows a time, and picks instants. */
  zone?: string;
  /** The key that opened the picker, which starts the box. */
  typed?: string | null;
  /** null clears the value. */
  onPick: (value: string | null) => void;
  /** Esc. */
  onCancel: () => void;
  /** A press outside with nothing typed; defaults to onCancel. */
  onDismiss?: () => void;
}) {
  const local = zone && given ? toLocal(given, zone) : null;
  // The day picked, in the zone; `clock` is the time that goes with it.
  const value = zone ? (local?.date ?? null) : given;
  const [clock, setClock] = useState(local?.time ?? '09:00');
  const shown = zone ? (local ? `${local.date} ${local.time}` : '') : (given ?? '');
  const [text, setText] = useState(typed ?? shown);
  const [invalid, setInvalid] = useState(false);
  const parse = (t: string) => (zone ? parseDateTime(t, zone) : parseDate(t));
  const dayOf = (t: string) => {
    if (!zone) return parseDate(t);
    const iso = parseDateTime(t, zone);
    return iso ? toLocal(iso, zone)?.date : undefined;
  };
  const [day, setDay] = useState(() => (typed && dayOf(typed)) || value || today());
  const [month, setMonth] = useState<Month>(() => monthOf(day));
  const box = useRef<HTMLInputElement>(null);
  const grid = useRef<HTMLDivElement>(null);
  const dirty = useRef(typed !== null);
  const days = monthDays(month);
  const now = today();
  // The day the keys move from: the highlighted one, or the 1st when the arrows have paged it out of view.
  const first = `${month.year}-${String(month.month + 1).padStart(2, '0')}-01`;
  const at = days.includes(day) ? day : first;

  // Moving with the keys keeps focus on the highlighted day, once the days have focus.
  useEffect(() => {
    if (grid.current?.contains(document.activeElement)) grid.current.querySelector<HTMLElement>('[tabindex="0"]')?.focus();
  }, [at]);

  function move(to: string) {
    setDay(to);
    setMonth(monthOf(to));
  }

  /** A day from the grid, at the time in the time box. */
  function onPick(d: string | null) {
    if (d === null || !zone) return pick(d);
    pick(fromLocal(d, clock, zone));
  }

  function pickTyped() {
    if (text.trim() === '') return pick(null);
    const parsed = parse(text);
    if (parsed) pick(parsed);
    else setInvalid(true);
  }

  function onDaysKey(e: KeyboardEvent<HTMLDivElement>) {
    if (e.key in STEPS) move(addDays(at, STEPS[e.key]));
    else if (e.key === 'PageUp' || e.key === 'PageDown') {
      const m = shiftMonth(month, e.key === 'PageUp' ? -1 : 1);
      const last = new Date(Date.UTC(m.year, m.month + 1, 0)).getUTCDate();
      move(`${m.year}-${String(m.month + 1).padStart(2, '0')}-${String(Math.min(date(at).getUTCDate(), last)).padStart(2, '0')}`);
    } else if (e.key.length === 1 && !e.metaKey && !e.ctrlKey && e.key !== ' ') {
      // Typing goes to the box, starting it afresh.
      dirty.current = true;
      setText('');
      setInvalid(false);
      box.current?.focus();
      return;
    } else return;
    e.preventDefault();
  }

  return (
    <Popover
      anchor={anchor}
      label={label}
      className="tb-datepicker"
      onClose={() => (dirty.current && (text.trim() === '' || parse(text)) ? pickTyped() : (onDismiss ?? onCancel)())}
      onEscape={onCancel}
    >
      <input
        ref={box}
        className="tb-input"
        aria-label={label}
        aria-invalid={invalid || undefined}
        placeholder={zone ? 'YYYY-MM-DD HH:MM' : 'YYYY-MM-DD'}
        value={text}
        data-autofocus={typed !== null ? true : undefined}
        onChange={(e) => {
          dirty.current = true;
          setText(e.target.value);
          setInvalid(false);
          const parsed = dayOf(e.target.value);
          if (parsed) move(parsed);
          const time = zone && parseDateTime(e.target.value, zone);
          if (time) setClock(toLocal(time, zone)?.time ?? clock);
        }}
        onKeyDown={(e) => {
          if (e.key === 'Enter') {
            e.preventDefault();
            pickTyped();
          } else if (e.key === 'ArrowDown') {
            e.preventDefault();
            grid.current?.querySelector<HTMLElement>('[tabindex="0"]')?.focus();
          }
        }}
      />
      {zone && (
        <label className="tb-datepicker__time">
          <span>Time</span>
          <input
            type="time"
            className="tb-input"
            aria-label={`${label} time`}
            value={clock}
            onChange={(e) => {
              const t = parseTime(e.target.value);
              if (!t) return;
              setClock(t);
              dirty.current = true;
              setInvalid(false);
              setText(`${dayOf(text) ?? day} ${t}`);
            }}
            onKeyDown={(e) => {
              if (e.key === 'Enter') {
                e.preventDefault();
                pickTyped();
              }
            }}
          />
          <span className="tb-muted" title={zone}>{zoneLabel(zone, given ?? undefined)}</span>
        </label>
      )}
      <div className="tb-datepicker__head">
        <span className="tb-datepicker__month" aria-live="polite">{monthName.format(date(first))}</span>
        <button type="button" className="tb-icon-btn" aria-label="Previous month" onClick={() => setMonth(shiftMonth(month, -1))}>
          <Icon name="chevronLeft" size="sm" />
        </button>
        <button type="button" className="tb-icon-btn" aria-label="Next month" onClick={() => setMonth(shiftMonth(month, 1))}>
          <Icon name="chevronRight" size="sm" />
        </button>
      </div>
      <div className="tb-datepicker__days" ref={grid} role="group" aria-label={label} onKeyDown={onDaysKey}>
        {days.slice(0, 7).map((d) => <span key={`w${d}`} className="tb-datepicker__weekday" aria-hidden="true">{weekday.format(date(d))}</span>)}
        {days.map((d) => (
          <button
            key={d}
            type="button"
            className={['tb-datepicker__day', monthOf(d).month !== month.month && 'tb-datepicker__day--out', d === now && 'tb-datepicker__day--today'].filter(Boolean).join(' ')}
            tabIndex={d === at ? 0 : -1}
            aria-label={fullDay.format(date(d))}
            aria-pressed={d === value}
            data-autofocus={typed === null && d === day ? true : undefined}
            onClick={() => onPick(d)}
          >
            {date(d).getUTCDate()}
          </button>
        ))}
      </div>
      <div className="tb-datepicker__foot">
        <button type="button" className="tb-btn tb-btn--sm tb-btn--ghost" onClick={() => onPick(now)}>Today</button>
        {value !== null && <button type="button" className="tb-btn tb-btn--sm tb-btn--ghost" onClick={() => onPick(null)}>Clear</button>}
      </div>
    </Popover>
  );
}

/** A button showing a date that opens the picker: the record sheet, forms and filters. Pass `field` for a date and time field. */
export function DateInput({ id, label, value, field, onChange, placeholder = 'Pick a date' }: {
  id?: string;
  label: string;
  value: string | null;
  onChange: (value: string | null) => void;
  /** A date and time field's: the picker shows its clock. */
  field?: Field;
  placeholder?: string;
}) {
  const zone = field?.type === 'dateTime' ? (field.options.timeZone ?? 'UTC') : undefined;
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  return (
    <>
      <button id={id} type="button" className="tb-select tb-date-input" aria-haspopup="dialog" aria-expanded={anchor !== null} onClick={(e) => setAnchor(e.currentTarget)}>
        <span className="tb-select__value">
          {value ? (field && zone ? formatDateTimeValue(field, value) : formatFullDate(value)) : <span className="tb-muted">{zone ? 'Pick a date and time' : placeholder}</span>}
        </span>
        <Icon name="calendar" size="sm" />
      </button>
      {anchor && (
        <DatePicker
          anchor={anchor}
          label={label}
          value={value}
          zone={zone}
          onPick={(v) => {
            setAnchor(null);
            onChange(v);
            anchor.focus();
          }}
          onCancel={() => setAnchor(null)}
        />
      )}
    </>
  );
}
