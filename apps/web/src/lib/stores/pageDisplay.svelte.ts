/**
 * Page display settings — the "Aa" popover model.
 *
 * One persisted, app-wide set of reading/writing preferences for the page
 * editor: font mode, text size, heading style, and focus/typewriter mode.
 * The page's width is the same setting every page has
 * (stores/pageWidth.svelte.ts).
 * The body font and the heading font are app-wide: they set `--font-body`,
 * `--font-heading`, `--md-body-family` and `--md-heading-major-family` on
 * the root (`applyFonts`), so chat, project pages and the wiki follow them
 * as well as pages. The sidebar's rows follow the body font too
 * (`--sidebar-font`, `--sidebar-font-size`). Headings default to the serif
 * and body text to the sans.
 * Font + size are surfaced to the editor via the `--prose-family`,
 * `--prose-size`, `--prose-lh` and `--prose-scale` custom properties (see
 * lib/styles/prose.css), set on an ancestor of the editor so they cascade in.
 */

export type FontMode = "sans" | "serif" | "mono";
export type HeadingFont = "serif" | "sans";
export type TextSize = "s" | "m" | "l";
/** `flat` draws every heading at the body's size, its level marked by `#`s in the margin. */
export type HeadingMode = "sized" | "flat";

const STORAGE_KEY = "virtues-page-display";

// Serif is the article's face, at the article's size (below): the serif drawn
// at the sans's 16px reads about 13% smaller, its x-height being 0.405 of its
// size against Avenir's 0.468.
const FONT_FAMILY: Record<FontMode, string> = {
	sans: "var(--font-sans, ui-sans-serif, system-ui, -apple-system, sans-serif)",
	serif: "var(--md-article-family)",
	mono: "var(--font-mono, ui-monospace, monospace)",
};

// The faces the root variables take. The body's serif is the article's face
// (`--md-article-family`), the heading's the plain serif.
const ROOT_BODY: Record<FontMode, string> = {
	sans: "var(--font-sans)",
	serif: "var(--font-serif)",
	mono: "var(--font-mono)",
};
// The sidebar's rows follow the body font. The serif there is the cut made
// for rows beside icons (`--font-serif-ui`), a step larger, since its
// x-height is 0.405 of its size against Avenir's 0.468: 16px of it stands
// as tall as 14px of the sans. The mono's x-height is larger, so it goes a
// step smaller.
const SIDEBAR_FONT: Record<FontMode, { family: string; size: string }> = {
	sans: { family: "var(--font-sans)", size: "var(--text-label)" },
	serif: { family: "var(--font-serif-ui)", size: "var(--text-body)" },
	mono: { family: "var(--font-mono)", size: "var(--text-small)" },
};
const ROOT_HEADING: Record<HeadingFont, string> = {
	serif: "var(--font-serif)",
	sans: "var(--font-sans)",
};

const FONT_SIZE: Record<TextSize, string> = {
	s: "0.9375rem",
	m: "1rem",
	l: "1.125rem",
};

// Line-height tracks the text size and lands on a whole pixel: 24px for small
// and medium, 28px for large. Medium is chat's body line (`--md-body-lh`), so
// a page and a reply read at one rhythm. Surfaced as `--prose-lh`.
const LINE_HEIGHT: Record<TextSize, string> = {
	s: "1.5rem",
	m: "var(--md-body-lh)",
	l: "1.75rem",
};

// Serif is the wiki's article (`prose--article`): medium is its size on its
// line, small and large a step either side, each on a whole pixel (16/26,
// 19/30).
const SERIF_SIZE: Record<TextSize, string> = {
	s: "1rem",
	m: "var(--md-article-size)",
	l: "1.1875rem",
};

const SERIF_LINE_HEIGHT: Record<TextSize, string> = {
	s: "1.625rem",
	m: "var(--md-article-lh)",
	l: "1.875rem",
};

// The text size against medium, in each set: what the headings' sizes are
// multiplied by (`--prose-scale`), so a heading keeps its step above the text.
const SCALE: Record<TextSize, number> = { s: 15 / 16, m: 1, l: 18 / 16 };
const SERIF_SCALE: Record<TextSize, number> = { s: 16 / 17, m: 1, l: 19 / 17 };

interface Persisted {
	fontMode: FontMode;
	headingFont: HeadingFont;
	textSize: TextSize;
	headingMode: HeadingMode;
	focusMode: boolean;
	spellcheck: boolean;
}

const DEFAULTS: Persisted = {
	fontMode: "sans",
	headingFont: "serif",
	textSize: "m",
	headingMode: "sized",
	focusMode: false,
	spellcheck: true,
};

function load(): Persisted {
	try {
		const saved = localStorage.getItem(STORAGE_KEY);
		if (saved) return { ...DEFAULTS, ...JSON.parse(saved) };
	} catch {
		// SSR or unavailable storage — fall through to defaults
	}
	return { ...DEFAULTS };
}

class PageDisplay {
	fontMode = $state<FontMode>(DEFAULTS.fontMode);
	headingFont = $state<HeadingFont>(DEFAULTS.headingFont);
	textSize = $state<TextSize>(DEFAULTS.textSize);
	headingMode = $state<HeadingMode>(DEFAULTS.headingMode);
	focusMode = $state(DEFAULTS.focusMode);
	spellcheck = $state(DEFAULTS.spellcheck);

	constructor() {
		const p = load();
		this.fontMode = p.fontMode;
		this.headingFont = p.headingFont;
		this.textSize = p.textSize;
		this.headingMode = p.headingMode;
		this.focusMode = p.focusMode;
		this.spellcheck = p.spellcheck;
		this.applyFonts();
	}

	/**
	 * Put the body and heading fonts on the root. The defaults (sans body,
	 * serif headings) are the tokens' own values, so nothing is set for them
	 * and the stylesheet's values stand.
	 */
	private applyFonts() {
		if (typeof document === "undefined") return;
		const root = document.documentElement.style;
		const set = (name: string, value: string | null) =>
			value ? root.setProperty(name, value) : root.removeProperty(name);
		const body = this.fontMode === DEFAULTS.fontMode ? null : ROOT_BODY[this.fontMode];
		const heading = this.headingFont === DEFAULTS.headingFont ? null : ROOT_HEADING[this.headingFont];
		set("--font-body", body);
		set("--md-body-family", body);
		const sidebar = body ? SIDEBAR_FONT[this.fontMode] : null;
		set("--sidebar-font", sidebar?.family ?? null);
		set("--sidebar-font-size", sidebar?.size ?? null);
		set("--font-heading", heading);
		set("--md-heading-major-family", heading);
	}

	/** CSS value for `--prose-family`. */
	get fontFamily(): string {
		return FONT_FAMILY[this.fontMode];
	}

	/** CSS value for `--prose-size`. */
	get fontSize(): string {
		return (this.article ? SERIF_SIZE : FONT_SIZE)[this.textSize];
	}

	/** CSS value for `--prose-lh`. Tracks the text size. */
	get lineHeight(): string {
		return (this.article ? SERIF_LINE_HEIGHT : LINE_HEIGHT)[this.textSize];
	}

	/** CSS value for `--prose-scale`: the text size against its medium. */
	get scale(): number {
		return (this.article ? SERIF_SCALE : SCALE)[this.textSize];
	}

	/** Serif mode reads as an article: the page wears `prose--article`, so its tables follow too. */
	get article(): boolean {
		return this.fontMode === "serif";
	}

	private persist() {
		try {
			localStorage.setItem(
				STORAGE_KEY,
				JSON.stringify({
					fontMode: this.fontMode,
					headingFont: this.headingFont,
					textSize: this.textSize,
					headingMode: this.headingMode,
					focusMode: this.focusMode,
					spellcheck: this.spellcheck,
				}),
			);
		} catch {
			// ignore
		}
	}

	setFontMode(mode: FontMode) {
		this.fontMode = mode;
		this.applyFonts();
		this.persist();
	}

	setHeadingFont(font: HeadingFont) {
		this.headingFont = font;
		this.applyFonts();
		this.persist();
	}

	setTextSize(size: TextSize) {
		this.textSize = size;
		this.persist();
	}

	setHeadingMode(mode: HeadingMode) {
		this.headingMode = mode;
		this.persist();
	}

	toggleFocus() {
		this.focusMode = !this.focusMode;
		this.persist();
	}

	toggleSpellcheck() {
		this.spellcheck = !this.spellcheck;
		this.persist();
	}
}

export const pageDisplay = new PageDisplay();
