import React, { useEffect, useRef } from 'react';
import { Compartment, EditorState, Extension } from '@codemirror/state';
import {
  EditorView,
  drawSelection,
  highlightActiveLine,
  highlightActiveLineGutter,
  keymap,
  lineNumbers,
} from '@codemirror/view';
import { defaultKeymap, history, historyKeymap, indentWithTab } from '@codemirror/commands';
import {
  HighlightStyle,
  StreamLanguage,
  bracketMatching,
  indentOnInput,
  syntaxHighlighting,
} from '@codemirror/language';
import { highlightSelectionMatches, search, searchKeymap } from '@codemirror/search';
import { markdown } from '@codemirror/lang-markdown';
import { json } from '@codemirror/lang-json';
import { yaml } from '@codemirror/lang-yaml';
import { tags } from '@lezer/highlight';

export interface ConfigCodeEditorProps {
  value: string;
  format: string;
  filePath: string;
  readOnly?: boolean;
  wordWrap?: boolean;
  fontSize?: number;
  lineHeight?: number;
  onChange: (value: string) => void;
  onSave?: () => void;
}

/** Lightweight key=value / section / comment highlighter for .env, .toml, .ini, .sh configs. */
const kvConfigLanguage = StreamLanguage.define({
  token(stream) {
    if (stream.sol() && stream.eatSpace()) return null;
    if (stream.match(/^#.*/)) return 'comment';
    if (stream.sol() && stream.match(/^\[[^\]]+\]/)) return 'heading';
    if (stream.match(/^[A-Za-z_][A-Za-z0-9_.-]*(?=\s*=)/)) return 'propertyName';
    if (stream.eat('=')) return 'operator';
    if (stream.match(/^"(?:[^"\\]|\\.)*"/)) return 'string';
    if (stream.match(/^'(?:[^'\\]|\\.)*'/)) return 'string';
    if (stream.match(/^(?:true|false|yes|no|on|off)\b/i)) return 'bool';
    if (stream.match(/^-?\d+(?:\.\d+)?\b/)) return 'number';
    stream.next();
    return null;
  },
});

function resolveLanguageExtension(format: string, filePath: string): Extension {
  const fmt = (format || 'auto').toLowerCase();
  const lowerPath = (filePath || '').toLowerCase();

  if (fmt === 'markdown' || (fmt === 'auto' && /\.(md|markdown|mdx)$/.test(lowerPath))) {
    return markdown();
  }
  if (fmt === 'json' || (fmt === 'auto' && /\.(json|jsonc)$/.test(lowerPath))) {
    return json();
  }
  if (fmt === 'yaml' || (fmt === 'auto' && /\.(ya?ml)$/.test(lowerPath))) {
    return yaml();
  }
  if (
    fmt === 'dotenv' ||
    fmt === 'toml' ||
    fmt === 'shell' ||
    (fmt === 'auto' &&
      (/(?:^|\/)\.env(?:\.[^/]*)?$/.test(lowerPath) ||
        /\.(toml|ini|conf|cfg|service|env|sh|bash|zsh)$/.test(lowerPath)))
  ) {
    return kvConfigLanguage;
  }
  return [];
}

const veronHighlightStyle = HighlightStyle.define([
  { tag: [tags.heading, tags.strong], color: 'var(--veron-accent)', fontWeight: '600' },
  { tag: tags.emphasis, fontStyle: 'italic', color: 'var(--veron-text)' },
  { tag: [tags.comment, tags.meta], color: 'var(--veron-text-faint)', fontStyle: 'italic' },
  { tag: [tags.propertyName, tags.attributeName, tags.keyword], color: 'var(--veron-accent)' },
  { tag: [tags.string, tags.special(tags.string)], color: 'var(--veron-success)' },
  { tag: [tags.number, tags.bool, tags.atom], color: 'var(--veron-warning)' },
  { tag: [tags.operator, tags.punctuation], color: 'var(--veron-text-muted)' },
  { tag: [tags.link, tags.url], color: 'var(--veron-accent)', textDecoration: 'underline' },
  { tag: tags.invalid, color: 'var(--veron-danger)' },
]);

function buildVeronEditorTheme(fontSize: number, lineHeight: number): Extension {
  return EditorView.theme({
    '&': {
      height: '100%',
      backgroundColor: 'var(--veron-card)',
      color: 'var(--veron-text)',
      fontSize: `${fontSize}px`,
      fontFamily: 'var(--font-mono)',
    },
    '.cm-scroller': {
      overflow: 'auto',
      lineHeight: String(lineHeight),
      fontFamily: 'var(--font-mono)',
    },
    '.cm-content': {
      padding: '14px 16px',
      caretColor: 'var(--veron-accent)',
    },
    '.cm-cursor, .cm-dropCursor': {
      borderLeftColor: 'var(--veron-accent)',
      borderLeftWidth: '2px',
    },
    '&.cm-focused .cm-selectionBackground, .cm-selectionBackground, ::selection': {
      backgroundColor: 'var(--veron-accent-dim)',
    },
    '.cm-activeLine': {
      backgroundColor: 'var(--veron-hover)',
    },
    '.cm-gutters': {
      backgroundColor: 'var(--veron-sidebar)',
      color: 'var(--veron-text-faint)',
      borderRight: '1px solid var(--veron-border-subtle)',
      paddingRight: '4px',
      userSelect: 'none',
    },
    '.cm-activeLineGutter': {
      backgroundColor: 'var(--veron-hover)',
      color: 'var(--veron-text-muted)',
    },
    '.cm-panels': {
      backgroundColor: 'var(--veron-card-header)',
      color: 'var(--veron-text)',
      borderTop: '1px solid var(--veron-border)',
    },
    '.cm-searchMatch': {
      backgroundColor: 'var(--veron-accent-dim)',
      borderRadius: '3px',
    },
    '.cm-textfield': {
      backgroundColor: 'var(--veron-control)',
      color: 'var(--veron-text)',
      border: '1px solid var(--veron-border)',
      borderRadius: '8px',
      padding: '3px 8px',
    },
    '.cm-button': {
      backgroundImage: 'none',
      backgroundColor: 'var(--veron-control)',
      color: 'var(--veron-text)',
      border: '1px solid var(--veron-border)',
      borderRadius: '8px',
      padding: '3px 8px',
      cursor: 'pointer',
    },
  });
}

export const ConfigCodeEditor: React.FC<ConfigCodeEditorProps> = ({
  value,
  format,
  filePath,
  readOnly = false,
  wordWrap = true,
  fontSize = 13,
  lineHeight = 1.55,
  onChange,
  onSave,
}) => {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const viewRef = useRef<EditorView | null>(null);
  const onChangeRef = useRef(onChange);
  const onSaveRef = useRef(onSave);
  onChangeRef.current = onChange;
  onSaveRef.current = onSave;

  const langCompartmentRef = useRef(new Compartment());
  const readOnlyCompartmentRef = useRef(new Compartment());
  const wrapCompartmentRef = useRef(new Compartment());
  const themeCompartmentRef = useRef(new Compartment());

  useEffect(() => {
    const parent = containerRef.current;
    if (!parent) return;

    const saveKeymap = keymap.of([
      {
        key: 'Mod-s',
        run: () => {
          onSaveRef.current?.();
          return true;
        },
      },
    ]);

    const state = EditorState.create({
      doc: value,
      extensions: [
        lineNumbers(),
        highlightActiveLineGutter(),
        highlightActiveLine(),
        history(),
        drawSelection(),
        indentOnInput(),
        bracketMatching(),
        highlightSelectionMatches(),
        search({ top: true }),
        syntaxHighlighting(veronHighlightStyle),
        saveKeymap,
        keymap.of([...defaultKeymap, ...historyKeymap, ...searchKeymap, indentWithTab]),
        langCompartmentRef.current.of(resolveLanguageExtension(format, filePath)),
        readOnlyCompartmentRef.current.of(EditorState.readOnly.of(readOnly)),
        wrapCompartmentRef.current.of(wordWrap ? EditorView.lineWrapping : []),
        themeCompartmentRef.current.of(buildVeronEditorTheme(fontSize, lineHeight)),
        EditorView.updateListener.of((update) => {
          if (update.docChanged) {
            onChangeRef.current(update.state.doc.toString());
          }
        }),
      ],
    });

    const view = new EditorView({ state, parent });
    viewRef.current = view;

    return () => {
      view.destroy();
      viewRef.current = null;
    };
    // Mount once; updates are dispatched incrementally via effects below.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    const view = viewRef.current;
    if (!view) return;
    const current = view.state.doc.toString();
    if (current !== value) {
      view.dispatch({
        changes: { from: 0, to: current.length, insert: value },
      });
    }
  }, [value]);

  useEffect(() => {
    const view = viewRef.current;
    if (!view) return;
    view.dispatch({
      effects: langCompartmentRef.current.reconfigure(resolveLanguageExtension(format, filePath)),
    });
  }, [format, filePath]);

  useEffect(() => {
    const view = viewRef.current;
    if (!view) return;
    view.dispatch({
      effects: readOnlyCompartmentRef.current.reconfigure(EditorState.readOnly.of(readOnly)),
    });
  }, [readOnly]);

  useEffect(() => {
    const view = viewRef.current;
    if (!view) return;
    view.dispatch({
      effects: wrapCompartmentRef.current.reconfigure(wordWrap ? EditorView.lineWrapping : []),
    });
  }, [wordWrap]);

  useEffect(() => {
    const view = viewRef.current;
    if (!view) return;
    view.dispatch({
      effects: themeCompartmentRef.current.reconfigure(
        buildVeronEditorTheme(fontSize, lineHeight)
      ),
    });
  }, [fontSize, lineHeight]);

  return <div ref={containerRef} className="w-full h-full min-h-0 overflow-hidden" />;
};
