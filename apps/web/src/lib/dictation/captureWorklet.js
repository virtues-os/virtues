// @ts-nocheck: this file runs in the audio worklet scope, whose globals the page's types do not have.
/**
 * Runs on the audio thread. Collects the microphone's samples into blocks of
 * about 40 ms and posts each block to the page, which resamples and sends
 * it (`browser.ts`). Plain JavaScript, loaded by address: an audio worklet
 * is its own module and the page's script policy allows only the page's own
 * files.
 */
const BLOCK = 2048;

class Capture extends AudioWorkletProcessor {
	constructor() {
		super();
		this.block = new Float32Array(BLOCK);
		this.filled = 0;
	}

	process(inputs) {
		const channel = inputs[0]?.[0];
		if (!channel) return true;
		let read = 0;
		while (read < channel.length) {
			const take = Math.min(channel.length - read, BLOCK - this.filled);
			this.block.set(channel.subarray(read, read + take), this.filled);
			this.filled += take;
			read += take;
			if (this.filled === BLOCK) {
				this.port.postMessage(this.block);
				this.block = new Float32Array(BLOCK);
				this.filled = 0;
			}
		}
		return true;
	}
}

registerProcessor('virtues-dictation-capture', Capture);
