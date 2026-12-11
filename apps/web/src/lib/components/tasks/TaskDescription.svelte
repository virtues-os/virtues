<script lang="ts">
	/**
	 * A task's description, written in the pages editor: the same blocks, the
	 * `/` menu, `@` and the selection toolbar a page has.
	 *
	 * The task keeps its description as markdown (`app_tasks.notes`), which
	 * the assistant reads. So the editor opens on that markdown, on a document
	 * that lives only in this view, and saves markdown back: when you leave
	 * the field, two seconds after you stop typing, and when the view closes.
	 * A save names its task, because the view may already show the next one.
	 *
	 * The description is not replaced under you while you write. A change
	 * from elsewhere (the assistant, another device) is taken when nothing
	 * here is unsaved.
	 */
	import { onDestroy, onMount, untrack } from 'svelte';
	import * as Y from 'yjs';
	import type { Editor } from '@tiptap/core';
	import { yUndoPluginKey } from '@tiptap/y-tiptap';
	import DocumentEditor from '$lib/components/pages/DocumentEditor.svelte';
	import Markdown from '$lib/components/Markdown.svelte';
	import { convertNow, converterSettled, loadConverter } from '$lib/document/converter';
	import { toMarkdown } from '$lib/document/markdown';

	let {
		taskId,
		value = '',
		placeholder = 'Add a description, or press / for commands',
		written: yours = (markdown: string) => markdown,
		onSave,
	}: {
		taskId: string;
		/** The task's description as markdown. */
		value?: string;
		placeholder?: string;
		/**
		 * The part of the markdown that is the task's own text. A line the
		 * host draws into `value` (a task's source) is spelled differently by
		 * the editor, and that difference is not a change from elsewhere.
		 */
		written?: (markdown: string) => string;
		/** Save the markdown. Answers whether your server kept it. */
		onSave: (taskId: string, markdown: string) => Promise<boolean>;
	} = $props();

	const SAVE_AFTER_MS = 2000;

	/**
	 * The task this view was opened for. The host draws one view per task,
	 * so it does not change, and reading it once means a save or the
	 * editor's teardown never reaches back into a host that has already
	 * moved on and has no task to give.
	 */
	const id = untrack(() => taskId);
	const pageKey = `task:${id}`;

	/** A document for this view alone. Nothing syncs it, so it has no carets of others. */
	const binding = { ydoc: new Y.Doc(), provider: null };
	let editor: Editor | null = null;
	/** The markdown this view last read from the task or saved to it. */
	let settled = '';
	/** The task's markdown as the editor writes it back, when nothing was typed. */
	let asOpened = '';
	let timer: ReturnType<typeof setTimeout> | null = null;
	/** The converter could not read the description, so it is shown and not edited. */
	let unread = $state(false);

	onMount(() => {
		void loadConverter();
	});

	/** Put `markdown` in the editor. Answers false when it could not be read. */
	function show(e: Editor, markdown: string): boolean {
		if (markdown.trim()) {
			const read = convertNow(markdown, 'written');
			if (read.kind !== 'converted') return false;
			e.commands.setContent(read.html, { emitUpdate: false });
		} else {
			e.commands.clearContent(false);
		}
		// Opening the description is not something to undo.
		(yUndoPluginKey.getState(e.state) as { undoManager?: { clear(): void } } | undefined)?.undoManager?.clear();
		settled = markdown.trim();
		asOpened = toMarkdown(e.state.doc.content).trim();
		return true;
	}

	function ready(e: Editor | null) {
		// The editor is going: save what is in it while it can still be read.
		// It goes before this view's own teardown runs.
		if (!e) save();
		editor = e;
		if (e && !show(e, value)) {
			unread = true;
			editor = null;
		}
	}

	/** The description as the editor has it now, or null when nothing was typed. */
	function written(): string | null {
		if (!editor || editor.isDestroyed) return null;
		const now = toMarkdown(editor.state.doc.content).trim();
		return now === asOpened || now === settled ? null : now;
	}

	function save() {
		if (timer) clearTimeout(timer);
		timer = null;
		const now = written();
		if (now === null) return;
		const before = { settled, asOpened };
		settled = now;
		asOpened = now;
		// A save that fails leaves the text unsaved here, so a value sent back
		// from before the change does not replace what you wrote.
		void onSave(id, now).then((kept) => {
			if (!kept && settled === now) ({ settled, asOpened } = before);
		});
	}

	function changed(local: boolean) {
		if (!local) return;
		if (timer) clearTimeout(timer);
		timer = setTimeout(save, SAVE_AFTER_MS);
	}

	// A description changed elsewhere is taken when nothing here is unsaved.
	$effect(() => {
		const next = value.trim();
		if (!editor || editor.isDestroyed || yours(next).trim() === yours(settled).trim()) return;
		if (written() !== null) return;
		show(editor, next);
	});

	onDestroy(() => {
		save();
		binding.ydoc.destroy();
	});
</script>

{#if unread}
	<div class="unread">
		<Markdown content={value} />
		<p class="why">The editor couldn't open this description, so it is shown read only. Reload the page to try again.</p>
	</div>
{:else if $converterSettled}
	<!-- svelte-ignore a11y_no_static_element_interactions -->
	<div
		class="task-description"
		onfocusout={(e) => {
			if (!(e.relatedTarget instanceof Node) || !e.currentTarget.contains(e.relatedTarget)) save();
		}}
	>
		<DocumentEditor doc={binding} pageId={pageKey} editable {placeholder} onEditorReady={ready} onDocChange={(_, local) => changed(local)} />
	</div>
{/if}

<style>
	/* A page leaves room to write below its last line. A description sits
	   above the rest of the task, so it is as tall as its text. */
	.task-description :global(.doc-prose) {
		min-height: 48px;
		padding-bottom: 0;
	}
	.why {
		margin: 8px 0 0;
		font-size: var(--text-label);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
</style>
