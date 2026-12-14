/**
 * The keyboard shortcut registry.
 *
 * One `keydown` listener for the whole app, fed by declarative bindings, so
 * that:
 *
 *  · shortcuts are discoverable — `shortcuts.all` is the cheat sheet, and it
 *    can't drift from what actually fires, because it *is* what fires;
 *  · modifiers match exactly. The hand-rolled chain this replaces tested
 *    `metaKey && key === 's'` without excluding Shift, so ⌘⇧S quietly
 *    collapsed the sidebar on its way to whatever the user meant;
 *  · conflicts are detectable rather than decided by source order — two
 *    bindings on the same chord now warn in dev instead of silently both
 *    firing;
 *  · rebinding later is a data change, not a refactor.
 *
 * Component-local handlers (a modal's Escape, an editor's Tab) deliberately
 * stay where they are. They're scoped to a focused thing and are correct as
 * local listeners; only *global* shortcuts belong here. The registry listens
 * first (capture, on the window), so a global chord means the same thing
 * everywhere: ⌘K is Ask or search even inside a page's editor, which has no
 * way to take it over.
 */

import { isAppleKeyboard, isTauri } from '$lib/utils/platform';
import { inComposition } from '$lib/utils/ime';

/** Canonical chord: lowercase parts, `mod` for ⌘/Ctrl, `+`-joined. */
export type Chord = string;

export interface Shortcut {
	/** Stable id, also the dedupe key. */
	id: string;
	/** e.g. `mod+k`, `mod+shift+n`. `mod` is ⌘ on Apple, Ctrl elsewhere. */
	keys: Chord;
	/** Shown in the cheat sheet. Imperative: "New chat", not "Creates a chat". */
	label: string;
	/** Cheat-sheet grouping. */
	group?: string;
	run: (event: KeyboardEvent) => void;
	/**
	 * Fire while a text field has focus. Defaults to true for `mod` chords
	 * (⌘K must work mid-sentence) and false otherwise, so bare-key shortcuts
	 * can never eat someone's typing.
	 */
	allowInInput?: boolean;
	/** Skip preventDefault — rare; only when the browser default is wanted too. */
	passive?: boolean;
	/**
	 * Only while this holds, as tabs on top's keys (⌘W closes the tab while
	 * the strip shows, and opens the Wiki otherwise). A binding whose `when`
	 * holds wins over one on the same chord with no `when`.
	 */
	when?: () => boolean;
}

const MODIFIERS = ['mod', 'meta', 'ctrl', 'alt', 'shift'] as const;

/**
 * Physical punctuation keys by `code`, so a binding can say `]` and still match
 * when Shift turns the emitted `key` into `}`. Without this, `mod+shift+]`
 * could never fire.
 */
const PUNCTUATION: Record<string, string> = {
	BracketLeft: '[',
	BracketRight: ']',
	Comma: ',',
	Period: '.',
	Slash: '/',
	Backslash: '\\',
	Semicolon: ';',
	Quote: "'",
	Backquote: '`',
	Minus: '-',
	Equal: '=',
};

/** Normalise so `Mod+Shift+N`, `shift+mod+n` and `mod+shift+n` are one chord. */
function normalize(keys: Chord): Chord {
	const parts = keys
		.toLowerCase()
		.split('+')
		.map((p) => p.trim())
		.filter(Boolean);

	const mods = MODIFIERS.filter((m) => parts.includes(m));
	const rest = parts.filter((p) => !MODIFIERS.includes(p as never)).sort();
	return [...mods, ...rest].join('+');
}

/**
 * Chords a desktop browser keeps for its own tabs and windows: the page never
 * sees them. Measured in Chrome and Safari on a Mac on 2026-12-13. Firefox
 * was not measured and gets the same list as Chrome. Ctrl-Tab is `mod+tab`
 * off an Apple keyboard, and ⌘Tab is the Mac's app switcher, so both
 * spellings are here. Off a Mac the same chords are left off, which can only
 * hide a key that works, never offer one that doesn't.
 */
const BROWSERS_KEEP: readonly Chord[] = [
	'mod+t',
	'mod+shift+t',
	'mod+w',
	'mod+n',
	'mod+shift+n',
	'mod+shift+[',
	'mod+shift+]',
	'ctrl+tab',
	'ctrl+shift+tab',
	'mod+tab',
	'mod+shift+tab',
].map(normalize);

/** Safari also keeps ⌘, (its Settings), ⇧⌘H (its Home page) and ⌘9 (its last tab). */
const SAFARI_ALSO_KEEPS: readonly Chord[] = ['mod+,', 'mod+shift+h', 'mod+9'].map(normalize);

/** Where the page runs: the Mac or iPhone app, which no browser wraps, Safari, or another browser. */
export type Host = 'app' | 'safari' | 'browser';

/** Whether pressing `keys` reaches the page in `host`. */
export function reachesPage(keys: Chord, host: Host): boolean {
	if (host === 'app') return true;
	const chord = normalize(keys);
	return !BROWSERS_KEEP.includes(chord) && !(host === 'safari' && SAFARI_ALSO_KEEPS.includes(chord));
}

function currentHost(): Host {
	if (isTauri) return 'app';
	const ua = typeof navigator === 'undefined' ? '' : navigator.userAgent;
	return /Safari\//.test(ua) && !/Chrome|Chromium|CriOS|Edg|Firefox|FxiOS/.test(ua) ? 'safari' : 'browser';
}

const HOST = currentHost();

/** The chord an event represents, in the same normal form. */
function chordOf(event: KeyboardEvent): Chord {
	const parts: string[] = [];

	// `mod` is the platform's primary accelerator. Matching it to the physical
	// key (meta on Apple, ctrl elsewhere) means one binding covers both.
	const modPressed = isAppleKeyboard ? event.metaKey : event.ctrlKey;
	if (modPressed) parts.push('mod');
	if (!isAppleKeyboard && event.metaKey) parts.push('meta');
	if (isAppleKeyboard && event.ctrlKey) parts.push('ctrl');
	if (event.altKey) parts.push('alt');
	if (event.shiftKey) parts.push('shift');

	// `event.key` shifts with modifiers ("N" vs "n", "†" for ⌥T on macOS, "}"
	// for ⇧]), so the chord is keyed off physical position via `code` where we
	// can get it. Falls back to `key` for synthetic events and everything not
	// covered below.
	let base = '';
	if (event.code?.startsWith('Key')) base = event.code.slice(3).toLowerCase();
	else if (event.code?.startsWith('Digit')) base = event.code.slice(5);
	else if (event.code && event.code in PUNCTUATION) base = PUNCTUATION[event.code];
	else if (event.key) base = event.key.toLowerCase();

	if (base) parts.push(base);
	return parts.join('+');
}

/** Whether a key's target is somewhere you type: a field, or editable text. */
export function isTextEntry(target: EventTarget | null): boolean {
	if (!(target instanceof HTMLElement)) return false;
	if (target.isContentEditable) return true;
	const tag = target.tagName;
	if (tag === 'TEXTAREA' || tag === 'SELECT') return true;
	if (tag !== 'INPUT') return false;
	// Checkboxes and buttons aren't text entry — shortcuts should still fire.
	const type = (target as HTMLInputElement).type;
	return !['checkbox', 'radio', 'button', 'submit', 'reset', 'range'].includes(type);
}

class ShortcutRegistry {
	#shortcuts = $state<Shortcut[]>([]);
	#listening = false;

	/** Everything currently bound — the cheat sheet's data source. */
	get all(): Shortcut[] {
		return this.#shortcuts;
	}

	/**
	 * Bind shortcuts; returns an unregister for onMount teardown. Re-registering
	 * the same id replaces it, so hot reload doesn't stack duplicates.
	 */
	register(...shortcuts: Shortcut[]): () => void {
		const ids = new Set(shortcuts.map((s) => s.id));
		this.#shortcuts = [...this.#shortcuts.filter((s) => !ids.has(s.id)), ...shortcuts];

		if (import.meta.env.DEV) {
			const seen = new Map<Chord, string>();
			for (const s of this.#shortcuts) {
				// A binding with `when` shares its chord on purpose.
				if (s.when) continue;
				const chord = normalize(s.keys);
				const prior = seen.get(chord);
				if (prior && prior !== s.id) {
					console.warn(
						`[shortcuts] "${chord}" is bound by both "${prior}" and "${s.id}" — ` +
							`both will fire, in registration order.`,
					);
				}
				seen.set(chord, s.id);
			}
		}

		this.#listen();
		return () => {
			this.#shortcuts = this.#shortcuts.filter((s) => !ids.has(s.id));
		};
	}

	/** Render a chord for display: `mod+shift+n` → `⌘⇧N` / `Ctrl+Shift+N`. */
	format(keys: Chord): string {
		const parts = normalize(keys).split('+');
		const glyphs: Record<string, string> = isAppleKeyboard
			? { mod: '⌘', meta: '⌘', ctrl: '⌃', alt: '⌥', shift: '⇧' }
			: { mod: 'Ctrl', meta: 'Win', ctrl: 'Ctrl', alt: 'Alt', shift: 'Shift' };

		const rendered = parts.map((p) => glyphs[p] ?? p.toUpperCase());
		return isAppleKeyboard ? rendered.join('') : rendered.join('+');
	}

	/**
	 * A key offered beside a control, as a tooltip or a menu row shows it:
	 * `format`, or nothing where the browser keeps the chord for itself
	 * (`reachesPage`). A sentence that names a key uses `format`.
	 */
	hint(keys: Chord): string | undefined {
		return reachesPage(keys, HOST) ? this.format(keys) : undefined;
	}

	#listen() {
		if (this.#listening || typeof window === 'undefined') return;
		this.#listening = true;
		window.addEventListener('keydown', this.#onKeydown, { capture: true });
	}

	#onKeydown = (event: KeyboardEvent) => {
		// Mid-composition (IME) keystrokes belong to the input method.
		if (inComposition(event)) return;

		const chord = chordOf(event);
		const inText = isTextEntry(event.target);

		const fits = (s: Shortcut) => {
			if (normalize(s.keys) !== chord) return false;
			const hasMod = normalize(s.keys).startsWith('mod');
			return !inText || (s.allowInInput ?? hasMod);
		};
		const match =
			this.#shortcuts.find((s) => s.when && fits(s) && s.when()) ??
			this.#shortcuts.find((s) => !s.when && fits(s));
		if (!match) return;
		if (!match.passive) event.preventDefault();
		match.run(event);
	};
}

export const shortcuts = new ShortcutRegistry();
