<script lang="ts">
	/**
	 * Light, Dark, Match system or Follow the day (design.md, "Themes"), as
	 * one row of four swatches. Each is a flat fill in its theme's page
	 * color: Match system is split corner to corner, and Follow the day
	 * runs from Light at the top to Dark at the bottom. The two long names
	 * are shortened under the swatch and kept whole in its tooltip and
	 * accessible name.
	 */
	import { getAvailableThemes, getThemeDisplayName, setTheme, themePreviewColors, type ThemeChoice } from '$lib/utils/theme';

	interface Props {
		value: ThemeChoice;
		onchange?: (choice: ThemeChoice) => void;
	}

	let { value, onchange }: Props = $props();

	const choices = getAvailableThemes();
	const light = themePreviewColors.oxford.surface;
	const dark = themePreviewColors.asgard.surface;

	const FILL: Record<ThemeChoice, string> = {
		oxford: light,
		asgard: dark,
		system: `linear-gradient(135deg, ${light} 50%, ${dark} 50%)`,
		day: `linear-gradient(180deg, ${light}, ${dark})`,
	};

	/** The name under a swatch, where the full one does not fit. */
	const SHORT: Partial<Record<ThemeChoice, string>> = { system: 'System', day: 'Daylight' };

	async function select(choice: ThemeChoice) {
		await setTheme(choice);
		onchange?.(choice);
	}
</script>

<div class="choices" role="radiogroup" aria-label="Theme">
	{#each choices as choice (choice)}
		{@const name = getThemeDisplayName(choice)}
		<button
			type="button"
			class="choice"
			role="radio"
			aria-checked={value === choice}
			aria-label={name}
			data-tip={SHORT[choice] ? name : undefined}
			class:selected={value === choice}
			onclick={() => select(choice)}
		>
			<span class="swatch" style:background={FILL[choice]}></span>
			<span class="name">{SHORT[choice] ?? name}</span>
		</button>
	{/each}
</div>

<style>
	.choices {
		display: grid;
		grid-template-columns: repeat(4, minmax(0, 1fr));
		gap: 12px;
	}

	.choice {
		display: flex;
		flex-direction: column;
		gap: 8px;
		min-width: 0;
		padding: 0;
		background: none;
		border: none;
		cursor: pointer;
		text-align: left;
	}

	.swatch {
		display: block;
		height: 44px;
		border-radius: var(--radius-lg);
		/* The selection is the accent edge: the one color a pressable thing
		   carries. Rest and hover are hairlines, drawn inside the swatch. */
		outline: 1px solid var(--color-border);
		outline-offset: -1px;
		transition: outline-color var(--motion-hover-out) var(--ease-premium);
	}

	.choice:hover .swatch {
		outline-color: var(--color-foreground-subtle);
		transition-duration: var(--motion-hover-in);
	}

	.choice.selected .swatch {
		outline: 2px solid var(--color-primary);
		outline-offset: -2px;
	}

	.name {
		overflow: hidden;
		font-size: var(--text-label);
		color: var(--color-foreground-muted);
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.choice.selected .name {
		color: var(--color-foreground);
	}

	@media (prefers-reduced-motion: reduce) {
		.swatch {
			transition: none;
		}
	}
</style>
