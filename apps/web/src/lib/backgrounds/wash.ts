/**
 * The wash style's thumbnail: the same tint WashField.svelte draws, as a
 * still for a picker card. The tints are theme colors (`--wash-<tint>` in
 * themes.css), read here from the page since a canvas cannot resolve a
 * variable.
 */
import type { WashParams } from './resolve';

const previews = new Map<string, string>();

/** A still of a wash as a `data:` URL: the tint rising from the bottom of the desk color. Cached per picture and theme. */
export function washPreview(id: string, p: WashParams, dark: boolean, width = 320, height = 160): string {
	const key = `${id}:${dark ? 'dark' : 'light'}`;
	const cached = previews.get(key);
	if (cached) return cached;
	if (typeof document === 'undefined') return '';
	const canvas = document.createElement('canvas');
	canvas.width = width;
	canvas.height = height;
	const ctx = canvas.getContext('2d');
	if (!ctx) return '';
	const styles = getComputedStyle(document.documentElement);
	const desk = styles.getPropertyValue('--desk').trim();
	const tint = styles.getPropertyValue(`--wash-${p.tint}`).trim();
	if (!desk || !tint) return '';
	ctx.fillStyle = desk;
	ctx.fillRect(0, 0, width, height);
	const fade = ctx.createLinearGradient(0, height, 0, height * 0.1);
	fade.addColorStop(0, tint);
	fade.addColorStop(1, desk);
	ctx.fillStyle = fade;
	ctx.fillRect(0, 0, width, height);
	const url = canvas.toDataURL('image/png');
	previews.set(key, url);
	return url;
}
