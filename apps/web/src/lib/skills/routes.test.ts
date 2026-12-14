// The addresses of skills and server tasks. Every name here is invented.
import { describe, expect, it } from 'vitest';
import { SKILLS_ROUTE, homeRoute, opensSkillsPage, optionsRoute, readAddress, sameAddress } from './routes';

describe('a skill or server task address', () => {
	it('says skill unless it is known to be a server task', () => {
		expect(homeRoute('star-map')).toBe('/skill/star-map');
		expect(homeRoute('meeting-prep', false)).toBe('/skill/meeting-prep');
		expect(homeRoute('tides', true)).toBe('/server-task/tides');
		expect(optionsRoute('star-map')).toBe('/skill/star-map/options');
		expect(optionsRoute('star-map', 'details')).toBe('/skill/star-map/options?panel=details');
		expect(optionsRoute('embedding-index', 'history', true)).toBe('/server-task/embedding-index/options?panel=history');
	});

	it('shows the id as it is, and reads it back as the whole id', () => {
		expect(homeRoute('google-gmail-sync.cred_1a2b', true)).toBe('/server-task/google-gmail-sync.cred_1a2b');
		// The address a skill with a view had still reads, as the address it has today.
		expect(readAddress('/site/water-log')).toEqual({
			id: 'water-log',
			word: 'site',
			side: 'home',
			open: null,
			route: '/skill/water-log',
		});
		expect(readAddress('/site/water-log/options?panel=history')?.route).toBe('/skill/water-log/options?panel=history');
		expect(readAddress('/server-task/google-gmail-sync.cred_1a2b/options?panel=details')).toEqual({
			id: 'google-gmail-sync.cred_1a2b',
			word: 'server-task',
			side: 'options',
			open: 'details',
			route: '/server-task/google-gmail-sync.cred_1a2b/options?panel=details',
		});
		expect(readAddress('/skill/tides')).toMatchObject({ id: 'tides', word: 'skill' });
	});

	it('is null for anything else', () => {
		expect(readAddress(SKILLS_ROUTE)).toBeNull();
		expect(readAddress('/sites')).toBeNull();
		expect(readAddress('/site/water-log/runs')).toBeNull();
		expect(readAddress('/page/page_1')).toBeNull();
		expect(readAddress('https://example.com/skill/tides')).toBeNull();
	});

	it('matches one side of a skill\'s page under any of its words', () => {
		expect(sameAddress('/site/water-log', '/skill/water-log')).toBe(true);
		expect(sameAddress('/skill/water-log/options?panel=history', '/site/water-log/options?panel=history')).toBe(true);
		// Another skill, the other side of the page, and another part of Options are other addresses.
		expect(sameAddress('/site/water-log', '/skill/tides')).toBe(false);
		expect(sameAddress('/site/water-log', '/skill/water-log/options')).toBe(false);
		expect(sameAddress('/skill/water-log/options', '/skill/water-log/options?panel=history')).toBe(false);
		// Only skills\' pages are matched this way.
		expect(sameAddress('/page/page_1', '/page/page_1')).toBe(false);
		expect(sameAddress('https://example.com/site/water-log', '/skill/water-log')).toBe(false);
	});
});

describe('the Skills page', () => {
	it('opens from its address and from the two it replaced', () => {
		expect(opensSkillsPage('/skills')).toBe(true);
		expect(opensSkillsPage('/sites')).toBe(true);
		expect(opensSkillsPage('/virtues/assistant/skills')).toBe(true);
		// A skill's own page and the rest of Settings are other pages.
		expect(opensSkillsPage('/skill/meeting-prep')).toBe(false);
		expect(opensSkillsPage('/virtues/assistant/tools')).toBe(false);
	});
});
