/**
 * The background setting, resolved to a picture.
 *
 * A setting is one path that can stop at any depth: `plain`, a style
 * (`watercolors`), a collection in it (`watercolors/forest`), or one
 * picture (`watercolors/forest/birch-grove`). The empty setting is the
 * default, which the store draws as Watercolors (`DEFAULT_STYLE`,
 * lib/backgrounds/builtin.ts). A path that stops above a picture rotates daily
 * through every picture under it, shuffled, with no repeat until each has
 * shown. Light and Dark are versions of a picture, never part of the path.
 * See agents/plan/backgrounds-plan.md; the manifests come from
 * tools/backgrounds/build.py through GET /api/backgrounds.
 */

import type { DotSceneId } from './dotScenes';
import type { SceneId } from './scenes';

/** The scenes ASCII draws (lib/backgrounds/scenes.ts) and the ones Dots draws (lib/backgrounds/dotScenes.ts). */
export type { DotSceneId, SceneId };

export type Appearance = 'light' | 'dark';

export interface Variant {
	source: string;
	title: string;
	/** Mean relative luminance of the painted pixels, 0 to 1. */
	luminance: number;
	/** [x, y, w, h] as fractions: roughly where the subject is. */
	focus: [number, number, number, number];
	/** The edge left unpainted (transparent), if any. */
	fade: 'top' | 'bottom' | 'none';
	width: number;
	height: number;
	/**
	 * Format, then width as a string, then the path under
	 * /api/backgrounds/files/<style>/. Styles are built as AVIF only; a style
	 * built before that also carries WebP.
	 */
	files: Partial<Record<ImageFormat, Record<string, string>>>;
	/**
	 * Set on the dark version of a pack that has one version of each
	 * picture: it is the light one, dimmed in Dark (`--window-scene-filter`).
	 */
	dim?: boolean;
	/**
	 * The picture moving: a video that loops, by format, as a path under
	 * /api/backgrounds/files/<style>/. `files` are its still, shown while it
	 * loads, in the pickers and under Reduce motion.
	 */
	loop?: Partial<Record<LoopFormat, string>>;
}

export type ImageFormat = 'avif' | 'webp';

export type LoopFormat = 'mp4' | 'webm';

/** A video source for a picture's loop. */
export interface LoopSource {
	src: string;
	type: `video/${LoopFormat}`;
}

/**
 * A variant's loop as `<source>`s, MP4 first: every app plays H.264, and
 * WebM is there for a browser that does not.
 */
export function loopSources(v: Variant, url: (rel: string) => string): LoopSource[] {
	return (['mp4', 'webm'] as const).flatMap((format) => {
		const rel = v.loop?.[format];
		return rel ? [{ src: url(rel), type: `video/${format}` as const }] : [];
	});
}

/** A variant's files from narrowest to widest, AVIF before WebP. */
export function filesOf(v: Variant): { width: number; rel: string }[] {
	const format = v.files.avif && Object.keys(v.files.avif).length ? 'avif' : 'webp';
	return Object.entries(v.files[format] ?? {})
		.map(([w, rel]) => ({ width: Number(w), rel }))
		.sort((a, b) => a.width - b.width);
}

/** The middle of the subject, as fractions: where a crop of the picture centers. */
export function focusPoint(v: Variant): [number, number] {
	const [x, y, w, h] = v.focus;
	return [x + w / 2, y + h / 2];
}

/** The ink for words on a picture: pale or dark. */
export type SceneInk = 'light' | 'dark';

/** The brightness `--window-scene-filter` leaves in Dark, and what that does to luminance. */
export const DIM_BRIGHTNESS = 0.55;
export const DIM_LUMINANCE = DIM_BRIGHTNESS ** 2.2;

/** The ink that reads over a relative luminance. Pale ink carries a shadow, so it is kept a little past even. */
export function inkOver(luminance: number): SceneInk {
	return luminance > 0.3 ? 'dark' : 'light';
}

/** A picture of an image style: one file set per appearance. */
export interface ImagePicture {
	id: string;
	light: Variant;
	dark: Variant;
}

/**
 * A picture of a style the app draws itself: parameters for its renderer,
 * which draws them in the current theme (lib/backgrounds/renderers.ts), so
 * one picture serves Light and Dark. The style's `renderer` says how to read
 * `params`.
 */
export interface DrawnPicture<P = unknown> {
	id: string;
	title: string;
	params: P;
}

/** The renderers that draw a style themselves, by manifest `renderer`. */
export type DrawnRenderer = 'dots' | 'ascii' | 'wash' | 'gradient' | 'animated-gradient';

export interface DotsParams {
	scene: DotSceneId;
	/** Space between dots on the grid, in CSS pixels. */
	gap: number;
	/** How fast the scene moves; 1 is its natural pace. */
	speed: number;
}

export interface AsciiParams {
	scene: SceneId;
	/** Font size of a character, in CSS pixels. */
	cell: number;
	/** How fast the scene moves; 1 is its natural pace. */
	speed: number;
}

/** The tints the wash renderer draws, each a `--wash-<tint>` color in themes.css. */
export type WashTint = 'dawn' | 'sage' | 'slate' | 'dusk';

export interface WashParams {
	tint: WashTint;
}

/** The gradients the gradient renderer draws (lib/backgrounds/gradients.ts). */
export type GradientId = 'ember' | 'tide' | 'apricot' | 'meadow' | 'orchid' | 'glacier' | 'twilight' | 'sand';

export interface GradientParams {
	gradient: GradientId;
}

/** The gradients the animated-gradient renderer draws (lib/backgrounds/animatedGradients.ts). */
export type AnimatedGradientId = 'afterglow' | 'aurora' | 'abyss' | 'nocturne' | 'forge' | 'nebula' | 'lichen' | 'polar';

export interface AnimatedGradientParams {
	gradient: AnimatedGradientId;
}

export type Picture = ImagePicture | DrawnPicture;

export function isDrawn(p: Picture): p is DrawnPicture {
	return 'params' in p;
}

/** A picture's name in the current appearance. */
export function pictureTitle(p: Picture, appearance: Appearance): string {
	return isDrawn(p) ? p.title : p[appearance].title;
}

export interface Collection<P extends Picture = Picture> {
	id: string;
	title: string;
	pictures: P[];
}

interface StyleBase {
	version: 1;
	style: string;
	/** The style's name in the pickers. */
	title: string;
}

/** A style of pictures, installed on the server (tools/backgrounds/build.py). */
export interface ImageStyle extends StyleBase {
	renderer: 'image';
	collections: Collection<ImagePicture>[];
}

/** A style drawn by the app itself, shipped with it (lib/backgrounds/builtin.ts). */
export interface DrawnStyle<R extends DrawnRenderer = DrawnRenderer, P = unknown> extends StyleBase {
	renderer: R;
	collections: Collection<DrawnPicture<P>>[];
}

export type DotsStyle = DrawnStyle<'dots', DotsParams>;
export type AsciiStyle = DrawnStyle<'ascii', AsciiParams>;
export type WashStyle = DrawnStyle<'wash', WashParams>;
export type GradientStyle = DrawnStyle<'gradient', GradientParams>;
export type AnimatedGradientStyle = DrawnStyle<'animated-gradient', AnimatedGradientParams>;

export type StyleManifest = ImageStyle | DrawnStyle;

/** A style the server can download (GET /api/backgrounds, `available`). */
export interface AvailableStyle {
	style: string;
	title: string;
	bytes: number;
	/** A small picture per appearance, as `data:` URLs. */
	preview: Partial<Record<Appearance, string>>;
}

/** A download in progress (GET /api/backgrounds, `installing`). */
export interface DownloadProgress {
	received_bytes: number;
	total_bytes: number;
}

export interface Address {
	style: string;
	collection: string;
	picture: string;
}

export type Setting =
	| { kind: 'default' }
	| { kind: 'plain' }
	| { kind: 'view'; id: string }
	| { kind: 'path'; style: string; collection?: string; picture?: string };

const SEGMENT = /^[a-z0-9-]{1,64}$/;
// A skill's id is its name: 1 to 64 lowercase letters, digits and single
// hyphens (`check_name` in virtues-core/src/skill_templates/skill.rs).
const SKILL_ID = /^(?=.{1,64}$)[a-z0-9]+(?:-[a-z0-9]+)*$/;

/**
 * The first part of the setting for a skill's view. No picture style may
 * be named it (`is_style_id` in virtues-core/src/api/backgrounds.rs), or
 * that style's setting would be read as a skill's view.
 */
export const VIEW_STYLE = 'view';
/**
 * The earlier spelling of that setting, `site:<name>`. Your server rewrites
 * a stored one when it starts (`FOLLOWERS` in
 * virtues-core/src/skill_templates/former_ids.rs), and a window that has
 * not reloaded since can still write one, so both spellings are read.
 */
const EARLIER_VIEW_PREFIX = 'site:';

/** The setting for a skill's view as the background: `view/` and the skill's id. */
export const viewSetting = (id: string) => `${VIEW_STYLE}/${id}`;

const viewOf = (id: string): Setting => (SKILL_ID.test(id) ? { kind: 'view', id } : { kind: 'default' });

/** Read a stored setting. Anything malformed is the default. */
export function parseSetting(raw: unknown): Setting {
	if (typeof raw !== 'string' || raw === '') return { kind: 'default' };
	if (raw === 'plain') return { kind: 'plain' };
	if (raw.startsWith(EARLIER_VIEW_PREFIX)) return viewOf(raw.slice(EARLIER_VIEW_PREFIX.length));
	const parts = raw.split('/');
	if (parts[0] === VIEW_STYLE) return parts.length === 2 ? viewOf(parts[1]) : { kind: 'default' };
	if (parts.length > 3 || !parts.every((p) => SEGMENT.test(p))) return { kind: 'default' };
	const [style, collection, picture] = parts;
	return { kind: 'path', style, collection, picture };
}

export function formatAddress(a: Address): string {
	return `${a.style}/${a.collection}/${a.picture}`;
}

/** Every picture the setting covers, in manifest order. Empty when nothing matches. */
export function pool(styles: StyleManifest[], setting: Setting): Address[] {
	if (setting.kind !== 'path') return [];
	const out: Address[] = [];
	for (const s of styles) {
		if (s.style !== setting.style) continue;
		for (const c of s.collections) {
			if (setting.collection && c.id !== setting.collection) continue;
			for (const p of c.pictures) {
				if (setting.picture && p.id !== setting.picture) continue;
				out.push({ style: s.style, collection: c.id, picture: p.id });
			}
		}
	}
	return out;
}

/**
 * The widest part of a setting that still names pictures: the collection
 * when its picture is gone, the style when its collection is gone, or null
 * when the style has none. A style's pictures can be redrawn and renamed
 * between versions, and a setting saved before then should keep its style.
 */
export function widen(styles: StyleManifest[], setting: Setting): string | null {
	if (setting.kind !== 'path') return null;
	const { style, collection, picture } = setting;
	if (pool(styles, setting).length > 0) return [style, collection, picture].filter(Boolean).join('/');
	if (picture && pool(styles, { kind: 'path', style, collection }).length > 0) return `${style}/${collection}`;
	return pool(styles, { kind: 'path', style }).length > 0 ? style : null;
}

export function find(styles: StyleManifest[], a: Address): Picture | undefined {
	return styles
		.find((s) => s.style === a.style)
		?.collections.find((c) => c.id === a.collection)
		?.pictures.find((p) => p.id === a.picture);
}

/** Whole local days since 1970-01-01, so the picture changes at local midnight. */
export function dayNumber(date: Date): number {
	return Math.floor(Date.UTC(date.getFullYear(), date.getMonth(), date.getDate()) / 86_400_000);
}

function hash(text: string): number {
	let h = 2166136261;
	for (let i = 0; i < text.length; i++) {
		h ^= text.charCodeAt(i);
		h = Math.imul(h, 16777619);
	}
	return h >>> 0;
}

function random(seed: number): () => number {
	let t = seed;
	return () => {
		t = (t + 0x6d2b79f5) >>> 0;
		let r = Math.imul(t ^ (t >>> 15), 1 | t);
		r ^= r + Math.imul(r ^ (r >>> 7), 61 | r);
		return ((r ^ (r >>> 14)) >>> 0) / 4294967296;
	};
}

/** The order a cycle walks the pool in: a shuffle seeded by the setting and the cycle. */
function cycleOrder(n: number, key: string, cycle: number): number[] {
	const order = Array.from({ length: n }, (_, i) => i);
	const next = random(hash(`${key}:${cycle}`));
	for (let i = n - 1; i > 0; i--) {
		const j = Math.floor(next() * (i + 1));
		[order[i], order[j]] = [order[j], order[i]];
	}
	return order;
}

/**
 * The picture for a day. Days are grouped into cycles as long as the pool;
 * each cycle walks its own shuffle of the pool, so a picture shows once per
 * cycle. `key` (the setting) seeds the shuffle, so two settings over the same
 * pictures do not walk in step. A cycle never opens with the picture the one
 * before it ended on, so no picture shows two days running.
 */
export function pickForDay<T>(items: T[], key: string, day: number): T | undefined {
	const n = items.length;
	if (n === 0) return undefined;
	if (n === 1) return items[0];
	// Two pictures can only alternate without a repeat.
	if (n === 2) return items[(((day + hash(key)) % 2) + 2) % 2];
	const cycle = Math.floor(day / n);
	const order = cycleOrder(n, key, cycle);
	if (order[0] === cycleOrder(n, key, cycle - 1)[n - 1]) [order[0], order[1]] = [order[1], order[0]];
	return items[order[((day % n) + n) % n]];
}

/** A `srcset` for one format of a variant, widest last; empty when the style has no files in it. */
export function srcset(v: Variant, format: ImageFormat, url: (rel: string) => string): string {
	return Object.entries(v.files[format] ?? {})
		.map(([w, rel]) => ({ w: Number(w), rel }))
		.sort((a, b) => a.w - b.w)
		.map(({ w, rel }) => `${url(rel)} ${w}w`)
		.join(', ');
}

/** The widest file, AVIF before WebP, for the `<img>` itself. */
export function widest(v: Variant, url: (rel: string) => string): string {
	const files = filesOf(v);
	return url(files[files.length - 1].rel);
}

