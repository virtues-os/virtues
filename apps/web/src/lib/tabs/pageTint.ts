/**
 * A web page lends its own color to the tab you are on in tabs on top and
 * to the header above it, as Safari and Dia do. The color is the one the
 * page names for itself (`<meta name="theme-color">`), which the Mac
 * browser core sends (`webPages.colorOf`). A page that names none, and
 * every Virtues page, keeps the card's own paper.
 *
 * The page picks the color; this picks the ink that reads on it: white,
 * or near black where black reads better.
 */
import { contrast, luminance, type RGBA } from '$lib/design/color';
import { webPages } from '$lib/stores/webPages.svelte';

const WHITE: RGBA = { r: 255, g: 255, b: 255, a: 1 };
const BLACK: RGBA = { r: 0, g: 0, b: 0, a: 1 };
/** The ink on a pale color, as an `rgb()` triple. */
const DARK_INK = '29 29 31';
const LIGHT_INK = '255 255 255';
/**
 * Colors this near black or white sit too close to one of the desks to
 * show their own outline, so the tab keeps the card's edge.
 */
const NEAR_BLACK = 0.02;
const NEAR_WHITE = 0.8;

function parseHex(color: string): RGBA | null {
	const m = /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(color);
	return m ? { r: parseInt(m[1], 16), g: parseInt(m[2], 16), b: parseInt(m[3], 16), a: 1 } : null;
}

/** A surface in the page's color: its paper, and the ink, hover and press of what stands on it. */
export interface Tint {
	paper: string;
	ink: string;
	muted: string;
	hover: string;
	press: string;
	/** Near black or white: the tab keeps the card's edge, as the card does. */
	edge: boolean;
}

/** The tint for a color the page names, or null for none. */
export function tintOf(color: string | null): Tint | null {
	const rgb = color ? parseHex(color) : null;
	if (!color || !rgb) return null;
	const ink = contrast(BLACK, rgb) > contrast(WHITE, rgb) ? DARK_INK : LIGHT_INK;
	return {
		paper: color,
		ink: `rgb(${ink})`,
		muted: `rgb(${ink} / 0.68)`,
		hover: `rgb(${ink} / 0.1)`,
		press: `rgb(${ink} / 0.16)`,
		edge: luminance(rgb) < NEAR_BLACK || luminance(rgb) > NEAR_WHITE,
	};
}

/** The tint of the page a tab shows: its web page's color, or none. */
export function tabTint(route: string): Tint | null {
	return tintOf(webPages.colorOf(route));
}
