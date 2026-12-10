import { describe, expect, it } from 'vitest';
import type { VoiceSession } from './transport';
import {
	audioAppend,
	base64ToFloat32,
	chunker,
	int16ToBase64,
	loudness,
	parseServerEvent,
	sessionUpdate,
	tellFrame,
	tellInstructions,
	toolOutput,
} from './wire';

const SESSION: VoiceSession = {
	token: 'tok',
	url: 'wss://gateway.example.com/realtime',
	model: 'voice-model',
	sample_rate: 24000,
	voice: 'Ara',
	instructions: 'Be brief.',
	tools: [{ type: 'function', name: 'ask_virtues' }],
	chat_id: 'chat_abc123',
};

describe('frames sent', () => {
	it('configures the session from what your server answered', () => {
		const frame = JSON.parse(sessionUpdate(SESSION));
		expect(frame.type).toBe('session-update');
		expect(frame.config).toMatchObject({
			instructions: 'Be brief.',
			voice: 'Ara',
			tools: SESSION.tools,
			inputAudioFormat: { type: 'audio/pcm', rate: 24000 },
			outputAudioFormat: { type: 'audio/pcm', rate: 24000 },
			inputAudioTranscription: {},
			outputAudioTranscription: {},
			turnDetection: { type: 'server-vad' },
		});
	});

	it("answers a tool and asks the model to go on", () => {
		const [item, next] = toolOutput('c1', 'ask_virtues', '{"status":"done"}').map((f) => JSON.parse(f));
		expect(item).toEqual({
			type: 'conversation-item-create',
			item: { type: 'function-call-output', callId: 'c1', name: 'ask_virtues', output: '{"status":"done"}' },
		});
		expect(next).toEqual({ type: 'response-create' });
	});

	it('carries a late reply in a response of its own', () => {
		const frame = JSON.parse(tellFrame(tellInstructions('Three flights found.')));
		expect(frame.type).toBe('response-create');
		expect(frame.options.instructions).toContain('Three flights found.');
		expect(frame.options.instructions).toContain('Tell the person');
	});

	it('gives a late reply its notes for follow-ups, and falls back to them', () => {
		const both = tellInstructions('Three flights found.', '- AA 12, 9 AM\n- UA 7, noon');
		expect(both).toContain('Tell the person this, as it is or shorter:\n\nThree flights found.');
		expect(both).toContain('for follow-up questions only');
		const notesOnly = tellInstructions('', '- AA 12, 9 AM\n- UA 7, noon');
		expect(notesOnly).toContain('the one thing in them that answers the request');
		expect(notesOnly).toContain('- AA 12, 9 AM');
	});

	it('sends audio as base64 little-endian samples', () => {
		const frame = JSON.parse(audioAppend(new Int16Array([1, -2])));
		expect(frame).toEqual({ type: 'input-audio-append', audio: 'AQD+/w==' });
	});
});

describe('frames received', () => {
	it('reads the events the transport uses', () => {
		expect(parseServerEvent('{"type":"session-updated","session":{}}')).toEqual({ type: 'session-updated' });
		expect(parseServerEvent('{"type":"audio-chunk","delta":"AAA="}')).toEqual({ type: 'audio-delta', delta: 'AAA=' });
		expect(
			parseServerEvent('{"type":"function-call-arguments-done","callId":"c1","name":"end_session","arguments":"{}"}'),
		).toEqual({ type: 'function-call-arguments-done', callId: 'c1', name: 'end_session', arguments: '{}' });
		expect(parseServerEvent('{"type":"input-transcription-completed","transcript":"Hi"}')).toEqual({
			type: 'input-transcription-completed',
			transcript: 'Hi',
		});
	});

	it('treats anything else as other', () => {
		expect(parseServerEvent('not json')).toEqual({ type: 'other' });
		expect(parseServerEvent('{"type":"rate-limits-updated"}')).toEqual({ type: 'other' });
		expect(parseServerEvent('null')).toEqual({ type: 'other' });
	});
});

describe('audio', () => {
	it('cuts samples into equal chunks across feeds', () => {
		const cut = chunker(4);
		expect(cut(new Int16Array([1, 2, 3]))).toEqual([]);
		const out = cut(new Int16Array([4, 5, 6, 7, 8, 9]));
		expect(out.map((c) => Array.from(c))).toEqual([
			[1, 2, 3, 4],
			[5, 6, 7, 8],
		]);
		expect(cut(new Int16Array([10, 11, 12])).map((c) => Array.from(c))).toEqual([[9, 10, 11, 12]]);
	});

	it('round-trips samples through base64', () => {
		const samples = new Int16Array([0, 16384, -16384, 32767, -32768]);
		const back = base64ToFloat32(int16ToBase64(samples));
		expect(Array.from(back)).toEqual([0, 0.5, -0.5, 32767 / 32768, -1]);
	});

	it('encodes a chunk past the size one call can spread', () => {
		const samples = new Int16Array(40000).fill(256);
		expect(base64ToFloat32(int16ToBase64(samples)).length).toBe(40000);
	});
});

describe('transcript pieces and loudness', () => {
	it('reads the pieces of both transcripts', () => {
		expect(parseServerEvent(JSON.stringify({ type: 'audio-transcript-delta', delta: 'You have' }))).toEqual({
			type: 'transcript-delta',
			who: 'assistant',
			delta: 'You have',
		});
		expect(parseServerEvent(JSON.stringify({ type: 'input-transcription-delta', delta: 'What' }))).toEqual({
			type: 'transcript-delta',
			who: 'you',
			delta: 'What',
		});
	});

	it('measures silence as 0 and a loud signal as 1', () => {
		expect(loudness(new Float32Array(480))).toBe(0);
		expect(loudness(new Float32Array(480).fill(0.5))).toBe(1);
		expect(loudness(new Float32Array(480).fill(0.05))).toBeCloseTo(0.3, 5);
	});
});
