<script lang="ts">
	import Icon from "$lib/components/Icon.svelte";

	/**
	 * The one icon-only button — a square control that carries a glyph and no
	 * words: a close, a toggle, a step, a `···`.
	 *
	 * It exists because `Button` deliberately refuses this shape. `Button`
	 * keeps `children` required so an accessible name can never go missing,
	 * and that is the right call there — but it left 59 icon-only call sites
	 * with nowhere to go, and all 59 hand-rolled their own. A triage on
	 * 2026-09-16 found ONE control drawn seventeen ways: ten box sizes (16,
	 * 18, 20, 24, 26, 28, 30, 32, 36, 44) and six radii (4, 6, 8, 10, 999px,
	 * `--radius-full`). Nine of those ten rows violate design.md, "Radius",
	 * which allows `{0, 6px, 12px, 50%, a pill}` and nothing else.
	 *
	 * None of that variance was a decision. It is what happens when a shape is
	 * copied rather than named — the same sentence §6 already writes about the
	 * 22 hand-rolled card blocks.
	 *
	 * WHAT COLLAPSED, and to what:
	 *
	 *   size    three, from design.md, "Controls": `control` (34px, the
	 *           default), `nested` (20px, a control inside a card, row or
	 *           field) and `touch` (44px, chrome made for a thumb).
	 *   radius  6px at every size. Six radii, one answer — the shell's radius
	 *           (design.md), and already the plurality of what shipped.
	 *   ink     `--color-foreground-muted`, the same ink `Button variant="ghost"`
	 *           uses. The tree was split between `-muted` and `-subtle` with no
	 *           rule behind the split.
	 *   ground  `--hover-bg` / `--active-bg`, the foreground-mix ramp. Four of
	 *           the hand-rolled hovers reached for `--color-background-hover`
	 *           or `--color-surface-elevated` instead, which BOTH bridge to
	 *           `--surface-elevated` — a 3-4% step that reads as nothing
	 *           happening. design.md names that exact bug as having shipped
	 *           twice; do not reintroduce it.
	 *
	 * `variant` borrows `Button`'s vocabulary on purpose, rather than the
	 * `ghost | quiet | danger` this was drafted with. Two primitives that name
	 * the same job differently is the disease this whole pass exists to end:
	 * a bordered control on a surface is `secondary` in `Button`, so it is
	 * `secondary` here, and there is nothing left for "quiet" to mean that
	 * `ghost` does not already say.
	 *
	 *   ghost      a control in chrome; nothing on the desk may out-shout the
	 *              page (design.md). 15 of the 19 surveyed sites.
	 *   secondary  a real control that needs an edge to be findable — a
	 *              toolbar affordance sitting on the page rather than in the
	 *              chrome. 2 sites.
	 *   danger     destroys something.
	 *
	 * `label` is required and feeds BOTH `aria-label` and `title`, for the
	 * reason `Button`'s `children` is required: an icon with no accessible
	 * name is a button that announces itself as "button", and the only way to
	 * make that impossible to get wrong is to leave no way to express it. A
	 * `<title>` on the icon would not do it — the glyph is `aria-hidden`.
	 *
	 * `pressed` is a toggle that is ON, and it is drawn in `--color-primary`
	 * because grammar §5 gives the accent exactly two meanings — *now* and
	 * *pressable* — and a lit toggle is *now*. Four of the five hand-rolled
	 * toggle states had already arrived at the accent independently.
	  *
 * FORWARDING A CLASS: a Tailwind layout utility passed as `class` is silently
 * EATEN. Svelte compiles this component's scoped rules as `.v-iconbtn.svelte-HASH`
 * (specificity 0,2,0) while Tailwind sits in `@layer utilities`, which loses to
 * unlayered CSS outright — so any utility setting a property declared below
 * (`margin`, `padding`, `display`, `border`, `border-radius`, `background`, `color`) dies with no warning. Put layout on a
 * WRAPPER element, never on this component. Utilities for properties this
 * component does not declare do pass through.
 */
	let {
		icon,
		label,
		size = "control",
		variant = "ghost",
		pressed,
		expanded,
		haspopup,
		controls,
		shortcut,
		disabled = false,
		type = "button",
		onclick,
		class: className = "",
	}: {
		/** An iconify name, e.g. `mynaui:x`. */
		icon: string;
		/**
		 * The accessible name — what the button DOES, as a verb where there is
		 * one ("Close", "Add filter"). Becomes `aria-label` and `title`.
		 */
		label: string;
		/** 34px, 20px inside a card, row or field, or 44px for a thumb. `touch` is a painted size, not a hit area; see the CSS. */
		size?: "control" | "nested" | "touch";
		variant?: "ghost" | "secondary" | "danger";
		/** A toggle's state. Renders `aria-pressed`; omit entirely for a plain button. */
		pressed?: boolean;
		/** For a disclosure or popover trigger: renders `aria-expanded`. */
		expanded?: boolean;
		/** For a popover trigger: renders `aria-haspopup`. */
		haspopup?: "menu" | "listbox" | "tree" | "grid" | "dialog" | true;
		/** The id of what the trigger opens: renders `aria-controls`. */
		controls?: string;
		/**
		 * The key that does the same thing, as the platform writes it ("⌘B").
		 * Shown after the label in the tooltip and said by `aria-keyshortcuts`,
		 * so the accessible name stays the verb alone.
		 */
		shortcut?: string;
		disabled?: boolean;
		type?: "button" | "submit" | "reset";
		onclick?: (e: MouseEvent) => void;
		class?: string;
	} = $props();
</script>

<button
	{type}
	class="v-iconbtn {className}"
	data-size={size}
	data-variant={variant}
	{disabled}
	title={shortcut ? `${label} (${shortcut})` : label}
	aria-label={label}
	aria-keyshortcuts={shortcut}
	aria-pressed={pressed}
	aria-expanded={expanded}
	aria-haspopup={haspopup}
	aria-controls={controls}
	{onclick}
>
	<!-- The glyph is decoration: `label` above is the whole accessible name, so
	     letting the icon contribute one would double it. -->
	<Icon {icon} width="1em" height="1em" aria-hidden="true" />
</button>

<style>
	.v-iconbtn {
		position: relative;
		display: inline-flex;
		align-items: center;
		justify-content: center;
		flex-shrink: 0;
		padding: 0;
		border: 1px solid transparent;
		/* A circle at every size, as the website draws an icon beside a
		   label (design.md, "Radius"). */
		border-radius: var(--radius-full);
		background: transparent;
		color: var(--color-foreground-muted);
		font-family: var(--font-sans);
		cursor: pointer;
		/* We paint our own :active ground; the platform's gray flash on touch
		   would land a beat later and in a color no theme chose. */
		-webkit-tap-highlight-color: transparent;
		/* The shell's press (design.md, Motion): a hover comes on fast and goes
		   off slow; a press sinks the square to 94% at once and it springs
		   back when you let go. */
		transition:
			background-color var(--motion-hover-out) var(--ease-premium),
			border-color var(--motion-hover-out) var(--ease-premium),
			color var(--motion-hover-out) var(--ease-premium),
			transform var(--motion-release) var(--ease-premium);
	}

	.v-iconbtn:hover:not(:disabled) {
		transition-duration: var(--motion-hover-in), var(--motion-hover-in), var(--motion-hover-in), var(--motion-release);
	}

	.v-iconbtn:active:not(:disabled) {
		transform: scale(var(--press-scale));
		transition-duration: var(--motion-press);
	}

	/* An inline SVG sits on the text baseline and hangs a descender's worth of
	   space below it; `block` takes it off the baseline so the flex box centers
	   the glyph on the square instead of on its own line box. (Button.svelte
	   carries the same note, for the same reason.) */
	.v-iconbtn :global(svg) {
		display: block;
	}

	.v-iconbtn:disabled {
		opacity: 0.5;
		cursor: not-allowed;
	}

	/* Sizes (design.md, "Controls"). */
	.v-iconbtn[data-size="nested"] {
		width: var(--control-nested-h);
		height: var(--control-nested-h);
		font-size: 14px;
	}

	.v-iconbtn[data-size="control"] {
		width: var(--control-h);
		height: var(--control-h);
		font-size: 16px;
	}

	.v-iconbtn[data-size="touch"] {
		width: var(--control-touch-h);
		height: var(--control-touch-h);
		font-size: 20px;
	}

	/* THE TOUCH FLOOR. Grammar §6: "Touch targets move INTO the control, not
	   around it" — the 44pt floor is cleared by the thing you press, not by
	   the space beside it. §6 gets there by having the row zero its padding
	   and the button take it, which needs the row's cooperation and therefore
	   cannot live in a primitive.

	   So the hit area grows without the painted box growing: a transparent
	   pseudo-element centered on the control, at least 44px square. Layout is
	   untouched, so a 20px tab-close stays 20px in its dense row and nothing
	   reflows — but on a phone or tablet it is a 44pt target rather than a
	   20pt one. That is why `touch` is a size and ALSO why it is not the
	   whole answer: `touch` is for chrome that should be VISIBLY 44px (the
	   mobile bar, the drawer's close), and this rule is for every control
	   that merely has to be pressable by a thumb.

	   The caveat, so it is not rediscovered: two of these closer together than
	   44px have overlapping halos, and the later one in the DOM takes the
	   overlap. A row of icon buttons meant for a phone wants `touch` and real
	   spacing, not this. */
	@media (pointer: coarse) {
		.v-iconbtn::after {
			content: "";
			position: absolute;
			top: 50%;
			left: 50%;
			width: max(100%, 44px);
			height: max(100%, 44px);
			transform: translate(-50%, -50%);
		}
	}

	/* Chrome. design.md: nothing on the desk may out-shout the page, so this
	   carries no ground and no edge until you reach for it. */
	.v-iconbtn[data-variant="ghost"]:hover:not(:disabled) {
		background: var(--hover-bg);
		color: var(--color-foreground);
	}

	.v-iconbtn[data-variant="ghost"]:active:not(:disabled) {
		background: var(--press-bg);
	}

	.v-iconbtn[data-variant="secondary"] {
		background: var(--color-surface);
		border-color: var(--color-border);
		color: var(--color-foreground-muted);
	}

	.v-iconbtn[data-variant="secondary"]:hover:not(:disabled) {
		background: var(--hover-bg);
		border-color: var(--color-border-strong);
		color: var(--color-foreground);
	}

	.v-iconbtn[data-variant="secondary"]:active:not(:disabled) {
		background: var(--press-bg);
	}

	/* Destroys something. Quiet until touched — an always-red icon in a
	   toolbar states the severity before anything is at stake, and §5 asks a
	   condition to be said once, where it can be acted on. */
	.v-iconbtn[data-variant="danger"]:hover:not(:disabled) {
		background: var(--hover-bg);
		color: var(--color-error);
	}

	.v-iconbtn[data-variant="danger"]:active:not(:disabled) {
		background: var(--press-bg);
	}

	/* A toggle that is ON. The accent means *now* (§5), and it outranks the
	   variant's own ink — a pressed danger toggle is still "on". */
	.v-iconbtn[aria-pressed="true"]:not(:disabled) {
		background: var(--active-bg);
		color: var(--color-primary);
	}

	.v-iconbtn[aria-pressed="true"]:hover:not(:disabled) {
		color: var(--color-primary);
	}

	@media (prefers-reduced-motion: reduce) {
		.v-iconbtn {
			transition: none;
		}

		.v-iconbtn:active:not(:disabled) {
			transform: none;
		}
	}
</style>
