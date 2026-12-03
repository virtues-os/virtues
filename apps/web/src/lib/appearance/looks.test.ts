import { describe, expect, it } from 'vitest';
import { BUILTIN_LOOKS, YOURS_ID, activeLookId, exportLook, importLook, nameLook, parseLooks, parseValues, sameLook, valuesOf, type LookValues } from './looks';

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
		const look = nameLook('Evening desk', { ...light, accent: 'teal', glass: 'low' }, []);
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
		const good = { id: 'evening', name: 'Evening', ...light };
		const looks = parseLooks([good, { ...good }, { id: 'light', name: 'Mine', ...light }, { name: 'Broken' }, 7]);
		expect(looks.map((l) => l.id)).toEqual(['evening']);
	});
});
