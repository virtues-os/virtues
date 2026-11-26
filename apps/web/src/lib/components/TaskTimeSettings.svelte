<script lang="ts">
	/**
	 * Whether your server estimates how long a task takes. With it on, a task
	 * made without a time gets one from a small model call, and the task's
	 * page marks it as an estimate until you set your own. The server stores
	 * the choice on the assistant profile (`is_estimating_task_time`) and
	 * reads it before each estimate (`tasks::estimate_duration`).
	 */
	import { onMount } from 'svelte';
	// By path, not the `$lib` barrel, which the component tests cannot load.
	import Switch from '$lib/components/settings/Switch.svelte';
	import { getAssistantProfile, updateAssistantProfile } from '$lib/api/client';

	let on = $state(true);
	let loaded = $state(false);
	let error = $state<string | null>(null);

	onMount(async () => {
		try {
			const p = await getAssistantProfile<{ is_estimating_task_time?: boolean }>();
			// A server older than the setting does not estimate.
			on = p.is_estimating_task_time ?? false;
			loaded = true;
		} catch {
			error = "Your server couldn't load this setting.";
		}
	});

	async function set(next: boolean) {
		const before = on;
		on = next;
		try {
			await updateAssistantProfile({ is_estimating_task_time: next });
			error = null;
		} catch {
			on = before;
			error = "Your server couldn't save that. It kept the setting before.";
		}
	}
</script>

<section>
	<h2 class="settings-label">Task times</h2>
	<p class="sec-hint">
		When you add a task without a time, your server works out how long it takes. The task's page
		says the number is an estimate until you set your own.
	</p>
	<div class="row">
		<span class="name">Estimate how long tasks take</span>
		<Switch checked={on} label="Estimate how long tasks take" disabled={!loaded} onchange={set} />
	</div>
	{#if error}
		<p class="field-error" role="alert">{error}</p>
	{/if}
</section>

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
		font-size: 15px;
		color: var(--color-foreground);
	}

	.sec-hint,
	.field-error {
		margin: 0;
		max-width: 60ch;
		font-size: 12px;
	}

	.sec-hint {
		color: var(--color-foreground-subtle);
	}

	.field-error {
		color: var(--color-error);
	}
</style>
