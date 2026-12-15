/** Movement before a press becomes a drag, so clicks still work. */
const THRESHOLD = 4;
/** Distance from a scroll container's edge where it starts scrolling. */
const EDGE = 48;
/** Fastest auto-scroll, in pixels per frame. */
const MAX_SPEED = 16;
/** How long a finger rests on a card before it lifts, so a swipe across cards still scrolls. */
const HOLD = 350;

export interface DragHandlers {
  /** The press became a drag. */
  onStart?: () => void;
  /** The pointer moved, or the content scrolled under it. */
  onMove: (x: number, y: number) => void;
  onDrop: () => void;
  /** Esc, or the browser took the pointer away. */
  onCancel: () => void;
  /** Elements that scroll when the pointer nears their edges. */
  scrollers: () => HTMLElement[];
}

/**
 * Follows a press on `source`. After THRESHOLD pixels a copy of it follows
 * the pointer and the handlers run. Call it from a pointerdown handler.
 * A touch lifts it only after a HOLD, unless it's a handle (touch-action: none)
 * that never scrolls anything.
 */
export function startDrag(e: PointerEvent, source: HTMLElement, h: DragHandlers) {
  if (e.button !== 0) return;
  const { pointerId, clientX: startX, clientY: startY } = e;
  const rect = source.getBoundingClientRect();
  const grabX = startX - rect.left;
  const grabY = startY - rect.top;
  let x = startX;
  let y = startY;
  let ghost: HTMLElement | null = null;
  let frame = 0;
  const hold = e.pointerType === 'touch' && getComputedStyle(source).touchAction !== 'none';
  // Touch events stay with the element the finger landed on, even after a lifted card leaves the page, so listen there.
  const touched = e.target!;
  // Moving before the hold ends scrolls instead, and the browser cancels the pointer.
  const timer = hold ? setTimeout(() => {
    navigator.vibrate?.(10);
    begin();
  }, HOLD) : 0;

  function begin() {
    ghost = source.cloneNode(true) as HTMLElement;
    ghost.removeAttribute('id');
    ghost.setAttribute('aria-hidden', 'true');
    ghost.classList.add('tb-drag-ghost');
    const style = getComputedStyle(source);
    ghost.style.width = `${rect.width}px`;
    ghost.style.height = `${rect.height}px`;
    // A grid row keeps its columns away from its original parent, so a lifted list row still lines up.
    if (style.display === 'grid') ghost.style.gridTemplateColumns = style.gridTemplateColumns;
    document.body.append(ghost);
    document.body.classList.add('tb-dragging');
    window.getSelection()?.removeAllRanges();
    follow();
    h.onStart?.();
    frame = requestAnimationFrame(scroll);
  }

  function follow() {
    if (ghost) ghost.style.transform = `translate(${x - grabX}px, ${y - grabY}px)`;
  }

  function scroll() {
    let moved = false;
    for (const el of h.scrollers()) {
      const r = el.getBoundingClientRect();
      const dx = y >= r.top && y <= r.bottom ? speed(x, r.left, r.right) : 0;
      const dy = x >= r.left && x <= r.right ? speed(y, r.top, r.bottom) : 0;
      if (dx === 0 && dy === 0) continue;
      const { scrollLeft, scrollTop } = el;
      el.scrollBy(dx, dy);
      if (el.scrollLeft !== scrollLeft || el.scrollTop !== scrollTop) moved = true;
    }
    if (moved) h.onMove(x, y);
    frame = requestAnimationFrame(scroll);
  }

  function onPointerMove(ev: PointerEvent) {
    if (ev.pointerId !== pointerId) return;
    x = ev.clientX;
    y = ev.clientY;
    if (!ghost) {
      if (hold || Math.hypot(x - startX, y - startY) < THRESHOLD) return;
      begin();
    }
    follow();
    h.onMove(x, y);
  }

  function onPointerUp(ev: PointerEvent) {
    if (ev.pointerId !== pointerId) return;
    const dragged = ghost !== null;
    end();
    if (!dragged) return;
    swallowClick();
    h.onDrop();
  }

  function onPointerCancel(ev: PointerEvent) {
    if (ev.pointerId !== pointerId) return;
    const dragged = ghost !== null;
    end();
    if (dragged) h.onCancel();
  }

  function onKeyDown(ev: KeyboardEvent) {
    if (ev.key !== 'Escape' || !ghost) return;
    ev.preventDefault();
    ev.stopPropagation();
    end();
    h.onCancel();
  }

  // Once lifted, the finger moves the card rather than the page, and a long press doesn't open the browser's menu.
  function onTouchMove(ev: TouchEvent) {
    if (ghost) ev.preventDefault();
  }

  function onContextMenu(ev: Event) {
    if (ghost) ev.preventDefault();
  }

  function end() {
    clearTimeout(timer);
    touched.removeEventListener('touchmove', onTouchMove as EventListener);
    window.removeEventListener('contextmenu', onContextMenu);
    window.removeEventListener('pointermove', onPointerMove);
    window.removeEventListener('pointerup', onPointerUp);
    window.removeEventListener('pointercancel', onPointerCancel);
    window.removeEventListener('keydown', onKeyDown, true);
    cancelAnimationFrame(frame);
    ghost?.remove();
    ghost = null;
    document.body.classList.remove('tb-dragging');
  }

  window.addEventListener('pointermove', onPointerMove);
  window.addEventListener('pointerup', onPointerUp);
  window.addEventListener('pointercancel', onPointerCancel);
  window.addEventListener('keydown', onKeyDown, true);
  if (hold) {
    touched.addEventListener('touchmove', onTouchMove as EventListener, { passive: false });
    window.addEventListener('contextmenu', onContextMenu);
  }
}

/** Scroll speed for a pointer at `p` in a container from `lo` to `hi`: negative near `lo`, positive near `hi`. */
function speed(p: number, lo: number, hi: number): number {
  if (p < lo + EDGE) return -Math.ceil(MAX_SPEED * Math.min(1, (lo + EDGE - p) / EDGE));
  if (p > hi - EDGE) return Math.ceil(MAX_SPEED * Math.min(1, (p - (hi - EDGE)) / EDGE));
  return 0;
}

/** The click that follows a drag's pointerup would open what was dragged. */
function swallowClick() {
  const stop = (ev: MouseEvent) => {
    ev.stopPropagation();
    ev.preventDefault();
  };
  window.addEventListener('click', stop, { capture: true, once: true });
  setTimeout(() => window.removeEventListener('click', stop, true), 0);
}
