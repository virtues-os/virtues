/**
 * The dots a day's cover is drawn in (DayCover.svelte): a grid of small round
 * lights over the painting. The cover lays a slightly brighter copy of the
 * picture over a slightly dimmed one and shows the bright copy only through
 * this mask, so each dot is a light on the painting and the painting still
 * shows between them.
 *
 * It is a CSS mask and not a canvas because the picture comes from your
 * server, which the app may reach on another origin, and a canvas cannot read
 * the pixels of such an image.
 */

/** How far apart the dots sit, in CSS pixels. */
export const DOT_PITCH = 4;
/** Dots along one side of the mask's tile. A smaller tile repeats often enough to show as a weave. */
const TILE_DOTS = 16;
/** A dot's radius before it is varied, in CSS pixels. */
const DOT_RADIUS = DOT_PITCH * 0.33;

/** The mask tile's side, in CSS pixels: the `mask-size` to draw it at. */
export const DOT_TILE = DOT_PITCH * TILE_DOTS;

/**
 * A dot's radius. The dots differ a little in size, because a grid of
 * identical dots is easier to see than the picture under it.
 */
export function dotRadius(x: number, y: number): number {
	// Mixed well enough that neighbors do not line up into rows or columns of one size.
	let hash = Math.imul(x, 374761393) + Math.imul(y, 668265263);
	hash = Math.imul(hash ^ (hash >>> 13), 1274126177);
	hash = (hash ^ (hash >>> 16)) >>> 0;
	return DOT_RADIUS * (0.8 + (hash % 29) / 100);
}

/** The mask as a CSS `url(...)`: one tile of dots, to repeat over the cover. */
export function dotMask(): string {
	let dots = '';
	for (let y = 0; y < TILE_DOTS; y++) {
		for (let x = 0; x < TILE_DOTS; x++) {
			const cx = x * DOT_PITCH + DOT_PITCH / 2;
			const cy = y * DOT_PITCH + DOT_PITCH / 2;
			dots += `<circle cx="${cx}" cy="${cy}" r="${dotRadius(x, y).toFixed(2)}"/>`;
		}
	}
	const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${DOT_TILE}" height="${DOT_TILE}">${dots}</svg>`;
	return `url("data:image/svg+xml,${encodeURIComponent(svg)}")`;
}
