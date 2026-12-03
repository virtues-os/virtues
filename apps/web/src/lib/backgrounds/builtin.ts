/**
 * Styles the app ships with: Dots and ASCII, which it draws itself
 * (agents/plan/backgrounds-plan.md, "Moving styles"), and the starter part
 * of Watercolors, whose pictures are in static/backgrounds/. They resolve
 * like any installed style (lib/backgrounds/resolve.ts), and the store lists
 * them before the server's.
 *
 * A starter is the first picture of each collection of a style the server
 * downloads (tools/backgrounds/starter.py cuts it). It is there so a new
 * server can show that style during Setup, before its account can download
 * anything. Once the server has the whole style, the server's copy takes the
 * starter's place (agents/build/backgrounds.md, "The starter set").
 */
import { filesOf, type AsciiStyle, type DotsStyle, type ImageStyle, type StyleManifest } from './resolve';
import watercolorsStarter from './watercolors-starter.json';

export const DOTS: DotsStyle = {
	version: 1,
	style: 'dots',
	title: 'Dots',
	renderer: 'dots',
	collections: [
		{
			id: 'current',
			title: 'Current',
			pictures: [
				{ id: 'fine', title: 'Fine', params: { motion: 'drift', gap: 15, radius: 1.35, reach: 6, period: 40 } },
				{ id: 'wide', title: 'Wide', params: { motion: 'drift', gap: 26, radius: 1.8, reach: 10, period: 60 } },
			],
		},
		{
			id: 'swell',
			title: 'Swell',
			pictures: [
				{ id: 'tide', title: 'Tide', params: { motion: 'swell', gap: 18, radius: 1.4, reach: 2, period: 14 } },
				{ id: 'breath', title: 'Breath', params: { motion: 'swell', gap: 24, radius: 1.8, reach: 3, period: 20 } },
			],
		},
		{
			id: 'rain',
			title: 'Rain',
			pictures: [
				{ id: 'drizzle', title: 'Drizzle', params: { motion: 'rain', gap: 16, radius: 1.25, reach: 3, period: 30 } },
				{ id: 'snowfall', title: 'Snowfall', params: { motion: 'rain', gap: 24, radius: 1.8, reach: 8, period: 50 } },
			],
		},
	],
};

export const ASCII: AsciiStyle = {
	version: 1,
	style: 'ascii',
	title: 'ASCII',
	renderer: 'ascii',
	collections: [
		{
			id: 'sea',
			title: 'Sea',
			pictures: [
				{ id: 'sharks', title: 'Sharks', params: { scene: 'sharks', cell: 11, speed: 1 } },
				{ id: 'whale', title: 'Whale', params: { scene: 'whale', cell: 12, speed: 1 } },
			],
		},
		{
			id: 'night',
			title: 'Night',
			pictures: [{ id: 'moon', title: 'Moon', params: { scene: 'moon', cell: 10, speed: 1 } }],
		},
	],
};

/** The starter parts of downloaded styles the app ships. */
// starter.py writes the manifest build.py wrote, cut down. A JSON import
// types `focus` as number[] rather than the four-number tuple, hence the
// cast through unknown.
export const STARTER_STYLES: ImageStyle[] = [watercolorsStarter as unknown as ImageStyle];

/** Every built-in style, in the order the pickers list them. */
export const BUILTIN_STYLES: StyleManifest[] = [DOTS, ASCII, ...STARTER_STYLES];

/** The style home shows until one is chosen: Watercolors, changing daily.
 *  The app ships its starter, so it draws before the server answers and on
 *  a server that can download nothing. */
export const DEFAULT_STYLE = 'watercolors';

/**
 * Downloaded styles whose pictures fill the window. The window shows a
 * picture only along its bottom edge, under the sidebar and the page, so
 * these are not offered, and a setting that names one shows the default.
 * The catalog still lists them, and a server that has one keeps its folder.
 */
const FULL_WINDOW_STYLES = new Set(['oil-paintings', 'photographs']);

/** Whether the pickers offer this style and a setting may name it. */
export function isOffered(style: string): boolean {
	return !FULL_WINDOW_STYLES.has(style);
}

export function isBuiltin(style: string): boolean {
	return BUILTIN_STYLES.some((s) => s.style === style);
}

/** Whether the app ships only a starter part of this style. */
export function isStarter(style: string): boolean {
	return STARTER_STYLES.some((s) => s.style === style);
}

/** Every file each starter style ships, by style. */
const STARTER_FILES = new Map(
	STARTER_STYLES.map((s) => [
		s.style,
		new Set(s.collections.flatMap((c) => c.pictures.flatMap((p) => [p.light, p.dark].flatMap((v) => filesOf(v).map((f) => f.rel))))),
	]),
);

/** A starter style's file URL: the app's own copy when the starter ships
 *  that file, else `elsewhere` (a picture of the whole style, cached from
 *  an earlier day, which only the server has). */
export function starterFileUrl(style: string, elsewhere: (rel: string) => string): (rel: string) => string {
	const own = STARTER_FILES.get(style);
	return (rel) => (own?.has(rel) ? `/backgrounds/${style}/${rel}` : elsewhere(rel));
}
