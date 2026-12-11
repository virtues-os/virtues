/**
 * The block editor for a page: Tiptap on the page's Yjs tree, its schema from
 * the contract (`schema.ts`), its widgets as Svelte node views (`views.ts`).
 *
 * Opening a page writes nothing to it. Every extension here either draws
 * (decorations, carets, node views) or acts on the person's input; none
 * rewrites what it is given. That is why `TrailingNode` is absent: its
 * `appendTransaction` adds a paragraph after a page ending in a table, an
 * image or a skill, once per client that opens it, a write nobody made. A
 * click below the last block adds that paragraph as the person's own edit,
 * and the gap cursor lets typing land after a final table.
 */

import { Editor, Extension, type AnyExtension } from '@tiptap/core';
import Collaboration from '@tiptap/extension-collaboration';
import CollaborationCaret from '@tiptap/extension-collaboration-caret';
import UniqueID from '@tiptap/extension-unique-id';
import { ListKeymap } from '@tiptap/extension-list';
import { Gapcursor, Placeholder } from '@tiptap/extensions';
import type { Node as PmNode, Slice } from '@tiptap/pm/model';
import { Plugin, TextSelection, type EditorState, type NodeSelection } from '@tiptap/pm/state';
import type { EditorView } from '@tiptap/pm/view';
import { yUndoPluginKey, ySyncPluginKey } from '@tiptap/y-tiptap';
import type * as Y from 'yjs';
import type { Awareness } from 'y-protocols/awareness';
import type { AiIntent } from '$lib/ai/inlineComplete';
import { contract, idTypes, newId, type Extras } from './schema';
import { pageExtensions } from './page-bases';
import {
	BlockEdges,
	BlockMoves,
	HeadingBackspace,
	IndentKeys,
	ListBackspace,
	ShortcutBackspace,
	TodoKeys,
	pageInputRules,
} from './commands';
import { TableKeys } from './tables';
import { localUser, renderCaret, renderSelection } from './presence';
import { drawnCaret } from './caret';
import { pageNodeViews } from './views';
import { clipboardText } from './markdown';
import { ProposalsPasted, ProposalsRead, TypingOutsideDeletions } from './suggestions';
import { KeptThroughOthersEdits } from './anchor';
import { DragHandle, type DragHandleOptions } from './drag-handle';
import { dropLine } from './drop-line';
import { scrollerOf } from './outline';
import { assertYKeys, isChangeOrigin } from './ykeys';

// The composer path checks the binding's keys by string; prove they match.
// `PluginKey.key` is ProseMirror's internal name for the string.
assertYKeys({
	sync: (ySyncPluginKey as unknown as { key: string }).key,
	undo: (yUndoPluginKey as unknown as { key: string }).key
});

/** What the editor binds to: a `TreeDocument`, or anything with its document and caret channel. */
export interface EditorBinding {
	ydoc: Y.Doc;
	/** The awareness channel other devices' carets come through; null for no carets. */
	provider: { awareness: Awareness } | null;
}

export interface PageEditorOptions {
	element: HTMLElement;
	doc: EditorBinding;
	editable: boolean;
	/** What assistive technology calls the editor: the page's title. */
	label?: string;
	/** How this device appears in others' carets; `localUser` by default. */
	user?: { name: string; color?: string; tint?: string };
	placeholder: string;
	/** Further extensions: the host's menus, find, uploads, … */
	plugins?: AnyExtension[];
	/** The node views; the page's own by default. */
	extras?: Extras;
	spellcheck?: boolean;
	/** The menu a click on a heading's level mark opens (Flat headings); none by default. */
	headingMenu?: DragHandleOptions['headingMenu'];
}

/**
 * The inline writer, as the editor drives it: ⌘J, `/ai` and Ask AI start it,
 * Escape and typing stop it. The page that mounts the editor supplies it;
 * without one, the editor offers no Ask AI.
 */
export interface TreeAiDriver {
	/** `article`: the page is an article, whose writer's markdown is read as one. */
	start(o: { editor: Editor; intent: AiIntent; instruction: string; pageTitle?: string; article?: boolean }): void;
	abortIn(editor: Editor): void;
	isActive(): boolean;
}

/**
 * Where a click below the last block puts the caret: at the end of the
 * page's last text, followed down through the containers that end the page
 * (a list, a quote, a callout) to the deepest last block. When that is a
 * widget (an image, a skill, a rule) or a table, its text is no end to
 * type at, and a new paragraph goes after it, in the container it ends, or
 * at the top level if that container holds none there. Never a selection of
 * the widget, which the next key would replace.
 */
export function endOfPage(doc: PmNode): { text: number } | { paragraphAt: number } {
	const top = doc.content.size;
	let node = doc;
	let start = 0;
	for (;;) {
		const last = node.lastChild;
		if (!last) return { paragraphAt: top };
		const at = start + node.content.size - last.nodeSize;
		if (last.isTextblock) return { text: at + 1 + last.content.size };
		if (last.isAtom || last.isLeaf || last.type.name === 'table') {
			const paragraph = doc.type.schema.nodes.paragraph;
			const fits = node.canReplaceWith(node.childCount, node.childCount, paragraph);
			return { paragraphAt: fits ? at + last.nodeSize : top };
		}
		node = last;
		start = at + 1;
	}
}

/** Put the caret at the end of the page for a click below its last block; false for a click elsewhere. */
function clickedBelowEnd(view: EditorView, event: MouseEvent): boolean {
	if (!view.editable || event.button !== 0) return false;
	const last = view.dom.lastElementChild;
	if (!last || event.clientY <= last.getBoundingClientRect().bottom) return false;
	const end = endOfPage(view.state.doc);
	const tr = view.state.tr;
	if ('text' in end) {
		tr.setSelection(TextSelection.create(tr.doc, end.text));
	} else {
		tr.insert(end.paragraphAt, view.state.schema.nodes.paragraph.create());
		tr.setSelection(TextSelection.create(tr.doc, end.paragraphAt + 1));
	}
	view.dispatch(tr.scrollIntoView());
	view.focus();
	event.preventDefault();
	return true;
}

/**
 * A click below the last block puts the caret at the end of the page
 * (`endOfPage`): in its last text, else in a new paragraph after the widget
 * or table that ends it. The paragraph is the person's own edit, so it is
 * theirs to undo. Below the editor's own box too, in the blank page under
 * it (the scroller's padding, the rest of a short page): a click on the
 * layout around the editor, never on a control or the scrollbar.
 */
const ClickBelowEnd = Extension.create({
	name: 'clickBelowEnd',
	addProseMirrorPlugins() {
		return [
			new Plugin({
				props: {
					handleDOMEvents: {
						mousedown: clickedBelowEnd,
					},
				},
				view(view) {
					const scroller = scrollerOf(view.dom);
					const down = (event: MouseEvent) => {
						const target = event.target;
						if (event.defaultPrevented || !(target instanceof Element)) return;
						if (view.dom.contains(target) || !target.contains(view.dom)) return;
						// The scroller's own scrollbar, past its content's width.
						if (target === scroller && event.offsetX >= scroller.clientWidth) return;
						clickedBelowEnd(view, event);
					};
					scroller.addEventListener('mousedown', down);
					return { destroy: () => scroller.removeEventListener('mousedown', down) };
				},
			}),
		];
	},
});

/**
 * The editor's own attributes. Tiptap names it a `textbox`; a page is many
 * lines, called by its title, and read only when it cannot be edited, which
 * assistive technology says only when told.
 */
export function editorAttributes(o: { spellcheck: boolean; editable: boolean; label?: string }): Record<string, string> {
	return {
		class: 'doc-prose prose',
		spellcheck: String(o.spellcheck),
		'aria-multiline': 'true',
		'aria-label': o.label || 'Page',
		...(o.editable ? {} : { 'aria-readonly': 'true' }),
	};
}

/**
 * Make an editor editable or read only and its spelling checked or not, and
 * name it, its attributes following.
 */
export function setPageEditorState(editor: Editor, o: { editable: boolean; spellcheck: boolean; label?: string }): void {
	editor.setOptions({ editorProps: { ...editor.options.editorProps, attributes: editorAttributes(o) } });
	if (editor.isEditable !== o.editable) editor.setEditable(o.editable);
}

/**
 * Where a selection is, for the inline writer: in one code block, in text,
 * or across the edge of a code block. A code block holds no marks, so a
 * rewrite there replaces the selection; across the edge it would replace
 * prose with nothing to accept or reject, so the writer is not offered.
 */
export function codeAt(state: EditorState): 'code' | 'text' | 'across' {
	const { $from, $to } = state.selection;
	const from = !!$from.parent.type.spec.code;
	const to = !!$to.parent.type.spec.code;
	if (from && to && $from.sameParent($to)) return 'code';
	return from || to ? 'across' : 'text';
}

/**
 * The platform's own undo: shake to undo, three fingers, the iPad's undo
 * key, Edit > Undo. They reach the page as `historyUndo` and `historyRedo`
 * input, not as ⌘Z; left alone, the browser would undo the DOM under
 * ProseMirror. They go to the editor's own undo.
 */
const PlatformUndo = Extension.create({
	name: 'platformUndo',
	addProseMirrorPlugins() {
		const editor = this.editor;
		return [
			new Plugin({
				props: {
					handleDOMEvents: {
						beforeinput(_view, event) {
							const type = (event as InputEvent).inputType;
							if (type !== 'historyUndo' && type !== 'historyRedo') return false;
							event.preventDefault();
							if (type === 'historyRedo') editor.commands.redo();
							else editor.commands.undo();
							return true;
						},
					},
				},
			}),
		];
	},
});

/** The page editor a drag started in, while it lasts. */
let dragSource: EditorView | null = null;

/**
 * What a drag from `source` carries, as a range of it to take out once it
 * lands elsewhere: the node dragged, or the selection dragged; null when
 * the page has changed so that it no longer holds it there.
 */
function draggedRange(source: EditorView): { from: number; to: number } | null {
	const dragging = source.dragging as { slice: Slice; move: boolean; node?: NodeSelection } | null;
	if (!dragging?.move) return null;
	if (dragging.node) {
		const { from, to, node } = dragging.node;
		return source.state.doc.nodeAt(from)?.eq(node) ? { from, to } : null;
	}
	const sel = source.state.selection;
	return !sel.empty && sel.content().eq(dragging.slice) ? { from: sel.from, to: sel.to } : null;
}

/**
 * A drag from one page's editor dropped on another's (two pages side by
 * side) moves what was dragged: ProseMirror puts it in the page it lands
 * on, and this takes it out of the page it came from, once, and only it,
 * as the person's own edit there. A drag with the copy modifier, or a drop
 * that put nothing in, takes nothing out. Tiptap's own version, which
 * deleted the other page's selection once per paste rule, is patched out
 * (`patches/@tiptap__core@3.32.0.patch`).
 */
const DragBetweenPages = Extension.create({
	name: 'dragBetweenPages',
	addProseMirrorPlugins() {
		return [
			new Plugin({
				props: {
					handleDOMEvents: {
						dragstart(view) {
							dragSource = view;
							return false;
						},
						dragend(view) {
							if (dragSource === view) dragSource = null;
							return false;
						},
						drop(view) {
							const source = dragSource;
							if (!source || source === view || source.isDestroyed || !source.editable) return false;
							const range = draggedRange(source);
							if (!range) return false;
							const before = view.state.doc;
							// After ProseMirror's own drop has put it in this page.
							queueMicrotask(() => {
								if (view.isDestroyed || source.isDestroyed || view.state.doc === before) return;
								const now = draggedRange(source);
								if (!now || now.from !== range.from || now.to !== range.to) return;
								source.dispatch(source.state.tr.delete(range.from, range.to).setMeta('uiEvent', 'drop'));
							});
							return false;
						},
					},
				},
			}),
		];
	},
});

/**
 * The Yjs binding writes the editor's document into the shared one from its
 * plugin view, which ProseMirror calls on every transaction. A caret move
 * leaves the document as it was, so the walk over the whole page and the Yjs
 * transaction it opened found nothing to write. This wrapper calls it only
 * when the document is a new one.
 */
export function syncOnDocChange(plugin: Plugin): Plugin {
	const make = plugin.spec.view;
	if (!make) return plugin;
	(plugin.spec as { view: typeof make }).view = (view) => {
		const inner = make(view);
		return {
			update: (v: EditorView, prev: EditorState) => {
				if (v.state.doc !== prev.doc) inner.update?.(v, prev);
			},
			destroy: () => inner.destroy?.(),
		};
	};
	return plugin;
}

const SyncOnDocChange = Collaboration.extend({
	addProseMirrorPlugins() {
		return (this.parent?.() ?? []).map((p) => (p.spec.key === ySyncPluginKey ? syncOnDocChange(p) : p));
	},
});

/**
 * The awareness the caret plugin reads, without the `change` events that only
 * moved this device's own cursor. y-tiptap redraws the other devices' carets
 * on every `change`, with a second dispatch on the next tick (`setMeta` in its
 * cursor plugin). This device's caret is not among the ones it draws, so a
 * change that touched only it redrew nothing, and every arrow press and
 * keystroke paid for a second full dispatch through every plugin view.
 * Changes from other devices, and every `update` event, pass through.
 */
export function othersOnly(awareness: Awareness): Awareness {
	type Listener = (changes: { added: number[]; updated: number[]; removed: number[] }, origin: unknown) => void;
	const wrapped = new Map<Listener, Listener>();
	return new Proxy(awareness, {
		get(target, prop) {
			if (prop === 'on') {
				return (name: string, fn: Listener) => {
					if (name !== 'change') return target.on(name, fn);
					const quiet: Listener = (changes, origin) => {
						const own = target.clientID;
						const onlyOwn =
							changes.added.length === 0 &&
							changes.removed.length === 0 &&
							changes.updated.every((id) => id === own);
						if (!onlyOwn) fn(changes, origin);
					};
					wrapped.set(fn, quiet);
					target.on('change', quiet);
				};
			}
			if (prop === 'off') {
				return (name: string, fn: Listener) => {
					const quiet = name === 'change' ? wrapped.get(fn) : undefined;
					if (quiet) wrapped.delete(fn);
					target.off(name, quiet ?? fn);
				};
			}
			const value = Reflect.get(target, prop, target);
			return typeof value === 'function' ? value.bind(target) : value;
		},
	});
}

/**
 * The provider with `othersOnly` in place of its awareness. Everything else
 * is the provider itself: UniqueID reads the caret extension's provider and
 * waits for its `synced` event.
 */
function withQuietAwareness<P extends { awareness: Awareness }>(provider: P): P {
	const awareness = othersOnly(provider.awareness);
	return new Proxy(provider, {
		get(target, prop) {
			if (prop === 'awareness') return awareness;
			const value = Reflect.get(target, prop, target);
			return typeof value === 'function' ? value.bind(target) : value;
		},
	});
}

export function createPageEditor(o: PageEditorOptions): Editor {
	const user = o.user ?? localUser(o.doc.ydoc.clientID);
	const extensions: AnyExtension[] = [
		...pageExtensions(o.extras ?? pageNodeViews()),
		UniqueID.configure({
			attributeName: contract.id.attr,
			types: idTypes,
			generateID: () => newId(),
			// Ids arrive with remote changes; assigning them again would fight.
			filterTransaction: (tr) => !isChangeOrigin(tr),
		}),
		// Its y-undo is the undo: one history of the person's own edits.
		SyncOnDocChange.configure({ document: o.doc.ydoc, field: contract.fragment }),
		KeptThroughOthersEdits,
		...(o.doc.provider
			? [
					CollaborationCaret.configure({
						provider: withQuietAwareness(o.doc.provider),
						user,
						render: renderCaret,
						selectionRender: renderSelection,
					}),
				]
			: []),
		dropLine(),
		DragHandle.configure({
			dragStarted: (view) => (dragSource = view),
			dragEnded: (view) => {
				if (dragSource === view) dragSource = null;
			},
			headingMenu: o.headingMenu ?? null,
		}),
		Gapcursor,
		drawnCaret(),
		ListKeymap,
		Placeholder.configure({ placeholder: o.placeholder }),
		pageInputRules,
		ShortcutBackspace,
		HeadingBackspace,
		ListBackspace,
		IndentKeys,
		BlockEdges,
		BlockMoves,
		TodoKeys,
		TableKeys,
		ClickBelowEnd,
		PlatformUndo,
		DragBetweenPages,
		ProposalsPasted,
		ProposalsRead,
		TypingOutsideDeletions,
		...(o.plugins ?? []),
	];
	return new Editor({
		element: o.element,
		editable: o.editable,
		extensions,
		editorProps: {
			attributes: editorAttributes({ spellcheck: o.spellcheck ?? true, editable: o.editable, label: o.label }),
			// Text copied out goes where markdown is read (the chat composer,
			// a markdown page): its links, headings and lists as markdown.
			clipboardTextSerializer: clipboardText,
			// The caret keeps a few lines of the page around it as typing,
			// arrows and Enter move it past the scroller's edge, rather than
			// riding the edge, ProseMirror's 5px.
			scrollThreshold: CARET_ROOM,
			scrollMargin: CARET_ROOM,
		},
	});
}

/** The room, in pixels, the caret keeps from the scroller's edge: three lines of text. */
const CARET_ROOM = 80;
