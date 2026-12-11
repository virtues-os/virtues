import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
	GOODBYE_MS,
	ASK_DEADLINE_MS,
	CHECK_IN_MS,
	IDLE_MS,
	LONGEST_MS,
	STEPS_MS,
	addCaption,
	createVoiceController,
	finishCaption,
	sentenceFor,
	spokenContext,
	type SessionDeps,
	type VoiceReply,
	type VoiceState,
} from './session';
import { NOT_STARTED, VoiceError } from './transport';
import { tellInstructions } from './wire';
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
	canMute = true;
	muted: boolean[] = [];
	instructions: string[] = [];
	setMuted(muted: boolean) {
		this.muted.push(muted);
	}
	updateInstructions(instructions: string) {
		this.instructions.push(instructions);
	}
	async open(session: VoiceSession, emit: (event: TransportEvent) => void) {
		this.emit = emit;
		this.opened = true;
		this.instructions.push(session.instructions);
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

/** A quiet stretch until the session ends: the check-in, the wait after it, and the goodbye's grace. */
const UNTIL_GONE = IDLE_MS + CHECK_IN_MS + 1_500;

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

	it('closes the transport it never opened when the session is refused', async () => {
		const { controller, transport } = setup({ start: vi.fn(async () => Promise.reject(new Error('x'))) });
		await controller.start('chat_abc123', 'UTC');
		await flush();
		expect(transport.opened).toBe(false);
		expect(transport.closed).toBe(1);
		expect(controller.state.phase).toBe('idle');
	});

	it('does not open a session that arrives after its deadline', async () => {
		const session = deferred<VoiceSession>();
		const { controller, transport } = setup({ start: vi.fn(() => session.promise) });
		const started = controller.start('chat_abc123', 'UTC', undefined, 4_000);
		await vi.advanceTimersByTimeAsync(5_000);
		session.resolve(SESSION);
		await started;
		expect(transport.opened).toBe(false);
		expect(transport.closed).toBe(1);
		expect(controller.state.phase).toBe('idle');
		expect(controller.state.error).toBeNull();
	});

	it('gives up at the deadline when the session never answers', async () => {
		const session = deferred<VoiceSession>();
		const { controller, transport } = setup({ start: vi.fn(() => session.promise) });
		void controller.start('chat_abc123', 'UTC', undefined, 4_000);
		await vi.advanceTimersByTimeAsync(4_000);
		expect(transport.opened).toBe(false);
		expect(transport.closed).toBe(1);
		expect(controller.state.phase).toBe('idle');
		expect(controller.state.error).toBeNull();
	});

	it('opens a session that arrives inside its deadline', async () => {
		const { controller, transport } = setup();
		await controller.start('chat_abc123', 'UTC', undefined, 4_000);
		expect(transport.opened).toBe(true);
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
		expect(deps.ask).toHaveBeenCalledWith(
			{ chat_id: 'chat_abc123', request: 'Remind me at 5', timezone: 'UTC', lines: [] },
			expect.any(AbortSignal),
		);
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
		expect(transport.told).toEqual([tellInstructions('Three flights found.')]);
		// Once it is said, silence ends the session again.
		await vi.advanceTimersByTimeAsync(UNTIL_GONE);
		expect(controller.state.phase).toBe('idle');
	});

	it('a request from an ended session does not change the next session', async () => {
		const first = deferred<VoiceReply>();
		const ask = vi
			.fn<SessionDeps['ask']>()
			.mockReturnValueOnce(first.promise)
			.mockReturnValueOnce(new Promise(() => {}));
		const { controller, transport } = setup({ ask });
		await controller.start('chat_abc123', 'UTC');
		transport.emit({ type: 'phase', phase: 'listening' });
		transport.emit({ type: 'tool', callId: 'c1', name: 'ask_virtues', args: '{"request":"x"}' });
		controller.end();
		await controller.start('chat_abc123', 'UTC');
		transport.emit({ type: 'phase', phase: 'listening' });
		first.resolve({ status: 'done', reply: 'Late.' });
		await flush();
		transport.emit({ type: 'tool', callId: 'c2', name: 'ask_virtues', args: '{"request":"y"}' });
		await flush();
		expect(controller.state.phase).toBe('thinking');
	});

	it('ending the session aborts the request and the wait it was holding', async () => {
		const signals: AbortSignal[] = [];
		const { controller, transport } = setup({
			ask: vi.fn(async (): Promise<VoiceReply> => ({ status: 'working', reply: 'Still working.' })),
			wait: vi.fn((_body, signal) => {
				signals.push(signal);
				return new Promise<VoiceReply>(() => {});
			}),
		});
		await controller.start('chat_abc123', 'UTC');
		transport.emit({ type: 'phase', phase: 'listening' });
		transport.emit({ type: 'tool', callId: 'c1', name: 'ask_virtues', args: '{"request":"x"}' });
		await flush();
		expect(signals[0].aborted).toBe(false);
		controller.end();
		expect(signals[0].aborted).toBe(true);
	});

	it('a request your server never answers is given up after its deadline', async () => {
		const { controller, transport } = setup({
			ask: vi.fn(
				(_body, signal) =>
					new Promise<VoiceReply>((_res, rej) => signal.addEventListener('abort', () => rej(new Error('aborted')))),
			),
		});
		await controller.start('chat_abc123', 'UTC');
		transport.emit({ type: 'phase', phase: 'listening' });
		transport.emit({ type: 'tool', callId: 'c1', name: 'ask_virtues', args: '{"request":"x"}' });
		await vi.advanceTimersByTimeAsync(ASK_DEADLINE_MS);
		expect(JSON.parse(transport.results[0].output).status).toBe('failed');
		expect(controller.state.phase).toBe('listening');
	});

	it('a late reply that lands while the assistant speaks is said once it stops', async () => {
		const later = deferred<VoiceReply>();
		const { controller, transport } = setup({
			ask: vi.fn(async (): Promise<VoiceReply> => ({ status: 'working', reply: 'Still working.' })),
			wait: vi.fn(() => later.promise),
		});
		await controller.start('chat_abc123', 'UTC');
		transport.emit({ type: 'phase', phase: 'listening' });
		transport.emit({ type: 'tool', callId: 'c1', name: 'ask_virtues', args: '{"request":"x"}' });
		await flush();
		transport.emit({ type: 'phase', phase: 'speaking' });
		later.resolve({ status: 'done', reply: 'Found it.' });
		await flush();
		expect(transport.told).toEqual([]);
		transport.emit({ type: 'phase', phase: 'listening' });
		expect(transport.told).toEqual([tellInstructions('Found it.')]);
	});

	it('answers a tool it does not know with an error', async () => {
		const { controller, transport } = setup();
		await controller.start('chat_abc123', 'UTC');
		transport.emit({ type: 'tool', callId: 'c9', name: 'delete_everything', args: '{}' });
		expect(JSON.parse(transport.results[0].output)).toHaveProperty('error');
	});
});

describe('ending', () => {
	it('does not end while you are still talking', async () => {
		const { controller, transport } = setup();
		await controller.start('chat_abc123', 'UTC');
		transport.emit({ type: 'phase', phase: 'listening' });
		await vi.advanceTimersByTimeAsync(IDLE_MS - 1_000);
		// You start a long sentence; your words arrive only when you stop.
		transport.emit({ type: 'speech' });
		await vi.advanceTimersByTimeAsync(IDLE_MS);
		expect(controller.state.phase).toBe('listening');
		transport.emit({ type: 'heard', text: 'And one more thing about Friday' });
		await vi.advanceTimersByTimeAsync(UNTIL_GONE);
		expect(controller.state.phase).toBe('idle');
	});

	it('asks whether you are still there, then says goodbye and ends', async () => {
		const { controller, transport } = setup();
		await controller.start('chat_abc123', 'UTC');
		transport.emit({ type: 'phase', phase: 'listening' });
		await vi.advanceTimersByTimeAsync(IDLE_MS - 100);
		transport.emit({ type: 'heard', text: 'Hello' });
		await vi.advanceTimersByTimeAsync(IDLE_MS - 100);
		expect(transport.told).toEqual([]);
		await vi.advanceTimersByTimeAsync(200);
		expect(transport.told).toHaveLength(1);
		expect(transport.told[0]).toContain('still there');
		// The check-in plays, then nobody answers.
		transport.emit({ type: 'phase', phase: 'speaking' });
		transport.emit({ type: 'phase', phase: 'listening' });
		await vi.advanceTimersByTimeAsync(CHECK_IN_MS);
		expect(transport.told).toHaveLength(2);
		expect(transport.told[1]).toContain('goodbye');
		expect(controller.state.phase).toBe('listening');
		transport.emit({ type: 'phase', phase: 'speaking' });
		transport.emit({ type: 'phase', phase: 'listening' });
		expect(controller.state.phase).toBe('idle');
		expect(controller.state.error).toBeNull();
		expect(transport.closed).toBe(1);
	});

	it('an answer to the check-in starts the clock over', async () => {
		const { controller, transport } = setup();
		await controller.start('chat_abc123', 'UTC');
		transport.emit({ type: 'phase', phase: 'listening' });
		await vi.advanceTimersByTimeAsync(IDLE_MS);
		expect(transport.told).toHaveLength(1);
		transport.emit({ type: 'heard', text: 'Yes, still here' });
		await vi.advanceTimersByTimeAsync(CHECK_IN_MS + 1_000);
		// No goodbye: the next quiet stretch is a full one, ending in a new check-in.
		expect(transport.told).toHaveLength(1);
		// A full quiet stretch after the answer.
		await vi.advanceTimersByTimeAsync(IDLE_MS - CHECK_IN_MS - 1_000);
		expect(transport.told).toHaveLength(2);
		expect(transport.told[1]).toContain('still there');
	});

	it('talking over the goodbye keeps the session', async () => {
		const { controller, transport } = setup();
		await controller.start('chat_abc123', 'UTC');
		transport.emit({ type: 'phase', phase: 'listening' });
		await vi.advanceTimersByTimeAsync(IDLE_MS + CHECK_IN_MS);
		expect(transport.told).toHaveLength(2);
		transport.emit({ type: 'phase', phase: 'speaking' });
		transport.emit({ type: 'speech' });
		transport.emit({ type: 'phase', phase: 'listening' });
		await vi.advanceTimersByTimeAsync(5_000);
		expect(controller.state.phase).toBe('listening');
		expect(transport.closed).toBe(0);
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

describe('what the chat keeps', () => {
	it('your last words are what you said after the assistant last spoke', () => {
		expect(
			spokenContext([
				{ who: 'assistant', text: 'Hi Nick.' },
				{ who: 'you', text: 'Move the cake thing' },
				{ who: 'you', text: 'to Friday' },
			]),
		).toEqual({
			words: 'Move the cake thing to Friday',
			lines: [
				{ who: 'assistant', text: 'Hi Nick.' },
				{ who: 'you', text: 'Move the cake thing' },
				{ who: 'you', text: 'to Friday' },
			],
		});
		expect(spokenContext([{ who: 'assistant', text: 'On it.' }])).toEqual({ lines: [{ who: 'assistant', text: 'On it.' }] });
	});

	it('a request carries your words, and the end of the session goes under its reply', async () => {
		const transcript = vi.fn(async () => undefined);
		const { controller, transport, deps } = setup({
			ask: vi.fn(async (): Promise<VoiceReply> => ({ status: 'done', reply: 'Moved.', message_id: 'msg_r1' })),
			transcript,
		});
		await controller.start('chat_abc123', 'UTC');
		transport.emit({ type: 'phase', phase: 'listening' });
		transport.emit({ type: 'said', text: 'Hi Nick.' });
		transport.emit({ type: 'heard', text: 'Move the cake thing to Friday' });
		transport.emit({ type: 'tool', callId: 'c1', name: 'ask_virtues', args: '{"request":"Move my task Order the cake to Friday"}' });
		await flush();
		expect(deps.ask).toHaveBeenCalledWith(
			expect.objectContaining({
				request: 'Move my task Order the cake to Friday',
				words: 'Move the cake thing to Friday',
				lines: [
					{ who: 'assistant', text: 'Hi Nick.' },
					{ who: 'you', text: 'Move the cake thing to Friday' },
				],
			}),
			expect.any(AbortSignal),
		);
		transport.emit({ type: 'said', text: 'Done, it is on Friday now.' });
		controller.end();
		expect(transcript).toHaveBeenCalledWith({
			chat_id: 'chat_abc123',
			lines: [{ who: 'assistant', text: 'Done, it is on Friday now.' }],
			after: 'msg_r1',
		});
	});

	it('a session where you said nothing leaves no chat behind', async () => {
		const transcript = vi.fn(async () => undefined);
		const { controller, transport } = setup({ transcript });
		await controller.start('chat_abc123', 'UTC');
		transport.emit({ type: 'phase', phase: 'listening' });
		transport.emit({ type: 'said', text: 'Hi Nick.' });
		controller.end();
		expect(transcript).not.toHaveBeenCalled();
	});
});

describe('sentenceFor', () => {
	it('reads a string rejection, an old server and an unknown failure', () => {
		expect(sentenceFor('The microphone is in use.')).toBe('The microphone is in use.');
		expect(sentenceFor({ status: 404 })).toMatch(/Update your server/);
		expect(sentenceFor(new Error('boom'))).toBe(NOT_STARTED);
	});
});

describe('captions', () => {
	it('joins pieces into the open line and finishes it with the whole transcript', () => {
		let lines = addCaption([], 'you', 'What tasks');
		lines = addCaption(lines, 'you', ' do I have?');
		expect(lines).toEqual([{ who: 'you', text: 'What tasks do I have?', final: false }]);
		lines = finishCaption(lines, 'you', 'What tasks do I have open?');
		expect(lines).toEqual([{ who: 'you', text: 'What tasks do I have open?', final: true }]);
		lines = addCaption(lines, 'assistant', 'You have');
		expect(lines.map((l) => l.who)).toEqual(['you', 'assistant']);
	});

	it('takes a whole line from a transport that sends no pieces', () => {
		expect(finishCaption([], 'assistant', 'Done.')).toEqual([{ who: 'assistant', text: 'Done.', final: true }]);
	});

	it('keeps the last six lines', () => {
		let lines: ReturnType<typeof addCaption> = [];
		for (let i = 0; i < 9; i++) lines = finishCaption(lines, i % 2 ? 'you' : 'assistant', `line ${i}`);
		expect(lines).toHaveLength(6);
		expect(lines[5].text).toBe('line 8');
	});

	it('records who said each finished line for the row the session ends in', async () => {
		const { controller, transport } = setup();
		await controller.start('chat_abc123', 'UTC');
		transport.emit({ type: 'caption', who: 'you', delta: 'Hello' });
		transport.emit({ type: 'heard', text: 'Hello there.' });
		transport.emit({ type: 'said', text: 'Hi.' });
		expect(controller.state.lines.map((l) => [l.who, l.text, l.final])).toEqual([
			['you', 'Hello there.', true],
			['assistant', 'Hi.', true],
		]);
		expect(controller.state.spoken).toEqual(['you', 'assistant']);
	});
});

describe('steps', () => {
	it('reads the steps while your server works, and marks them done when the turn ends', async () => {
		const asked = deferred<VoiceReply>();
		const steps = vi
			.fn()
			.mockResolvedValueOnce({ steps: [], done: true })
			.mockResolvedValueOnce({
				steps: [{ id: 'c1', tool: 'sql_query', input: {}, state: 'running' }],
				done: false,
			})
			.mockResolvedValue({ steps: [], done: true });
		const { controller, transport } = setup({ ask: vi.fn(() => asked.promise), steps });
		await controller.start('chat_abc123', 'UTC');
		transport.emit({ type: 'tool', callId: 'call_1', name: 'ask_virtues', args: '{"request":"Tasks?"}' });
		await flush();
		await vi.advanceTimersByTimeAsync(STEPS_MS);
		expect(controller.state.steps).toEqual([{ id: 'c1', tool: 'sql_query', input: {}, state: 'running' }]);
		asked.resolve({ status: 'done', reply: 'Three.' });
		await vi.advanceTimersByTimeAsync(STEPS_MS * 2);
		expect(controller.state.steps.map((s) => s.state)).toEqual(['done']);
		const reads = steps.mock.calls.length;
		await vi.advanceTimersByTimeAsync(STEPS_MS * 5);
		expect(steps.mock.calls.length).toBe(reads);
	});
});

describe('mute', () => {
	it('stops sending the microphone on a transport that can mute', async () => {
		const { controller, transport } = setup();
		await controller.start('chat_abc123', 'UTC');
		expect(controller.state.canMute).toBe(true);
		controller.setMuted(true);
		expect(transport.muted).toEqual([true]);
		expect(controller.state.muted).toBe(true);
	});

	it('passes levels on without changing the state', async () => {
		const onLevel = vi.fn();
		const { controller, transport, states } = setup({ onLevel });
		await controller.start('chat_abc123', 'UTC');
		const before = states.length;
		transport.emit({ type: 'level', mic: 0.4, out: 0 });
		expect(onLevel).toHaveBeenCalledWith(0.4, 0);
		expect(states.length).toBe(before);
	});
});

describe('looking at', () => {
	const TASK = { line: 'Looking at: task "Order the cake"', page: null };
	const PAGE = { line: 'Looking at: page "Trip"', page: { page_id: 'page_trip', page_title: 'Trip' } };

	it('opens with the line last in the instructions', async () => {
		const { controller, transport } = setup();
		controller.lookAt(TASK);
		await controller.start('chat_abc123', 'UTC');
		expect(transport.instructions).toEqual([`${SESSION.instructions}\n\n${TASK.line}`]);
	});

	it('sends the new line when you move, and nothing when it is the same', async () => {
		const { controller, transport } = setup();
		await controller.start('chat_abc123', 'UTC');
		controller.lookAt(PAGE);
		controller.lookAt({ ...PAGE });
		expect(transport.instructions).toEqual([SESSION.instructions, `${SESSION.instructions}\n\n${PAGE.line}`]);
	});

	it('sends nothing while no session runs', () => {
		const { controller, transport } = setup();
		controller.lookAt(TASK);
		expect(transport.instructions).toEqual([]);
	});

	it('sends the open page with a spoken request', async () => {
		const { controller, transport, deps } = setup();
		await controller.start('chat_abc123', 'UTC');
		controller.lookAt(PAGE);
		transport.emit({ type: 'tool', callId: 'c1', name: 'ask_virtues', args: '{"request":"Summarize this page"}' });
		await flush();
		expect(deps.ask).toHaveBeenCalledWith(
			{ chat_id: 'chat_abc123', request: 'Summarize this page', timezone: 'UTC', page: PAGE.page, lines: [] },
			expect.any(AbortSignal),
		);
	});
});
