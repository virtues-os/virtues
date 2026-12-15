import { describe, expect, it } from 'vitest';
import {
	BUILTIN_LOOKS,
	YOURS_ID,
	activeLookId,
	canonicalBackground,
	exportLook,
	importLook,
	nameLook,
	parseLooks,
	parseValues,
	sameLook,
	valuesOf,
	type LookValues,
} from './looks';

const light = valuesOf(BUILTIN_LOOKS[0]);

describe('looks', () => {
	it('gives every built-in look a unique id and distinct choices', () => {
		const ids = BUILTIN_LOOKS.map((l) => l.id);
		expect(new Set(ids).size).toBe(ids.length);
		for (const a of BUILTIN_LOOKS) for (const b of BUILTIN_LOOKS) if (a !== b) expect(sameLook(a, b)).toBe(false);
	});

	it('keeps every built-in look valid', () => {
		for (const look of BUILTIN_LOOKS) expect(parseValues(look)).toEqual(valuesOf(look));
	});

	it('names the look your settings match', () => {
		expect(activeLookId(light, BUILTIN_LOOKS)).toBe('light');
	});

	it('calls settings that match no look yours', () => {
		const changed: LookValues = { ...light, accent: 'pink' };
		expect(activeLookId(changed, BUILTIN_LOOKS)).toBe(YOURS_ID);
	});

	it('refuses a look with a choice the page does not offer', () => {
		expect(parseValues({ ...light, glass: 'frosted' })).toBeNull();
		expect(parseValues({ ...light, theme: 'solarized' })).toBeNull();
		expect(parseValues({ ...light, textSize: 'xl' })).toBeNull();
		expect(parseValues({ ...light, background: '../../etc' })).toBeNull();
		expect(parseValues(null)).toBeNull();
	});

	it('takes a color of your own as an accent', () => {
		expect(parseValues({ ...light, accent: '#336699' })?.accent).toBe('#336699');
	});

	it('gives a saved look an id no other look has', () => {
		const first = nameLook('Light', light, []);
		expect(first?.id).toBe('light-2');
		const second = nameLook('Light', light, first ? [first] : []);
		expect(second?.id).toBe('light-3');
	});

	it('refuses a look with no name', () => {
		expect(nameLook('   ', light, [])).toBeNull();
	});

	it('reads back the file it exports', () => {
		const look = nameLook('Evening desk', { ...light, accent: 'teal', glass: false }, []);
		expect(look).not.toBeNull();
		const again = importLook(exportLook(look!), []);
		expect(again).toEqual(look);
	});

	it('refuses a file that is not a look', () => {
		expect(importLook('not json', [])).toBeNull();
		expect(importLook('{"name":"Half"}', [])).toBeNull();
		expect(importLook(JSON.stringify({ ...light }), [])).toBeNull();
	});

	it('drops stored looks that do not parse, repeat an id or shadow a built-in', () => {
		const good = { id: 'evening', name: 'Evening', ...light, accent: 'teal' };
		const looks = parseLooks([good, { ...good }, { id: 'light', name: 'Mine', ...light, accent: 'pink' }, { name: 'Broken' }, 7]);
		expect(looks.map((l) => l.id)).toEqual(['evening']);
	});

	it('drops a stored look with the choices of a look already listed, since it could never be picked or removed', () => {
		const evening = { id: 'evening', name: 'Evening', ...light, accent: 'teal' };
		const looks = parseLooks([{ id: 'copy-of-light', name: 'Copy of Light', ...light }, evening, { ...evening, id: 'evening-again', name: 'Evening again' }]);
		expect(looks.map((l) => l.id)).toEqual(['evening']);
	});

	it('keeps a background in one spelling, so the same background always compares equal', () => {
		expect(canonicalBackground('')).toBe('');
		expect(canonicalBackground('watercolors')).toBe('');
		expect(canonicalBackground('watercolors/forest')).toBe('watercolors/forest');
		expect(canonicalBackground('plain')).toBe('plain');
		expect(canonicalBackground('view/garden-plan')).toBe('view/garden-plan');
		expect(canonicalBackground('site:garden-plan')).toBe('view/garden-plan');
		expect(parseValues({ ...light, background: 'watercolors' })).toEqual(light);
	});

	it('refuses a background that is not a setting', () => {
		expect(canonicalBackground('Watercolors')).toBeNull();
		expect(canonicalBackground('dots/sea_side')).toBeNull();
		expect(canonicalBackground('a/b/c/d')).toBeNull();
		expect(canonicalBackground(7)).toBeNull();
	});

	it("gives an imported look the default background in place of a skill's view", () => {
		for (const background of ['view/garden-plan', 'site:garden-plan']) {
			const file = JSON.stringify({ virtues_look: 1, name: 'From a friend', ...light, accent: 'teal', background });
			expect(importLook(file, [])?.background).toBe('');
		}
	});

	it("keeps a skill's view as the background of a look you saved yourself, in the setting's spelling", () => {
		const mine = { id: 'garden', name: 'Garden', ...light, background: 'view/garden-plan' };
		expect(parseLooks([mine])[0]?.background).toBe('view/garden-plan');
		expect(parseLooks([{ ...mine, background: 'site:garden-plan' }])[0]?.background).toBe('view/garden-plan');
	});

	// An app from before `view/<name>` reads that setting as a picture style
	// it does not have. It has to keep such a look in the list and save it
	// back unchanged, or looks would be erased by a window that has not
	// reloaded since your server moved to the new spelling.
	it('keeps a look whose background names a style this build does not have', () => {
		const later = { id: 'later', name: 'Later', ...light, accent: 'teal', background: 'not-a-style-yet/garden-plan' };
		expect(parseLooks([later])).toEqual([later]);
	});
});
