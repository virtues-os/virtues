<!--
	Setup's Server step: where Virtues runs, and, before this device has a
	server, finding it on the network or by its address and pairing with the
	code `virtues pair` printed.

	The phases:

	  where       first, before any search: two compact cards for where a new
	              server runs, one radio group, and under them a band for
	              someone who already has one.
	                mini  "A separate server", picked at first and marked
	                      Recommended: the guide to choosing a mini computer,
	                      and the line that installs Virtues on one.
	                here  "This Mac, for now", marked "Not recommended for
	                      lasting use": what installing here will do,
	                      "Install on this Mac", and the choice between
	                      a released server and an early build.
	              The band, "Already have a server?", goes on with "Find my
	              server", to the scan on an iPhone that can scan and to the
	              search elsewhere. It is also the last step of the mini
	              path, once that server is installed. A phone cannot be the
	              server, so it gets the mini card only. On a device that is
	              already paired (`paired`), the band gives way to a line
	              saying so (and the server's address when the page knows
	              it) and Continue.
	  installing  the app runs the install through macOS's password prompt
	              (`server_install.rs`). Every section of the install is
	              listed from the start (`INSTALL_STEPS`), each done, under
	              way or still to come, under a bar in as many parts, with
	              the guide to a mini computer beside it for the wait. When
	              the installer prints its pairing code, the
	              page pairs with http://127.0.0.1:8000 on its own and goes on
	              to paired. A failed install, or a failed pairing with the
	              server it made, says why, with Try again (the whole install
	              again) and Back. The bar can leave the step mid-install, so a
	              page that opens while an install runs opens here and follows
	              it, unless this device already used that install's code.
	  scan        on an iPhone that can scan (`prePair.canJoinExisting`): the
	              QR code the installer printed. The camera is the connect
	              page's (`prePair.joinExisting`), which reads a server's code
	              and a paired computer's alike.
	  looking     the network search runs (`prePair.serversOnNetwork`). One
	              server found goes straight to address, filled in.
	  choose      "Which server is yours?" when it finds more than one. With
	              nothing found, the address and code come first, because some
	              networks block the search while the server is right there.
	              The search keeps running underneath.
	  address     the address and code, typed or pasted from `virtues pair`
	              (one pasted line fills both), filled in for a server found
	              alone or picked from the list
	  pairing     pairing by address (`prePair.pairByAddress`)
	  paired      the server's name, held long enough to read, then Setup
	              moves on by itself. After a typed code it waits instead,
	              showing the server's fingerprint to compare with the one
	              `virtues pair` printed, with Continue and "It doesn't
	              match", which forgets that server. This is the moment right
	              after pairing here. A device that was paired before opens on where, above.
	              When the server took the code but this device's side failed
	              (another copy of Virtues holds the port), the page says what
	              to do and Setup waits there.

	The page names no model of computer: the server for macOS is not
	released, and the second choice is where it will appear. It never says
	either choice is more private: both are computers the person owns.
-->
<script lang="ts">
	import { onMount, tick } from "svelte";
	import Button from "$lib/components/Button.svelte";
	import TextAction from "$lib/components/TextAction.svelte";
	import Icon from "$lib/components/Icon.svelte";
	import StepFrame from "../StepFrame.svelte";
	import ServerPicture from "../ServerPicture.svelte";
	import { prePair } from "../prepair.svelte";
	import {
		openExternal,
		serverInstallStatus,
		serverInstallSupport,
		serverInstallTakesChannel,
		startServerInstall,
		type NetworkServer,
		type ServerChannel,
		type ServerInstallStatus,
	} from "$lib/tauri/bridge";
	import { RELEASED, BETA } from "$lib/settings/updateChannels";
	import { getBackendOrigin } from "$lib/config/backend";
	import { isIOS, isIPad, isMacOS, isPhoneBrowser } from "$lib/utils/platform";
	import { pairError, servedFrom, serverLabel, splitPasted } from "../pairing";

	let {
		paired = false,
		oncontinue,
		onpairing,
		onpaired,
	}: {
		/** This device already has a server: where Virtues runs says so,
		 *  with Continue in place of "Find my server". */
		paired?: boolean;
		/** Continue, on a device that is already paired. */
		oncontinue?: () => void;
		/** Pairing has started: the route keeps this step on screen through
		 *  the paired moment, though the device is no longer unpaired. */
		onpairing?: () => void;
		onpaired: () => Promise<void> | void;
	} = $props();

	// TODO(2026-11-23): virtues.com/server is being rewritten as the guide to
	// choosing a mini computer for your server. This link is right once that
	// page deploys.
	const SERVER_GUIDE_URL = "https://virtues.com/server";
	/** The guide opens in the browser, not in this window. */
	function openGuide(e: MouseEvent) {
		e.preventDefault();
		void openExternal(SERVER_GUIDE_URL);
	}
	const INSTALL_LINE = "curl -sSL https://virtues.com/sh | sudo sh";
	/** The server an install on this Mac puts there, as this Mac reaches it. */
	const LOCAL_SERVER = "http://127.0.0.1:8000";
	/** How often the page asks how the install is going. */
	const INSTALL_POLL_MS = 1000;

	const cap = (s: string) => s[0].toUpperCase() + s.slice(1);
	/** A phone or an iPad, in the app or a phone's browser, cannot be the server. */
	const phone = isIOS || isPhoneBrowser;
	const here = isIOS ? (isIPad ? "this iPad" : "this iPhone") : isMacOS ? "this Mac" : "this device";
	/** The computer in hand, for the choice of running the server on it. */
	const thisComputer = isMacOS ? "this Mac" : "this computer";
	const ThisComputer = cap(thisComputer);
	/** What asks for the password, and what pairs, once this computer can
	 *  be the server. */
	const asks = isMacOS ? "macOS" : "Your computer";
	const app = isMacOS ? "this app" : "the Virtues app";

	/** The choice on a computer: a mini computer, or this one for now. */
	let where = $state<Where>("mini");

	type Where = "mini" | "here";
	/** Whether this computer can be offered as the server: not a phone. */
	const offerHere = !phone;
	/** The cards, in order. A phone cannot be the server, so it has no card
	 *  for itself. Someone who already has a server goes on from the band
	 *  under the cards. */
	const choices: { id: Where; title: string; tag?: string; line: string; warn?: string }[] = [
		{ id: "mini", title: "A separate server", tag: "Recommended", line: "A mini computer at home that stays on." },
		...(offerHere
			? [
					{
						id: "here" as const,
						title: `${ThisComputer}, for now`,
						line: `Start on ${thisComputer} and move to a mini computer later.`,
						warn: "Not recommended for lasting use",
					},
				]
			: []),
	];
	/** Every section of an install here, in the order the installer runs
	 *  them, as `server_install.rs` (`phase_label`) words them, then the
	 *  pairing this page does once the installer prints its code. */
	const INSTALL_STEPS = [
		"Checking this Mac",
		"Setting up search",
		"Installing the database",
		"Installing the server",
		"Checking that the server runs",
	];

	/** The cards are one radio group: the picked card is its tab stop, and
	 *  the arrows move the pick. */
	function cardKeys(e: KeyboardEvent) {
		const step = e.key === "ArrowRight" || e.key === "ArrowDown" ? 1 : e.key === "ArrowLeft" || e.key === "ArrowUp" ? -1 : 0;
		if (!step) return;
		e.preventDefault();
		const group = e.currentTarget as HTMLElement;
		const i = choices.findIndex((c) => c.id === where);
		const j = (i + step + choices.length) % choices.length;
		where = choices[j].id;
		void tick().then(() => group.querySelectorAll<HTMLElement>('[role="radio"]')[j]?.focus());
	}

	/** Where this device's server is, when the page knows: the address it
	 *  paired with in this launch, or the page's own host where the server
	 *  serves it. A loopback address says nothing to the person (an install
	 *  on this Mac pairs with 127.0.0.1), so neither one is shown. */
	const knownAt = $derived(
		(prePair.pairedAt ? servedFrom(`http://${prePair.pairedAt}`, "") : null) ??
			(typeof location === "undefined" ? null : servedFrom(location.href, getBackendOrigin())),
	);

	type Phase = "where" | "installing" | "scan" | "looking" | "choose" | "address" | "pairing" | "paired";
	/** After "Find my server" an iPhone that can scan opens on the code the
	 *  installer printed: scanning it is what the person expects to do, and
	 *  it needs nothing typed. */
	const scanFirst = isIOS && prePair.canJoinExisting;
	let phase = $state<Phase>("where");
	let network = $state<NetworkServer[]>([]);
	let error = $state<string | null>(null);
	let address = $state("");
	let code = $state("");
	let addressEl = $state<HTMLInputElement | null>(null);
	let codeEl = $state<HTMLInputElement | null>(null);
	const digits = $derived(code.replace(/\D/g, ""));
	const codeOk = $derived(digits.length === 6);
	/** Connect was pressed with something missing. */
	let tried = $state(false);
	/** What is missing, said once the code is whole or Connect was pressed,
	 *  so it never nags someone still typing. */
	const missing = $derived(
		!address.trim() && (codeOk || tried)
			? "Add the address your server printed, above the code."
			: tried && !codeOk
				? "The code has six digits."
				: null,
	);
	/** The name the server appears under once paired. */
	let pairedName = $state("Your server");
	/** Paired, but this device's own side needs something done first, in
	 *  words for the person (`pairError` with `paired: true`). Setup waits
	 *  on the paired page for it rather than moving on. */
	let pairedNote = $state<string | null>(null);
	/** The server id the pasted QR line carried, if any (`splitPasted`). */
	let serverId = $state<string | undefined>(undefined);
	/** The fingerprint of the server a typed code paired with, shown for the
	 *  person to compare with the one `virtues pair` printed. Setup waits on
	 *  the paired page while it shows. Null after a QR (the id was checked),
	 *  after an install here, and from an older server or app. */
	let fingerprint = $state<string | null>(null);
	/** Pairing with the server an install here just made. The page stays on
	 *  the install while it runs. */
	let pairingInstall = $state(false);
	/** Paired, and waiting for the server to answer through this device's
	 *  new connection before Setup goes on. */
	let connecting = $state(false);

	/** "Show details" is open under the install. */
	let detailsOpen = $state(false);
	let detailsEl = $state<HTMLPreElement | null>(null);
	/** Keep the newest line in view while the details are open. */
	$effect(() => {
		void install?.log?.length;
		if (detailsEl) detailsEl.scrollTop = detailsEl.scrollHeight;
	});

	/** The install line was just copied. */
	let copied = $state(false);
	let copiedTimer: ReturnType<typeof setTimeout> | undefined;
	async function copyInstallLine() {
		try {
			await navigator.clipboard.writeText(INSTALL_LINE);
		} catch (e) {
			console.error("[setup] could not copy the install line", e);
			return;
		}
		copied = true;
		clearTimeout(copiedTimer);
		copiedTimer = setTimeout(() => (copied = false), 1600);
	}
	const nothing = $derived(network.length === 0);

	/** Bumped by anything that ends a search, so a stale round can't redraw. */
	let gen = 0;

	/** Whether this app can install the server here. */
	let installSupport = $state<"ready" | "update" | "elsewhere">("elsewhere");
	const canInstall = $derived(installSupport === "ready");
	/** Whether this app can install an early build. An app older than the
	 *  choice installs the released server whatever it is asked. */
	let takesChannel = $state(false);
	/** Which build to install here. */
	let channel = $state<ServerChannel>("stable");
	/** The choice of build is open: only after "Choose a beta build
	 *  instead", or once a released install has said to choose Beta. */
	let showBuilds = $state(false);
	let install = $state<ServerInstallStatus | null>(null);
	/** The install could not start, or failed, in words for the person. */
	let installError = $state<string | null>(null);

	/** The install's rows: every section, and the pairing after them. The
	 *  last section the installer started is under way (or failed, with
	 *  `installError`), the ones before it are done, the rest to come. A
	 *  section the installer names that this list doesn't know goes after
	 *  the known ones. The furthest section seen counts, so a section the
	 *  installer names again never moves the bar back. */
	const installRows = $derived.by(() => {
		const seen = install?.phases ?? [];
		const sections = [...INSTALL_STEPS];
		for (const p of seen) if (!sections.includes(p)) sections.push(p);
		const rows = [...sections, `Pairing ${thisComputer} with it`];
		const at = pairingInstall ? rows.length - 1 : Math.max(-1, ...seen.map((p) => rows.indexOf(p)));
		return rows.map((label, i) => ({
			label,
			state: i < at ? "done" : i === at ? (installError ? "failed" : "current") : "pending",
		}));
	});

	/** Why the install did not start, in words for the person. The app's
	 *  refusal of a second install never reaches here: that install is
	 *  followed instead. */
	function startFailure(e: unknown): string {
		const raw = e instanceof Error ? e.message : String(e);
		if (/only on a Mac|from the Virtues app on your Mac/i.test(raw)) {
			return "The server installs from the Virtues app on a Mac. Open Setup there, or install Virtues on a mini computer.";
		}
		console.error("[setup] the install did not start", raw);
		return "The install didn't start. Check your connection and try again.";
	}

	/** Why a running install stopped, in words for the person. The app
	 *  (`server_install.rs`) and the installer both write their errors for
	 *  people ("The server is installed, but…", "Virtues needs macOS 26.2 or
	 *  later…"), so a line that reads as one sentence is shown as it is,
	 *  less its backticks. Anything else, a lowercase fragment or a
	 *  program's output, gets the general sentence. */
	function installFailure(raw: string | null): string {
		const line = raw?.trim().replace(/`/g, "") ?? "";
		// The released install script before the server ran on a Mac says only
		// which system it wants.
		if (/Linux-only/i.test(line)) {
			return "The released server doesn't run on a Mac yet. Go back and choose Beta to install a beta build.";
		}
		if (/^[A-Z][^\n]{8,400}[.!?]$/.test(line)) return line;
		if (raw) console.error("[setup] the installer stopped", raw);
		return "The install stopped before it finished. Check your connection, then choose Try again.";
	}

	/** The install code this device already paired with, so a page that
	 *  opens after "Forget this server" doesn't pair again with a code the
	 *  server has used. */
	const USED_INSTALL_CODE_KEY = "virtues-install-code-used";
	function usedInstallCode(): string | null {
		try {
			return localStorage.getItem(USED_INSTALL_CODE_KEY);
		} catch {
			return null;
		}
	}
	function markInstallCodeUsed(code: string) {
		try {
			localStorage.setItem(USED_INSTALL_CODE_KEY, code);
		} catch {
			/* without it, a later visit may try the used code once and say so */
		}
	}

	async function installHere() {
		const my = ++gen;
		error = null;
		installError = null;
		install = null;
		phase = "installing";
		onpairing?.();
		try {
			await startServerInstall(channel);
		} catch (e) {
			if (my !== gen) return;
			// An install already running, from an earlier visit to this step,
			// is the one to follow.
			if (!/already running/i.test(e instanceof Error ? e.message : String(e))) {
				installError = startFailure(e);
				return;
			}
		}
		await follow(my);
	}

	/** The page opened while an install runs, after the bar left the step
	 *  mid-install, or after one finished with a code this device has not
	 *  used: open on the install and follow it. */
	async function resumeInstall() {
		// A paired device has its server, so there is no install to follow.
		if (paired) return;
		const my = gen;
		let s: ServerInstallStatus;
		try {
			s = await serverInstallStatus();
		} catch {
			// Outside the Mac app there is no install to follow.
			return;
		}
		if (my !== gen || phase !== "where" || !s) return;
		if (s.state !== "running" && !(s.state === "done" && s.pair)) return;
		// A finished install whose code this device already used. After
		// "Forget this server" the code is spent, and pairing with it again
		// would only fail.
		if (s.state === "done" && s.pair && s.pair.code === usedInstallCode()) return;
		const mine = ++gen;
		install = s;
		installError = null;
		where = "here";
		phase = "installing";
		onpairing?.();
		await follow(mine);
	}

	/** Ask how the install is going until it prints its code, then pair. */
	async function follow(my: number) {
		while (my === gen) {
			let s: ServerInstallStatus;
			try {
				s = await serverInstallStatus();
			} catch (e) {
				console.error("[setup] could not read how the install is going", e);
				installError = "The app lost track of the install. Try again.";
				return;
			}
			if (my !== gen) return;
			install = s;
			if (s.pair) {
				address = LOCAL_SERVER;
				code = s.pair.code;
				serverId = undefined;
				await pairHere(true);
				return;
			}
			if (s.state === "failed" || s.state === "done") {
				installError = installFailure(s.error);
				// Told to choose Beta: the choice is open when they go back.
				if (/Linux-only/i.test(s.error ?? "")) showBuilds = true;
				return;
			}
			await new Promise((r) => setTimeout(r, INSTALL_POLL_MS));
		}
	}

	async function look() {
		const my = ++gen;
		phase = "looking";
		error = null;
		network = await prePair.serversOnNetwork();
		if (my !== gen) return;
		// One server on the network: straight to its code.
		if (network.length === 1) {
			void toAddress(network[0].origin);
			return;
		}
		phase = "choose";
		void keepLooking(my);
	}

	/** While nothing is found, search again every few seconds, so a server
	 *  that comes up appears here without anyone asking. */
	async function keepLooking(my: number) {
		while (my === gen && phase === "choose" && nothing) {
			await new Promise((r) => setTimeout(r, 4000));
			if (my !== gen || phase !== "choose" || !nothing) return;
			network = await prePair.serversOnNetwork();
		}
	}

	/** On from where Virtues runs, to find the server they have. */
	function haveServer() {
		if (scanFirst) phase = "scan";
		else void look();
	}

	/** The way back to where Virtues runs. A phone opened on connecting, so
	 *  there it is the way on for someone with no server. */
	const backLabel = phone ? "I don't have a server yet" : "Back";

	/** Back to where Virtues runs, for someone who has no server yet. */
	function toWhere() {
		gen++;
		error = null;
		tried = false;
		phase = "where";
	}

	/** The address and code form, filled in with `origin` when one was picked. */
	async function toAddress(origin = "") {
		gen++;
		error = null;
		address = origin;
		phase = "address";
		await tick();
		(origin ? codeEl : addressEl)?.focus();
	}

	/** A whole line from `virtues pair` fills both fields, wherever it lands. */
	function takeLine(text: string): boolean {
		const line = splitPasted(text);
		if (!line) return false;
		address = line.address;
		code = line.code;
		serverId = line.serverId;
		return true;
	}

	function onPaste(e: ClipboardEvent) {
		if (!takeLine(e.clipboardData?.getData("text") ?? "")) return;
		e.preventDefault();
		error = null;
	}

	/** What to call the server when it appears: the name the network search
	 *  reported, else a host name from the address, else "Your server". */
	function nameFor(origin: string): string {
		const found = network.find((s) => s.origin === origin);
		if (found) return serverLabel(found.name);
		try {
			const host = new URL(origin.includes("://") ? origin : `http://${origin}`).hostname;
			if (/^[\d.]+$/.test(host) || host.includes(":")) return "Your server";
			return serverLabel(host.replace(/\.local$/, ""));
		} catch {
			return "Your server";
		}
	}

	/** Pair by the address and code. `fromInstall` is the install here,
	 *  whose code the app read from the installer: the page stays on the
	 *  install, and a failure says what to do without asking for a code the
	 *  person never saw. */
	async function pairHere(fromInstall = false) {
		if (phase === "pairing" || pairingInstall) return;
		if (!address.trim() || !codeOk) {
			tried = true;
			(address.trim() ? codeEl : addressEl)?.focus();
			return;
		}
		if (fromInstall) pairingInstall = true;
		else phase = "pairing";
		error = null;
		onpairing?.();
		let paired: { fingerprint: string | null };
		try {
			if (fromInstall) markInstallCodeUsed(digits);
			paired = await prePair.pairByAddress(address.trim(), digits, serverId);
		} catch (e) {
			console.error("[setup] pairing by address failed", e);
			pairingInstall = false;
			const failure = pairError(e, { address, device: here, local: fromInstall });
			if (failure.paired) {
				// The server took the code. What is left is on this device,
				// and the note says what to do.
				pairedName = nameFor(address.trim());
				pairedNote = failure.text;
				phase = "paired";
				return;
			}
			if (fromInstall) {
				installError = failure.text;
				return;
			}
			error = failure.text;
			phase = "address";
			// The fields were disabled while pairing, so focus fell to the
			// page; put it back on the code.
			await tick();
			codeEl?.focus();
			return;
		}
		pairingInstall = false;
		pairedName = nameFor(address.trim());
		pairedNote = null;
		// A typed code carries no server id, so the person compares the
		// fingerprint, and Setup waits for them.
		fingerprint = !fromInstall && !serverId ? (paired?.fingerprint ?? null) : null;
		phase = "paired";
		if (fingerprint) return;
		// Long enough to read the name.
		await new Promise((r) => setTimeout(r, 1500));
		connecting = true;
		try {
			await onpaired();
		} finally {
			connecting = false;
		}
	}

	/** The fingerprint didn't match: forget that server and go back to the
	 *  address and code. */
	async function notMyServer() {
		try {
			await prePair.forget();
		} catch (e) {
			console.error("[setup] could not forget the server", e);
			pairedNote = "Virtues couldn't forget that server. Quit and reopen Virtues, then try again.";
			return;
		}
		fingerprint = null;
		code = "";
		serverId = undefined;
		error = "Virtues forgot that server. Check the address, then run virtues pair on your server for a fresh code.";
		phase = "address";
		await tick();
		addressEl?.focus();
	}

	onMount(() => {
		serverInstallSupport()
			.then((s) => (installSupport = s))
			.catch((e) => console.info("[setup] could not tell whether this app can install the server", e));
		serverInstallTakesChannel()
			.then((t) => (takesChannel = t))
			.catch((e) => console.info("[setup] could not tell whether this app can install an early build", e));
		if (!phone) void resumeInstall();
		// A phone is nearly always joining a server that exists, so it opens
		// on connecting to it: the scan where it can, else the search. The
		// choice of where Virtues runs is one press away.
		else if (!paired) haveServer();
		return () => {
			gen++;
			clearTimeout(copiedTimer);
		};
	});

	const title = $derived(
		phase === "where"
			? "Where Virtues runs"
			: phase === "installing"
				? `Installing Virtues on ${thisComputer}`
				: phase === "paired"
				? `${cap(here)} is paired with ${pairedName === "Your server" ? "your server" : pairedName}`
				: phase === "scan"
					? "Scan your server's code"
					: phase === "address" || phase === "pairing"
						? "Connect to your server"
						: network.length > 1
							? "Which server is yours?"
							: "Find your server",
	);
	/** Where a computer can get a code besides `virtues pair`: a device that
	 *  already uses the server makes one from its Devices page. */
	const fromAnotherDevice =
		"If your iPhone already uses your server, it can make a code for you. In Virtues on the iPhone, open Devices and choose Add a device.";
	/** The one sentence under the title. */
	const subtitle = $derived(
		phase === "where"
			? "Virtues runs on a computer you own, called your server."
			: phase === "installing"
				? `${asks} asks for your password once, and the install takes a few minutes.`
				: phase === "paired"
					? fingerprint
						? "Check that this is your server before you go on."
						: "Only the devices you pair can reach it, and any program on a paired computer."
					: phase === "scan"
						? "Your server printed a QR code when it finished installing."
						: phase === "address" || phase === "pairing"
							? "Enter the address and six-digit code your server printed."
							: phase === "looking"
								? `${cap(here)} is looking for your server on this network.`
								: nothing
									? "Enter the address and code that virtues pair printed on your server."
									: "Pick your server, then enter the code that virtues pair printed.",
	);
</script>

<StepFrame {title} {subtitle}>
	{#if phase === "where"}
		<div class="server-cards" role="radiogroup" aria-label="Where Virtues runs" tabindex="-1" onkeydown={cardKeys}>
			{#each choices as c (c.id)}
				<button
					type="button"
					role="radio"
					class="server-card"
					aria-checked={where === c.id}
					aria-describedby="server-line-{c.id}"
					tabindex={where === c.id ? 0 : -1}
					onclick={() => (where = c.id)}
				>
					<span class="server-card-pic"><ServerPicture kind={c.id} on={where === c.id} /></span>
					<span class="server-card-words">
						<span class="server-card-title">{c.title}{#if c.tag}<span class="server-card-tag">{c.tag}</span>{/if}</span>
						<span class="server-card-line" id="server-line-{c.id}">
							{c.line}
							{#if c.warn}<span class="server-card-warn"><Icon icon="mynaui:danger-triangle" width="14" height="14" />{c.warn}</span>{/if}
						</span>
					</span>
					<span class="server-card-radio" aria-hidden="true"></span>
				</button>
			{/each}
		</div>
		<div class="server-detail" aria-live="polite">
			{#if where === "mini"}
				<p>
					No server yet?
					<TextAction inline href={SERVER_GUIDE_URL} onclick={openGuide}>Choose a mini computer</TextAction>,
					then install Virtues on it from its terminal.
				</p>
				<div class="server-install-line">
					<pre><code>{INSTALL_LINE}</code></pre>
					<button type="button" class="server-copy" onclick={copyInstallLine}>{copied ? "Copied" : "Copy"}</button>
				</div>
				{#if !paired}
					<p class="server-have-line">
						Already set one up?
						<TextAction inline onclick={haveServer}>I already have a server</TextAction>
					</p>
				{/if}
			{:else}
				<p>
					Virtues will download its server to {thisComputer} and install it. {asks} will ask for your password once,
					then {app} will pair with it.
				</p>
				<p class="server-why">
					It works, but not for lasting use. Your server writes each day after it ends and answers your phone when you're
					away, so it needs to stay on. A laptop sleeps, travels and runs low on battery: while {thisComputer} sleeps,
					nothing new is written and your phone can't reach your server. Your phone keeps what it collects and sends it
					when {thisComputer} wakes.
				</p>
				<p>You can move to a mini computer later, from Settings › Server › Move your server.</p>
				{#if canInstall && takesChannel}
					<!-- The released server unless asked: Beta sits behind a quiet
					     link, so nobody picks a build that can break by accident. -->
					{#if showBuilds}
						<div class="server-builds" role="radiogroup" aria-label="Which build to install">
							<label class="server-build">
								<input type="radio" name="server-build" checked={channel === "stable"} onchange={() => (channel = "stable")} />
								<span>
									<span class="server-build-name">Released</span>
									<span class="server-build-sub">{RELEASED}</span>
								</span>
							</label>
							<label class="server-build">
								<input type="radio" name="server-build" checked={channel === "prerelease"} onchange={() => (channel = "prerelease")} />
								<span>
									<span class="server-build-name">Beta</span>
									<span class="server-build-sub">{BETA}</span>
								</span>
							</label>
						</div>
					{:else}
						<p class="setup-quiet">
							Installs the released server.
							<TextAction inline onclick={() => (showBuilds = true)}>Choose a beta build instead</TextAction>
						</p>
					{/if}
				{/if}
				{#if !canInstall && installSupport === "update"}
					<p class="setup-quiet">Update the Virtues app to install the server from here.</p>
				{/if}
			{/if}
		</div>
		{#if paired}
			<p>{cap(here)} is paired with your server{knownAt ? ` at ${knownAt}` : ""}.</p>
		{/if}
	{:else if phase === "installing"}
		<div class="server-install">
			<div class="server-install-progress">
				<div
					class="server-install-bar"
					role="progressbar"
					aria-label="Install progress"
					aria-valuemin={0}
					aria-valuemax={installRows.length}
					aria-valuenow={installRows.filter((r) => r.state === "done").length}
				>
					{#each installRows as r (r.label)}
						<span class="server-install-part" data-state={r.state}></span>
					{/each}
				</div>
				<ol class="server-install-steps">
					{#each installRows as r (r.label)}
						<li data-state={r.state} aria-current={r.state === "current" ? "step" : undefined}>
							<span class="server-install-mark" aria-hidden="true">
								{#if r.state === "done"}
									<Icon icon="mynaui:check-circle-solid" width="20" height="20" />
								{:else if r.state === "failed"}
									<Icon icon="mynaui:danger-circle-solid" width="20" height="20" />
								{:else if r.state === "current"}
									<svg class="server-install-spin" viewBox="0 0 20 20" width="20" height="20"><circle cx="10" cy="10" r="8" /><path d="M10 2a8 8 0 0 1 8 8" /></svg>
								{:else}
									<svg viewBox="0 0 20 20" width="20" height="20"><circle cx="10" cy="10" r="8" /></svg>
								{/if}
							</span>
							{r.label}
						</li>
					{/each}
				</ol>
				{#if installError}
					<p role="alert">{installError}</p>
					<p class="setup-quiet">Try again runs the whole install again.</p>
				{:else if !install?.phases.length}
					<p class="setup-quiet">Waiting for your password…</p>
				{:else}
					<p class="setup-quiet">Keep {thisComputer} awake until it finishes.</p>
				{/if}
				{#if install?.log?.length}
					<TextAction quiet onclick={() => (detailsOpen = !detailsOpen)}>{detailsOpen ? "Hide details" : "Show details"}</TextAction>
					{#if detailsOpen}
						<pre class="server-install-log" bind:this={detailsEl} aria-label="The installer's output">{install.log.join("\n")}</pre>
					{/if}
				{/if}
			</div>
			<aside class="server-install-aside">
				<span class="server-install-pic"><ServerPicture kind="here" /></span>
				<section class="server-wait" aria-labelledby="server-wait-title">
					<span class="server-wait-label">While you wait</span>
					<h2 id="server-wait-title">Look at our recommended servers</h2>
					<p>Pick a mini computer that stays on at home. It keeps Virtues running while {thisComputer} sleeps, and you can move to it later.</p>
					<TextAction href={SERVER_GUIDE_URL} onclick={openGuide}>See recommended servers</TextAction>
				</section>
			</aside>
		</div>
	{:else if phase === "paired"}
		{#if knownAt}
			<p>Your server is at {knownAt}.</p>
		{/if}
		{#if fingerprint}
			<p>Its fingerprint is <span class="server-fingerprint">{fingerprint}</span>.</p>
			<p class="setup-quiet">
				<code>virtues pair</code>, or the device that made the code, shows a fingerprint beside the code. If the two don't match, this isn't your server.
			</p>
		{/if}
		{#if pairedNote}
			<p>{pairedNote}</p>
		{:else if connecting}
			<p class="setup-quiet server-connecting"><svg class="server-install-spin" viewBox="0 0 20 20" width="16" height="16" aria-hidden="true"><circle cx="10" cy="10" r="8" /><path d="M10 2a8 8 0 0 1 8 8" /></svg> Connecting to {pairedName === "Your server" ? "your server" : pairedName}. This can take a minute.</p>
		{/if}
	{:else if phase === "scan"}
		<!-- Three ways in, each a button: the camera first, since scanning
		     needs nothing typed. -->
		<div class="server-ways">
			<Button onclick={() => prePair.joinExisting()}>Open the camera</Button>
			<Button variant="secondary" onclick={look}>Find it on this network</Button>
			<Button variant="secondary" onclick={() => toAddress()}>Type the address and code</Button>
		</div>
	{:else if phase === "looking"}
		<p class="setup-quiet">If {here} asks to find devices on your network, allow it.</p>
	{:else if phase === "choose" && nothing}
		<p class="setup-quiet">No server has turned up on this network yet, and the search keeps running. Some networks block it.</p>
	{:else if phase === "choose"}
		<ul>
			{#each network as s (s.origin)}
				<li>
					<TextAction onclick={() => toAddress(s.origin)}>{serverLabel(s.name)}</TextAction>
					<span class="setup-quiet">
						{s.claimed === true ? "Already set up, " : ""}{s.origin.replace(/^https?:\/\//, "")}
					</span>
				</li>
			{/each}
		</ul>
	{:else if phase === "address" || phase === "pairing"}
		<!-- Raw fields, not Input: pairing needs their elements for focus, a
		     paste handler, inputmode, maxlength, autocapitalize and spellcheck,
		     and Input exposes none of them. setup.css sizes them for touch. -->
		<form id="setup-pair" onsubmit={(e) => (e.preventDefault(), pairHere())}>
			<label>
				Address
				<input
					type="text"
					autocomplete="off"
					autocapitalize="off"
					spellcheck="false"
					placeholder="For example, http://192.168.1.20:8000"
					bind:this={addressEl}
					bind:value={address}
					disabled={phase === "pairing"}
					oninput={() => ((error = null), takeLine(address))}
					onpaste={onPaste}
				/>
			</label>
			<label>
				Code
				<input
					type="text"
					inputmode="numeric"
					autocomplete="one-time-code"
					maxlength="7"
					placeholder="123 456"
					bind:this={codeEl}
					bind:value={code}
					disabled={phase === "pairing"}
					oninput={() => (error = null)}
					onpaste={onPaste}
				/>
			</label>
			<p class="setup-quiet">If you paste the whole line from <code>virtues pair</code>, both fields fill in.</p>
			<p class="setup-quiet">A code works once, for a short while. For a new one, run <code>virtues pair</code> on your server.</p>
			{#if !phone}
				<p class="setup-quiet">{fromAnotherDevice}</p>
			{/if}
		</form>
	{/if}

	{#if phase !== "paired" && phase !== "where" && phase !== "installing"}
		<p role={error ? "alert" : undefined} aria-live="polite">{error ?? (phase === "address" ? missing : null) ?? ""}</p>
	{/if}

	{#if phase === "choose" && isIOS && prePair.canJoinExisting}
		<!-- The phone's other way in: the code a paired computer shows, on the
		     connect page (prepair.joinExisting). -->
		<p>
			If another device already uses your server,
			<TextAction inline onclick={() => prePair.joinExisting()}>scan the code it shows</TextAction>.
		</p>
	{/if}

	{#snippet actions()}
		<!-- The secondary ways first and the main way last, so Tab reaches it
		     last (setup.css). -->
		{#if phase === "paired" && fingerprint}
			<TextAction quiet onclick={notMyServer}>It doesn't match</TextAction>
			<Button onclick={() => void onpaired()}>Continue</Button>
		{:else if phase === "where" && paired}
			<Button onclick={() => oncontinue?.()}>Continue</Button>
		{:else if phase === "where" && where === "here"}
			<Button disabled={!canInstall} onclick={installHere}>Install on {thisComputer}</Button>
		{:else if phase === "installing" && installError}
			<TextAction quiet onclick={toWhere}>{backLabel}</TextAction>
			<Button onclick={installHere}>Try again</Button>
		{:else if phase === "scan"}
			<TextAction quiet onclick={toWhere}>{backLabel}</TextAction>
		{:else if phase === "looking"}
			<TextAction quiet onclick={toWhere}>{backLabel}</TextAction>
		{:else if phase === "choose" && nothing}
			<TextAction quiet onclick={toWhere}>{backLabel}</TextAction>
			<Button onclick={() => toAddress()}>Enter address and code</Button>
		{:else if phase === "choose"}
			<TextAction quiet onclick={toWhere}>{backLabel}</TextAction>
			<TextAction quiet onclick={() => toAddress()}>Enter address and code</TextAction>
		{:else if phase === "address" || phase === "pairing"}
			<TextAction quiet onclick={toWhere} disabled={phase === "pairing"}>{backLabel}</TextAction>
			<TextAction quiet onclick={look} disabled={phase === "pairing"}>Find it on this network</TextAction>
			<!-- The form's own submit button, so Return in either field pairs. -->
			<Button type="submit" form="setup-pair" loading={phase === "pairing"}>Connect</Button>
		{/if}
	{/snippet}
</StepFrame>

<style>
	/* Where Virtues runs: a compact card per answer, the drawing on the left
	   and the words beside it, the whole card pressable, as the app's Card
	   (1px border, radius 12, no shadow). Hover darkens the edge; the picked
	   card's edge turns to ink, drawn inside so nothing moves, and the filled
	   radio carries the accent. */
	.server-cards {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(320px, 1fr));
		gap: 16px;
		margin-bottom: 28px;
		outline: none;
	}
	.server-card {
		position: relative;
		display: flex;
		align-items: center;
		gap: 20px;
		margin: 0;
		padding: 16px 44px 16px 16px;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-xl);
		background: var(--color-surface);
		color: var(--color-foreground);
		font: inherit;
		text-align: left;
		cursor: pointer;
		transition:
			border-color var(--motion-hover-out) var(--ease-premium),
			transform var(--motion-release) var(--ease-premium);
	}
	.server-card:hover {
		border-color: var(--color-border-strong);
		transition-duration: var(--motion-hover-in), var(--motion-release);
	}
	.server-card[aria-checked="true"] {
		border-color: var(--color-foreground);
		outline: 0.5px solid var(--color-foreground);
		outline-offset: -1.5px;
	}
	.server-card:active {
		transform: scale(0.992);
		transition-duration: var(--motion-press);
	}
	.server-card-pic {
		flex: none;
		display: flex;
		align-items: center;
		justify-content: center;
		width: 128px;
		height: 88px;
		border-radius: var(--radius-sm);
		background: var(--color-background);
	}
	.server-card-pic :global(.server-picture) {
		width: 120px;
		height: auto;
	}
	.server-card-words {
		display: flex;
		flex-direction: column;
		gap: 4px;
		min-width: 0;
	}
	.server-card-radio {
		position: absolute;
		right: 16px;
		top: 16px;
		box-sizing: border-box;
		width: 16px;
		height: 16px;
		border: 1.5px solid var(--color-border-field);
		border-radius: 50%;
		background: var(--color-surface);
		transition: border-color var(--motion-state) var(--ease-premium);
	}
	.server-card-radio::after {
		content: "";
		position: absolute;
		inset: 2.5px;
		border-radius: 50%;
		background: var(--color-primary);
		transform: scale(0);
		transition: transform var(--motion-exit) var(--ease-exit);
	}
	.server-card[aria-checked="true"] .server-card-radio {
		border-color: var(--color-primary);
	}
	.server-card[aria-checked="true"] .server-card-radio::after {
		transform: scale(1);
		transition: transform var(--motion-release) var(--ease-premium);
	}
	.server-card-title {
		display: flex;
		flex-wrap: wrap;
		align-items: baseline;
		column-gap: 8px;
		font-family: var(--font-serif);
		font-size: var(--text-heading);
		line-height: 28px;
	}
	.server-card-tag {
		font-family: var(--font-sans);
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground);
	}
	.server-card-line {
		display: block;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
		text-wrap: pretty;
	}
	.server-card-warn {
		display: flex;
		align-items: center;
		gap: 6px;
		margin-top: 4px;
		color: var(--color-error);
	}
	.server-detail {
		max-width: 640px;
	}
	/* Which build an install on this Mac takes: two plain radios. */
	.server-builds {
		display: flex;
		flex-direction: column;
		gap: 4px;
		margin-bottom: 16px;
	}
	.server-build {
		display: grid;
		grid-template-columns: 16px minmax(0, 1fr);
		align-items: start;
		gap: 12px;
		padding: 4px 0;
		cursor: pointer;
	}
	.server-build input {
		width: 16px;
		height: 16px;
		margin: 4px 0 0;
		accent-color: var(--color-primary);
		cursor: pointer;
	}
	.server-build-name {
		display: block;
		color: var(--color-foreground);
	}
	.server-build-sub {
		display: block;
		font-size: var(--text-small);
		line-height: 1.45;
		color: var(--color-foreground-muted);
	}
	/* The fingerprint reads in groups, with even digits. */
	.server-fingerprint {
		font-variant-numeric: lining-nums tabular-nums;
		letter-spacing: 0.04em;
	}
	/* The install line with its Copy beside it. The row carries the block's
	   bottom margin, so the frame and the button line up on their centers. */
	.server-install-line {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px;
		margin-bottom: 16px;
	}
	.server-install-line pre {
		margin: 0;
		min-width: 0;
	}
	/* The install command is the way on for a separate server, so it carries
	   the accent: the command on the primary color, its Copy in the surface. */
	.server-install-line {
		padding: 12px 12px 12px 16px;
		border-radius: var(--radius-xl);
		background: var(--color-primary);
		color: var(--color-surface);
	}
	.server-install-line pre,
	.server-install-line code {
		flex: 1;
		padding: 0;
		border: 0;
		background: transparent;
		color: inherit;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.server-copy {
		flex: none;
		min-height: 36px;
		padding: 0 16px;
		border: 0;
		border-radius: var(--radius-md);
		background: var(--color-surface);
		color: var(--color-primary);
		font: inherit;
		font-size: var(--text-small);
		cursor: pointer;
		transition: opacity var(--motion-hover-out) var(--ease-premium);
	}
	.server-copy:hover {
		opacity: 0.9;
		transition-duration: var(--motion-hover-in);
	}
	.server-have-line {
		margin: 0;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.server-why {
		color: var(--color-foreground-muted);
	}
	@media (max-width: 720px) {
		.server-card {
			gap: 12px;
			padding: 12px 40px 12px 12px;
		}
		.server-card-pic {
			width: 72px;
			height: 56px;
		}
		.server-card-pic :global(.server-picture) {
			width: 68px;
		}
	}

	/* Installing here: every section listed from the start, under a bar in
	   as many parts, with the guide to a mini computer beside them. */
	.server-install {
		display: grid;
		grid-template-columns: minmax(0, 1fr) minmax(0, 400px);
		gap: 64px;
		align-items: start;
	}
	.server-install-bar {
		display: grid;
		grid-auto-flow: column;
		grid-auto-columns: minmax(0, 1fr);
		gap: 4px;
		margin: 8px 0 24px;
	}
	.server-install-log {
		max-height: 240px;
		margin: 0;
		padding: 12px;
		overflow: auto;
		border-radius: var(--radius-md);
		background: var(--color-surface);
		font-family: var(--font-mono); /* design-ok: the installer's own output, as a terminal prints it */
		font-size: var(--text-caption);
		line-height: 16px;
		color: var(--color-foreground-muted);
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.server-ways {
		display: flex;
		flex-direction: column;
		gap: 12px;
		max-width: 420px;
	}
	.server-ways :global(button) {
		width: 100%;
	}
	.server-connecting {
		display: flex;
		align-items: center;
		gap: 8px;
	}
	.server-install-part {
		position: relative;
		overflow: hidden;
		height: 4px;
		border-radius: var(--radius-xs);
		background: var(--color-border);
	}
	.server-install-part[data-state="done"] {
		background: var(--color-primary);
	}
	.server-install-part[data-state="failed"] {
		background: var(--color-error);
	}
	/* The section under way fills slowly toward its end and holds there: the
	   installer says when a section starts, not how far along it is, and a
	   fill that moved back read as the install going backwards. */
	.server-install-part[data-state="current"]::after {
		content: "";
		position: absolute;
		inset: 0 auto 0 0;
		width: 40%;
		border-radius: var(--radius-xs);
		background: var(--color-primary);
		animation: server-install-fill 90s cubic-bezier(0.1, 0.6, 0.3, 1) forwards;
	}
	@keyframes server-install-fill {
		from {
			width: 12%;
		}
		to {
			width: 88%;
		}
	}
	.server-install-steps {
		list-style: none;
		margin: 0 0 20px;
		padding: 0;
	}
	.server-install-steps li {
		display: flex;
		align-items: center;
		gap: 12px;
		min-height: 44px;
		border-bottom: 1px solid var(--color-border-subtle);
		color: var(--color-foreground);
	}
	.server-install-steps li:last-child {
		border-bottom: 0;
	}
	.server-install-steps li[data-state="pending"] {
		color: var(--color-foreground-subtle);
	}
	.server-install-mark {
		display: flex;
		flex: none;
		color: var(--color-primary);
	}
	.server-install-steps li[data-state="failed"] .server-install-mark {
		color: var(--color-error);
	}
	.server-install-mark svg {
		fill: none;
		stroke: var(--color-border-strong);
		stroke-width: 1.5;
	}
	.server-install-spin {
		animation: server-install-turn 1s linear infinite;
	}
	.server-install-spin circle {
		stroke: var(--color-border);
		stroke-width: 2;
	}
	.server-install-spin path {
		stroke: var(--color-primary);
		stroke-width: 2;
		stroke-linecap: round;
	}
	@keyframes server-install-turn {
		to {
			transform: rotate(360deg);
		}
	}
	.server-install-aside {
		display: flex;
		flex-direction: column;
		gap: 16px;
	}
	.server-install-pic {
		display: flex;
		align-items: center;
		justify-content: center;
		height: 200px;
		border-radius: var(--radius-xl);
		background: var(--color-background);
	}
	.server-install-pic :global(.server-picture) {
		width: 240px;
		height: auto;
	}
	.server-wait {
		padding: 20px;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-xl);
	}
	.server-wait-label {
		display: block;
		font-size: var(--text-small);
		color: var(--color-foreground-subtle);
	}
	.server-wait h2 {
		margin: 4px 0 4px;
		font-family: var(--font-serif);
		font-weight: 400;
		font-size: var(--text-heading);
		line-height: 28px;
	}
	.server-wait p {
		margin: 0 0 12px;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	@media (max-width: 899px) {
		.server-install {
			grid-template-columns: minmax(0, 1fr);
			gap: 24px;
		}
		.server-install-pic {
			display: none;
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.server-card,
		.server-card-radio,
		.server-card-radio::after,
		.server-copy {
			transition: none;
		}
		.server-install-spin,
		.server-install-part[data-state="current"]::after {
			animation: none;
		}
	}
</style>
