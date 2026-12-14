/**
 * Check if a value is an emoji (vs a Remix Icon name like "mynaui:folder").
 * Emojis are raw Unicode characters and don't contain ":".
 */
export function isEmoji(val: string): boolean {
	return !val.includes(':');
}

/**
 * A project's glyph when it has none of its own: the Projects door's glyph.
 * Every surface that shows a project reads this, so the tab, the row, the
 * menu and the trash agree.
 */
export const PROJECT_ICON = 'atlas:projects';

/**
 * The Atlas glyph name for what a url opens: the base mark of its kind, the
 * one its door draws. A thing with no icon of its own wears this everywhere
 * it shows (its pin, its tab, the icon picker's preview).
 */
export function kindGlyph(url: string): string {
	// A web address, and a web page open in the Mac app (`/web/<id>`).
	if (/^https?:\/\//i.test(url) || url.startsWith('/web/')) return 'wiki';
	if (url.startsWith('/chat')) return 'chats';
	if (url.startsWith('/project/')) return 'projects';
	if (/^\/(sites?|skill|server-task)(\/|$)/.test(url)) return 'skills';
	// The Tasks door, and a task's own page.
	if (/^\/tasks?(\/|\?|$)/.test(url)) return 'tasks';
	if (url.startsWith('/projects')) return 'projects';
	if (url.startsWith('/wiki')) return 'wiki';
	if (url.startsWith('/day/')) return 'day';
	return 'pages';
}

/** `kindGlyph` as an icon string, for surfaces that take one (tabs, the picker). */
export function kindIcon(url: string): string {
	return `atlas:${kindGlyph(url)}`;
}
