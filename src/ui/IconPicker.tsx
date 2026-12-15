import { useState } from 'react';
import type { ItemIcon } from '../../shared/types.ts';
import { searchEmoji, typedEmoji } from './emojis.ts';
import { Icon, PICKER_ICONS, type IconName } from './Icon.tsx';
import { ItemGlyph } from './ItemGlyph.tsx';
import { Popover } from './Popover.tsx';
import { useAction } from './useAction.ts';

type Props = {
  anchor: HTMLElement;
  /** What the icon is for, such as "Expenses". */
  name: string;
  current: ItemIcon | null;
  /** The kind's icon, shown when there's none. */
  fallback: IconName;
  onPick: (icon: ItemIcon | null) => Promise<void>;
  onClose: () => void;
};

/** Picks an app's emoji or icon, or removes it. Projects, tables and views use GlyphPicker. Search filters either tab; a pasted emoji can be used as it is. */
export function IconPicker({ anchor, name, current, fallback, onPick, onClose }: Props) {
  const [tab, setTab] = useState<'emoji' | 'icon'>(current?.kind === 'icon' ? 'icon' : 'emoji');
  const [query, setQuery] = useState('');
  const { run, busy, error } = useAction(async (icon: ItemIcon | null) => {
    await onPick(icon);
    onClose();
  });

  const emojis = searchEmoji(query);
  const typed = typedEmoji(query);
  const extra = typed && !emojis.some((e) => e.emoji === typed) ? typed : null;
  const terms = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  const icons = PICKER_ICONS.filter((i) => terms.every((t) => i.words.split(' ').some((w) => w.startsWith(t))));
  const picked = (icon: ItemIcon) =>
    current?.kind === icon.kind && (icon.kind === 'emoji' ? current.kind === 'emoji' && current.value === icon.value : current.kind === 'icon' && icon.kind === 'icon' && current.name === icon.name);

  return (
    <Popover anchor={anchor} label={`Icon for ${name}`} className="tb-icon-picker" onClose={onClose}>
      <div className="tb-icon-picker__head">
        <div className="tb-segmented" role="group" aria-label="Kind">
          <button type="button" aria-pressed={tab === 'emoji'} onClick={() => setTab('emoji')}>Emoji</button>
          <button type="button" aria-pressed={tab === 'icon'} onClick={() => setTab('icon')}>Icons</button>
        </div>
        {current && (
          <button type="button" className="tb-btn tb-btn--sm" disabled={busy} onClick={() => run(null)}>
            Remove
          </button>
        )}
      </div>
      <input
        className="tb-input tb-icon-picker__search"
        type="search"
        placeholder={tab === 'emoji' ? 'Search or paste an emoji' : 'Search icons'}
        aria-label={tab === 'emoji' ? 'Search emoji' : 'Search icons'}
        data-autofocus
        value={query}
        onChange={(e) => setQuery(e.target.value)}
        onKeyDown={(e) => {
          // Enter takes the first match.
          if (e.key !== 'Enter' || e.nativeEvent.isComposing) return;
          e.preventDefault();
          if (tab === 'emoji') {
            const first = extra ?? emojis[0]?.emoji;
            if (first) run({ kind: 'emoji', value: first });
          } else if (icons[0]) run({ kind: 'icon', name: icons[0].name });
        }}
      />
      {tab === 'emoji' ? (
        <div className="tb-icon-picker__grid" role="group" aria-label="Emoji">
          {extra && (
            <button type="button" className="tb-icon-picker__cell tb-icon-picker__cell--emoji" aria-label={`Use ${extra}`} title="Use this emoji" disabled={busy} onClick={() => run({ kind: 'emoji', value: extra })}>
              {extra}
            </button>
          )}
          {emojis.map((e) => (
            <button
              key={e.emoji}
              type="button"
              className="tb-icon-picker__cell tb-icon-picker__cell--emoji"
              aria-label={e.words.split(' ')[0]}
              aria-pressed={picked({ kind: 'emoji', value: e.emoji })}
              title={e.words}
              disabled={busy}
              onClick={() => run({ kind: 'emoji', value: e.emoji })}
            >
              {e.emoji}
            </button>
          ))}
          {!extra && emojis.length === 0 && <p className="tb-icon-picker__empty">No emoji match. Paste one to use it.</p>}
        </div>
      ) : (
        <div className="tb-icon-picker__grid" role="group" aria-label="Icons">
          {icons.map((i) => (
            <button
              key={i.name}
              type="button"
              className="tb-icon-picker__cell"
              aria-label={i.words.split(' ')[0]}
              aria-pressed={picked({ kind: 'icon', name: i.name })}
              title={i.words.split(' ')[0]}
              disabled={busy}
              onClick={() => run({ kind: 'icon', name: i.name })}
            >
              <Icon name={i.name} size="lg" />
            </button>
          ))}
          {icons.length === 0 && <p className="tb-icon-picker__empty">No icons match.</p>}
        </div>
      )}
      <div className="tb-icon-picker__foot">
        <span className="tb-icon-picker__now"><ItemGlyph icon={current} fallback={fallback} size={16} /></span>
        <span>{current ? 'Current icon' : 'Default icon'}</span>
        {error && <span className="tb-form-error">{error.message}</span>}
      </div>
    </Popover>
  );
}
