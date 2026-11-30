/**
 * How the browsing page lists a run's pages: grouped by site, and without a
 * page opened again right after itself. Kept apart from `./api`, which loads
 * before the app's first paint; this loads with the browsing page.
 */
import { clock, type BrowsingPage } from './api';

/** A run's pages on one site, in the order you opened them. */
export interface SiteGroup {
	/** The site, or null for pages with none. */
	site: string | null;
	pages: BrowsingPage[];
}

/**
 * A run's pages grouped by site, sites in the order you first opened them.
 * Going back to a site adds to its group, so reading, a game and reading
 * again show as two groups with the reading together.
 */
export function bySite(pages: BrowsingPage[]): SiteGroup[] {
	const groups: SiteGroup[] = [];
	for (const page of pages) {
		const group = groups.find((g) => g.site === page.site);
		if (group) group.pages.push(page);
		else groups.push({ site: page.site, pages: [page] });
	}
	return groups.map((g) => ({ site: g.site, pages: withoutRepeats(g.pages) }));
}

/**
 * The pages without one opened again right after itself. A reload or a
 * redirect records the same page several times in a row, and a map records a
 * new address each time you move it, under one title. The list reads better
 * with the page once, at its first time. Two pages are the same when they
 * share an address, or a site and a title.
 */
export function withoutRepeats(pages: BrowsingPage[]): BrowsingPage[] {
	const same = (a: BrowsingPage, b: BrowsingPage) =>
		(a.url !== null && a.url === b.url) || (a.title !== null && a.title === b.title && a.site === b.site);
	return pages.filter((page, i) => i === 0 || !same(pages[i - 1], page));
}

/** "9:10 to 11:20 am", or one time when both read the same. */
export function clockSpan(from: string, to: string, timezone: string): string {
	const a = clock(from, timezone);
	const b = clock(to, timezone);
	if (a === b) return a;
	return `${a.slice(-2) === b.slice(-2) ? a.slice(0, -3) : a} to ${b}`;
}
