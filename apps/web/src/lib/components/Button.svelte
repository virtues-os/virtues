<script lang="ts">
	import type { Snippet } from "svelte";
	import Icon from "$lib/components/Icon.svelte";

	/**
	 * The one button.
	 *
	 * It was written in Tailwind utilities (`px-3 py-1.5`, `rounded-lg`,
	 * `focus:ring-2 focus:ring-offset-2`) while 192 of the app's 227 components
	 * are written in scoped CSS against the theme tokens. That is the reason it
	 * had fourteen importers against 418 hand-rolled `<button>` elements: a
	 * developer working in a scoped-CSS file could not reach this button's
	 * styling from the stylesheet they were already writing, so they wrote
	 * their own. The fix was not a bigger API — it already took snippets. It
	 * was speaking the same language as everything around it.
	 *
	 * Shape is design.md, "Primitives": a box at `--radius-md`, and one filled
	 * action per page, in ink. One height, `--control-h`, and 44px on
	 * a touch screen.
	 *
	 * `variant` is a claim about the button's job, not its color:
	 *
	 *   primary    the one action the page is for, filled with ink. At most one per page.
	 *   secondary  a real action that is not the point of the page.
	 *   ghost      a control in chrome; nothing on the desk may out-shout the page.
	 *   danger     destroys something. Never also the primary. Red ink and an
	 *              edge at rest; it fills only under the pointer.
	 *
	 * The ramp (`--hover-bg` / `--active-bg`) is a foreground mix, never a
	 * surface token — `--surface-elevated` against `--surface` is a 4% step
	 * that reads as nothing happening, and shipping it as a hover state is a
	 * bug this codebase has had twice.
	 *
	 * `loading` and `icon` exist because their absence was measured: the
	 * component gallery's API notes recorded "no `loading` and no `icon`", and
	 * every call site that needed a pending button wrote its own — `{importing
	 * ? 'Importing…' : 'Import'}` in one modal, `{working ? 'Turning on…' :
	 * 'Turn it on'}` in another, so two buttons doing the same thing announce
	 * it differently and neither tells assistive tech anything at all. The
	 * label swap also resizes the button mid-press, which is why loading here
	 * keeps the label in the box and lays the spinner over it.
	 *
	 * There is no icon-ONLY button, and that is the design, not an omission:
	 * `children` stays required, so the accessible name can never go missing.
	 * An `icon` with no label and no `aria-label` is a button that reads as
	 * "button" to a screen reader, and the only way to make that impossible to
	 * get wrong is to leave no way to express it.
	 */
	let {
		variant = "primary",
		disabled = false,
		loading = false,
		icon,
		type = "button",
		form,
		label,
		describedby,
		expanded,
		haspopup,
		controls,
		onclick,
		tip,
		tipKey,
		class: className = "",
		children,
	}: {
		variant?: "primary" | "secondary" | "ghost" | "danger";
		disabled?: boolean;
		/** Working. Holds its size, stops taking clicks, and says `aria-busy`. */
		loading?: boolean;
		/** A leading iconify name, e.g. `mynaui:plus`. Sizes with the label. */
		icon?: string;
		type?: "button" | "submit" | "reset";
		/** The form a submit button belongs to, when it stands outside it
		 *  (Setup puts each step's ways on at the corner of its sheet). */
		form?: string;
		/** The accessible name, when the visible words need a fuller one
		 *  ("Connect" in a list reads as "Connect Notion"). */
		label?: string;
		/** The id of the words that say why the button is as it is, such as
		 *  what a disabled Continue waits for. */
		describedby?: string;
		/** For a disclosure or popover trigger: renders `aria-expanded`. */
		expanded?: boolean;
		/** For a popover trigger: renders `aria-haspopup`. */
		haspopup?: "menu" | "listbox" | "tree" | "grid" | "dialog" | true;
		/** The id of what the trigger opens: renders `aria-controls`. */
		controls?: string;
		onclick?: (e: MouseEvent) => void;
		/** Shown on hover (TooltipLayer), for what the label leaves out, such as its shortcut. */
		tip?: string;
		/** The tip's shortcut, as TooltipLayer formats it: "c", "shift+c", "mod+n". */
		tipKey?: string;
		class?: string;
		children: Snippet;
	} = $props();
</script>

<button
	{type}
	{form}
	aria-label={label}
	aria-describedby={describedby}
	class="v-btn {className}"
	data-variant={variant}
	data-loading={loading ? "true" : undefined}
	disabled={disabled || loading}
	aria-busy={loading || undefined}
	data-tip={tip}
	aria-expanded={expanded}
	aria-haspopup={haspopup}
	aria-controls={controls}
	data-tip-key={tipKey}
	{onclick}
>
	<!-- The label stays in the box while loading — hidden with `opacity`, not
	     `visibility` or an `{#if}`, both of which would take the text out of the
	     accessible name and leave the button announcing itself as "button". -->
	<span class="v-btn-body">
		{#if icon}
			<Icon {icon} width="1em" height="1em" />
		{/if}
		{@render children()}
	</span>

	{#if loading}
		<span class="v-btn-spinner">
			<Icon icon="mynaui:spinner" width="1em" height="1em" />
		</span>
	{/if}
</button>

<style>
	.v-btn {
		position: relative;
		display: inline-flex;
		align-items: center;
		justify-content: center;
		gap: 6px;
		border: 1px solid transparent;
		/* A control's box radius (design.md, "Radius"): the pill is the
		   composer's alone. */
		border-radius: var(--radius-md);
		font-family: var(--font-sans);
		/* Sans text is 400 everywhere in the app, and a button's words are no
		   exception: its box and its press say it can be pressed. */
		font-weight: 400;
		white-space: nowrap;
		cursor: pointer;
		/* The shell's press (design.md, Motion): a hover comes on fast and goes
		   off slow, and a press fills at once. A labelled button takes the
		   fill only, like a row: a wide control that shrank would wobble. */
		transition:
			background-color var(--motion-hover-out) var(--ease-premium),
			border-color var(--motion-hover-out) var(--ease-premium),
			color var(--motion-hover-out) var(--ease-premium);
	}

	.v-btn:hover:not(:disabled) {
		transition-duration: var(--motion-hover-in);
	}

	.v-btn:active:not(:disabled) {
		transition-duration: var(--motion-press);
	}

	.v-btn:disabled {
		opacity: 0.5;
		cursor: not-allowed;
	}

	/* The label and its icon, as one flex row, so the spinner can be laid over
	   the whole of it without the button changing width. Swapping the label for
	   a spinner is what every hand-rolled pending button does, and it resizes
	   the button under the pointer that is still on it. */
	.v-btn-body {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		gap: 6px;
	}

	/* An inline SVG sits on the text baseline and hangs a descender's worth of
	   space below it; `block` takes it off the baseline so the flex row centers
	   the glyph against the label's x-height instead of against its own box. */
	.v-btn-body :global(svg) {
		display: block;
		flex-shrink: 0;
	}

	.v-btn[data-loading="true"] .v-btn-body {
		opacity: 0;
	}

	.v-btn-spinner {
		position: absolute;
		inset: 0;
		display: flex;
		align-items: center;
		justify-content: center;
	}

	.v-btn-spinner :global(svg) {
		display: block;
		animation: virtues-spin 1s linear infinite;
	}

	/* Busy is not disabled. The button takes no clicks while it works, but the
	   `:disabled` dimming above would make a button that is DOING the thing
	   look like one that refuses to — so loading takes its color back. */
	.v-btn[data-loading="true"]:disabled {
		opacity: 1;
		cursor: progress;
	}

	/* One height (design.md, "Controls"): the 34px every box you click
	   shares, and the thumb's 44px on a touch screen. */
	.v-btn {
		height: var(--control-h);
		padding: 0 16px;
		font-size: var(--text-label);
	}

	@media (pointer: coarse) {
		.v-btn {
			height: var(--control-touch-h);
			padding: 0 20px;
		}
	}

	/* The page's single filled action, in ink: the foreground as a fill with
	   the surface as its words, so dark on Light and light on Dark, as the
	   website draws it (design.md, "Primitives"). The accent stays free for
	   what is current or picked. One per page: never a second filled button. */
	.v-btn[data-variant="primary"] {
		background: var(--color-foreground);
		color: var(--color-surface);
	}

	.v-btn[data-variant="primary"]:hover:not(:disabled) {
		background: color-mix(in srgb, var(--color-foreground) 86%, var(--color-surface));
	}

	.v-btn[data-variant="primary"]:active:not(:disabled) {
		background: color-mix(in srgb, var(--color-foreground) 78%, var(--color-surface));
	}

	.v-btn[data-variant="secondary"] {
		background: var(--color-surface);
		border-color: var(--color-border);
		color: var(--color-foreground);
	}

	.v-btn[data-variant="secondary"]:hover:not(:disabled) {
		background: var(--hover-bg);
		border-color: var(--color-border-strong);
	}

	.v-btn[data-variant="secondary"]:active:not(:disabled) {
		background: var(--press-bg);
	}

	.v-btn[data-variant="ghost"] {
		background: transparent;
		color: var(--color-foreground-muted);
	}

	.v-btn[data-variant="ghost"]:hover:not(:disabled) {
		background: var(--hover-bg);
		color: var(--color-foreground);
	}

	.v-btn[data-variant="ghost"]:active:not(:disabled) {
		background: var(--press-bg);
	}

	/* Danger is drawn, not filled, until you point at it: the one filled
	   button on a page is the action the page is for (design.md,
	   "Primitives"), and a destructive one must not look like it at rest. */
	.v-btn[data-variant="danger"] {
		background: var(--color-surface);
		border-color: color-mix(in srgb, var(--color-error) 45%, transparent);
		color: var(--color-error);
	}

	.v-btn[data-variant="danger"]:hover:not(:disabled) {
		background: var(--color-error);
		border-color: var(--color-error);
		color: var(--color-surface);
	}

	.v-btn[data-variant="danger"]:active:not(:disabled) {
		/* Toward the ink, not toward black: in Dark that lightens the red
		   instead of sinking it into the ground. */
		background: color-mix(in srgb, var(--color-error) 85%, var(--color-foreground));
		border-color: transparent;
		color: var(--color-surface);
	}

	/* Keep the information, drop the travel (StateBlock.svelte does the same).
	   A spinner that cannot spin still has to read as "working", so it stays
	   drawn at full strength rather than being hidden with its animation. */
	@media (prefers-reduced-motion: reduce) {
		.v-btn {
			transition: none;
		}

		.v-btn-spinner :global(svg) {
			animation: none;
		}
	}
</style>
