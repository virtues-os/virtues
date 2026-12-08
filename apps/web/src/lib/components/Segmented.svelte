<script lang="ts" generics="T extends string">
	/**
	 * A segmented control: two to five choices side by side, one picked. For a
	 * setting whose few options are worth seeing at once (text size, glass,
	 * units), in place of a menu that hides them.
	 *
	 * Arrow keys move the choice, as in a radio group. An option may carry a
	 * `style` so it shows what it picks (a font, a size), or an `icon`, which
	 * then stands in for the label (the label stays its accessible name).
	 * When `value` is none of the options (a saved theme Setup doesn't offer,
	 * say), the first option is the tab stop, and the arrows start from the
	 * first or last.
	 *
	 * The picked option sits on one thumb that slides to the new choice, as
	 * a menu's one fill glides between its rows (lib/actions/glide), instead
	 * of one segment going out and another coming up. It is measured from
	 * the picked button, so a caller that stretches the segments moves it
	 * too. The first placement lands without sliding.
	 */
	import Icon from '$lib/components/Icon.svelte';

	let {
		value,
		options,
		label,
		id,
		disabled = false,
		onchange,
	}: {
		value: T;
		options: readonly { value: T; label: string; style?: string; icon?: string }[];
		/** The group's accessible name. */
		label: string;
		id?: string;
		disabled?: boolean;
		onchange: (value: T) => void;
	} = $props();

	function onkeydown(e: KeyboardEvent) {
		const step = e.key === 'ArrowRight' || e.key === 'ArrowDown' ? 1 : e.key === 'ArrowLeft' || e.key === 'ArrowUp' ? -1 : 0;
		if (!step) return;
		e.preventDefault();
		const i = options.findIndex((o) => o.value === value);
		const next = i < 0 ? options[step > 0 ? 0 : options.length - 1] : options[(i + step + options.length) % options.length];
		onchange(next.value);
		const group = e.currentTarget as HTMLElement;
		requestAnimationFrame(() => group.querySelector<HTMLElement>('[aria-checked="true"]')?.focus());
	}

	const matched = $derived(options.some((o) => o.value === value));

	let group: HTMLDivElement | undefined = $state();
	let thumb = $state<{ x: number; w: number } | null>(null);
	let sliding = $state(false);

	function measure() {
		const picked = group?.querySelector<HTMLElement>('button[aria-checked="true"]');
		thumb = picked ? { x: picked.offsetLeft, w: picked.offsetWidth } : null;
	}

	// Moves with the choice and with the options. A width change (fonts
	// loading, a stretched parent) re-measures in place.
	$effect(() => {
		void value;
		void options;
		measure();
	});

	$effect(() => {
		const el = group;
		if (!el) return;
		const sized = new ResizeObserver(() => {
			if (!sliding) return measure();
			sliding = false;
			measure();
			requestAnimationFrame(() => (sliding = true));
		});
		sized.observe(el);
		// Only placements after the first one slide.
		const frame = requestAnimationFrame(() => (sliding = true));
		return () => {
			cancelAnimationFrame(frame);
			sized.disconnect();
		};
	});
</script>

<div bind:this={group} class="segmented" role="radiogroup" tabindex="-1" aria-label={label} {id} {onkeydown}>
	{#if thumb}
		<span
			class="thumb"
			class:sliding
			aria-hidden="true"
			style:width="{thumb.w}px"
			style:transform="translateX({thumb.x}px)"
		></span>
	{/if}
	{#each options as option, i (option.value)}
		{@const picked = option.value === value}
		<button
			type="button"
			role="radio"
			aria-checked={picked}
			tabindex={picked || (!matched && i === 0) ? 0 : -1}
			class:picked
			{disabled}
			style={option.style}
			class:icon={!!option.icon}
			aria-label={option.icon ? option.label : undefined}
			title={option.icon ? option.label : undefined}
			onclick={() => !picked && onchange(option.value)}
		>
			{#if option.icon}<Icon icon={option.icon} width={16} />{:else}{option.label}{/if}
		</button>
	{/each}
</div>

<style>
	.segmented {
		position: relative;
		isolation: isolate;
		display: inline-flex;
		padding: 2px; /* design-ok: 30px segments make a 34px control */
		border-radius: calc(var(--radius-md) + 2px);
		background: var(--color-surface-elevated);
	}

	/* The picked option's white on a hairline, under the segments. */
	.thumb {
		position: absolute;
		top: 2px;
		bottom: 2px;
		left: 0;
		z-index: -1;
		box-sizing: border-box;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-md);
		background: var(--color-surface);
		pointer-events: none;
	}

	.thumb.sliding {
		transition:
			transform var(--motion-state) var(--ease-premium),
			width var(--motion-state) var(--ease-premium);
	}

	button {
		height: 30px;
		padding: 0 12px;
		border: 1px solid transparent;
		border-radius: var(--radius-md);
		background: none;
		font: inherit;
		font-size: 13px;
		color: var(--color-foreground-muted);
		cursor: pointer;
		transition: color var(--motion-hover-out) var(--ease-premium);
	}

	button.icon {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		padding: 0 8px;
	}

	button:hover:not(.picked):not(:disabled) {
		color: var(--color-foreground);
	}

	button.picked {
		color: var(--color-foreground);
		cursor: default;
	}

	button:disabled {
		cursor: default;
		opacity: 0.6;
	}

	/* Touch: 40px buttons in the 2px padding make the control 44px tall. */
	@media (pointer: coarse) {
		button {
			height: 40px;
		}
	}

	@media (prefers-reduced-motion: reduce) {
		button,
		.thumb.sliding {
			transition: none;
		}
	}
</style>
