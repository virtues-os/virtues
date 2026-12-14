<!--
	Meet the assistant, the last step before Meet yourself: the assistant's
	name, what it calls you, and where home is. It comes after the accounts
	and the chats, and the assistant reads your week right after it, so its
	button says so.

	What it calls you and home start filled in from what your server already
	has (`GET /api/setup/guesses`): the name on the mail you send, and the
	city you sleep in most from your phone's places. A line under each field
	says where it came from, until you change it. Beside the fields, a card
	shows what the assistant says first, in its name and to yours.

	The step is done once you have said what to be called (the server's
	`introductions` step reads `preferred_name`). Home is a city and its time
	zone. The zone is where your server starts each new day, unless your
	server knows you woke up somewhere else (virtues-core/src/timezone.rs,
	`day_timezone`). A city from the list (cities.ts) carries its own zone. A
	name the list lacks is kept as typed, on the zone chosen beside it. The
	zone starts as the saved one, else this device's clock.

	The assistant's name comes first and starts as the one the server has.
	The title and every label that names the assistant follow it as it is
	typed.

	The name fields stay raw inputs styled by setup.css: the app's Input has
	no `maxlength`, `spellcheck` or `list`, and the city needs `list` for its
	datalist. The time zone is the app's Select, which has typeahead.
-->
<script lang="ts">
	import { onMount } from "svelte";
	import { browser } from "$app/environment";
	import { getSetupGuesses, updateAssistantProfile, updateProfile, type SetupGuesses } from "$lib/api/client";
	import { DEFAULT_ASSISTANT_NAME } from "$lib/settings";
	import { isIOS, isIPad, isMacOS } from "$lib/utils/platform";
	import Button from "$lib/components/Button.svelte";
	import Icon from "$lib/components/Icon.svelte";
	import Select from "$lib/components/Select.svelte";
	import { CITIES, cityForZone, zoneLeaf } from "../cities";
	import { setup } from "../setup.svelte";
	import StepFrame from "../StepFrame.svelte";

	let { onnext }: { onnext: () => void } = $props();

	const browserZone = browser ? Intl.DateTimeFormat().resolvedOptions().timeZone : "UTC";
	/** A zone names a place: "America/Chicago", not "UTC" or "Etc/GMT+5". */
	const isPlaceZone = (zone: string) => zone.includes("/") && !zone.startsWith("Etc/");
	const fold = (s: string) =>
		s
			.normalize("NFD")
			.replace(/[̀-ͯ]/g, "")
			.toLowerCase()
			.trim();
	/** The listed city with this name, if the list has it. */
	const listed = (name: string) => CITIES.find((c) => fold(c.name) === fold(name)) ?? null;

	let assistant = $state(setup.assistantName);
	let yourName = $state("");
	let city = $state("");
	let zone = $state(browserZone);
	/** Where the city shown was guessed from, when it wasn't saved. */
	let guessed = $state<"places" | "clock" | "zone" | null>(null);
	/** What your server guessed, for the lines that say where a value
	 *  came from. */
	let guesses = $state<SetupGuesses | null>(null);
	let busy = $state(false);
	let error = $state<string | null>(null);

	/** Every place zone this browser knows, and the chosen one if it isn't
	 *  one, grouped by region so typeahead finds the city. */
	const zones = $derived.by(() => {
		const all =
			browser && "supportedValuesOf" in Intl
				? (Intl as unknown as { supportedValuesOf(k: string): string[] }).supportedValuesOf("timeZone").filter(isPlaceZone)
				: [];
		return (all.includes(zone) ? all : [zone, ...all]).map((z) => {
			const cut = z.indexOf("/");
			return cut < 0
				? { value: z, label: z.replace(/_/g, " ") }
				: { value: z, label: z.slice(cut + 1).replace(/_/g, " ").replace(/\//g, " / "), group: z.slice(0, cut) };
		});
	});

	function fill() {
		const p = setup.profile;
		assistant = setup.assistantName;
		yourName = p?.preferred_name?.trim() || guesses?.name?.value || "";
		// A datacenter box writes UTC before anyone has said anything; that is not an answer.
		const savedZone = p?.home_timezone && p.home_timezone !== "UTC" ? p.home_timezone : null;
		const saved = p?.home_city?.trim();
		// The places' city only when nothing about home is saved: a saved
		// zone is an answer it must not contradict.
		const fromPlaces = !saved && !savedZone ? guesses?.home : null;
		zone = savedZone ?? fromPlaces?.zone ?? browserZone;
		city = saved || fromPlaces?.city || cityForZone(zone)?.name || (isPlaceZone(zone) ? zoneLeaf(zone) : "");
		guessed = saved || !city ? null : fromPlaces ? "places" : savedZone ? "zone" : "clock";
	}

	onMount(async () => {
		// The store may still be reading when the step mounts. An older
		// server has no guesses; the fields start as they always did.
		const [, g] = await Promise.all([setup.loaded ? null : setup.refresh(), getSetupGuesses().catch(() => null)]);
		guesses = g;
		fill();
	});

	/** Where what it calls you came from, while the field still holds it. */
	const nameFrom = $derived.by(() => {
		const g = guesses?.name;
		if (!g || setup.profile?.preferred_name?.trim() || yourName.trim() !== g.value) return null;
		return g.from === "mail"
			? { icon: "mynaui:envelope", text: "From the mail you send" }
			: { icon: "mynaui:user", text: "From your profile" };
	});

	/** A city from the list sets its own zone. */
	function onCity() {
		guessed = null;
		const c = listed(city);
		if (c) zone = c.zone;
	}

	/** The card's line: the assistant's first words, to the name typed. */
	const firstWords = $derived(
		`Hi${yourName.trim() ? ` ${yourName.trim()}` : ""}. I'll read your last week now and write each day down.`,
	);

	const ready = $derived(!!assistant.trim() && !!yourName.trim());
	/** What Continue waits for, said beside it while it is off. */
	const needs = $derived(
		!assistant.trim() && !yourName.trim()
			? "Name your assistant and say what it should call you."
			: !assistant.trim()
				? "Give your assistant a name to continue."
				: "Say what your assistant should call you.",
	);
	const device = isIOS ? (isIPad ? "this iPad" : "this iPhone") : isMacOS ? "this Mac" : "this device";

	/** Home, as the day line names it: the city typed, unless it is a listed
	 *  city whose zone isn't the one chosen. Then the zone names it. */
	const home = $derived.by(() => {
		const typed = city.trim();
		const c = typed ? listed(typed) : null;
		return typed && (!c || c.zone === zone) ? typed : "";
	});
	const dayLine = $derived(
		home
			? `Your server starts each new day at midnight in ${home}.`
			: `Your server starts each new day at midnight, ${zoneLeaf(zone)} time.`,
	);

	/** The assistant's name as it stands, for the labels that name it. */
	const aname = $derived(assistant.trim() || DEFAULT_ASSISTANT_NAME);
	/** The assistant was given a name other than the one it came with. */
	const renamed = $derived(!!assistant.trim() && assistant.trim() !== setup.assistantName);

	async function save() {
		if (!ready || busy) return;
		busy = true;
		error = null;
		const name = assistant.trim();
		try {
			if (name !== setup.assistantName) await updateAssistantProfile({ assistant_name: name });
			setup.assistantName = name;
			await updateProfile({
				preferred_name: yourName.trim(),
				home_timezone: zone,
				// An empty city clears the saved one (api/profile.rs stores NULL).
				home_city: city.trim(),
			});
		} catch (e) {
			console.error("[setup] saving the names failed", e);
			error = "Your server couldn't save your names and home. Check your connection and try again.";
			busy = false;
			return;
		}
		// The save is done. A refresh that fails only leaves the store a
		// moment behind, which the next step's own refresh repairs.
		await setup.refresh().catch(() => {});
		busy = false;
		onnext();
	}
</script>

<StepFrame title="Meet {aname}" subtitle="{aname} reads your week next. Pick a name, and check what {aname} knows about you.">
	<div class="you-cols">
	<form
		id="names"
		class="you"
		onsubmit={(e) => {
			e.preventDefault();
			void save();
		}}
	>
		<label>
			Name
			<input bind:value={assistant} maxlength="32" autocomplete="off" spellcheck="false" disabled={busy} />
		</label>
		<p class="you-help you-swap" aria-live="polite">
			{#key renamed}
				<span>{renamed ? `${aname} it is. You can change it later in Settings.` : `${setup.assistantName} is the name we picked. Use any name you like.`}</span>
			{/key}
		</p>
		<div class="you-rule" aria-hidden="true"></div>
		<div class="you-one">
			<label>
				What {aname} calls you
				<input bind:value={yourName} maxlength="48" autocomplete="given-name" spellcheck="false" disabled={busy} />
			</label>
			{#if nameFrom}
				<p class="you-help you-from"><Icon icon={nameFrom.icon} width={12} />{nameFrom.text}</p>
			{/if}
		</div>

		<div class="you-pair">
			<label>
				Home
				<input
					bind:value={city}
					oninput={onCity}
					list="setup-cities"
					maxlength="80"
					autocomplete="off"
					spellcheck="false"
					disabled={busy}
				/>
			</label>
			<div class="you-zone">
				<label for="you-zone">Time zone</label>
				<Select
					id="you-zone"
					block
					label="Time zone"
					value={zone}
					options={zones}
					display={zone.replace(/_/g, " ")}
					disabled={busy}
					onchange={(z) => (zone = z)}
				/>
			</div>
			{#if guessed === "places"}
				<p class="you-help you-from"><Icon icon="mynaui:mobile" width={12} />From your phone's places</p>
			{/if}
			<p class="you-help">
				{guessed === "clock"
					? `Guessed from ${device}'s clock.`
					: guessed === "zone"
						? "Guessed from the time zone your server has saved."
						: guessed === "places"
							? ""
							: "A city from the list brings its own time zone."}
				{dayLine}
			</p>
		</div>
		<datalist id="setup-cities">
			{#each CITIES as c (c.name + c.zone)}
				<option value={c.name}>{c.country}</option>
			{/each}
		</datalist>

	</form>

	<div class="you-first">
		<span class="you-first-label">What {aname} says first</span>
		<div class="you-say">
			<span class="you-say-who">
				<svg viewBox="0 0 24 24" width="12" height="12" aria-hidden="true" focusable="false">
					<circle cx="12" cy="6" r="3" /><circle cx="5.36" cy="17.5" r="3" /><circle cx="18.64" cy="17.5" r="3" />
				</svg>
				{aname}
			</span>
			<span class="you-say-line" aria-live="polite">{firstWords}</span>
		</div>
	</div>
	</div>

	{#if error}<p role="alert">{error}</p>{/if}

	{#snippet actions()}
		{#if !ready}<span id="you-needs" class="you-needs">{needs}</span>{/if}
		<Button type="submit" form="names" disabled={!ready} loading={busy} describedby={ready ? undefined : "you-needs"}>Read my week</Button>
	{/snippet}
</StepFrame>

<style>
	/* The fields, and beside them the card with what the assistant says
	   first. Where there is no room beside, the card goes under. */
	.you-cols {
		display: flex;
		flex-wrap: wrap;
		/* Setup's own gap between two columns (setup.css). */
		gap: 32px var(--setup-split-gap);
		align-items: flex-start;
	}
	/* One column of fields, as the design: the assistant's name, yours, then
	   the city and its time zone side by side. */
	form {
		display: flex;
		flex-direction: column;
		gap: 20px;
		flex: 0 1 400px;
		min-width: 0;
		margin: 0;
	}
	form > label {
		max-width: 380px;
		margin: 0;
	}
	.you-rule {
		height: 1px;
		max-width: 380px;
		background: var(--color-border-subtle);
	}
	.you-one > label {
		max-width: 380px;
		margin: 0;
	}
	/* Where a value came from: the source's own icon, then its name. */
	.you-from {
		display: flex;
		align-items: center;
		gap: 6px;
	}
	.you-first {
		flex: 0 1 300px;
		min-width: 240px;
		display: flex;
		flex-direction: column;
		gap: 8px;
	}
	.you-first-label {
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-foreground-subtle);
	}
	.you-say {
		display: flex;
		flex-direction: column;
		gap: 8px;
		padding: 20px;
		border-radius: var(--radius-xl);
		border: 1px solid var(--color-border-subtle);
		background: var(--color-background);
		animation: you-say var(--motion-enter) var(--ease-premium) 260ms both;
	}
	.you-say-who {
		display: flex;
		align-items: center;
		gap: 8px;
		font-size: var(--text-caption);
		color: var(--color-foreground-muted);
	}
	.you-say-who circle {
		fill: currentColor;
	}
	.you-say-line {
		font-family: var(--font-serif);
		font-size: 19px;
		line-height: 27px;
		color: var(--color-foreground);
		text-wrap: pretty;
	}
	.you-pair {
		display: grid;
		grid-template-columns: repeat(2, minmax(0, 1fr));
		gap: 0 16px;
	}
	.you-pair label {
		display: block;
		margin: 0;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.you-pair input {
		max-width: none;
	}
	/* The Select stands where an input would, 4px under its label. */
	.you-zone > :global(.popover-trigger) {
		margin-top: 4px;
	}
	.you-pair .you-help {
		grid-column: 1 / -1;
	}
	.you-help {
		margin: 4px 0 0;
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-foreground-subtle);
		text-wrap: pretty;
	}
	/* The help under the assistant's name sits under its field. */
	.you-swap {
		display: grid;
		margin-top: -16px;
	}
	.you-swap > span {
		grid-area: 1 / 1;
		animation: you-swap var(--motion-enter) var(--ease-premium);
	}
	.you-needs {
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-subtle);
		text-align: right;
	}
	@container (max-width: 400px) {
		.you-pair {
			grid-template-columns: minmax(0, 1fr);
			gap: 12px;
		}
		.you-pair .you-help {
			margin-top: -8px;
		}
	}
	@keyframes you-say {
		from {
			opacity: 0;
			transform: translateY(6px);
		}
	}
	@keyframes you-swap {
		from {
			opacity: 0;
			transform: translateY(2px);
		}
		to {
			opacity: 1;
			transform: none;
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.you-swap > span,
		.you-say {
			animation-name: none;
		}
	}
</style>
