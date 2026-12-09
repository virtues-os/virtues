<script lang="ts">
	/**
	 * The voice your assistant speaks in when you talk live. Choosing one saves
	 * it at once on the assistant profile (`voice`); a live session and the
	 * spoken greetings use it when they name no voice of their own. The play
	 * control plays one of that voice's greetings, which your server writes
	 * and renders the first time a voice is asked for
	 * (`GET /api/voice/greetings`).
	 */
	import { onDestroy, onMount } from 'svelte';
	import { toast } from 'svelte-sonner';
	import { getAssistantProfile, request, updateAssistantProfile } from '$lib/api/client';

	interface Greetings {
		clips: { index: number; text: string; url: string }[];
	}

	let voices = $state<string[]>([]);
	// `null` until the profile says; the first voice when it holds none.
	let current = $state<string | null>(null);
	let error = $state<string | null>(null);
	let preparing = $state<string | null>(null);
	let playing = $state<string | null>(null);
	let audio: HTMLAudioElement | null = null;
	let audioUrl: string | null = null;

	onMount(() => {
		void load();
		return stop;
	});

	async function load() {
		try {
			const [list, profile] = await Promise.all([
				request<{ voices: string[] }>('/voice/voices'),
				getAssistantProfile<{ voice?: string | null }>(),
			]);
			voices = list.voices;
			current = profile.voice ?? list.voices[0] ?? null;
			error = null;
		} catch {
			error = "Your server couldn't load the voices.";
		}
	}

	async function choose(voice: string) {
		if (voice === current) return;
		const before = current;
		current = voice;
		try {
			await updateAssistantProfile({ voice });
			error = null;
		} catch {
			current = before;
			error = "Your server couldn't save that. It kept the voice before.";
		}
	}

	function stop() {
		audio?.pause();
		audio = null;
		if (audioUrl) URL.revokeObjectURL(audioUrl);
		audioUrl = null;
		playing = null;
	}

	// Each sample gets a number; one that finishes after another started, or
	// after Settings closed, is dropped instead of played.
	let sampleN = 0;
	let gone = false;
	onDestroy(() => {
		gone = true;
		sampleN++;
	});

	async function sample(voice: string) {
		if (preparing === voice) return;
		if (playing === voice) {
			stop();
			return;
		}
		stop();
		const n = ++sampleN;
		preparing = voice;
		try {
			const set = await request<Greetings>('/voice/greetings', { query: { voice } });
			const clip = set.clips[Math.floor(Math.random() * set.clips.length)];
			if (!clip) throw new Error('no clips');
			// A clip is a file, not JSON, so it is fetched as one, as a drive
			// download is; the object URL plays on every platform.
			const res = await fetch(clip.url);
			if (!res.ok) throw new Error(res.statusText);
			const blob = await res.blob();
			if (n !== sampleN || gone) return;
			audioUrl = URL.createObjectURL(blob);
			audio = new Audio(audioUrl);
			audio.onended = stop;
			playing = voice;
			await audio.play();
		} catch {
			if (n !== sampleN || gone) return;
			stop();
			toast.error(`Your server couldn't play a sample of ${voice}. Try again in a moment.`);
		} finally {
			if (n === sampleN) preparing = null;
		}
	}
</script>

<section>
	<h2 class="settings-label">Voice</h2>
	<p class="sec-hint">The voice your assistant speaks in when you talk live.</p>
	{#if voices.length && current}
		<ul class="voices" role="radiogroup" aria-label="Voice">
			{#each voices as voice (voice)}
				<li class="voice" class:chosen={voice === current}>
					<button
						type="button"
						class="pick"
						role="radio"
						aria-checked={voice === current}
						onclick={() => choose(voice)}
					>
						<span class="mark" aria-hidden="true"></span>
						<span class="name">{voice}</span>
					</button>
					<button
						type="button"
						class="play"
						aria-label={playing === voice ? `Stop the sample of ${voice}` : `Play a sample of ${voice}`}
						disabled={preparing !== null && preparing !== voice}
						onclick={() => sample(voice)}
					>
						{#if preparing === voice}
							<span class="status">Preparing a sample</span>
						{:else if playing === voice}
							<svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">
								<rect x="4" y="4" width="8" height="8" rx="1.5" fill="currentColor" />
							</svg>
						{:else}
							<svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">
								<path d="M5 3.5v9l7.5-4.5z" fill="currentColor" />
							</svg>
						{/if}
					</button>
				</li>
			{/each}
		</ul>
	{/if}
	{#if error}
		<p class="field-error" role="alert">{error}</p>
	{/if}
</section>

<style>
	section {
		display: flex;
		flex-direction: column;
		gap: 12px;
	}

	.voices {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
		gap: 4px 16px;
	}

	.voice {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 8px;
		min-height: 36px;
	}

	.pick,
	.play {
		background: none;
		border: none;
		padding: 0;
		color: inherit;
		font: inherit;
		cursor: pointer;
		outline: none;
	}

	.pick {
		display: flex;
		align-items: center;
		gap: 10px;
		min-height: 36px;
		flex: 1;
		text-align: left;
	}

	.mark {
		width: 14px;
		height: 14px;
		border-radius: 50%;
		border: 1.25px solid var(--color-border-strong, var(--color-foreground-subtle));
		flex: none;
		transition: border-color 120ms ease;
	}

	.chosen .mark {
		border: 4.5px solid var(--color-foreground);
	}

	.name {
		font-size: var(--text-body);
		color: var(--color-foreground);
	}

	.play {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		min-width: 28px;
		min-height: 28px;
		border-radius: 50%;
		color: var(--color-foreground-subtle);
	}

	.play:hover:not(:disabled) {
		color: var(--color-foreground);
	}

	.play:disabled {
		opacity: 0.4;
		cursor: default;
	}

	.status {
		font-size: var(--text-caption);
		color: var(--color-foreground-subtle);
		white-space: nowrap;
	}

	.sec-hint,
	.field-error {
		margin: 0;
		max-width: 60ch;
		font-size: var(--text-caption);
	}

	.sec-hint {
		color: var(--color-foreground-subtle);
	}

	.field-error {
		color: var(--color-error);
	}
</style>
