/**
 * Theme colors for a still drawn on a canvas, which cannot resolve a CSS
 * variable. They are read from a hidden element that wears the theme, so a
 * thumbnail can be drawn in Light while the app is in Dark, as a look's
 * card needs (components/settings/AppearanceLab.svelte).
 */
import { DEFAULT_THEMES } from '$lib/utils/theme';

/** Read raw theme tokens (`--desk`, `--foreground`, `--wash-dawn`) for Light or Dark. Empty strings outside a browser. */
export function themeTokens(dark: boolean, names: readonly string[]): Record<string, string> {
	const out: Record<string, string> = {};
	if (typeof document === 'undefined') {
		for (const name of names) out[name] = '';
		return out;
	}
	const probe = document.createElement('span');
	probe.hidden = true;
	probe.dataset.theme = dark ? DEFAULT_THEMES.dark : DEFAULT_THEMES.light;
	document.body.append(probe);
	const styles = getComputedStyle(probe);
	for (const name of names) out[name] = styles.getPropertyValue(name).trim();
	probe.remove();
	return out;
}

/** The ground and the ink a drawn style's still uses in a theme. */
export function stillColors(dark: boolean): { desk: string; ink: string } {
	const tokens = themeTokens(dark, ['--desk', '--foreground']);
	return { desk: tokens['--desk'] || (dark ? '#141416' : '#f4f4f4'), ink: tokens['--foreground'] || (dark ? '#ededef' : '#1a2030') };
}
