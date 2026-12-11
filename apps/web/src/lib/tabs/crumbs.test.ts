import { describe, expect, it } from 'vitest';
import { crumbsForRoute, hasParentPages, pathMenuItems, projectCrumb, projectsCrumb } from './crumbs';

const labels = (route: string, title: string) => crumbsForRoute(route, title).crumbs.map((c) => c.label);

describe("Settings' crumbs", () => {
	it('put each page under its heading in the landing page site map', () => {
		expect(labels('/virtues/assistant', 'Settings · How Ari talks to you')).toEqual(['Settings', 'Assistant', 'Name and style']);
		expect(labels('/virtues/assistant/tools', 'Settings · What Ari can do')).toEqual(['Settings', 'Assistant', 'Tools']);
		expect(labels('/virtues/assistant/spending', 'Settings · Models and spending')).toEqual(['Settings', 'Assistant', 'Models']);
		expect(labels('/virtues/data', 'Settings · What Ari may read')).toEqual(['Settings', 'Server', 'Data']);
		expect(labels('/virtues/billing', 'Settings · Billing')).toEqual(['Settings', 'Account', 'Billing']);
		expect(labels('/virtues/data/keys', 'Settings · Keys')).toEqual(['Settings', 'Server', 'Data', 'Keys']);
		expect(labels('/virtues/data/shared', 'Settings · Shared links')).toEqual(['Settings', 'Server', 'Data', 'Shared links']);
	});

	it("put Server's pages under its name, and This device on its own", () => {
		expect(labels('/virtues/system', 'Settings · Your server')).toEqual(['Settings', 'Server', 'Status']);
		expect(labels('/virtues/devices', 'Settings · Devices')).toEqual(['Settings', 'Server', 'Devices']);
		expect(labels('/virtues/updates', 'Settings · Updates')).toEqual(['Settings', 'Server', 'Updates']);
		expect(labels('/virtues/devices/dev_x', 'Settings · Office iMac')).toEqual(['Settings', 'Server', 'Devices', 'Office iMac']);
		expect(labels('/virtues/devices/this', 'Settings · This device')).toEqual(['Settings', 'This device']);
		expect(labels('/sources', 'Sources')).toEqual(['Settings', 'Server', 'Sources']);
	});

	it("link Server's crumb to the landing page, where its links are", () => {
		const crumbs = crumbsForRoute('/virtues/devices', 'Settings · Devices').crumbs;
		expect(crumbs[1]).toMatchObject({ label: 'Server', route: '/virtues' });
	});

	it('keep a page under its parent page', () => {
		expect(labels('/virtues/assistant/spending/cost', 'Settings · What AI has cost')).toEqual([
			'Settings',
			'Assistant',
			'Usage',
		]);
		expect(labels('/virtues/assistant/spending/models', 'Settings · Every model you can pick')).toEqual([
			'Settings',
			'Assistant',
			'Models',
			'Every model you can pick',
		]);
	});
});

describe('the path menu', () => {
	const task = { glyph: 'projects', crumbs: [projectsCrumb(), projectCrumb('t1', 'Marathon in April'), { label: 'Buy shoes' }] };

	it('lists the parents top down, then the page checked', () => {
		const items = pathMenuItems(task, 'Buy shoes', () => {});
		expect(items.map((i) => [i.label, !!i.checked])).toEqual([
			['Projects', false],
			['Marathon in April', false],
			['Buy shoes', true],
		]);
	});

	it('opens a parent by its route', () => {
		const opened: string[] = [];
		pathMenuItems(task, 'Buy shoes', (r) => opened.push(r))[1].action?.();
		expect(opened).toEqual(['/project/t1']);
	});

	it('leaves out parents with no page and adds Rename last', () => {
		const day = { glyph: 'wiki', crumbs: [{ label: 'Wiki', route: '/wiki' }, { label: 'December' }, { label: 'Tue, Dec 1' }] };
		expect(pathMenuItems(day, 'Tue, Dec 1', () => {}, () => {}).map((i) => i.label)).toEqual(['Wiki', 'Tue, Dec 1', 'Rename']);
	});

	it('treats a path that leaves the page out as all parents', () => {
		const chat = { glyph: 'projects', crumbs: [projectsCrumb(), projectCrumb('t1', 'Marathon in April')], withoutPage: true };
		expect(pathMenuItems(chat, 'Pace questions', () => {}).map((i) => i.label)).toEqual(['Projects', 'Marathon in April', 'Pace questions']);
		expect(hasParentPages({ glyph: 'tasks', crumbs: [{ label: 'Tasks' }] })).toBe(false);
	});
});

describe("the Skills page's crumbs", () => {
	it('put a site and a skill under Skills, and name the page alone on the door', () => {
		expect(crumbsForRoute('/skills', 'Skills').crumbs).toEqual([{ label: 'Skills' }]);
		expect(crumbsForRoute('/site/water-log', 'Water log').crumbs).toEqual([{ label: 'Skills', route: '/skills' }, { label: 'Water log' }]);
		expect(crumbsForRoute('/skill/meeting-prep', 'Meeting prep').crumbs).toEqual([{ label: 'Skills', route: '/skills' }, { label: 'Meeting prep' }]);
	});

	it("leave a server task's page out of them", () => {
		expect(crumbsForRoute('/server-task/embedding-index', 'Embedding index').crumbs[0]).not.toEqual({ label: 'Skills', route: '/skills' });
	});
});
