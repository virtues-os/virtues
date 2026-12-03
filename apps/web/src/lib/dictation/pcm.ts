/**
 * Turns the microphone's samples into what the transcription stream takes:
 * 16-bit little-endian mono PCM at the stream's rate.
 */

/**
 * A resampler from `fromRate` to `toRate`, fed one block at a time. Each
 * output sample is the average of the input samples that fall in its span,
 * which also filters out what the lower rate cannot carry. The span left
 * over at the end of a block is carried into the next, so blocks join
 * without a click.
 */
export function resampler(fromRate: number, toRate: number): (block: Float32Array) => Int16Array<ArrayBuffer> {
	const step = fromRate / toRate;
	let sum = 0;
	let count = 0;
	// How far into the current output sample's span the input has come.
	let position = 0;
	return (block) => {
		const out = new Int16Array(Math.ceil((block.length + position) / step) + 1);
		let written = 0;
		for (let i = 0; i < block.length; i++) {
			sum += block[i];
			count++;
			position++;
			if (position >= step) {
				out[written++] = toInt16(sum / count);
				sum = 0;
				count = 0;
				position -= step;
			}
		}
		return out.subarray(0, written);
	};
}

function toInt16(sample: number): number {
	const clamped = Math.max(-1, Math.min(1, sample));
	return Math.round(clamped < 0 ? clamped * 0x8000 : clamped * 0x7fff);
}
