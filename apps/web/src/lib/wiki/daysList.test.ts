import { describe, expect, it } from 'vitest';
import { dayRows, gapTitle, matchLine, type DayRow } from './daysList';

const COVER = '```figure\nkind: picture\nsrc: /api/drive/files/f_9/download\ncaption: Fog over ⟦the Harrow Pier⟧.\nstyle: band:oil\n```';
const PAGE = `You and Nick walked to the pier before breakfast.\n\n${COVER}\n\n## The pier\n\nThe gulls had the railing to themselves. You counted eleven boats on the water.`;

const kinds = (rows: DayRow[]) =>
	rows.map((r) => (r.kind === 'week' ? '|' : r.kind === 'gap' ? `gap ${r.from}..${r.to}` : `${r.date}${r.page ? '' : ' quiet'}${r.today ? ' today' : ''}`));

describe('the days list', () => {
	it('starts on today, even before your server has the day', () => {
		const rows = dayRows([{ date: '2026-12-13', article: PAGE }], '2026-12-14', '2026-12-13');
		// 14 December 2026 is a Monday, so its week ends after it.
		expect(kinds(rows)).toEqual(['2026-12-14 quiet today', '|', '2026-12-13']);
	});

	it('reads a day with records and no page as quiet', () => {
		const rows = dayRows([{ date: '2026-12-13', article: null }, { date: '2026-12-12', article: '  ' }], '2026-12-13', '2026-12-12');
		expect(kinds(rows)).toEqual(['2026-12-13 quiet today', '2026-12-12 quiet']);
	});

	it('folds days with nothing recorded into one row', () => {
		const rows = dayRows(
			[{ date: '2026-12-04', article: PAGE }, { date: '2026-11-30', article: PAGE }],
			'2026-12-04',
			'2026-11-30',
		);
		// 1–3 December is one row; 30 November is a Monday, so its week ends there.
		expect(kinds(rows)).toEqual(['2026-12-04 today', 'gap 2026-12-01..2026-12-03', '2026-11-30']);
	});

	it('leaves a little air where a week ends', () => {
		// 7 December 2026 is a Monday; the 6th is the Sunday before it.
		const rows = dayRows(
			[{ date: '2026-12-08' }, { date: '2026-12-07' }, { date: '2026-12-06' }, { date: '2026-12-05' }],
			'2026-12-08',
			'2026-12-05',
		);
		expect(kinds(rows)).toEqual(['2026-12-08 quiet today', '2026-12-07 quiet', '|', '2026-12-06 quiet', '2026-12-05 quiet']);
	});

	it("leaves no air around a gap that holds a week's end", () => {
		const rows = dayRows([{ date: '2026-12-09' }, { date: '2026-12-03' }], '2026-12-09', '2026-12-03');
		// The gap runs 4–8 December, Friday to Tuesday, so the week ends inside it.
		expect(kinds(rows)).toEqual(['2026-12-09 quiet today', 'gap 2026-12-04..2026-12-08', '2026-12-03 quiet']);
	});
});

describe('a gap row', () => {
	it('names a run inside one month by its days', () => {
		expect(gapTitle('2026-12-01', '2026-12-03')).toEqual({ n: '1–3', month: 'December', year: '2026' });
	});

	it('names both months when it crosses one', () => {
		expect(gapTitle('2026-11-30', '2026-12-02')).toEqual({ n: '30', month: 'November – 2 December', year: '2026' });
	});

	it('names both years when it crosses one', () => {
		expect(gapTitle('2025-12-30', '2026-01-02')).toEqual({ n: '30', month: 'December 2025 – 2 January', year: '2026' });
	});

	it('is a plain date for a single day', () => {
		expect(gapTitle('2026-12-02', '2026-12-02')).toEqual({ n: '2', month: 'December', year: '2026' });
	});
});

describe('a search hit', () => {
	it('shows the sentence the words are in, with them marked', () => {
		expect(matchLine(PAGE, 'eleven boats')).toEqual({
			before: 'You counted ',
			match: 'eleven boats',
			after: ' on the water.',
			phrases: [],
		});
	});

	it('finds them in the opening paragraph and ignores case', () => {
		expect(matchLine(PAGE, 'PIER')?.before).toBe('You and Nick walked to the ');
	});

	it('keeps what the veil hides', () => {
		const line = matchLine('You met ⟦David Okafor⟧ at the station.', 'station');
		expect(line?.phrases).toEqual(['David Okafor']);
		expect(line?.before).toBe('You met David Okafor at the ');
	});

	it('cuts a long sentence around the match', () => {
		const long = `${'Some quiet words here. '.repeat(1).trim()} ${'and then more of the morning went by '.repeat(8)}until the ferry came in late.`;
		const line = matchLine(long, 'ferry');
		expect(line?.match).toBe('ferry');
		expect(line!.before.startsWith('…')).toBe(true);
		expect(line!.before.length + line!.match.length + line!.after.length).toBeLessThanOrEqual(150);
	});

	it('is nothing when the words are only in markup', () => {
		expect(matchLine(PAGE, 'f_9')).toBeNull();
	});
});
