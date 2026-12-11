// @vitest-environment happy-dom
/**
 * Link decorations: after any edit, the incrementally kept set equals one
 * built from scratch over the whole page.
 */

import { afterEach, describe, expect, it, vi } from 'vitest';

vi.hoisted(() => {
	(globalThis as Record<string, unknown>).$state = <T>(v: T) => v;
});

vi.mock('$lib/components/pages/nodes/MentionNode.svelte', () => ({ default: () => {} }));
vi.mock('$lib/components/pages/nodes/MediaNode.svelte', () => ({ default: () => {} }));
vi.mock('$lib/components/pages/nodes/SkillNode.svelte', () => ({ default: () => {} }));
vi.mock('$lib/components/pages/nodes/CalloutNode.svelte', () => ({ default: () => {} }));
vi.mock('$lib/components/pages/nodes/CodeBlockNode.svelte', () => ({ default: () => {} }));
vi.mock('$lib/components/pages/nodes/FootnoteNode.svelte', () => ({ default: () => {} }));
vi.mock('$lib/components/pages/nodes/FigureNode.svelte', () => ({ default: () => {} }));
vi.mock('svelte-sonner', () => ({ toast: { error: vi.fn(), info: vi.fn() } }));
vi.mock('$lib/stores/window-shell.svelte', () => ({ windowShellStore: {} }));
vi.mock('$lib/stores/contextMenu.svelte', () => ({ contextMenu: { show: vi.fn() } }));
vi.mock('$lib/stores/linkEditor.svelte', () => ({ linkEditor: {} }));
vi.mock('$lib/utils/openMenuItems', () => ({ openMenuItems: () => [] }));
vi.mock('$lib/utils/webLinks', () => ({ defaultBrowserItem: () => null, openWebLink: vi.fn() }));

import type { Editor } from '@tiptap/core';
import type { Decoration, DecorationSet } from '@tiptap/pm/view';
import { links, refDecorations } from './links';
import { htmlEditor, posIn } from './test-utils';

const editors: Editor[] = [];
afterEach(() => editors.splice(0).forEach((e) => e.destroy()));

function shape(set: DecorationSet): string[] {
	return (set.find() as Decoration[])
		.map((d) => `${d.from}-${d.to} ${(d as unknown as { type: { attrs: Record<string, string> } }).type.attrs.class}`)
		.sort();
}

function kept(editor: Editor): DecorationSet {
	const plugin = editor.state.plugins.find((p) => (p as unknown as { key: string }).key.startsWith('refLinks'));
	if (!plugin) throw new Error('no link plugin');
	return plugin.getState(editor.state) as DecorationSet;
}

const PAGE =
	'<p>One <a href="https://example.com">web link</a> here.</p>' +
	'<p>Two <a href="/pages/abc">page link</a> and more.</p>' +
	'<p>Three plain words.</p>';

describe('link decorations', () => {
	it('match a full rebuild after typing, linking, unlinking and deleting', () => {
		const editor = htmlEditor(PAGE, [links()]);
		editors.push(editor);
		const check = () => expect(shape(kept(editor))).toEqual(shape(refDecorations(editor.state.doc)));
		check();
		expect(shape(kept(editor)).length).toBe(2);

		editor.commands.insertContentAt(posIn(editor, 'web link', 3), 'XX');
		check();
		editor.commands.insertContentAt(posIn(editor, 'One'), 'Lead ');
		check();
		const p = posIn(editor, 'plain');
		editor.chain().setTextSelection({ from: p, to: p + 5 }).setLink({ href: 'https://example.org' }).run();
		check();
		expect(shape(kept(editor)).length).toBe(3);
		const w = posIn(editor, 'page link');
		editor.chain().setTextSelection({ from: w, to: w + 9 }).unsetLink().run();
		check();
		expect(shape(kept(editor)).length).toBe(2);
		const a = posIn(editor, 'Two');
		editor.chain().setTextSelection({ from: a, to: posIn(editor, 'Three') + 2 }).deleteSelection().run();
		check();
		editor.commands.setContent(PAGE);
		check();
	});
});
