/**
 * Styles the app ships with: Dots, ASCII, Gradients, Animated gradients and the washes, which it draws
 * itself (agents/plan/backgrounds-plan.md, "Moving styles"), and the starter part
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
import { filesOf, type AsciiStyle, type DotSceneId, type DotsStyle, type GradientId, type GradientStyle, type AnimatedGradientId, type AnimatedGradientStyle, type ImageStyle, type SceneId, type StyleManifest, type WashStyle, type WashTint } from './resolve';
import watercolorsStarter from './watercolors-starter.json';

/** The scenes Dots draws, in the order the pickers list them. */
const DOT_SCENE_TITLES: readonly (readonly [DotSceneId, string])[] = [
	['ringed', 'Ringed planet'],
	['system', 'Planetary system'],
	['spaceship', 'Spaceship'],
	['tree', 'Tree in a meadow'],
	['moonrise', 'Moonrise'],
	['pines', 'Pines'],
	['lake', 'Lake'],
	['mountains', 'Mountains'],
	['sea', 'Sea'],
	['fields', 'Fields'],
	['dunes', 'Dunes'],
	['city', 'City'],
];

/** The scenes ASCII draws, in the order the pickers list them. */
const SCENE_TITLES: readonly (readonly [SceneId, string])[] = [
	['mountains', 'Mountains'],
	['sea', 'Sea'],
	['fields', 'Fields'],
	['dunes', 'Dunes'],
	['city', 'City'],
];

// Each scene is a collection of one picture, so a setting can name it as
// `dots/sea` and a later second version of a scene has a place to go.
export const DOTS: DotsStyle = {
	version: 1,
	style: 'dots',
	title: 'Dots',
	renderer: 'dots',
	collections: DOT_SCENE_TITLES.map(([scene, title]) => ({ id: scene, title, pictures: [{ id: scene, title, params: { scene, gap: 6, speed: 1 } }] })),
};

export const ASCII: AsciiStyle = {
	version: 1,
	style: 'ascii',
	title: 'ASCII',
	renderer: 'ascii',
	collections: SCENE_TITLES.map(([scene, title]) => ({ id: scene, title, pictures: [{ id: scene, title, params: { scene, cell: 11, speed: 1 } }] })),
};

const WASH_TITLES: readonly (readonly [WashTint, string])[] = [
	['dawn', 'Dawn'],
	['sage', 'Sage'],
	['slate', 'Slate'],
	['dusk', 'Dusk'],
];

/** The style of the washes: a soft tint rising from the bottom of the window.
 *  The picker lists them under Plain (BackgroundPicker). */
export const WASH_STYLE = 'wash';

export const WASH: WashStyle = {
	version: 1,
	style: WASH_STYLE,
	// Its name where a style is named beside one of its pictures (the home
	// control): the tints are the ones under Plain.
	title: 'Plain',
	renderer: 'wash',
	collections: WASH_TITLES.map(([tint, title]) => ({ id: tint, title, pictures: [{ id: tint, title, params: { tint } }] })),
};

/** The gradients, in the order the pickers list them. */
const GRADIENT_TITLES: readonly (readonly [GradientId, string])[] = [
	['ember', 'Ember'],
	['tide', 'Tide'],
	['apricot', 'Apricot'],
	['meadow', 'Meadow'],
	['orchid', 'Orchid'],
	['glacier', 'Glacier'],
	['twilight', 'Twilight'],
	['sand', 'Sand'],
];

export const GRADIENT: GradientStyle = {
	version: 1,
	style: 'gradients',
	title: 'Gradients',
	renderer: 'gradient',
	collections: GRADIENT_TITLES.map(([gradient, title]) => ({ id: gradient, title, pictures: [{ id: gradient, title, params: { gradient } }] })),
};

/** The animated gradients, in the order the pickers list them. */
const ANIMATED_GRADIENT_TITLES: readonly (readonly [AnimatedGradientId, string])[] = [
	['afterglow', 'Afterglow'],
	['aurora', 'Aurora'],
	['abyss', 'Abyss'],
	['nocturne', 'Nocturne'],
	['forge', 'Forge'],
	['nebula', 'Nebula'],
	['lichen', 'Lichen'],
	['polar', 'Polar'],
];

export const ANIMATED_GRADIENT: AnimatedGradientStyle = {
	version: 1,
	style: 'animated-gradients',
	title: 'Animated gradients',
	renderer: 'animated-gradient',
	collections: ANIMATED_GRADIENT_TITLES.map(([gradient, title]) => ({ id: gradient, title, pictures: [{ id: gradient, title, params: { gradient } }] })),
};

/** The starter parts of downloaded styles the app ships. */
// starter.py writes the manifest build.py wrote, cut down. A JSON import
// types `focus` as number[] rather than the four-number tuple, hence the
// cast through unknown.
export const STARTER_STYLES: ImageStyle[] = [watercolorsStarter as unknown as ImageStyle];

/** Every built-in style, in the order the pickers list them. */
export const BUILTIN_STYLES: StyleManifest[] = [DOTS, ASCII, GRADIENT, ANIMATED_GRADIENT, WASH, ...STARTER_STYLES];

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
