/**
 * Focus rings are for people moving with the keyboard. A pointer press rings
 * nothing, so a clicked sidebar chevron or toolbar button doesn't flash a bar;
 * the next key press brings the rings back.
 *
 * Browsers already do this through :focus-visible, but Safari keeps a ring on a
 * control that was focused with the keyboard earlier. A modality class on
 * <html> makes the rule the same everywhere.
 */
export function watchPointerModality() {
  const root = document.documentElement;
  const pointer = () => root.classList.add('tb-pointer');
  const keys = () => root.classList.remove('tb-pointer');
  document.addEventListener('pointerdown', pointer, true);
  // Any key, not just Tab: a keyboard visitor sees the ring on the very next key, even
  // when it activates the control already focused by a click.
  document.addEventListener('keydown', keys, true);
  return () => {
    document.removeEventListener('pointerdown', pointer, true);
    document.removeEventListener('keydown', keys, true);
  };
}
