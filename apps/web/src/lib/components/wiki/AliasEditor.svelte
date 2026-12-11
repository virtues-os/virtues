<script lang="ts">
	/**
	 * AliasEditor — the other words an entity answers to everywhere.
	 *
	 * Each chip is a row in `wiki_aliases` (`api::aliases`): ones you add here
	 * are yours, and the list can also hold ones from your contacts card. An
	 * alias may be as short as two letters ("tm"), and matching ignores case,
	 * so a chip keeps the case you typed. Aliases that hold only with one
	 * person are written when you answer who a name meant, and are not shown
	 * here.
	 *
	 * Deliberately plain: a row of chips and one input. An alias is a short
	 * string a person types when they notice the record calling someone by the
	 * wrong name, and anything more elaborate would make that moment heavier
	 * than the correction deserves.
	 */
	import IconButton from '$lib/components/IconButton.svelte';

	interface Props {
		aliases: string[];
		/** Persist. Receives the full next list; the server normalizes again. */
		onSave: (next: string[]) => Promise<void>;
		/** Shown as the reason this entity might need one. */
		canonicalName?: string;
	}

	let { aliases, onSave, canonicalName }: Props = $props();

	let draft = $state('');
	let saving = $state(false);
	let failed = $state<string | null>(null);

	// Optimistic overlay, so a chip disappears the instant you dismiss it rather
	// than after a round trip. `null` means "nothing pending — show the server's
	// list", which is also the state after the parent hands us a different
	// entity, so switching people cannot leave the previous one's chips on
	// screen.
	let pending = $state<string[] | null>(null);
	const local = $derived(pending ?? aliases);
	$effect(() => {
		aliases;
		pending = null;
	});

	/** Trimmed, with runs of spaces made one, as the server stores it. */
	function normalize(v: string): string {
		return v.trim().replace(/\s+/g, ' ');
	}

	/** Whether two aliases are the same word, in any case. */
	function same(a: string, b: string): boolean {
		return a.toLowerCase() === b.toLowerCase();
	}

	async function commit(next: string[]) {
		saving = true;
		failed = null;
		const previous = local;
		pending = next;
		try {
			await onSave(next);
		} catch (e) {
			pending = previous;
			failed = e instanceof Error ? e.message : 'Could not save';
		} finally {
			saving = false;
		}
	}

	async function add() {
		const a = normalize(draft);
		if (!a) return;
		// Adding a name the entity already answers to is a no-op, not an error.
		if (local.some((x) => same(x, a)) || same(normalize(canonicalName ?? ''), a)) {
			draft = '';
			return;
		}
		draft = '';
		await commit([...local, a]);
	}

	async function remove(a: string) {
		await commit(local.filter((x) => x !== a));
	}

	function onKeydown(e: KeyboardEvent) {
		if (e.key === 'Enter') {
			e.preventDefault();
			void add();
		} else if (e.key === 'Backspace' && draft === '' && local.length) {
			e.preventDefault();
			void remove(local[local.length - 1]);
		}
	}
</script>

<div class="aliases" class:saving>
	{#each local as alias (alias)}
		<span class="chip">
			{alias}
			<IconButton
				icon="mynaui:x"
				label="Remove alias {alias}"
				size="nested"
				disabled={saving}
				onclick={() => remove(alias)}
			/>
		</span>
	{/each}

	<input
		class="alias-input"
		type="text"
		bind:value={draft}
		onkeydown={onKeydown}
		onblur={add}
		disabled={saving}
		placeholder={local.length ? 'Add another…' : 'Also known as…'}
		aria-label="Add an alias"
	/>
</div>

{#if failed}
	<p class="alias-error">{failed}</p>
{/if}

<style>
	@reference "../../../app.css";

	.aliases {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.375rem;
	}

	.aliases.saving {
		opacity: 0.6;
	}

	.chip {
		display: inline-flex;
		align-items: center;
		gap: 0.25rem;
		padding: 0.125rem 0.25rem 0.125rem 0.5rem;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-full);
		font-size: 12px;
		color: var(--color-foreground);
		white-space: nowrap;
	}

	/* Borderless until focused: a row of empty boxes reads as a form to fill
	   in, and most entities never need an alias at all. */
	.alias-input {
		flex: 1;
		min-width: 8ch;
		padding: 0.125rem 0.25rem;
		border: none;
		background: transparent;
		font-size: 12px;
		color: var(--color-foreground);
	}

	.alias-input::placeholder {
		color: var(--color-foreground-subtle);
	}

	.alias-input:focus {
		border-bottom: 1px solid var(--color-border);
	}

	.alias-error {
		margin-top: 0.25rem;
		font-size: 12px;
		color: var(--color-error);
	}
</style>
