import { describe, expect, it } from 'vitest';
import { clickAction, type CellClick } from './clickEdit.ts';

const A = { v: 2, col: 1 };
const B = { v: 3, col: 1 };
const click = (over: Partial<CellClick> = {}): CellClick => ({
  down: A, up: A, editing: null, type: 'text', pointerType: 'mouse', wasFocus: false, shift: false, mod: false, detail: 1, onControl: false, ...over,
});

describe('clickAction', () => {
  it('edits on one mouse or pen click, even when the cell was not selected', () => {
    expect(clickAction(click())).toBe('edit');
    expect(clickAction(click({ pointerType: 'pen' }))).toBe('edit');
    expect(clickAction(click({ wasFocus: true }))).toBe('edit');
    expect(clickAction(click({ type: 'date' }))).toBe('edit');
    expect(clickAction(click({ type: 'link' }))).toBe('edit');
  });

  it('toggles a checkbox once', () => {
    expect(clickAction(click({ type: 'checkbox' }))).toBe('toggle');
    expect(clickAction(click({ type: 'checkbox', detail: 2 }))).toBe('none');
  });

  it('leaves drags, shift-clicks and modifier clicks to selection', () => {
    expect(clickAction(click({ up: B }))).toBe('none');
    expect(clickAction(click({ down: null }))).toBe('none');
    expect(clickAction(click({ up: null }))).toBe('none');
    expect(clickAction(click({ shift: true }))).toBe('none');
    expect(clickAction(click({ mod: true }))).toBe('none');
    expect(clickAction(click({ shift: true, type: 'checkbox' }))).toBe('none');
  });

  it("doesn't reset the cell being edited, but a click elsewhere edits that cell", () => {
    expect(clickAction(click({ editing: A }))).toBe('none');
    expect(clickAction(click({ editing: B }))).toBe('edit');
  });

  it('lets links and buttons in a cell do their own thing', () => {
    expect(clickAction(click({ onControl: true }))).toBe('none');
  });

  it('ignores the later clicks of a double-click', () => {
    expect(clickAction(click({ detail: 2 }))).toBe('none');
  });

  it('keeps tap to select, tap again to edit on touch', () => {
    expect(clickAction(click({ pointerType: 'touch' }))).toBe('none');
    expect(clickAction(click({ pointerType: 'touch', wasFocus: true }))).toBe('edit');
    expect(clickAction(click({ pointerType: 'touch', wasFocus: true, detail: 2 }))).toBe('edit');
    expect(clickAction(click({ pointerType: 'touch', wasFocus: true, type: 'checkbox' }))).toBe('toggle');
  });
});
