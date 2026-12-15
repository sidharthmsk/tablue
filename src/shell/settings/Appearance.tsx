import { useRef, useState, type CSSProperties } from 'react';
import { useStore } from '../../stores/store.ts';
import { Icon } from '../../ui/Icon.tsx';
import { isDark, prefs, setPrefs } from '../../ui/prefs.ts';
import { ACCENTS, accentColor, DEFAULT_PREFS, onAccentColor, TEXT_MAX, TEXT_MIN, textScale, type ThemeChoice } from '../../ui/prefsModel.ts';

const THEMES: [ThemeChoice, string][] = [
  ['system', 'System'], ['light', 'Light'], ['white', 'White'], ['dark', 'Dark'], ['black', 'Black'],
];

/** Sample rows drawn like the grid, so the preview follows the text size and accent. */
const SAMPLE = [
  { done: false, name: 'Collapsible sidebar', status: 'In progress', color: 'blue', who: 'SW', person: 'Steve W', when: 'Wed' },
  { done: false, name: 'Grid redesign spec', status: 'In review', color: 'gray', who: 'TC', person: 'Tim C', when: 'Mon' },
  { done: true, name: 'Cell T favicon set', status: 'Done', color: 'green', who: 'SW', person: 'Steve W', when: 'Today' },
] as const;

/** Theme, accent and text size, applied live and kept in this browser. */
export function Appearance() {
  const p = useStore(prefs);
  const accent = ACCENTS.find((a) => a.key === p.accent)!;
  const ticks = Array.from({ length: TEXT_MAX - TEXT_MIN + 1 }, (_, i) => TEXT_MIN + i);
  // While the slider is held only the preview follows it: rescaling the whole app under the
  // pointer moves the slider itself, and the page jumps. Release applies it (#135).
  const [draft, setDraft] = useState<number | null>(null);
  const held = useRef<number | null>(null);
  const size = draft ?? p.textSize;
  function hold() {
    held.current = p.textSize;
    const release = () => {
      window.removeEventListener('pointerup', release);
      window.removeEventListener('pointercancel', release);
      const next = held.current;
      held.current = null;
      setDraft(null);
      if (next !== null && next !== prefs.get().textSize) setPrefs({ textSize: next });
    };
    window.addEventListener('pointerup', release);
    window.addEventListener('pointercancel', release);
  }
  return (
    <div className="tb-appearance">
      <div className="tb-setting-row">
        <span className="tb-setting-row__label">Theme</span>
        <div className="tb-segmented" role="group" aria-label="Theme">
          {THEMES.map(([value, label]) => (
            <button key={value} type="button" aria-pressed={p.theme === value} onClick={() => setPrefs({ theme: value })}>
              {label}
            </button>
          ))}
        </div>
      </div>

      <div className="tb-setting-row">
        <span className="tb-setting-row__label">Accent</span>
        <div className="tb-setting-row__control">
          <div className="tb-swatches" role="radiogroup" aria-label="Accent colour">
            {ACCENTS.map((a) => (
              <button
                key={a.key}
                type="button"
                role="radio"
                aria-checked={p.accent === a.key}
                aria-label={a.label}
                className={a.key === 'mono' ? 'tb-swatch tb-swatch--light' : 'tb-swatch'}
                style={{ background: accentColor(a.key, isDark()), color: onAccentColor(a.key, isDark()) }}
                onClick={() => setPrefs({ accent: a.key })}
              >
                {p.accent === a.key && <Icon name="check" size="sm" />}
              </button>
            ))}
          </div>
          <span className="tb-setting-row__value">{accent.label}</span>
        </div>
      </div>

      <div className="tb-setting-row">
        <span className="tb-setting-row__label">
          Text size <span className="tb-muted">default {DEFAULT_PREFS.textSize} px</span>
        </span>
        <div className="tb-setting-row__control">
          <label className="tb-textsize">
            <span className="tb-textsize__a tb-textsize__a--sm" aria-hidden="true">A</span>
            <span className="tb-textsize__track">
              <input
                type="range"
                min={TEXT_MIN}
                max={TEXT_MAX}
                step={1}
                value={size}
                aria-label="Text size"
                aria-valuetext={`${size} px`}
                onPointerDown={hold}
                onChange={(e) => {
                  const next = Number(e.target.value);
                  if (held.current === null) {
                    setPrefs({ textSize: next });
                    return;
                  }
                  held.current = next;
                  setDraft(next);
                }}
              />
              <span className="tb-textsize__ticks" aria-hidden="true">
                {ticks.map((t) => <span key={t} className={t === DEFAULT_PREFS.textSize ? 'tb-textsize__tick tb-textsize__tick--default' : 'tb-textsize__tick'} />)}
              </span>
            </span>
            <span className="tb-textsize__a tb-textsize__a--lg" aria-hidden="true">A</span>
          </label>
          <span className="tb-setting-row__value tb-textsize__value">{size} px</span>
          {p.textSize !== DEFAULT_PREFS.textSize && (
            <button type="button" className="tb-link-btn" onClick={() => setPrefs({ textSize: DEFAULT_PREFS.textSize })}>Reset</button>
          )}
        </div>
      </div>

      <div className="tb-appearance__preview">
        <div className="tb-appearance__preview-label">Preview · {size} px</div>
        <div className="tb-appearance__sample" aria-hidden="true" style={{ '--tb-scale': textScale(size) } as CSSProperties}>
          {SAMPLE.map((r) => (
            <div key={r.name} className="tb-appearance__row">
              <span className={r.done ? 'tb-check' : 'tb-check tb-check--off'}>{r.done && <Icon name="check" size="xs" />}</span>
              <span className="tb-appearance__name">{r.name}</span>
              <span className={`tb-tag tb-color-${r.color}`}>{r.status}</span>
              <span className="tb-appearance__person"><span className="tb-avatar tb-avatar--sm tb-color-gray">{r.who}</span>{r.person}</span>
              <span className="tb-appearance__when">{r.when}</span>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
