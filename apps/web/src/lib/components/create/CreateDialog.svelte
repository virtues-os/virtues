<script lang="ts">
	/**
	 * The frame New task and New project open on: you write first, and the
	 * dialog shows what it read. A large title (with a glyph before it when
	 * the owner gives one, `lead`), a description under it, then one line
	 * with the property chips and a round Add button. It opens over a veil,
	 * as ⌘K's search does. New task shows the description once you ask for
	 * one; New project always shows it (`bodyAlways`).
	 *
	 * The words the owner of the draft read out of the title (`marks`) or
	 * the description (`bodyMarks`) are
	 * drawn in the subtle ink with a thin underline, by a copy of the text
	 * behind a transparent field: the field keeps the caret and selection,
	 * the copy shows the color. The title is 22px while it fits on one line
	 * and 18px once it would wrap.
	 *
	 * Return creates. Shift+Return in the title moves to the description;
	 * Backspace in an empty description goes back.
	 *
	 * With `pasteLines`, a pasted line break is kept and the title becomes a
	 * list, one item a line (New task's several at once). While the title
	 * has more than one line, Shift+Return starts a new line, there is no
	 * description, and the owner shows what it read under the text (`list`). Escape closes an open
	 * picker first, then the dialog. Closing keeps what you wrote: the dialog
	 * that owns the draft decides when to clear it.
	 */
	import type { Snippet } from 'svelte';
	import Modal from '$lib/components/Modal.svelte';
	import Icon from '$lib/components/Icon.svelte';

	let {
		open,
		onClose,
		label,
		title = $bindable(''),
		titlePlaceholder,
		marks = [],
		lead,
		body = $bindable(''),
		bodyPlaceholder,
		bodyMarks = [],
		bodyAlways = false,
		pasteLines = false,
		list,
		chips,
		note,
		canCreate,
		saving = false,
		createLabel,
		createText,
		onCreate,
	}: {
		open: boolean;
		onClose: () => void;
		/** The dialog's name for a screen reader: "New task". */
		label: string;
		title?: string;
		titlePlaceholder: string;
		/** Where the words that became chips sit in the title, `[start, end)`, in order. */
		marks?: [number, number][];
		/** Before the title, such as a project's glyph. */
		lead?: Snippet;
		body?: string;
		bodyPlaceholder: string;
		/** As `marks`, in the description. */
		bodyMarks?: [number, number][];
		/** The description is always shown, and Return in the title moves to it. */
		bodyAlways?: boolean;
		/** A pasted line break is kept, so the title can be a list. */
		pasteLines?: boolean;
		/** Under the text while the title is a list. */
		list?: Snippet;
		chips: Snippet;
		/** A line under the text, such as why nothing was guessed. */
		note?: string | null;
		canCreate: boolean;
		saving?: boolean;
		/** What the round button does, for a screen reader and its tooltip: "Add task". */
		createLabel: string;
		/** Words beside the arrow, such as "Add 3". */
		createText?: string | null;
		onCreate: () => void;
	} = $props();

	let titleEl = $state<HTMLTextAreaElement | null>(null);
	let bodyEl = $state<HTMLTextAreaElement | null>(null);
	let bodyShown = $state(false);
	const isList = $derived(pasteLines && title.includes('\n'));
	const showBody = $derived(!isList && (bodyAlways || bodyShown || !!body));

	$effect(() => {
		if (open) requestAnimationFrame(() => titleEl?.focus());
	});

	/** Text split into plain runs and the runs that were read. */
	function split(text: string, read: [number, number][]) {
		const out: { text: string; read: boolean }[] = [];
		let at = 0;
		for (const [start, end] of read) {
			if (start < at || end > text.length) continue;
			if (start > at) out.push({ text: text.slice(at, start), read: false });
			out.push({ text: text.slice(start, end), read: true });
			at = end;
		}
		out.push({ text: text.slice(at), read: false });
		return out;
	}
	const runs = $derived(split(title, marks));
	const bodyRuns = $derived(split(body, bodyMarks));

	// 22px while the title fits on one line, 18px once it would wrap. Measured
	// at 22px whatever the size now, so the switch does not flicker.
	let big = $state(true);
	let measure: CanvasRenderingContext2D | null = null;
	$effect(() => {
		const text = title;
		const el = titleEl;
		if (!el) return;
		measure ??= document.createElement('canvas').getContext('2d');
		if (!measure) return;
		const family = getComputedStyle(el).fontFamily;
		measure.font = `22px ${family}`;
		big = !text.includes('\n') && measure.measureText(text).width <= el.clientWidth;
	});

	// The field grows with what is in it; the copy behind it follows.
	$effect(() => {
		void title;
		void big;
		const el = titleEl;
		if (!el) return;
		el.style.height = 'auto';
		el.style.height = `${el.scrollHeight}px`;
	});

	function create() {
		if (canCreate && !saving) onCreate();
	}

	function onTitleKey(e: KeyboardEvent) {
		if (e.key !== 'Enter' || e.isComposing) return;
		// In a list, Shift+Return is a new line, as the textarea does it.
		if (e.shiftKey && isList) return;
		e.preventDefault();
		if (e.shiftKey || bodyAlways) {
			bodyShown = true;
			// A field already on screen takes the keys at once, so fast typing does not land in the title.
			if (bodyEl) bodyEl.focus();
			else requestAnimationFrame(() => bodyEl?.focus());
		} else {
			create();
		}
	}

	function onBodyKey(e: KeyboardEvent) {
		if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
			e.preventDefault();
			create();
		} else if (e.key === 'Backspace' && !body && !bodyAlways) {
			e.preventDefault();
			bodyShown = false;
			titleEl?.focus();
		}
	}

	/** A pasted line break would make a title of two lines: it becomes a space, unless the title can be a list. */
	function onTitleInput() {
		if (!pasteLines && title.includes('\n')) title = title.replace(/\s*\n\s*/g, ' ');
	}
</script>

<Modal {open} {onClose} {label} width="xl" bare veil>
	<div class="frame">
		<button type="button" class="close" aria-label="Close" title="Close" onclick={onClose}>
			<Icon icon="mynaui:x" width="12" height="12" aria-hidden="true" />
		</button>

		<div class="head" class:led={!!lead}>
		{#if lead}<div class="lead">{@render lead()}</div>{/if}
		<div class="title-wrap" class:small={!big}>
			<div class="mirror" aria-hidden="true">{#each runs as run, i (i)}<span class:read={run.read}>{run.text}</span>{/each}&#8203;</div>
			<textarea
				bind:this={titleEl}
				bind:value={title}
				class="title"
				rows="1"
				placeholder={titlePlaceholder}
				aria-label="Title"
				oninput={onTitleInput}
				onkeydown={onTitleKey}
			></textarea>
		</div>
		</div>

		{#if showBody}
			<div class="body-wrap">
				<div class="mirror body-mirror" aria-hidden="true">{#each bodyRuns as run, i (i)}<span class:read={run.read}>{run.text}</span>{/each}&#8203;</div>
				<textarea
					bind:this={bodyEl}
					bind:value={body}
					class="body"
					placeholder={bodyPlaceholder}
					aria-label={bodyPlaceholder}
					rows="1"
					onkeydown={onBodyKey}
					onblur={() => (bodyShown = false)}
				></textarea>
			</div>
		{/if}

		{#if note}
			<p class="note">
				<Icon icon="mynaui:info-circle" width="14" height="14" aria-hidden="true" />
				<span>{note}</span>
			</p>
		{/if}

		{#if isList && list}
			<div class="list">{@render list()}</div>
		{/if}

		<div class="foot">
			<div class="chips">{@render chips()}</div>
			<button
				type="button"
				class="add"
				class:worded={!!createText}
				aria-label={createLabel}
				title={createLabel}
				disabled={!canCreate || saving}
				onclick={create}
			>
				<Icon icon="mynaui:arrow-up" width="14" height="14" aria-hidden="true" />
				{#if createText}<span>{createText}</span>{/if}
			</button>
		</div>
	</div>
</Modal>

<style>
	.frame {
		position: relative;
		display: flex;
		flex-direction: column;
		padding: 24px;
	}
	/* Centered on the title's first line, as far in from the right as the
	   text is from the left. */
	.close {
		position: absolute;
		top: 26px;
		right: 24px;
		display: grid;
		place-items: center;
		width: 28px;
		height: 28px;
		padding: 0;
		border: 0;
		border-radius: var(--radius-full);
		background: var(--fill-bg);
		color: var(--color-foreground-muted);
		cursor: pointer;
		transition:
			background-color var(--motion-hover-out) var(--ease-premium),
			transform var(--motion-release) var(--ease-premium);
	}
	.close:hover,
	.close:focus-visible {
		background: var(--active-bg);
		outline: none;
		transition-duration: var(--motion-hover-in);
	}
	.close:active {
		transform: scale(0.96);
		transition-duration: var(--motion-press);
	}

	.head {
		display: flex;
		align-items: flex-start;
		gap: 12px;
		margin-right: 44px;
	}
	.lead {
		display: flex;
		flex: none;
	}
	.title-wrap {
		position: relative;
		flex: 1 1 auto;
		min-width: 0;
		font-family: var(--font-serif);
		font-weight: 400;
		font-size: var(--text-heading);
		line-height: 32px;
		transition:
			font-size var(--motion-enter) var(--ease-premium),
			line-height var(--motion-enter) var(--ease-premium);
	}
	.title-wrap.small {
		font-size: var(--text-lead);
		line-height: 28px;
	}
	.mirror,
	.title {
		font: inherit;
		white-space: pre-wrap;
		overflow-wrap: break-word;
	}
	.mirror {
		position: absolute;
		inset: 0;
		overflow: hidden;
		color: var(--color-foreground);
		pointer-events: none;
	}
	.mirror .read {
		color: var(--color-foreground-subtle);
		text-decoration: underline;
		text-decoration-thickness: 1px;
		text-underline-offset: 5px;
		text-decoration-color: var(--color-border-strong);
		transition:
			color 240ms var(--ease-premium),
			text-decoration-color 240ms var(--ease-premium);
	}
	.title {
		position: relative;
		display: block;
		width: 100%;
		margin: 0;
		padding: 0;
		border: 0;
		background: transparent;
		color: transparent;
		caret-color: var(--color-foreground);
		resize: none;
		overflow: hidden;
		outline: none;
	}
	.title::placeholder {
		color: var(--color-foreground-subtle);
	}

	.body-wrap {
		position: relative;
		margin-top: 4px;
		font-size: var(--text-body);
		line-height: 24px;
	}
	.head.led + .body-wrap {
		margin-top: 12px;
	}
	.body-mirror {
		color: var(--color-foreground-muted);
	}
	.body {
		position: relative;
		display: block;
		width: 100%;
		margin: 0;
		padding: 0;
		border: 0;
		background: transparent;
		font: inherit;
		white-space: pre-wrap;
		overflow-wrap: break-word;
		color: transparent;
		caret-color: var(--color-foreground);
		resize: none;
		field-sizing: content;
		max-height: 240px;
		outline: none;
	}
	.body::placeholder {
		color: var(--color-foreground-subtle);
	}

	.list {
		margin-top: 16px;
	}
	.note {
		display: flex;
		align-items: flex-start;
		gap: 8px;
		margin: 12px 0 0;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.foot {
		display: flex;
		align-items: flex-start;
		gap: 16px;
		margin-top: 20px;
	}
	.chips {
		display: flex;
		flex: 1 1 auto;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px;
		min-width: 0;
		min-height: 28px;
	}
	.add {
		display: grid;
		place-items: center;
		flex: none;
		width: 28px;
		height: 28px;
		padding: 0;
		border: 0;
		border-radius: var(--radius-full);
		background: var(--color-foreground);
		color: var(--color-background);
		cursor: pointer;
		transition:
			background-color var(--motion-state) var(--ease-premium),
			transform var(--motion-release) var(--ease-premium);
	}
	/* With words: a pill, the arrow first. */
	.add.worded {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		width: auto;
		padding: 0 12px 0 8px;
		font-size: var(--text-small);
	}
	.add:active:not(:disabled) {
		transform: scale(0.92);
		transition-duration: var(--motion-press);
	}
	.add:focus-visible {
		outline: none;
		background: var(--color-foreground-muted);
	}
	.add:disabled {
		background: var(--fill-bg);
		color: var(--color-foreground-subtle);
		cursor: default;
	}

	@media (prefers-reduced-motion: reduce) {
		.close,
		.add,
		.title-wrap,
		.mirror .read {
			transition: none;
		}
	}
</style>
