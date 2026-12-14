/**
 * Whether the list beside a wiki page (WikiListPane) is showing. The list's
 * head already says where the page sits (Wiki › Places), so a page under it
 * leaves out its own parent line (WikiCrumbs). WikiDetailView provides it.
 */
import { getContext, setContext } from 'svelte';

const KEY = Symbol('wiki-list-beside');

export function provideListBeside(shown: () => boolean): void {
	setContext(KEY, shown);
}

/** Call while a component initialises. Outside WikiDetailView it reads false. */
export function listBeside(): () => boolean {
	return getContext<(() => boolean) | undefined>(KEY) ?? (() => false);
}
