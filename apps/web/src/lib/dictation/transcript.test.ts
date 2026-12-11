import { describe, expect, it } from 'vitest';
import { transcript, type StreamPart } from './transcript';

function heard(parts: StreamPart[]): string[] {
	const t = transcript();
	return parts.map((part) => {
		t.add(part);
		return t.text();
	});
}

describe('transcript', () => {
	it('shows a revised partial in place of the one before it', () => {
		expect(
			heard([
				{ type: 'transcript-partial', text: 'The very' },
				{ type: 'transcript-partial', text: 'The ferry leaves' },
			]),
		).toEqual(['The very', 'The ferry leaves']);
	});

	it('does not show settled words twice while the old partial still holds them', () => {
		expect(
			heard([
				{ type: 'transcript-partial', text: 'The ferry leaves at nine' },
				{ type: 'transcript-delta', delta: 'The ferry' },
				{ type: 'transcript-partial', text: ' leaves at nine tomorrow' },
				{ type: 'transcript-delta', delta: ' leaves' },
			]),
		).toEqual([
			'The ferry leaves at nine',
			'The ferry leaves at nine',
			'The ferry leaves at nine tomorrow',
			'The ferry leaves at nine tomorrow',
		]);
	});

	it('keeps partials for different stretches of audio in the order they were spoken', () => {
		expect(
			heard([
				{ type: 'transcript-partial', text: 'pack the umbrella', startSecond: 2.9 },
				{ type: 'transcript-partial', text: 'Remind me to', startSecond: 0 },
				{ type: 'transcript-partial', text: 'pack the blue umbrella', startSecond: 2.9 },
			]),
		).toEqual(['pack the umbrella', 'Remind me to pack the umbrella', 'Remind me to pack the blue umbrella']);
	});

	it('replaces what led up to a finished stretch and carries on after it', () => {
		expect(
			heard([
				{ type: 'transcript-delta', delta: 'Remind me' },
				{ type: 'transcript-partial', text: ' to pack' },
				{ type: 'transcript-final', text: 'Remind me to pack.' },
				{ type: 'transcript-partial', text: 'Then call' },
			]),
		).toEqual(['Remind me', 'Remind me to pack', 'Remind me to pack.', 'Remind me to pack. Then call']);
	});

	it("ends on the stream's whole text", () => {
		expect(
			heard([
				{ type: 'transcript-partial', text: 'Remind me to pak' },
				{ type: 'finish', text: 'Remind me to pack.' },
			]).at(-1),
		).toBe('Remind me to pack.');
	});

	it('keeps what it has when the stream ends without a text', () => {
		expect(heard([{ type: 'transcript-final', text: 'Remind me to pack.' }, { type: 'finish', text: '' }]).at(-1)).toBe(
			'Remind me to pack.',
		);
	});

	it('ignores parts that carry no words', () => {
		const t = transcript();
		expect(t.add({ type: 'stream-start' })).toBe(false);
		expect(t.text()).toBe('');
	});
});
