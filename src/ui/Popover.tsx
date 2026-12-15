import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { useExitAnimation } from './useExitAnimation.ts';

type Props = {
  anchor: HTMLElement;
  onClose: () => void;
  /** Esc, when it should do something other than a press outside. Defaults to onClose. */
  onEscape?: () => void;
  label: string;
  /** Open at this point (a right-click) instead of under the anchor. */
  at?: { x: number; y: number };
  /** Below the anchor, or beside it to the right with its top level with the anchor's. */
  side?: 'below' | 'right';
  role?: 'dialog' | 'menu' | 'listbox';
  className?: string;
  children: ReactNode;
};

/**
 * A small panel under `anchor`, or above it when there's no room below.
 * Closes on a press outside, or on Esc, which returns focus to the anchor.
 * A popover opened from inside another one leaves its parent open, and Esc
 * closes only the topmost.
 */
export function Popover({ anchor, onClose, onEscape, label, at, side = 'below', role = 'dialog', className = '', children }: Props) {
  const ref = useRef<HTMLDivElement>(null);
  const close = useRef(onClose);
  close.current = onClose;
  const escape = useRef(onEscape);
  escape.current = onEscape;
  // The popover keeps itself mounted for the exit keyframe; the parent unmounts it after onClose.
  const [visible, setVisible] = useState(true);
  const { mounted, closing, onAnimationEnd } = useExitAnimation(visible);
  const requestClose = () => setVisible(false);
  useEffect(() => {
    if (!mounted) close.current();
  }, [mounted]);

  // Position before paint, then focus the element marked data-autofocus, or else the first control.
  useLayoutEffect(() => {
    place(ref.current!, anchor, at, side);
    const el = ref.current!;
    (el.querySelector<HTMLElement>('[data-autofocus]') ?? el.querySelector<HTMLElement>('input, select, textarea, button'))?.focus();
  }, [anchor]);

  // Follow the anchor when anything scrolls (a grid cell moves with its grid), the window resizes, or the content changes size.
  // The anchor belonging to a virtualized row or column unmounts as the grid scrolls; the menu goes with it rather than
  // floating over whatever replaced it.
  useEffect(() => {
    const el = ref.current!;
    if (!anchor.isConnected) {
      requestClose();
      return;
    }
    const update = () => {
      if (at) place(el, anchor, at, side);
      else if (anchor.isConnected) place(el, anchor, undefined, side);
      else requestClose();
    };
    const observer = new ResizeObserver(update);
    observer.observe(el);
    window.addEventListener('scroll', update, true);
    window.addEventListener('resize', update);
    return () => {
      observer.disconnect();
      window.removeEventListener('scroll', update, true);
      window.removeEventListener('resize', update);
    };
  }, [anchor]);

  useEffect(() => {
    function onPointerDown(e: PointerEvent) {
      const target = e.target as Node;
      const self = ref.current;
      // A target that's gone was replaced by this popover's own render, as when the press that opened it re-rendered the cell.
      if (!self || !target.isConnected || self.contains(target) || anchor.contains(target)) return;
      // A popover opened from this one comes later in the document; pressing in it keeps this one open.
      const other = (target instanceof Element ? target : target.parentElement)?.closest('.tb-popover');
      if (other && self.compareDocumentPosition(other) & Node.DOCUMENT_POSITION_FOLLOWING) return;
      requestClose();
    }
    function onKeyDown(e: KeyboardEvent) {
      if (e.key !== 'Escape' || !ref.current) return;
      const open = document.querySelectorAll('.tb-popover');
      if (open[open.length - 1] !== ref.current) return;
      // The topmost panel owns Esc: a modal <dialog> under it must not close too.
      e.preventDefault();
      e.stopPropagation();
      (escape.current ?? requestClose)();
      focusAnchor(anchor);
    }
    document.addEventListener('pointerdown', onPointerDown);
    document.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('pointerdown', onPointerDown);
      document.removeEventListener('keydown', onKeyDown);
    };
  }, [anchor]);

  // A modal <dialog> lives in the browser's top layer, above every z-index on the page. A popover opened
  // from a control inside one has to join it, or it paints behind the dialog and can't be pressed.
  if (!mounted) return null;
  return createPortal(
    <div ref={ref} role={role} aria-label={label} className={`tb-popover ${className}`} data-closing={closing ? '' : undefined} onAnimationEnd={onAnimationEnd}>
      {children}
    </div>,
    portalRoot(),
  );
}

/** The topmost open modal dialog, or the page. */
function portalRoot(): HTMLElement {
  const dialogs = document.querySelectorAll<HTMLElement>('dialog[open]');
  return dialogs[dialogs.length - 1] ?? document.body;
}

function place(el: HTMLElement, anchor: HTMLElement, at?: { x: number; y: number }, side: 'below' | 'right' = 'below') {
  const a = at ? { top: at.y, bottom: at.y, left: at.x, right: at.x } : anchor.getBoundingClientRect();
  if (side === 'right') {
    const beside = a.right + 8;
    const left = beside + el.offsetWidth <= window.innerWidth - 8 ? beside : Math.max(8, a.left - el.offsetWidth - 8);
    el.style.left = `${left}px`;
    el.style.top = `${Math.max(8, Math.min(a.top, window.innerHeight - el.offsetHeight - 8))}px`;
    return;
  }
  const below = a.bottom + 4;
  const top = below + el.offsetHeight > window.innerHeight - 8 ? Math.max(8, a.top - el.offsetHeight - 4) : below;
  el.style.top = `${top}px`;
  el.style.left = `${Math.max(8, Math.min(a.left, window.innerWidth - el.offsetWidth - 8))}px`;
}

/** Esc returns focus to the control that opened the panel, or to a menu anchor's first focusable child. */
function focusAnchor(anchor: HTMLElement) {
  const target = anchor.matches('a[href], button, input, select, textarea, [tabindex]')
    ? anchor
    : anchor.querySelector<HTMLElement>('a[href], button, input, select, textarea, [tabindex]');
  target?.focus({ preventScroll: true });
}
