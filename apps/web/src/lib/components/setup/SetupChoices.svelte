<!--
	The one way Setup offers a choice: a framed list, a row per option, each
	a radio with its title in the serif and one line under it, as the app's
	Card list (setup.css, `.setup fieldset`). The picked row is tinted. An
	option can carry a tag ("Recommended") and a warning ("Not for lasting
	use"). Every step that asks for a choice uses this, so each looks and
	sizes the same; what follows from the choice goes beside it (SetupSplit).
-->
<script lang="ts" module>
	export interface Choice {
		id: string;
		title: string;
		line?: string;
		tag?: string;
		warn?: string;
	}
</script>

<script lang="ts">
	import Icon from "$lib/components/Icon.svelte";

	interface Props {
		/** The group's name, for screen readers; the step's title says it on screen. */
		label: string;
		/** The radios' shared name. */
		name: string;
		choices: readonly Choice[];
		value: string | null;
		onchange: (id: string) => void;
		disabled?: boolean;
	}

	let { label, name, choices, value, onchange, disabled = false }: Props = $props();
</script>

<fieldset class="choices" {disabled}>
	<legend>{label}</legend>
	{#each choices as c (c.id)}
		<label class:on={value === c.id}>
			<input
				type="radio"
				{name}
				value={c.id}
				checked={value === c.id}
				aria-describedby={c.line ? `${name}-${c.id}-line` : undefined}
				onchange={() => onchange(c.id)}
			/>
			<span class="choice-title">{c.title}{#if c.tag}<span class="choice-tag">{c.tag}</span>{/if}</span>
			{#if c.line}<span class="choice-line" id="{name}-{c.id}-line">{c.line}</span>{/if}
			{#if c.warn}<span class="choice-warn"><Icon icon="mynaui:danger-triangle" width="14" height="14" />{c.warn}</span>{/if}
		</label>
	{/each}
</fieldset>

<style>
	.choices {
		max-width: none;
		margin: 0;
	}
	.choices > label.on {
		background: var(--active-bg);
	}
	.choices input[type="radio"] {
		width: 16px;
		height: 16px;
	}
	.choice-title {
		font-family: var(--font-serif);
		font-size: var(--text-lead);
		line-height: 24px;
		color: var(--color-foreground);
	}
	.choice-tag {
		margin-left: 8px;
		padding: 0 8px;
		border-radius: var(--radius-full);
		background: color-mix(in srgb, var(--color-primary) 14%, transparent);
		color: var(--color-primary);
		font-family: var(--font-sans);
		font-size: var(--text-caption);
		line-height: 20px;
		vertical-align: middle;
	}
	.choice-line,
	.choice-warn {
		display: block;
		margin-top: 4px;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.choice-warn {
		display: flex;
		align-items: center;
		gap: 6px;
		color: var(--color-error);
	}
</style>
