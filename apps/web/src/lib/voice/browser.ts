/**
 * The voice transport for the Mac app and a browser tab: Web Audio records
 * the microphone and plays the model's voice, and a browser WebSocket
 * carries both to the Vercel AI Gateway's realtime stream. The audio goes
 * from here to the gateway and the model's provider, never through your
 * server (`agents/build/privacy-boundary.md`).
 *
 * The browser's own echo cancellation keeps the assistant's voice out of
 * the microphone, so it can listen while it speaks and you can interrupt.
 */

import captureWorkletUrl from '$lib/dictation/captureWorklet.js?url';
import { resampler } from '$lib/dictation/pcm';
import { VoiceError } from './session';
import type { TransportEvent, VoiceSession, VoiceTransport } from './transport';
import {
	AUTH_SUBPROTOCOL_PREFIX,
	CHUNK_MS,
	SUBPROTOCOL,
	audioAppend,
	base64ToFloat32,
	chunker,
	loudness,
	parseServerEvent,
	sessionUpdate,
	tellFrame,
	toolOutput,
} from './wire';

const MIC_FAILURES: Record<string, string> = {
	NotAllowedError: 'Your browser blocked the microphone. Allow it for this site, then try again.',
	SecurityError: 'Your browser blocked the microphone. Allow it for this site, then try again.',
	NotFoundError: 'No microphone was found. Connect one, then try again.',
	NotReadableError: "Your microphone couldn't be opened. Close other apps using it, then try again.",
};
const NOT_CONNECTED = "Voice couldn't connect. Try again in a moment.";
const DROPPED = 'Voice lost its connection. Start it again to keep talking.';

/** How long the socket may take to open before the session gives up. */
const OPEN_TIMEOUT_MS = 10_000;
/** How often the levels go out: about 30 times a second. */
const LEVEL_MS = 33;

export function createBrowserTransport(): VoiceTransport {
	let socket: WebSocket | null = null;
	let mic: MediaStream | null = null;
	let audio: AudioContext | null = null;
	let emit: (event: TransportEvent) => void = () => {};
	let over = false;
	let muted = false;

	// Levels: one analyser listens to the microphone, one to the voice on
	// its way to the speakers.
	let micMeter: AnalyserNode | null = null;
	let outMeter: AnalyserNode | null = null;
	let output: GainNode | null = null;
	let meterTimer: ReturnType<typeof setInterval> | undefined;

	// Playback: each delta is scheduled right after the last, and every
	// source is kept so an interruption can stop them all at once.
	let playAt = 0;
	const playing = new Set<AudioBufferSourceNode>();
	let responding = false;
	let responseDone = false;

	/** The session `open` configured, for `updateInstructions` to send again. */
	let config: VoiceSession | null = null;
	const send = (frame: string) => {
		if (socket?.readyState === WebSocket.OPEN) socket.send(frame);
	};

	function release() {
		clearInterval(meterTimer);
		micMeter = outMeter = output = null;
		for (const source of playing) source.stop();
		playing.clear();
		for (const track of mic?.getTracks() ?? []) track.stop();
		mic = null;
		void audio?.close().catch(() => {});
		audio = null;
	}

	function end(reason: 'closed' | 'error', message?: string) {
		if (over) return;
		over = true;
		release();
		if (socket && socket.readyState <= WebSocket.OPEN) socket.close(1000);
		socket = null;
		emit({ type: 'ended', reason, message });
	}

	/** The response's audio has all played: back to listening. */
	function settle() {
		if (!responseDone || playing.size > 0) return;
		responding = false;
		responseDone = false;
		emit({ type: 'phase', phase: 'listening' });
	}

	function play(delta: string, rate: number) {
		if (!audio) return;
		const samples = base64ToFloat32(delta);
		if (samples.length === 0) return;
		const buffer = audio.createBuffer(1, samples.length, rate);
		buffer.getChannelData(0).set(samples);
		const source = audio.createBufferSource();
		source.buffer = buffer;
		source.connect(output ?? audio.destination);
		playAt = Math.max(playAt, audio.currentTime);
		source.start(playAt);
		playAt += buffer.duration;
		playing.add(source);
		source.onended = () => {
			playing.delete(source);
			settle();
		};
	}

	/** You started talking over the assistant: stop its voice where it is. */
	function interrupt() {
		for (const source of playing) {
			source.onended = null;
			source.stop();
		}
		playing.clear();
		playAt = 0;
		if (responding) {
			responding = false;
			responseDone = false;
			emit({ type: 'phase', phase: 'listening' });
		}
	}

	function onFrame(data: string, rate: number) {
		const ev = parseServerEvent(data);
		switch (ev.type) {
			case 'session-updated':
				emit({ type: 'phase', phase: 'listening' });
				return;
			case 'speech-started':
				interrupt();
				emit({ type: 'speech' });
				return;
			case 'input-transcription-completed':
				if (ev.transcript.trim()) emit({ type: 'heard', text: ev.transcript.trim() });
				return;
			case 'audio-delta':
				if (!responding) {
					responding = true;
					responseDone = false;
					emit({ type: 'phase', phase: 'speaking' });
				}
				play(ev.delta, rate);
				return;
			case 'transcript-delta':
				if (ev.delta) emit({ type: 'caption', who: ev.who, delta: ev.delta });
				return;
			case 'audio-transcript-done':
				if (ev.transcript.trim()) emit({ type: 'said', text: ev.transcript.trim() });
				return;
			case 'function-call-arguments-done':
				emit({ type: 'tool', callId: ev.callId, name: ev.name, args: ev.arguments });
				return;
			case 'response-done':
				if (responding) {
					responseDone = true;
					settle();
				}
				return;
			case 'error':
				// The gateway reports a problem in a frame and closes the socket
				// when it is fatal, so the frame alone ends nothing.
				console.warn('[voice] gateway error:', ev.message);
				return;
		}
	}

	return {
		canMute: true,
		async open(session, onEvent) {
			emit = onEvent;
			config = session;
			emit({ type: 'phase', phase: 'connecting' });
			try {
				mic = await navigator.mediaDevices.getUserMedia({
					audio: { channelCount: 1, echoCancellation: true, noiseSuppression: true, autoGainControl: true },
				});
			} catch (e) {
				over = true;
				throw new VoiceError(MIC_FAILURES[(e as DOMException)?.name] ?? NOT_CONNECTED);
			}
			if (over) {
				release();
				return;
			}

			const toChunks = chunker(Math.round((session.sample_rate * CHUNK_MS) / 1000));
			try {
				audio = new AudioContext();
				// A context made after the permission prompt can start suspended.
				void audio.resume().catch(() => {});
				await audio.audioWorklet.addModule(captureWorkletUrl);
				const capture = new AudioWorkletNode(audio, 'virtues-dictation-capture', {
					numberOfOutputs: 0,
					channelCount: 1,
					channelCountMode: 'explicit',
				});
				const resample = resampler(audio.sampleRate, session.sample_rate);
				capture.port.onmessage = (e: MessageEvent<Float32Array>) => {
					// Muted: nothing leaves, and the session stays open.
					if (muted) return;
					for (const chunk of toChunks(resample(e.data))) send(audioAppend(chunk));
				};
				const source = audio.createMediaStreamSource(mic);
				source.connect(capture);
				micMeter = audio.createAnalyser();
				micMeter.fftSize = 1024;
				source.connect(micMeter);
				output = audio.createGain();
				outMeter = audio.createAnalyser();
				outMeter.fftSize = 1024;
				output.connect(outMeter);
				outMeter.connect(audio.destination);
				const micBuf = new Float32Array(micMeter.fftSize);
				const outBuf = new Float32Array(outMeter.fftSize);
				meterTimer = setInterval(() => {
					if (!micMeter || !outMeter) return;
					micMeter.getFloatTimeDomainData(micBuf);
					outMeter.getFloatTimeDomainData(outBuf);
					emit({ type: 'level', mic: muted ? 0 : loudness(micBuf), out: loudness(outBuf) });
				}, LEVEL_MS);
			} catch {
				over = true;
				release();
				throw new VoiceError(NOT_CONNECTED);
			}
			// Closed while the microphone was starting.
			if (over) {
				release();
				return;
			}

			await new Promise<void>((resolve, reject) => {
				const ws = new WebSocket(session.url, [SUBPROTOCOL, AUTH_SUBPROTOCOL_PREFIX + session.token]);
				socket = ws;
				let opened = false;
				const fail = () => {
					if (opened) return;
					over = true;
					release();
					socket = null;
					ws.close();
					reject(new VoiceError(NOT_CONNECTED));
				};
				const timeout = setTimeout(fail, OPEN_TIMEOUT_MS);
				ws.onopen = () => {
					opened = true;
					clearTimeout(timeout);
					ws.send(sessionUpdate(session));
					resolve();
				};
				ws.onmessage = (e) => {
					if (!over && typeof e.data === 'string') onFrame(e.data, session.sample_rate);
				};
				ws.onerror = () => (opened ? end('error', DROPPED) : fail());
				ws.onclose = (e) => {
					if (!opened) return fail();
					if (e.code === 1000) end('closed');
					else end('error', DROPPED);
				};
			});
		},
		toolResult(callId, name, output) {
			for (const frame of toolOutput(callId, name, output)) send(frame);
		},
		tell(text) {
			send(tellFrame(text));
		},
		setMuted(next) {
			muted = next;
		},
		updateInstructions(instructions) {
			if (config) send(sessionUpdate({ ...config, instructions }));
		},
		close() {
			end('closed');
		},
	};
}
