/**
 * Display settings: the body font, the heading font, the text size, heading
 * style, focus mode and spellcheck. Settings, Appearance and a page's "Aa"
 * popover both set them, and they are kept in this browser.
 *
 * The two fonts are app-wide. The app is drawn with two faces, `--font-sans`
 * for text and the chrome and `--font-serif` for titles, so `applyFonts`
 * sets those tokens on the root to a face fitted to take the other's place
 * (app.css, "The fonts fitted to each other's sizes"). Pages, chats, the
 * wiki, the sidebar, menus and Settings all follow. Code stays in the mono.
 *
 * Reading text that is set as an article (chat replies, wiki and day
 * articles, a serif page) reads the `--md-article-*` tokens. Those follow
 * the body font too: the serif at the article's size and line, the sans at
 * the body's.
 *
 * The text size is for reading text: pages, chat replies and wiki articles
 * (`--md-body-size`, `--md-article-size`, `--prose-scale` on the root). The
 * chrome's labels keep their size; the browser's own zoom scales those.
 *
 * The page editor also takes its face and size through `--prose-family`,
 * `--prose-size`, `--prose-lh` and `--prose-scale` (lib/styles/prose.css),
 * set on an ancestor of the editor, where a serif page reads as an article.
 */

export type FontMode = "sans" | "serif" | "mono";
export type HeadingFont = "serif" | "sans" | "mono";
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

// The face each choice puts in the app's text token and its title token.
// The defaults are the tokens' own values, so nothing is set for them.
const ROOT_BODY: Record<FontMode, string | null> = {
	sans: null,
	serif: "var(--font-fit-serif-text)",
	mono: "var(--font-fit-mono-text)",
};
const ROOT_HEADING: Record<HeadingFont, string | null> = {
	serif: null,
	sans: "var(--font-fit-sans-title)",
	mono: "var(--font-fit-mono-title)",
};

const FONT_SIZE: Record<TextSize, string> = {
	s: "0.9375rem",
	m: "1rem",
	l: "1.125rem",
};

// Line-height tracks the text size and lands on a whole pixel: 26px for small,
// 28px for medium, 32px for large, the site's open line (16 on 28). Medium is
// chat's body line (`--md-body-lh`), so a page and a reply read at one rhythm.
// Surfaced as `--prose-lh`.
const LINE_HEIGHT: Record<TextSize, string> = {
	s: "1.625rem",
	m: "var(--md-body-lh)",
	l: "2rem",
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

// An article in the sans, on the same lines as LINE_HEIGHT. Medium is a
// number here because chat sets `--md-body-lh` from the article's line, so
// naming `--md-body-lh` would refer to itself.
const SANS_ARTICLE_LINE_HEIGHT: Record<TextSize, string> = {
	s: "1.625rem",
	m: "1.75",
	l: "2rem",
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
		this.applySize();
	}

	/** Put the body and heading fonts on the root, app-wide. */
	private applyFonts() {
		if (typeof document === "undefined") return;
		const root = document.documentElement.style;
		const set = (name: string, value: string | null) =>
			value ? root.setProperty(name, value) : root.removeProperty(name);
		const body = ROOT_BODY[this.fontMode];
		const heading = ROOT_HEADING[this.headingFont];
		for (const name of ["--font-sans", "--font-body", "--md-body-family"]) set(name, body);
		for (const name of ["--font-serif", "--font-serif-ui", "--font-heading", "--md-heading-major-family"]) set(name, heading);
		// An article's text (a chat reply, the wiki, a serif page) is in the
		// body font. The serif one reads `--font-serif`, which a sans or mono
		// heading has just replaced, so the face is named outright then.
		const article =
			this.fontMode === "mono"
				? "var(--font-mono)"
				: this.fontMode === "serif"
					? heading
						? "var(--face-serif)"
						: null
					: "var(--font-sans)";
		set("--md-article-family", article);
		// Bold in a chat reply set in the serif is the serif's semibold cut
		// (prose.css, `.prose--essay`). Another body font keeps its own bold,
		// which is what prose.css draws while these two are unset.
		const serif = this.fontMode === "serif";
		set("--md-article-strong-family", serif ? "var(--font-serif-lead)" : null);
		set("--md-article-strong-weight", serif ? "600" : null);
	}

	/** Put the text size on the root, for reading text everywhere. */
	private applySize() {
		if (typeof document === "undefined") return;
		const root = document.documentElement.style;
		const set = (name: string, value: string | null) =>
			value ? root.setProperty(name, value) : root.removeProperty(name);
		const medium = this.textSize === DEFAULTS.textSize;
		set("--md-body-size", medium ? null : FONT_SIZE[this.textSize]);
		// The article's size and line are the serif's. In the sans an article
		// is set at the body's size on the body's line.
		if (this.fontMode === "sans") {
			set("--md-article-size", FONT_SIZE[this.textSize]);
			set("--md-article-lh", SANS_ARTICLE_LINE_HEIGHT[this.textSize]);
		} else {
			set("--md-article-size", medium ? null : SERIF_SIZE[this.textSize]);
			set("--md-article-lh", null);
		}
		set("--prose-scale", medium ? null : String(SCALE[this.textSize]));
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
		this.applySize();
		this.persist();
	}

	setHeadingFont(font: HeadingFont) {
		this.headingFont = font;
		this.applyFonts();
		this.persist();
	}

	setTextSize(size: TextSize) {
		this.textSize = size;
		this.applySize();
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
