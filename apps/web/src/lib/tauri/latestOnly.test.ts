import { describe, expect, it, vi } from 'vitest';
import { latestOnly } from './latestOnly';

/** A send whose calls finish only when the test says so. */
function slowSend() {
	const sent: string[] = [];
	const finish: (() => void)[] = [];
	const send = (v: string) =>
		new Promise<void>((resolve) => {
			sent.push(v);
			finish.push(resolve);
		});
	return { sent, finish, send };
}

const tick = () => new Promise((r) => setTimeout(r, 0));

describe('latestOnly', () => {
	it('sends one at a time and skips to the newest', async () => {
		const { sent, finish, send } = slowSend();
		const push = latestOnly(send);
		push('show at 1');
		push('show at 2');
		push('hide');
		await tick();
		expect(sent).toEqual(['show at 1']);
		finish[0]();
		await tick();
		expect(sent).toEqual(['show at 1', 'hide']);
		finish[1]();
		await tick();
		expect(sent).toEqual(['show at 1', 'hide']);
	});

	it('the last value pushed is always the last one sent', async () => {
		const { sent, finish, send } = slowSend();
		const push = latestOnly(send);
		push('show');
		await tick();
		push('hide');
		finish[0]();
		await tick();
		finish[1]?.();
		await tick();
		expect(sent.at(-1)).toBe('hide');
	});

	it('keeps sending after a failure', async () => {
		const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
		const sent: string[] = [];
		const push = latestOnly(async (v: string) => {
			sent.push(v);
			if (v === 'bad') throw new Error('refused');
		});
		push('bad');
		await tick();
		push('hide');
		await tick();
		expect(sent).toEqual(['bad', 'hide']);
		warn.mockRestore();
	});
});
