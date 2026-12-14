/**
 * Into the app: where Setup ends, by Welcome's answer ("What brings you
 * here?"). Setup opens the app on the answer's page, and the app shell
 * covers that page once with "Welcome home" (WelcomeHome.svelte).
 *
 *   days       the day written in full, on its own day page
 *   numbers    your sleep beside your usual range, and the findings' bars
 *   insights   the findings, and what else your server noticed
 *   threads    the projects your server found, each kept with one click
 *   ownership  each source your server has read
 *
 * Every answer but days opens /welcome (WelcomeView.svelte), which draws
 * the page from GET /api/setup/meet. An answer whose page would be empty
 * goes to the next one that has something, in the order above, so nobody
 * lands on a blank page. With no answer, the page is the days one, the
 * narrative seeker's.
 */
import type { SetupMeet } from '$lib/api/client';
import type { StartWith } from '$lib/settings/startWith';
import { parseDateSlug } from '$lib/utils/dateUtils';

export type AnswerPage = StartWith;

export const WELCOME_ROUTE = '/welcome';

const ORDER: AnswerPage[] = ['days', 'numbers', 'insights', 'threads', 'ownership'];

export interface LeadDay {
	date: string | null;
	title: string;
	text: string;
	route: string | null;
}

/** `YYYY-MM-DD` out of a day page's route (`/day/day_2026-12-10`). */
function dateOf(route: string | null | undefined): string | null {
	return route?.match(/\d{4}-\d{2}-\d{2}/)?.[0] ?? null;
}

export function weekday(date: string): string {
	return parseDateSlug(date).toLocaleDateString('en-US', { weekday: 'long' });
}

/** The day to read first: the one the compose step chose, else the written
 *  day with the most records in the reading, else the newest written. */
export function leadDay(meet: SetupMeet): LeadDay | null {
	const first = meet.compose?.first_read;
	if (first) return { date: dateOf(first.route), title: first.title, text: first.lede, route: first.route };
	const written = meet.days.filter((d) => d.state === 'written' && d.title);
	if (!written.length) return null;
	const size = new Map(
		(meet.wall?.reading ?? []).map((r) => [
			r.date,
			r.messages.count + r.events.count + r.places.count + r.heart.count,
		]),
	);
	const day = written.reduce((best, d) => ((size.get(d.date) ?? 0) > (size.get(best.date) ?? 0) ? d : best));
	return { date: day.date, title: day.title ?? '', text: day.abstract ?? '', route: day.route };
}

/** What each answer's page needs to have something on it. */
function has(meet: SetupMeet, page: AnswerPage): boolean {
	switch (page) {
		case 'days':
			return !!leadDay(meet);
		case 'numbers':
			return (meet.wall?.sleep?.nights.length ?? 0) >= 3 || meet.findings.some((f) => f.chart?.series.length);
		case 'insights':
			return meet.findings.length > 0 || (meet.compose?.discoveries.length ?? 0) > 0;
		case 'threads':
			return meet.suggestions.ordinary.length > 0;
		case 'ownership':
			return (meet.wall?.sources.length ?? 0) > 0;
	}
}

/** The answer's page, or the next one with something on it; null when
 *  every page would be empty. */
export function pageFor(meet: SetupMeet, startWith: StartWith | null): AnswerPage | null {
	const asked = startWith ?? 'days';
	if (has(meet, asked)) return asked;
	return ORDER.find((p) => has(meet, p)) ?? null;
}

/** Where Setup opens the app. */
export function routeFor(meet: SetupMeet, startWith: StartWith | null): string {
	const page = pageFor(meet, startWith);
	if (!page) return '/chat';
	if (page === 'days') return leadDay(meet)?.route ?? WELCOME_ROUTE;
	return WELCOME_ROUTE;
}

/** The line under "Welcome home", in the assistant's name. */
export function welcomeLine(meet: SetupMeet, page: AnswerPage | null, name: string): string {
	switch (page) {
		case 'days': {
			const lead = leadDay(meet);
			return lead?.date
				? `${name} read your last week and wrote it down. Here is ${weekday(lead.date)}.`
				: `${name} read your last week and wrote it down.`;
		}
		case 'numbers':
			return `${name} compared your last week with your own history.`;
		case 'insights':
			return `${name} read your last week. Here is what stood out.`;
		case 'threads':
			return `${name} found what you're in the middle of.`;
		case 'ownership':
			return `Everything ${name} reads stays yours. Here is what it has read so far.`;
		default:
			return `${name} writes a page for each day after it ends. What it finds shows up here.`;
	}
}

// ── the one-time cover ─────────────────────────────────────────────────

const KEY = 'virtues:welcome-home';

export interface WelcomeHomeCover {
	/** Your name, for "Welcome home, Nick". Empty without one. */
	who: string;
	line: string;
}

/** Setup calls this on its way into the app: the shell covers the page it
 *  opens once, then not again. */
export function markWelcomeHome(cover: WelcomeHomeCover): void {
	try {
		sessionStorage.setItem(KEY, JSON.stringify(cover));
	} catch {
		/* a private window: the app opens without the cover, nothing worse */
	}
	// The app may already be open (the ready notice's Open): its cover takes
	// this now instead of at the next load.
	window.dispatchEvent(new Event(WELCOME_HOME_EVENT));
}

export const WELCOME_HOME_EVENT = 'virtues:welcome-home';

/** The cover to show, once: reading it clears it. */
export function takeWelcomeHome(): WelcomeHomeCover | null {
	try {
		const raw = sessionStorage.getItem(KEY);
		if (!raw) return null;
		sessionStorage.removeItem(KEY);
		const v = JSON.parse(raw) as Partial<WelcomeHomeCover>;
		return typeof v.line === 'string' ? { who: typeof v.who === 'string' ? v.who : '', line: v.line } : null;
	} catch {
		return null;
	}
}
