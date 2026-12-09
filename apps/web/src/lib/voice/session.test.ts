import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
	GOODBYE_MS,
	IDLE_MS,
	LONGEST_MS,
	NOT_STARTED,
	VoiceError,
	createVoiceController,
	sentenceFor,
	type SessionDeps,
	type VoiceReply,
	type VoiceState,
} from './session';
import type { TransportEvent, VoiceSession, VoiceTransport } from './transport';

const SESSION: VoiceSession = {
	token: 'tok',
	url: 'wss://gateway.example.com/realtime',
	model: 'voice-model',
	sample_rate: 24000,
	voice: 'Ara',
	instructions: 'Be brief.',
	tools: [],
	chat_id: 'chat_abc123',
};

class FakeTransport implements VoiceTransport {
	emit: (event: TransportEvent) => void = () => {};
	results: { callId: string; name: string; output: string }[] = [];
	told: string[] = [];
	closed = 0;
	opened = false;
	async open(_session: VoiceSession, emit: (event: TransportEvent) => void) {
		this.emit = emit;
		this.opened = true;
	}
	toolResult(callId: string, name: string, output: string) {
		this.results.push({ callId, name, output });
	}
	tell(text: string) {
		this.told.push(text);
	}
	close() {
		this.closed++;
		this.emit({ type: 'ended', reason: 'closed' });
	}
}

/** A promise and the functions that settle it, for a reply the test hands out when it wants. */
function deferred<T>() {
	let resolve!: (value: T) => void;
	let reject!: (e: unknown) => void;
	const promise = new Promise<T>((res, rej) => {
		resolve = res;
		reject = rej;
	});
	return { promise, resolve, reject };
}

function setup(overrides: Partial<SessionDeps> = {}) {
	const transport = new FakeTransport();
	const states: VoiceState[] = [];
	const turns: [string, boolean][] = [];
	const deps: SessionDeps = {
		start: vi.fn(async () => SESSION),
		ask: vi.fn(async (): Promise<VoiceReply> => ({ status: 'done', reply: 'Added.' })),
		wait: vi.fn(async (): Promise<VoiceReply> => ({ status: 'done', reply: 'Found it.' })),
		transport: vi.fn(async () => transport),
		onTurn: (chatId, ended) => turns.push([chatId, ended]),
		...overrides,
	};
	const controller = createVoiceController(deps, (s) => states.push(s));
	return { controller, transport, states, turns, deps };
}

/** Let the promise callbacks run. */
const flush = () => vi.advanceTimersByTimeAsync(0);

beforeEach(() => {
	vi.useFakeTimers();
});
afterEach(() => {
	vi.useRealTimers();
});

describe('starting', () => {
	it('asks for a session in the open chat with the time zone, then opens the transport', async () => {
		const { controller, transport, deps } = setup();
		await controller.start('chat_abc123', 'America/Chicago');
		expect(deps.start).toHaveBeenCalledWith({ chat_id: 'chat_abc123', timezone: 'America/Chicago' });
		expect(transport.opened).toBe(true);
		expect(controller.state.phase).toBe('connecting');
		transport.emit({ type: 'phase', phase: 'listening' });
		expect(controller.state.phase).toBe('listening');
	});

	it("shows the server's sentence when the session is refused", async () => {
		const refusal = Object.assign(new Error('x'), {
			status: 503,
			body: { error: 'Your server has no AI connected.' },
		});
		const { controller } = setup({ start: vi.fn(async () => Promise.reject(refusal)) });
		await controller.start('chat_abc123', 'UTC');
		expect(controller.state.phase).toBe('idle');
		expect(controller.state.error).toBe('Your server has no AI connected.');
	});

	it('shows the transport sentence when the microphone is refused', async () => {
		const transport = new FakeTransport();
		transport.open = async () => {
			throw new VoiceError('Your browser blocked the microphone.');
		};
		const { controller } = setup({ transport: vi.fn(async () => transport) });
		await controller.start('chat_abc123', 'UTC');
		expect(controller.state.error).toBe('Your browser blocked the microphone.');
	});

	it('ends the running session before starting another', async () => {
		const { controller, transport } = setup();
		await controller.start('chat_one', 'UTC');
		await controller.start('chat_two', 'UTC');
		expect(transport.closed).toBe(1);
		expect(controller.state.chatId).toBe('chat_two');
		expect(controller.state.error).toBeNull();
	});
});

describe('ask_virtues', () => {
	it("sends the request to your server and hands the model the server's answer", async () => {
		const { controller, transport, deps, turns } = setup();
		await controller.start('chat_abc123', 'UTC');
		transport.emit({ type: 'phase', phase: 'listening' });
		transport.emit({ type: 'tool', callId: 'c1', name: 'ask_virtues', args: '{"request":"Remind me at 5"}' });
		expect(controller.state.phase).toBe('thinking');
		await flush();
		expect(deps.ask).toHaveBeenCalledWith({ chat_id: 'chat_abc123', request: 'Remind me at 5', timezone: 'UTC' });
		expect(transport.results).toEqual([
			{ callId: 'c1', name: 'ask_virtues', output: JSON.stringify({ status: 'done', reply: 'Added.' }) },
		]);
		expect(controller.state.phase).toBe('listening');
		expect(turns).toEqual([
			['chat_abc123', false],
			['chat_abc123', true],
		]);
	});

	it('tells the model when your server could not be reached', async () => {
		const { controller, transport } = setup({ ask: vi.fn(async () => Promise.reject(new TypeError('offline'))) });
		await controller.start('chat_abc123', 'UTC');
		transport.emit({ type: 'tool', callId: 'c1', name: 'ask_virtues', args: '{"request":"x"}' });
		await flush();
		const output = JSON.parse(transport.results[0].output) as VoiceReply;
		expect(output.status).toBe('failed');
	});

	it('waits for a reply that is still working, and has the model say it when it lands', async () => {
		const later = deferred<VoiceReply>();
		const wait = vi
			.fn<SessionDeps['wait']>()
			.mockResolvedValueOnce({ status: 'working', reply: 'Still working.' })
			.mockReturnValueOnce(later.promise);
		const { controller, transport } = setup({
			ask: vi.fn(async (): Promise<VoiceReply> => ({ status: 'working', reply: 'Still working.' })),
			wait,
		});
		await controller.start('chat_abc123', 'UTC');
		transport.emit({ type: 'phase', phase: 'listening' });
		transport.emit({ type: 'tool', callId: 'c1', name: 'ask_virtues', args: '{"request":"Find flights"}' });
		await flush();
		expect(wait).toHaveBeenCalledTimes(2);
		// Silence while the reply is awaited does not end the session.
		await vi.advanceTimersByTimeAsync(IDLE_MS * 3);
		expect(controller.state.phase).toBe('listening');
		later.resolve({ status: 'done', reply: 'Three flights found.' });
		await flush();
		expect(transport.told).toEqual(['Three flights found.']);
		// Once it is said, silence ends the session again.
		await vi.advanceTimersByTimeAsync(IDLE_MS);
		expect(controller.state.phase).toBe('idle');
	});

	it('answers a tool it does not know with an error', async () => {
		const { controller, transport } = setup();
		await controller.start('chat_abc123', 'UTC');
		transport.emit({ type: 'tool', callId: 'c9', name: 'delete_everything', args: '{}' });
		expect(JSON.parse(transport.results[0].output)).toHaveProperty('error');
	});
});

describe('ending', () => {
	it('ends after the silence limit while listening', async () => {
		const { controller, transport } = setup();
		await controller.start('chat_abc123', 'UTC');
		transport.emit({ type: 'phase', phase: 'listening' });
		await vi.advanceTimersByTimeAsync(IDLE_MS - 100);
		transport.emit({ type: 'heard', text: 'Hello' });
		await vi.advanceTimersByTimeAsync(IDLE_MS - 100);
		expect(controller.state.phase).toBe('listening');
		await vi.advanceTimersByTimeAsync(200);
		expect(controller.state.phase).toBe('idle');
		expect(controller.state.error).toBeNull();
		expect(transport.closed).toBe(1);
	});

	it('does not count silence while the assistant speaks', async () => {
		const { controller, transport } = setup();
		await controller.start('chat_abc123', 'UTC');
		transport.emit({ type: 'phase', phase: 'speaking' });
		await vi.advanceTimersByTimeAsync(IDLE_MS * 2);
		expect(controller.state.phase).toBe('speaking');
	});

	it('ends at the time limit and says why', async () => {
		const { controller, transport } = setup();
		await controller.start('chat_abc123', 'UTC');
		transport.emit({ type: 'phase', phase: 'speaking' });
		await vi.advanceTimersByTimeAsync(LONGEST_MS);
		expect(controller.state.phase).toBe('idle');
		expect(controller.state.error).toMatch(/10 minutes/);
	});

	it('closes after the goodbye has played when the model calls end_session', async () => {
		const { controller, transport } = setup();
		await controller.start('chat_abc123', 'UTC');
		transport.emit({ type: 'phase', phase: 'speaking' });
		transport.emit({ type: 'tool', callId: 'c2', name: 'end_session', args: '{}' });
		// The call gets no answer, which would make the model speak again.
		expect(transport.results).toEqual([]);
		await vi.advanceTimersByTimeAsync(2_000);
		expect(controller.state.phase).toBe('speaking');
		transport.emit({ type: 'phase', phase: 'listening' });
		expect(controller.state.phase).toBe('idle');
		expect(transport.closed).toBe(1);
	});

	it('closes anyway when the goodbye runs long', async () => {
		const { controller, transport } = setup();
		await controller.start('chat_abc123', 'UTC');
		transport.emit({ type: 'phase', phase: 'speaking' });
		transport.emit({ type: 'tool', callId: 'c2', name: 'end_session', args: '{}' });
		await vi.advanceTimersByTimeAsync(GOODBYE_MS);
		expect(controller.state.phase).toBe('idle');
	});

	it('shows the sentence when the transport drops', async () => {
		const { controller, transport } = setup();
		await controller.start('chat_abc123', 'UTC');
		transport.emit({ type: 'ended', reason: 'error', message: 'Voice lost its connection.' });
		expect(controller.state.phase).toBe('idle');
		expect(controller.state.error).toBe('Voice lost its connection.');
	});

	it('ignores what an ended session reports afterwards', async () => {
		const { controller, transport } = setup();
		await controller.start('chat_abc123', 'UTC');
		const emit = transport.emit;
		controller.end();
		emit({ type: 'phase', phase: 'speaking' });
		emit({ type: 'tool', callId: 'c1', name: 'ask_virtues', args: '{"request":"x"}' });
		expect(controller.state.phase).toBe('idle');
		await flush();
		expect(transport.results).toEqual([]);
	});
});

describe('sentenceFor', () => {
	it('reads a string rejection, an old server and an unknown failure', () => {
		expect(sentenceFor('The microphone is in use.')).toBe('The microphone is in use.');
		expect(sentenceFor({ status: 404 })).toMatch(/Update your server/);
		expect(sentenceFor(new Error('boom'))).toBe(NOT_STARTED);
	});
});
