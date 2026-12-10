/**
 * The domains a record belongs to, as a person reads them: nine names, each
 * with its color from the theme's category set.
 *
 * The registry's `domain` on a record type has more values than these (it
 * splits documents from content, and names the collector family for a few).
 * `domainOf` folds them onto the nine.
 *
 * TODO(2026-12-09): move this list into the registry as a closed `Domain`
 * type, and have the server send these ids, once the list is settled there.
 */

export interface Domain {
	id: string;
	name: string;
	/** A CSS color, from the theme's category tokens. */
	color: string;
}

export const DOMAINS: Domain[] = [
	{ id: 'health', name: 'Health', color: 'var(--cat-rose)' },
	{ id: 'location', name: 'Location', color: 'var(--cat-emerald)' },
	{ id: 'communication', name: 'Communication', color: 'var(--cat-indigo)' },
	{ id: 'media', name: 'Screen and media', color: 'var(--cat-orange)' },
	{ id: 'content', name: 'Content', color: 'var(--cat-violet)' },
	{ id: 'plans', name: 'Plans', color: 'var(--cat-purple)' },
	{ id: 'writing', name: 'Your writing', color: 'var(--cat-pink)' },
	{ id: 'finance', name: 'Finance', color: 'var(--cat-yellow)' },
	{ id: 'environment', name: 'Environment', color: 'var(--cat-cyan)' },
];

/** What the server keeps outside the nine, so the domain list sums to the total. */
export const OTHER_DOMAIN: Domain = { id: 'other', name: 'Other', color: 'var(--color-border-strong)' };

const FROM_REGISTRY: Record<string, string> = {
	health: 'health',
	location: 'location',
	communication: 'communication',
	activity: 'media',
	content: 'content',
	documents: 'content',
	calendar: 'plans',
	app: 'writing',
	financial: 'finance',
	environment: 'environment',
};

const BY_ID = new Map(DOMAINS.map((d) => [d.id, d]));

/** The domain a registry `domain` value reads as, or null for one outside the nine. */
export function domainOf(registryDomain: string | null | undefined): Domain | null {
	const id = registryDomain ? FROM_REGISTRY[registryDomain] : undefined;
	return id ? (BY_ID.get(id) ?? null) : null;
}
