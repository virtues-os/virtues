<script lang="ts">
	/**
	 * Whether your server looks over your threads each morning. With it on,
	 * each active thread that changed gets one look a day, which may update
	 * where the thread stands or suggest one change in the Inbox. Each thread
	 * has its own switch in its ⋯ menu. The server stores this one on the
	 * assistant profile (`is_suggesting`) and reads it before each morning
	 * (`thread_pass`).
	 */
	import { onMount } from 'svelte';
	// By path, not the `$lib` barrel, which the component tests cannot load.
	import Switch from '$lib/components/settings/Switch.svelte';
	import { getAssistantProfile, updateAssistantProfile } from '$lib/api/client';

	// Shown only once the profile has said which it is.
	let on = $state(false);
	let loaded = $state(false);
	let error = $state<string | null>(null);

	onMount(async () => {
		try {
			const p = await getAssistantProfile<{ is_suggesting?: boolean }>();
			// A server older than the setting has no morning pass to turn off.
			if (p.is_suggesting === undefined) return;
			on = p.is_suggesting;
			loaded = true;
		} catch {
			error = "Your server couldn't load this setting.";
		}
	});

	async function set(next: boolean) {
		const before = on;
		on = next;
		try {
			await updateAssistantProfile({ is_suggesting: next });
			error = null;
		} catch {
			on = before;
			error = "Your server couldn't save that. It kept the setting before.";
		}
	}
</script>

{#if loaded || error}
	<section>
		<h2 class="settings-label">Suggestions and insights</h2>
		<p class="sec-hint">
			Each morning your server looks over the threads that changed. It may update where a thread
			stands or suggest one change in your Inbox. Each thread also has its own switch.
		</p>
		{#if loaded}
			<div class="row">
				<span class="name">Look over my threads each morning</span>
				<Switch checked={on} label="Look over my threads each morning" onchange={set} />
			</div>
		{/if}
		{#if error}
			<p class="field-error" role="alert">{error}</p>
		{/if}
	</section>
{/if}

<style>
	section {
		display: flex;
		flex-direction: column;
		gap: 12px;
	}

	.row {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 24px;
	}

	.name {
		font-size: var(--text-body);
		color: var(--color-foreground);
	}

	.sec-hint,
	.field-error {
		margin: 0;
		max-width: 60ch;
		font-size: var(--text-caption);
	}

	.sec-hint {
		color: var(--color-foreground-subtle);
	}

	.field-error {
		color: var(--color-error);
	}
</style>
