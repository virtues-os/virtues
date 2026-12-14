<!--
	MobileAudioSettings — what the microphone can be told, on the Audio page.

	Three sections, each an ordinary Settings section (a serif heading, the
	shared Card, Switch and Fold):
	  - Recording hours: Always / Don't record during / Only record during,
	    then windows, each with the days it starts on. The plugin stores one
	    default and per-day windows that invert it (see
	    agents/plan/audio-schedule-places-plan.md); a window here is the days
	    that share one start and end, folded for editing.
	  - Never record at: the muted places, each with the radius the phone's
	    gate uses, and an Add a place button that opens the picker. A muted
	    place is a wiki place; this screen and the place's own page on the
	    desktop are the two doors to the same flag.
	  - Alerts and wake phrase: Notify me if recording stops (the gap
	    nudge), and Listen for "Hey Virtues", the phone's wake phrase, shown
	    only on a native build that reports it. How recording works, the
	    consent text, folds under them.

	Everything here is mute-don't-release: the mic stays armed, chunks stop
	being written, and the box is told why (a metadata-only marker).
-->
<script lang="ts">
	import { invoke } from "@tauri-apps/api/core";
	import { untrack } from "svelte";
	import { syncGreetings } from "$lib/voice/wake";
	import Icon from "$lib/components/Icon.svelte";
	import Button from "$lib/components/Button.svelte";
	import Card from "$lib/components/Card.svelte";
	import Switch from "$lib/components/settings/Switch.svelte";
	import Fold from "$lib/components/settings/Fold.svelte";
	import Segmented from "$lib/components/Segmented.svelte";
	import TextAction from "$lib/components/TextAction.svelte";
	import MobilePlacePicker from "./MobilePlacePicker.svelte";
	import {
		PLACE_RADII,
		effectiveRadius,
		setPlaceMuted,
		setPlaceRadius,
		syncMutedPlaces,
		type MutedPlace,
	} from "$lib/mobile/audioPlaces";
	import {
		DAYS,
		minToTime,
		scheduleHasWindows,
		scheduleWindows,
		timeToMin,
		windowsToDays,
		type AudioStatus,
		type HoursWindow,
	} from "$lib/mobile/deviceTypes";

	interface Props {
		audio: AudioStatus;
		/** The phone's last fix, for "Use my current location". */
		fix: { lat: number; lon: number } | null;
		/** Every command resolves a full status; hand it up so the page and list agree. */
		onStatus: (s: AudioStatus) => void;
		onError: (msg: string) => void;
	}
	let { audio, fix, onStatus, onError }: Props = $props();

	const DEFAULT_WINDOW: [number, number] = [22 * 60, 7 * 60];
	const WORK_WINDOW: [number, number] = [9 * 60, 17 * 60];
	/** Day initials in `DAYS` order (Monday first). */
	const DAY_INITIALS = ["M", "T", "W", "T", "F", "S", "S"];

	async function call(cmd: string, args?: Record<string, unknown>) {
		try {
			onStatus(await invoke<AudioStatus>(`plugin:audio|${cmd}`, args));
		} catch (e) {
			onError(String(e));
		}
	}

	// ── Notify ───────────────────────────────────────────────────────────
	function toggleNotify() {
		void call("set_notify", { enabled: !audio.notify });
	}

	// ── Wake phrase ──────────────────────────────────────────────────────
	function toggleWakePhrase() {
		void call("set_wake_phrase", { enabled: !audio.wakePhrase });
	}

	async function toggleTalkBack() {
		const on = !audio.wakeTalkBack;
		await call("set_wake_talk_back", { enabled: on });
		if (on) void syncGreetings();
	}

	// ── Recording hours ─────────────────────────────────────────────────
	type Mode = "always" | "except" | "only";
	const MODE_OPTIONS: { value: Mode; label: string }[] = [
		{ value: "always", label: "Always" },
		{ value: "except", label: "Not during" },
		{ value: "only", label: "Only during" },
	];
	const RADIUS_OPTIONS = PLACE_RADII.map((r) => ({ value: String(r), label: `${r} m` }));
	const sched = $derived(audio.schedule ?? null);
	/** A native build that predates the schedule: fall back to the quiet-hours pair. */
	const legacy = $derived(sched == null);
	const quietOn = $derived((audio.quietStart ?? -1) >= 0 && (audio.quietEnd ?? -1) >= 0);
	const windows = $derived(scheduleWindows(sched));
	const mode = $derived<Mode>(
		!sched || (!scheduleHasWindows(sched) && !sched.default_muted)
			? "always"
			: sched.default_muted
				? "only"
				: "except",
	);

	function save(defaultMuted: boolean, ws: HoursWindow[]) {
		void call("set_schedule", {
			schedule: { v: 1, default_muted: defaultMuted, days: windowsToDays(ws) },
		});
	}
	function everyDay([start, end]: [number, number]): HoursWindow {
		return { start, end, days: DAYS.map(() => true) };
	}

	function setMode(m: Mode) {
		if (m === mode) return;
		if (m === "always") return save(false, []);
		// The windows carry over; only what they mean flips.
		const ws = windows.length ? windows : [everyDay(m === "only" ? WORK_WINDOW : DEFAULT_WINDOW)];
		save(m === "only", ws);
	}
	function editWindow(i: number, patch: Partial<HoursWindow>) {
		const next = { ...windows[i], ...patch };
		// A window that starts when it ends covers nothing; the store would drop it.
		if (next.start === next.end) return onError("A window needs different start and end times.");
		save(
			mode === "only",
			windows.map((w, j) => (j === i ? { ...w, ...patch } : w)),
		);
	}
	function toggleDay(i: number, di: number) {
		const w = windows[i];
		// A window keeps at least one day; remove the window to drop the last.
		if (w.days[di] && w.days.filter(Boolean).length === 1) return;
		editWindow(i, { days: w.days.map((on, j) => (j === di ? !on : on)) });
	}
	function addWindow() {
		const used = DAYS.map((_, di) => windows.some((w) => w.days[di]));
		let days = used.map((u) => !u);
		if (!days.some(Boolean)) days = DAYS.map((_, di) => di < 5);
		save(mode === "only", [...windows, { start: WORK_WINDOW[0], end: WORK_WINDOW[1], days }]);
	}
	function removeWindow(i: number) {
		save(
			mode === "only",
			windows.filter((_, j) => j !== i),
		);
	}

	const hoursSentence = $derived.by(() => {
		if (mode === "always")
			return hasPlaces
				? "Virtues records whenever the mic is on, except at the places below."
				: "Virtues records whenever the mic is on.";
		if (mode === "except")
			return "During these hours, Virtues doesn't record. The mic stays on, so recording picks up again when they end.";
		return "Outside these hours, Virtues doesn't record. The mic stays on, so recording picks up again when they begin.";
	});

	function setQuiet(start: number, end: number) {
		void call("set_quiet_hours", { start, end });
	}
	function toggleQuiet() {
		if (quietOn) setQuiet(-1, -1);
		else setQuiet(DEFAULT_WINDOW[0], DEFAULT_WINDOW[1]);
	}

	// ── Places ──────────────────────────────────────────────────────────
	const places = $derived(audio.places ?? []);
	const hasPlaces = $derived(audio.places != null);
	let pickerOpen = $state(false);
	let placeBusy = $state(false);
	/** The place whose radius choices are showing. */
	let openPlace = $state<string | null>(null);

	/** The box's rows → the plugin's cache, when they differ. */
	async function refreshPlaces() {
		const s = await syncMutedPlaces<AudioStatus>(audio.places);
		if (s) onStatus(s);
	}

	async function placeEdit(write: () => Promise<boolean>) {
		placeBusy = true;
		try {
			if (!(await write())) throw new Error("Your server didn't save that change. Try again.");
			await refreshPlaces();
		} catch (e) {
			onError(e instanceof Error ? e.message : String(e));
		} finally {
			placeBusy = false;
		}
	}
	function unmute(p: MutedPlace) {
		openPlace = null;
		void placeEdit(() => setPlaceMuted(p.id, false));
	}
	function setRadius(p: MutedPlace, r: number) {
		void placeEdit(() => setPlaceRadius(p.id, r));
	}

	async function pickerDone() {
		pickerOpen = false;
		await refreshPlaces();
	}

	// Copy the box's muted places into the plugin whenever this page opens.
	// Untracked: the page re-reads the plugin every few seconds, and reading
	// `audio.places` here would refetch the box's places on every read.
	$effect(() => {
		if (hasPlaces) untrack(() => void refreshPlaces());
	});
</script>

<section class="group">
	<h2 class="settings-label">Recording hours</h2>
	{#if legacy}
		<div class="switch-row">
			<span class="name">Quiet hours</span>
			<Switch checked={quietOn} label="Quiet hours" onchange={toggleQuiet} />
		</div>
		{#if quietOn}
			<div class="times">
				<input
					class="time"
					type="time"
					aria-label="Quiet hours start"
					value={minToTime(audio.quietStart ?? 0)}
					onchange={(e) => setQuiet(timeToMin(e.currentTarget.value), audio.quietEnd ?? 0)}
				/>
				<span class="t-label">to</span>
				<input
					class="time"
					type="time"
					aria-label="Quiet hours end"
					value={minToTime(audio.quietEnd ?? 0)}
					onchange={(e) => setQuiet(audio.quietStart ?? 0, timeToMin(e.currentTarget.value))}
				/>
			</div>
		{/if}
	{:else}
		<Card>
			<div class="seg">
				<Segmented value={mode} options={MODE_OPTIONS} label="Recording hours" onchange={setMode} />
			</div>
			{#if mode !== "always"}
				{#each windows as w, i (`${w.start}-${w.end}-${i}`)}
					<div class="win">
						<div class="times">
							<span class="t-label">From</span>
							<input
								class="time"
								type="time"
								aria-label="Start"
								value={minToTime(w.start)}
								onchange={(e) => editWindow(i, { start: timeToMin(e.currentTarget.value) })}
							/>
							<span class="t-label">to</span>
							<input
								class="time"
								type="time"
								aria-label="End"
								value={minToTime(w.end)}
								onchange={(e) => editWindow(i, { end: timeToMin(e.currentTarget.value) })}
							/>
							{#if w.end <= w.start}<span class="t-label">next day</span>{/if}
						</div>
						<div class="starts">
							<span class="t-label">Starts on</span>
							<div class="chips">
								{#each DAY_INITIALS as d, di (di)}
									<button
										type="button"
										class="chip"
										class:on={w.days[di]}
										aria-pressed={w.days[di]}
										aria-label={DAYS[di][1]}
										onclick={() => toggleDay(i, di)}>{d}</button
									>
								{/each}
							</div>
						</div>
						{#if windows.length > 1}
							<div class="win-foot">
								<TextAction onclick={() => removeWindow(i)}>Remove window</TextAction>
							</div>
						{/if}
					</div>
				{/each}
				<div class="add">
					<TextAction onclick={addWindow}>Add another window</TextAction>
				</div>
			{/if}
		</Card>
		<p class="note">{hoursSentence}</p>
	{/if}
</section>

{#if hasPlaces}
	<section class="group">
		<h2 class="settings-label">Never record at</h2>
		{#if places.length > 0}
			<Card list>
				{#each places as p (p.id)}
					{@const open = openPlace === p.id}
					<div>
						<button class="place" type="button" aria-expanded={open} onclick={() => (openPlace = open ? null : p.id)}>
							<span class="place-name">{p.name || "Unnamed place"}</span>
							<span class="place-radius">{effectiveRadius(p)} m</span>
							<Icon icon={open ? "mynaui:chevron-up" : "mynaui:chevron-down"} width={16} class="chev" />
						</button>
						{#if open}
							<div class="place-edit">
								<span class="t-label">Covers</span>
								<Segmented
									value={String(effectiveRadius(p))}
									options={RADIUS_OPTIONS}
									label="Covers"
									disabled={placeBusy}
									onchange={(v) => setRadius(p, Number(v))}
								/>
								<TextAction class="remove" onclick={() => unmute(p)} disabled={placeBusy}>Remove</TextAction>
							</div>
						{/if}
					</div>
				{/each}
			</Card>
		{/if}
		<p class="note">
			{#if audio.mutedBy === "place"}
				You're at one of these places now, so Virtues isn't recording.
			{:else if places.length === 0}
				Add a place to stop recording there. While you're inside it, Virtues doesn't record.
			{:else}
				While you're inside one of these places, Virtues doesn't record. Your history shows a gap but not where you were.
			{/if}
		</p>
		<Button variant="secondary" class="add-place" onclick={() => (pickerOpen = true)} disabled={placeBusy}>
			{places.length === 0 ? "Add a place" : "Add another place"}
		</Button>
	</section>
{/if}

<section class="group">
	<h2 class="settings-label">Alerts and wake phrase</h2>
	<div class="switch-row">
		<span class="name">Notify me if recording stops</span>
		<Switch checked={!!audio.notify} label="Notify me if recording stops" onchange={toggleNotify} />
	</div>
	{#if audio.wakePhrase !== undefined}
		<div class="switch-row">
			<span class="name">Listen for "Hey Virtues"</span>
			<Switch checked={!!audio.wakePhrase} label="Listen for Hey Virtues" onchange={toggleWakePhrase} />
		</div>
		{#if audio.wakePhrase && audio.wakeTalkBack !== undefined}
			<div class="switch-row">
				<span class="name">Answer out loud</span>
				<Switch checked={!!audio.wakeTalkBack} label="Answer out loud" onchange={() => void toggleTalkBack()} />
			</div>
		{/if}
	{/if}
	<Fold label="How recording works" sub="What it records, consent, and where your audio goes.">
		<p class="kind">What it records</p>
		<p class="about-text">
			The microphone stays on while your phone is with you. Virtues keeps a recording when
			there is sound, and notes quiet time without keeping the audio. Other people's voices
			are included.
		</p>
		<p class="kind">Consent</p>
		<p class="about-text">
			In some places, recording a conversation needs everyone's consent. Getting it is up to you.
		</p>
		<p class="kind">Where your audio goes</p>
		<p class="about-text">
			Your phone sends recordings to your server. Your server has a cloud AI model transcribe
			them, then adds the transcripts to each day's record.
		</p>
		<p class="kind">When it isn't recording</p>
		<p class="about-text">
			When your recording hours or a place you've added stop recording, Virtues keeps
			nothing. The mic stays on, so your iPhone's orange microphone dot stays lit and recording
			picks up again on its own. Your history shows a gap but not where you were.
		</p>
	</Fold>
</section>

{#if pickerOpen}
	<MobilePlacePicker muted={places} {fix} onDone={pickerDone} onClose={() => (pickerOpen = false)} />
{/if}

<style>
	/* A section of the Audio page, as This iPhone's sections are. */
	.group {
		padding: 24px 0 8px;
	}

	.note {
		margin: 8px 0 0;
		max-width: 60ch;
		font-size: var(--text-small);
		line-height: 1.5;
		color: var(--color-foreground-muted);
	}

	/* A switch with its name, as SwitchList draws one. */
	.switch-row {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 24px;
		min-height: 44px;
		padding: 8px 0;
	}

	.name {
		min-width: 0;
		font-size: 15px;
		color: var(--color-foreground);
	}

	/* The three choices share the card's width. */
	.seg :global(.segmented) {
		width: 100%;
	}

	.seg :global(.segmented button) {
		flex: 1 1 0;
		padding-inline: 0;
	}

	.win,
	.add {
		margin-top: 16px;
	}

	.t-label {
		flex: none;
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
	}

	.times {
		display: flex;
		align-items: center;
		flex-wrap: wrap;
		gap: 8px;
	}

	.time {
		font: inherit;
		font-size: var(--text-label);
		color: var(--color-foreground);
		background: transparent;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-md);
		padding: 4px 8px;
	}

	.starts {
		display: flex;
		align-items: center;
		gap: 8px;
		margin-top: 12px;
	}

	.starts .t-label {
		width: 58px;
	}

	.chips {
		display: flex;
		flex: 1;
		justify-content: space-between;
		gap: 4px;
	}

	.chip {
		width: 32px;
		height: 32px;
		padding: 0;
		border: 1px solid var(--color-border);
		border-radius: 50%;
		background: transparent;
		color: var(--color-foreground-muted);
		font: inherit;
		font-size: var(--text-small);
		cursor: pointer;
	}

	.chip.on {
		border-color: var(--color-primary);
		background: color-mix(in srgb, var(--color-primary) 14%, transparent);
		color: var(--color-primary);
	}

	.win-foot {
		display: flex;
		justify-content: flex-end;
		margin-top: 8px;
	}

	/* A place: its name and how far it covers; a tap opens its choices. */
	.place {
		display: flex;
		align-items: center;
		gap: 12px;
		width: 100%;
		min-height: 48px;
		padding: 8px 16px;
		border: 0;
		background: transparent;
		font: inherit;
		color: inherit;
		text-align: left;
		cursor: pointer;
	}

	.place-name {
		flex: 1;
		min-width: 0;
		font-size: 15px;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.place-radius {
		font-size: var(--text-label);
		color: var(--color-foreground-muted);
		white-space: nowrap;
	}

	.place :global(.chev) {
		flex: none;
		color: var(--color-foreground-muted);
	}

	.place-edit {
		display: flex;
		align-items: center;
		flex-wrap: wrap;
		gap: 8px;
		padding: 0 16px 12px;
	}

	.place-edit :global(.remove) {
		margin-left: auto;
	}

	.group :global(.add-place) {
		margin-top: 12px;
	}

	/* How recording works: a heading word, then its sentences. */
	.kind {
		margin: 12px 0 4px;
		font-size: var(--text-caption);
		color: var(--color-foreground-muted);
	}

	.kind:first-child {
		margin-top: 0;
	}

	.about-text {
		margin: 0;
		max-width: 60ch;
		font-size: var(--text-label);
		line-height: 1.5;
		color: var(--color-foreground-muted);
	}
</style>
