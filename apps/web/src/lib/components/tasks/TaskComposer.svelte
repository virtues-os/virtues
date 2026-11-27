<script lang="ts">
	/**
	 * The chat composer's editor, for what you write to the assistant about
	 * a task: a reply to a ready request, a note for its next run, and the
	 * box under a thing in the Inbox. It has the same keys and the same prose
	 * as a chat message. Return sends, Shift+Return breaks the line, Escape
	 * leaves the field. A task's description is written in the pages editor
	 * (`TaskDescription`).
	 */
	import { onMount, untrack } from "svelte";
	import { createComposer, type Composer } from "$lib/document/composer";
	import { mobileLayout } from "$lib/stores/mobileLayout.svelte";

	let {
		value = "",
		placeholder = "",
		label,
		autofocus = false,
		sendLabel,
		onCommit,
	}: {
		/** The markdown to open with. */
		value?: string;
		placeholder?: string;
		/** The field's accessible name. */
		label: string;
		autofocus?: boolean;
		/** Draw a button that commits, labeled this. A phone's Return breaks the line, so a reply needs one. */
		sendLabel?: string;
		/** Called with the field's markdown. Resolve true to clear the field. */
		onCommit: (markdown: string) => Promise<boolean | void> | boolean | void;
	} = $props();

	let element: HTMLDivElement | undefined = $state();
	let composer: Composer | undefined;
	// The field owns its text once open; a later `value` does not replace it.
	let draft = $state(untrack(() => value));

	/** One send at a time: Return again while one is out does nothing. */
	let sending = false;
	async function commit() {
		if (sending) return;
		sending = true;
		const sent = draft;
		try {
			const clear = await onCommit(sent);
			// Clear only what was sent: text typed while it was out stays.
			if (clear && draft === sent) {
				composer?.setMarkdown("");
				draft = "";
			}
		} finally {
			sending = false;
		}
	}

	onMount(() => {
		if (!element) return;
		composer = createComposer({
			element,
			markdown: value,
			placeholder,
			label,
			isMobile: () => mobileLayout.isMobile,
			onSubmit: () => void commit(),
			onChange: (markdown) => (draft = markdown),
			onFocusChange: () => {},
			onHeight: () => {},
			onEscape: () => {
				composer?.editor.commands.blur();
				return true;
			},
		});
		if (autofocus) composer.focus();
		return () => composer?.destroy();
	});
</script>

<div class="task-composer" bind:this={element}></div>
{#if sendLabel}
	<div class="send-row">
		<button type="button" class="send" disabled={!draft.trim()} onclick={() => void commit()}>{sendLabel}</button>
	</div>
{/if}

<style>
	.task-composer {
		min-height: 1.5rem;
		color: var(--color-foreground);
	}
	.send-row {
		display: flex;
		justify-content: flex-end;
		margin-top: 0.25rem;
	}
	.send {
		background: none;
		border: none;
		padding: 0.125rem 0;
		font: inherit;
		font-size: var(--text-small);
		font-weight: 500;
		color: var(--color-foreground);
		cursor: pointer;
	}
	.send:disabled {
		color: var(--color-foreground-subtle);
		cursor: default;
	}
	.task-composer :global(.composer-field) {
		outline: none;
	}
	.task-composer :global(.composer-field p.is-editor-empty:first-child::before) {
		content: attr(data-placeholder);
		float: left;
		height: 0;
		pointer-events: none;
		color: var(--color-foreground-subtle);
	}
</style>
