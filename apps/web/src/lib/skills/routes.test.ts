// The addresses of skills and server tasks. Every name here is invented.
import { describe, expect, it } from 'vitest';
import { SKILLS_ROUTE, homeRoute, opensSkillsPage, optionsRoute, readAddress } from './routes';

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
		// The address a skill with a view had still reads.
		expect(readAddress('/site/water-log')).toEqual({
			id: 'water-log',
			word: 'site',
			side: 'home',
			open: null,
			route: '/site/water-log',
		});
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
