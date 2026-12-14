/**
 * The order of the Skills page's two lists.
 */
import type { Skill } from '$lib/api/client';
import { hasView, isOff } from './kind';
import { needsYou } from './standing';

const byName = (a: Skill, b: Skill) => a.name.localeCompare(b.name);

/**
 * Yours: the ones that need you, then the ones with a view, then the rest.
 * In the last two groups the ones that are on come before the ones that are
 * off. Each run is by name.
 */
export function yoursInOrder(skills: Skill[], now = Date.now()): Skill[] {
	const rank = (a: Skill) => (needsYou(a, now) ? 0 : (hasView(a) ? 1 : 3) + Number(isOff(a)));
	return [...skills].sort((a, b) => rank(a) - rank(b) || byName(a, b));
}

/** Virtues: the ones with a view, then the rest, each by name. */
export function shippedInOrder(skills: Skill[]): Skill[] {
	return [...skills].sort((a, b) => Number(hasView(b)) - Number(hasView(a)) || byName(a, b));
}
