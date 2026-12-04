import { describe, expect, it } from 'vitest';
import { dayBar } from './front';

const H = 3_600_000;
const s = (id: string, start: number, end: number, label: string, o: { travel?: boolean; unknown?: boolean } = {}) => ({
	id,
	start: start * H,
	end: end * H,
	label,
	travel: !!o.travel,
	unknown: !!o.unknown,
});

describe('dayBar', () => {
	it('adds up a label that comes back and ranks the key by time', () => {
		const { segments, key } = dayBar(
			[s('a', 0, 6, 'Home'), s('b', 6, 7, 'Train north', { travel: true }), s('c', 7, 10, 'Lakeside Hall'), s('d', 10, 12, 'Train south', { travel: true }), s('e', 12, 24, 'Home')],
			0,
			24 * H,
		);
		expect(key.map((k) => [k.label, k.ms / H])).toEqual([
			['Home', 18],
			['Lakeside Hall', 3],
			['Traveling', 3],
		]);
		expect(segments.find((x) => x.id === 'e')).toMatchObject({ at: 0.5, width: 0.5, rank: 0 });
		expect(segments.find((x) => x.id === 'b')).toMatchObject({ label: 'Traveling', travel: true, rank: 2 });
	});

	it('leaves unrecorded hours out of the bar and the key', () => {
		const { segments, key } = dayBar([s('a', 0, 8, 'Unknown', { unknown: true }), s('b', 8, 9, 'Home')], 0, 24 * H);
		expect(segments.map((x) => x.id)).toEqual(['b']);
		expect(key.map((k) => k.label)).toEqual(['Home']);
	});

	it('names four labels in the key and marks the rest as outside it', () => {
		const { segments, key } = dayBar(
			[s('a', 0, 5, 'A'), s('b', 5, 9, 'B'), s('c', 9, 12, 'C'), s('d', 12, 14, 'D'), s('e', 14, 15, 'E')],
			0,
			24 * H,
		);
		expect(key).toHaveLength(4);
		expect(segments.find((x) => x.id === 'e')?.rank).toBe(-1);
	});
});
