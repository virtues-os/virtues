/**
 * Looks: a look is a set of appearance choices picked together in
 * Settings, Appearance (agents/plan/appearance-lab-plan.md). It names the
 * theme, the accent, both fonts, the text size, the background and the glass.
 * The app ships four, and you can save or import more; those are stored on
 * the profile (`ui_preferences.looks`).
 *
 * "Yours" is the look you made by changing things, kept in this browser so
 * trying another look does not lose it. It exists while your settings match
 * no named look.
 */
import { isAccent, isValidTheme, type Accent, type ThemeChoice } from '$lib/utils/theme';
import { DEFAULT_STYLE } from '$lib/backgrounds/builtin';
import { parseSetting, siteSetting } from '$lib/backgrounds/resolve';
import type { FontMode, HeadingFont, TextSize } from '$lib/stores/pageDisplay.svelte';

/** The choices a look sets. */
export interface LookValues {
	theme: ThemeChoice;
	accent: Accent;
	headingFont: HeadingFont;
	bodyFont: FontMode;
	textSize: TextSize;
	/** The background setting (lib/backgrounds/resolve.ts); empty is the default. */
	background: string;
	/** Whether the painting shows through the glass. */
	glass: boolean;
}

export interface Look extends LookValues {
	id: string;
	name: string;
}

/** The card for the look you made yourself. */
export const YOURS_ID = 'yours';

export const BUILTIN_LOOKS: readonly Look[] = [
	{ id: 'light', name: 'Light', theme: 'oxford', accent: 'navy', headingFont: 'serif', bodyFont: 'sans', textSize: 'm', background: '', glass: true },
	{ id: 'dark', name: 'Dark', theme: 'asgard', accent: 'navy', headingFont: 'serif', bodyFont: 'sans', textSize: 'm', background: '', glass: true },
	{ id: 'reading-room', name: 'Reading room', theme: 'oxford', accent: 'teal', headingFont: 'serif', bodyFont: 'serif', textSize: 'l', background: 'wash/dawn', glass: true },
	{ id: 'terminal', name: 'Terminal', theme: 'asgard', accent: 'graphite', headingFont: 'mono', bodyFont: 'mono', textSize: 'm', background: 'ascii', glass: false },
];

/**
 * Read a glass value from a look or a settings change. Glass had four
 * levels before it became a switch, and saved looks and Changed lately
 * still carry them: None is off, Low, Medium and High are on.
 */
export function glassOn(value: unknown): boolean | null {
	if (typeof value === 'boolean') return value;
	if (value === 'none') return false;
	if (value === 'low' || value === 'medium' || value === 'high') return true;
	return null;
}

const KEYS = ['theme', 'accent', 'headingFont', 'bodyFont', 'textSize', 'background', 'glass'] as const satisfies readonly (keyof LookValues)[];

const FONTS: readonly string[] = ['serif', 'sans', 'mono'];
const SIZES: readonly string[] = ['s', 'm', 'l'];

/** The look's choices alone, without its id and name. */
export function valuesOf(look: LookValues): LookValues {
	return {
		theme: look.theme,
		accent: look.accent,
		headingFont: look.headingFont,
		bodyFont: look.bodyFont,
		textSize: look.textSize,
		background: look.background,
		glass: look.glass,
	};
}

export function sameLook(a: LookValues, b: LookValues): boolean {
	return KEYS.every((k) => a[k] === b[k]);
}

/** The named look these choices are, or `YOURS_ID` when they match none. */
export function activeLookId(now: LookValues, looks: readonly Look[]): string {
	return looks.find((l) => sameLook(l, now))?.id ?? YOURS_ID;
}

/**
 * A background setting in the one spelling a look keeps, or null when it
 * is not a setting. The default and the style it draws are one choice, so
 * both are the empty setting. Two looks with the same background then
 * compare equal however the setting was written.
 */
export function canonicalBackground(raw: unknown): string | null {
	if (typeof raw !== 'string' || raw.length > 200) return null;
	if (raw === '') return '';
	const setting = parseSetting(raw);
	if (setting.kind === 'default') return null;
	if (setting.kind === 'plain') return 'plain';
	if (setting.kind === 'site') return siteSetting(setting.id);
	const path = [setting.style, setting.collection, setting.picture].filter(Boolean).join('/');
	return path === DEFAULT_STYLE ? '' : path;
}

/**
 * Read a look's choices from stored or imported data. Anything that is not
 * a full set of valid choices is refused. The background is a setting the
 * background store resolves, and one that names a style it does not have
 * draws the default.
 */
export function parseValues(raw: unknown): LookValues | null {
	const o = raw as Record<string, unknown> | null;
	if (!o || typeof o !== 'object') return null;
	const { theme, accent, headingFont, bodyFont, textSize, background, glass } = o;
	if (typeof theme !== 'string' || !isValidTheme(theme)) return null;
	if (!isAccent(accent)) return null;
	if (typeof headingFont !== 'string' || !FONTS.includes(headingFont)) return null;
	if (typeof bodyFont !== 'string' || !FONTS.includes(bodyFont)) return null;
	if (typeof textSize !== 'string' || !SIZES.includes(textSize)) return null;
	const place = canonicalBackground(background);
	if (place === null) return null;
	const glassIsOn = glassOn(glass);
	if (glassIsOn === null) return null;
	return {
		theme,
		accent,
		headingFont: headingFont as HeadingFont,
		bodyFont: bodyFont as FontMode,
		textSize: textSize as TextSize,
		background: place,
		glass: glassIsOn,
	};
}

const MAX_NAME = 40;

/** A stored or imported look, or null when it is not one. */
export function parseLook(raw: unknown): Look | null {
	const values = parseValues(raw);
	const o = raw as Record<string, unknown> | null;
	if (!values || !o) return null;
	const name = typeof o.name === 'string' ? o.name.trim().slice(0, MAX_NAME) : '';
	if (!name) return null;
	const id = typeof o.id === 'string' && /^[a-z0-9-]{1,60}$/.test(o.id) ? o.id : slug(name);
	return { id, name, ...values };
}

/**
 * The saved looks in a profile's `ui_preferences.looks`. One that does not
 * parse is dropped, and so is one with the same choices as a built-in look
 * or an earlier saved one: the page marks the first look your settings
 * match, so a second with the same choices could never be picked or
 * removed.
 */
export function parseLooks(raw: unknown): Look[] {
	if (!Array.isArray(raw)) return [];
	const seen = new Set<string>();
	const out: Look[] = [];
	for (const item of raw) {
		const look = parseLook(item);
		if (!look || seen.has(look.id) || isBuiltinId(look.id)) continue;
		if (BUILTIN_LOOKS.some((l) => sameLook(l, look)) || out.some((l) => sameLook(l, look))) continue;
		seen.add(look.id);
		out.push(look);
	}
	return out;
}

export function isBuiltinId(id: string): boolean {
	return id === YOURS_ID || BUILTIN_LOOKS.some((l) => l.id === id);
}

function slug(name: string): string {
	return (
		name
			.toLowerCase()
			.replace(/[^a-z0-9]+/g, '-')
			.replace(/^-+|-+$/g, '')
			.slice(0, 48) || 'look'
	);
}

/** A new look from these choices, with an id no other look has. */
export function nameLook(name: string, values: LookValues, taken: readonly Look[]): Look | null {
	const clean = name.trim().slice(0, MAX_NAME);
	if (!clean) return null;
	const base = slug(clean);
	let id = base;
	for (let n = 2; isBuiltinId(id) || taken.some((l) => l.id === id); n++) id = `${base}-${n}`;
	return { id, name: clean, ...valuesOf(values) };
}

/** The file a look is exported as. */
export function exportLook(look: Look): string {
	return JSON.stringify({ virtues_look: 1, name: look.name, ...valuesOf(look) }, null, '\t');
}

/**
 * A look from an exported file's text, or null when the file is not one.
 * A file can only pick among the choices the page offers everyone: a
 * skill's view as the background names something on one person's server,
 * so an imported look gets the default background in its place.
 */
export function importLook(text: string, taken: readonly Look[]): Look | null {
	let raw: unknown;
	try {
		raw = JSON.parse(text);
	} catch {
		return null;
	}
	const values = parseValues(raw);
	const name = (raw as { name?: unknown } | null)?.name;
	if (!values || typeof name !== 'string') return null;
	if (parseSetting(values.background).kind === 'site') values.background = '';
	return nameLook(name, values, taken);
}
