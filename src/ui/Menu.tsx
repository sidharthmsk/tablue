import type { FocusEvent, KeyboardEvent } from 'react';
import { Glyph } from './glyph/Glyph.tsx';
import type { Bits } from './glyph/bits.ts';
import { Icon, type IconName } from './Icon.tsx';
import { Popover } from './Popover.tsx';

export interface MenuItem {
  label: string;
  onSelect: () => void;
  icon?: IconName;
  /** A view's 3×3 glyph, shown instead of `icon`. */
  glyph?: Bits;
  /** The item this menu acts on, marked with a check. */
  checked?: boolean;
  /** A keyboard shortcut, shown on the right. */
  hint?: string;
  danger?: boolean;
  disabled?: boolean;
  /** Draw a divider above this item. Dangerous items get one automatically. */
  divider?: boolean;
}

/**
 * A list of actions in a popover. Arrow keys move between them; Tab or a
 * press elsewhere closes the menu, and choosing an item gives focus back to
 * the control that opened it, so the keyboard carries on where it was.
 */
export function Menu({ anchor, at, label, items, onClose }: {
  anchor: HTMLElement;
  /** Open at a point, such as a right-click, instead of under the anchor. */
  at?: { x: number; y: number };
  label: string;
  items: MenuItem[];
  onClose: () => void;
}) {
  function onKeyDown(e: KeyboardEvent<HTMLDivElement>) {
    if (e.key === 'Tab') {
      onClose();
      return;
    }
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
    e.preventDefault();
    const buttons = [...e.currentTarget.querySelectorAll<HTMLElement>('[role="menuitem"]:not(:disabled)')];
    const i = buttons.indexOf(document.activeElement as HTMLElement);
    const step = e.key === 'ArrowDown' ? 1 : buttons.length - 1;
    buttons[(i + step) % buttons.length]?.focus();
  }
  const withIcons = items.some((item) => item.icon || item.glyph);

  // Close when focus moves to another control. Focus going nowhere isn't leaving: Safari doesn't
  // focus a pressed button, so pressing an item blurs to nothing, and closing then would swallow
  // the click. A press outside the menu still closes it through the popover.
  function onBlur(e: FocusEvent<HTMLDivElement>) {
    const next = e.relatedTarget as Node | null;
    if (next && !e.currentTarget.contains(next)) onClose();
  }

  return (
    <Popover anchor={anchor} at={at} label={label} role="menu" className="tb-menu" onClose={onClose}>
      <div onKeyDown={onKeyDown} onBlur={onBlur}>
        {items.map((item, i) => {
          const divider = i > 0 && (item.divider || (item.danger && !items[i - 1].danger));
          return (
            <div key={`${item.label}-${i}`} className="tb-menu__group">
              {divider && <div className="tb-menu__divider" role="separator" />}
              <button
                type="button"
                role="menuitem"
                className={item.danger ? 'tb-menu__item tb-menu__item--danger' : 'tb-menu__item'}
                disabled={item.disabled}
                aria-current={item.checked ? 'true' : undefined}
                onClick={() => {
                  const restore = focusTarget(anchor);
                  onClose();
                  item.onSelect();
                  // An action that opens a dialog or another popover takes focus first; only a bare action returns it here.
                  requestAnimationFrame(() => {
                    const active = document.activeElement;
                    if (restore?.isConnected && (!active || active === document.body)) restore.focus({ preventScroll: true });
                  });
                }}
              >
                {withIcons && <span className="tb-menu__icon">{item.glyph ? <Glyph bits={item.glyph} size={14} /> : item.icon && <Icon name={item.icon} size="sm" />}</span>}
                <span className="tb-menu__label">{item.label}</span>
                {item.hint && <kbd className="tb-menu__hint">{item.hint}</kbd>}
                {item.checked && <Icon name="check" size="xs" />}
              </button>
            </div>
          );
        })}
      </div>
    </Popover>
  );
}

/** The anchor itself when it can take focus, else its first focusable child (a row's link, a header's button). */
function focusTarget(anchor: HTMLElement): HTMLElement | null {
  if (anchor.matches('a[href], button, input, select, textarea, [tabindex]')) return anchor;
  return anchor.querySelector<HTMLElement>('a[href], button, input, select, textarea, [tabindex]');
}
