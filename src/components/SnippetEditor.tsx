import { useState, type KeyboardEvent, type ReactNode } from "react";
import { EditorContent, useEditor, useEditorState, type Editor, type JSONContent } from "@tiptap/react";
import { StarterKit } from "@tiptap/starter-kit";

/** Longest expansion, in visible characters (the backend's limit). */
const MAX_LEN = 4000;

/**
 * Only what Utter can paste: paragraph, line break, bold, italic, both lists, link, plus undo/redo.
 * Everything else StarterKit ships is off, so pasted headings, code, strike, underline and the like
 * come in as plain text and never reach the backend (which would refuse them).
 */
const EXTENSIONS = [
  StarterKit.configure({
    blockquote: false,
    code: false,
    codeBlock: false,
    dropcursor: false,
    gapcursor: false,
    heading: false,
    horizontalRule: false,
    listKeymap: false,
    strike: false,
    trailingNode: false,
    underline: false,
    // A typed or pasted bare "example.com" becomes https://, the same as the backend does.
    link: { openOnClick: false, autolink: true, defaultProtocol: "https" },
  }),
];

const EDITOR_PROPS = {
  attributes: {
    class: "snippet-editor-text",
    "aria-label": "Expansion",
    "aria-multiline": "true",
    "data-testid": "snippet-editor",
  },
};

/** Characters of the text itself, counted like the backend: a line break is one, list markers and link URLs none. */
function visibleLength(editor: Editor): number {
  const { doc } = editor.state;
  return Array.from(doc.textBetween(0, doc.content.size, "", "\n")).length;
}

/** The small link form: the range it applies to and what's typed so far. */
interface LinkForm {
  from: number;
  to: number;
  /** The range's text when the form opened. */
  original: string;
  text: string;
  url: string;
  /** The range already has a link, so Remove has something to remove. */
  linked: boolean;
}

interface Props {
  /** TipTap JSON to start from; null for an empty editor. */
  initial: unknown | null;
  onChange(doc: unknown, isEmpty: boolean): void;
}

/** The Expansion field: a rich-text editor limited to the formatting Utter supports. */
export function SnippetEditor({ initial, onChange }: Props) {
  const [linkForm, setLinkForm] = useState<LinkForm | null>(null);

  const editor = useEditor({
    extensions: EXTENSIONS,
    content: initial as JSONContent | null,
    editorProps: EDITOR_PROPS,
    onUpdate: ({ editor }) => {
      // The form's range may no longer point at the same text.
      setLinkForm(null);
      onChange(editor.getJSON(), editor.isEmpty);
    },
  });

  const active = useEditorState({
    editor,
    selector: ({ editor }) => ({
      bold: editor.isActive("bold"),
      italic: editor.isActive("italic"),
      bulletList: editor.isActive("bulletList"),
      orderedList: editor.isActive("orderedList"),
      link: editor.isActive("link"),
      length: visibleLength(editor),
    }),
  });

  /** Opens the link form for the selection, or for the whole link under the cursor. */
  function openLink() {
    editor.commands.extendMarkRange("link");
    const { from, to } = editor.state.selection;
    const text = editor.state.doc.textBetween(from, to, " ");
    const href: unknown = editor.getAttributes("link").href;
    setLinkForm({
      from,
      to,
      original: text,
      text,
      url: typeof href === "string" ? href : "",
      linked: typeof href === "string",
    });
  }

  function closeLink() {
    setLinkForm(null);
    editor.commands.focus();
  }

  function applyLink() {
    if (!linkForm) return;
    const href = linkForm.url.trim();
    if (!href) return;
    const range = { from: linkForm.from, to: linkForm.to };
    // setMark rather than setLink: setLink silently ignores URLs TipTap doesn't like. The backend
    // checks links when the snippet is saved and says what's wrong.
    if (range.from !== range.to && linkForm.text === linkForm.original) {
      // Same text: keep its bold/italic and just link it.
      editor.chain().focus().setTextSelection(range).setMark("link", { href }).setMeta("preventAutolink", true).run();
    } else {
      const text = linkForm.text.trim() ? linkForm.text : href;
      editor
        .chain()
        .focus()
        .insertContentAt(range, { type: "text", text, marks: [{ type: "link", attrs: { href } }] })
        .setMeta("preventAutolink", true)
        .run();
    }
    setLinkForm(null);
  }

  function removeLink() {
    if (!linkForm) return;
    editor.chain().focus().setTextSelection({ from: linkForm.from, to: linkForm.to }).unsetLink().run();
    setLinkForm(null);
  }

  function onEditorKeyDown(e: KeyboardEvent<HTMLDivElement>) {
    if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === "k") {
      e.preventDefault();
      openLink();
    }
  }

  function onLinkKeyDown(e: KeyboardEvent<HTMLInputElement>) {
    if (e.key === "Enter") {
      // Not the dialog's form: Enter here would save the whole snippet.
      e.preventDefault();
      applyLink();
    } else if (e.key === "Escape") {
      // Close this form, not the dialog.
      e.preventDefault();
      closeLink();
    }
  }

  const over = active.length > MAX_LEN;

  return (
    <>
      <div className="snippet-editor">
        <div className="snippet-toolbar" role="toolbar" aria-label="Formatting">
          <ToolButton
            label="Bold"
            title="Bold (Ctrl+B)"
            active={active.bold}
            onClick={() => editor.chain().focus().toggleBold().run()}
          >
            <path d="M7 4.5h5.5a3.75 3.75 0 0 1 0 7.5H7zM7 12h6.5a3.75 3.75 0 0 1 0 7.5H7z" />
          </ToolButton>
          <ToolButton
            label="Italic"
            title="Italic (Ctrl+I)"
            active={active.italic}
            onClick={() => editor.chain().focus().toggleItalic().run()}
          >
            <path d="M10 4.5h8M6 19.5h8M14 4.5l-4 15" />
          </ToolButton>
          <ToolButton
            label="Bulleted list"
            title="Bulleted list"
            active={active.bulletList}
            onClick={() => editor.chain().focus().toggleBulletList().run()}
          >
            <path d="M9.5 6H20M9.5 12H20M9.5 18H20" />
            <circle cx="4.5" cy="6" r="1" />
            <circle cx="4.5" cy="12" r="1" />
            <circle cx="4.5" cy="18" r="1" />
          </ToolButton>
          <ToolButton
            label="Numbered list"
            title="Numbered list"
            active={active.orderedList}
            onClick={() => editor.chain().focus().toggleOrderedList().run()}
          >
            <path d="M10.5 6H20M10.5 12H20M10.5 18H20M3.5 4.5 5 3.5v5M3.5 13.8c.3-.6.8-.9 1.4-.9.8 0 1.3.5 1.3 1.2 0 1.2-2.7 1.9-2.7 3.9h2.8" />
          </ToolButton>
          <ToolButton
            label="Link"
            title="Link (Ctrl+K)"
            active={active.link}
            onClick={() => (linkForm ? closeLink() : openLink())}
          >
            <path d="M10 14a3.5 3.5 0 0 0 5 0l3.5-3.5a3.5 3.5 0 0 0-5-5l-1 1M14 10a3.5 3.5 0 0 0-5 0l-3.5 3.5a3.5 3.5 0 0 0 5 5l1-1" />
          </ToolButton>
        </div>

        {linkForm && (
          <div className="snippet-link" role="group" aria-label="Link">
            <label htmlFor="snippet-link-text">Text</label>
            <input
              id="snippet-link-text"
              value={linkForm.text}
              onChange={(e) => {
                const text = e.target.value;
                setLinkForm((f) => f && { ...f, text });
              }}
              onKeyDown={onLinkKeyDown}
              autoComplete="off"
            />
            <label htmlFor="snippet-link-url">URL</label>
            <input
              id="snippet-link-url"
              value={linkForm.url}
              onChange={(e) => {
                const url = e.target.value;
                setLinkForm((f) => f && { ...f, url });
              }}
              onKeyDown={onLinkKeyDown}
              placeholder="example.com"
              autoFocus
              autoComplete="off"
              spellCheck={false}
            />
            <div className="snippet-link-actions">
              <button type="button" className="btn-honey" onClick={applyLink} disabled={!linkForm.url.trim()}>
                Apply
              </button>
              <button type="button" className="btn-quiet" onClick={removeLink} disabled={!linkForm.linked}>
                Remove
              </button>
            </div>
          </div>
        )}

        <EditorContent editor={editor} onKeyDown={onEditorKeyDown} />
      </div>
      <p className={over ? "snippet-count snippet-count-over" : "snippet-count"}>
        {active.length.toLocaleString("en-US")} / 4,000
      </p>
    </>
  );
}

interface ToolButtonProps {
  label: string;
  title: string;
  active: boolean;
  onClick(): void;
  children: ReactNode;
}

function ToolButton({ label, title, active, onClick, children }: ToolButtonProps) {
  return (
    <button
      type="button"
      className="icon-btn"
      aria-label={label}
      aria-pressed={active}
      title={title}
      // Keep the editor's focus and selection: the button acts on what's selected.
      onMouseDown={(e) => e.preventDefault()}
      onClick={onClick}
    >
      <svg viewBox="0 0 24 24" aria-hidden="true">
        {children}
      </svg>
    </button>
  );
}
