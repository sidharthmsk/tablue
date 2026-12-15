import { TaskItem, TaskList } from '@tiptap/extension-list';
import { Markdown } from '@tiptap/markdown';
import { EditorContent, useEditor } from '@tiptap/react';
import StarterKit from '@tiptap/starter-kit';
import { useEffect, useRef, useState } from 'react';
import { parseValue } from '../../../shared/paste.ts';
import type { CellValue, Field } from '../../../shared/types.ts';
import type { CellContext } from '../format.ts';

interface Props {
  id?: string;
  field: Field;
  value: CellValue;
  ctx: CellContext;
  onCommit: (value: CellValue) => void;
}

/** The blank lines an empty first or last block leaves around the Markdown. */
function tidy(markdown: string): string {
  return markdown.replace(/^\n+/, '').trimEnd();
}

/**
 * A long text field edited as Markdown: headings, lists, to-dos, quotes, code
 * and links. Saves on blur or ⌘/Ctrl+Enter; Esc puts the saved value back.
 */
export default function MarkdownInput({ id, field, value, ctx, onCommit }: Props) {
  const saved = typeof value === 'string' ? value : '';
  const dirty = useRef(false);
  const latest = useRef({ saved, field, ctx, onCommit });
  latest.current = { saved, field, ctx, onCommit };

  const [extensions] = useState(() => [
    StarterKit.configure({ heading: { levels: [1, 2, 3] }, link: { openOnClick: false } }),
    TaskList,
    TaskItem.configure({ nested: true }),
    Markdown,
  ]);

  const editor = useEditor({
    extensions,
    content: saved,
    contentType: 'markdown',
    immediatelyRender: true,
    editorProps: {
      attributes: { ...(id ? { id } : {}), class: 'tb-input tb-markdown', role: 'textbox', 'aria-multiline': 'true', 'aria-label': field.name },
      handleKeyDown: (_view, e) => {
        if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
          commit();
          return true;
        }
        return false;
      },
    },
    onUpdate: () => {
      dirty.current = true;
    },
    onBlur: () => commit(),
  });

  function commit() {
    if (!editor || !dirty.current) return;
    const { field, ctx, onCommit } = latest.current;
    const parsed = parseValue(field, tidy(editor.getMarkdown()), { users: ctx.users });
    if (!parsed.ok) return;
    dirty.current = false;
    onCommit(parsed.value);
  }

  // A live update shows unless the person is typing in this field.
  useEffect(() => {
    if (!editor || editor.isFocused || dirty.current) return;
    if (tidy(editor.getMarkdown()) !== saved) editor.commands.setContent(saved, { contentType: 'markdown', emitUpdate: false });
  }, [editor, saved]);

  return (
    <div
      className="tb-markdown-wrap"
      onKeyDown={(e) => {
        if (e.key !== 'Escape' || !editor) return;
        // Esc leaves the field, not the record sheet.
        e.preventDefault();
        e.stopPropagation();
        dirty.current = false;
        editor.commands.setContent(latest.current.saved, { contentType: 'markdown', emitUpdate: false });
        editor.commands.blur();
      }}
    >
      <EditorContent editor={editor} />
    </div>
  );
}
