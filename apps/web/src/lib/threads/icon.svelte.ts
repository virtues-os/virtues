/**
 * The mark a thread wears.
 *
 * A thread you gave an icon keeps it. One without an icon gets one chosen
 * from its name, or from a calm pool by its id when no word matches
 * (iconWords.ts). Nothing is stored: the choice is made where the thread is
 * drawn, so threads your server makes get one too, and renaming a thread you
 * never gave an icon can change it. Picking an icon in the thread's menu
 * replaces it.
 *
 * The word lists load just after the first paint, as the Myna icons they
 * name do (icons.ts). Until then a thread with no icon of its own gets an
 * empty mark, which holds its space so nothing moves when the icon arrives.
 */
type Words = typeof import('./iconWords');

let words = $state<Words | null>(null);
let loading: Promise<void> | null = null;

/** Load the word lists once. */
export function loadThreadIcons(): Promise<void> {
	loading ??= import('./iconWords').then((m) => {
		words = m;
	});
	return loading;
}

if (typeof window !== 'undefined') {
	const soon = () => setTimeout(() => void loadThreadIcons(), 0);
	if (document.readyState === 'complete') soon();
	else window.addEventListener('load', soon, { once: true });
}

/**
 * The icon a thread wears: yours, else one from its name, else one from the
 * pool. An empty string while the word lists are still loading.
 */
export function threadIcon(thread: { id: string; name?: string | null; icon?: string | null }): string {
	if (thread.icon) return thread.icon;
	if (!words) return '';
	return words.iconForName(thread.name ?? '') ?? words.poolIcon(thread.id);
}
