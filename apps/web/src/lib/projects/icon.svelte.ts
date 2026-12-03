/**
 * The mark a project wears.
 *
 * A project you gave an icon keeps it. One without an icon gets one chosen
 * from its name, or from a calm pool by its id when no word matches
 * (iconWords.ts). Nothing is stored: the choice is made where the project is
 * drawn, so projects your server makes get one too, and renaming a project you
 * never gave an icon can change it. Picking an icon in the project's menu
 * replaces it.
 *
 * The word lists load just after the first paint, as the Myna icons they
 * name do (icons.ts). Until then a project with no icon of its own gets an
 * empty mark, which holds its space so nothing moves when the icon arrives.
 */
type Words = typeof import('./iconWords');

let words = $state<Words | null>(null);
let loading: Promise<void> | null = null;

/** Load the word lists once. */
export function loadProjectIcons(): Promise<void> {
	loading ??= import('./iconWords').then((m) => {
		words = m;
	});
	return loading;
}

if (typeof window !== 'undefined') {
	const soon = () => setTimeout(() => void loadProjectIcons(), 0);
	if (document.readyState === 'complete') soon();
	else window.addEventListener('load', soon, { once: true });
}

/**
 * The icon a project wears: yours, else one from its name, else one from the
 * pool. An empty string while the word lists are still loading.
 */
export function projectIcon(project: { id: string; name?: string | null; icon?: string | null }): string {
	if (project.icon) return project.icon;
	if (!words) return '';
	return words.iconForName(project.name ?? '') ?? words.poolIcon(project.id);
}
