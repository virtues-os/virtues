<!--
	Setup's Server step: where Virtues runs, and, before this device has a
	server, finding it on the network or by its address and pairing with the
	code `virtues pair` printed.

	The phases:

	  where       first, before any search: two compact cards for where a new
	              server runs, one radio group. The page asks only that.
	                mini  "A separate server", picked at first and marked
	                      Recommended: why it suits, the guide to choosing a
	                      mini computer, and Continue, which goes to command.
	                here  "This Mac, for now", "The quickest start": what
	                      sleep does to a server here, as a plain fact,
	                      "Install on this Mac", and the choice between
	                      a released server and an early build.
	              A phone cannot be the server, so it gets the mini card
	              only. On a device that is already paired (`paired`), the
	              page says so (and the server's address when the page knows
	              it) and Continue leaves the step.
	  command     the mini path's own page: the line that installs Virtues on
	              a mini computer, with Copy, and what to do with the code it
	              prints. "Find my server" is the page's main button, going
	              to the scan on an iPhone that can scan and to the search
	              elsewhere. It is also the way on for a server installed
	              before.
	  installing  the app runs the install through macOS's password prompt
	              (`server_install.rs`). Every section of the install is
	              listed from the start (`INSTALL_STEPS`), each done, under
	              way or still to come, under a bar in as many parts, with
	              the guide to a mini computer beside it for the wait. When
	              the installer prints its pairing code, the
	              page pairs with http://127.0.0.1:8000 on its own and goes on
	              to paired. A failed install, or a failed pairing with the
	              server it made, says why, with Try again (the whole install
	              again) and Back. The sidebar can leave the step mid-install, so a
	              page that opens while an install runs opens here and follows
	              it, unless this device already used that install's code.
	  waiting     a phone's page for someone with no server, in place of where
	              and command: a phone can never be the server, so it never
	              shows an install. It says Virtues starts on a computer,
	              sends the downloads page there through the share sheet (or
	              copies it), and says what comes next: the computer's Setup
	              installs the server and shows a code at Add your phone. The
	              page searches the network every few seconds meanwhile, and a
	              server that comes up turns the main button into Connect.
	  scan        on an iPhone that can scan (`prePair.canJoinExisting`): the
	              QR code the installer printed. The camera is the connect
	              page's (`prePair.joinExisting`), which reads a server's code
	              and a paired computer's alike.
	  looking     the network search runs (`prePair.serversOnNetwork`). One
	              server found goes straight to address, filled in.
	  choose      "Which server is yours?" when it finds more than one: a
	              pick-one list of each server's name, address, and whether
	              it is set up, with the first picked. The search keeps
	              running while the list shows, and says so. With
	              nothing found, the address and code come first, because some
	              networks block the search while the server is right there.
	              The search keeps running underneath.
	  address     the address and the code, typed or pasted from `virtues
	              pair` (one pasted line fills both), filled in for a server
	              found alone or picked from the list. The code is six boxes
	              over one field. The page pairs once the code is complete
	              and the address is there, and Connect pairs too.
	  pairing     pairing by address (`prePair.pairByAddress`)
	  paired      the server's name, held long enough to read, then Setup
	              moves on by itself. After a typed code it waits instead, on
	              the same page as the code: the server's fingerprint comes
	              up under it, to compare with the one printed beside the
	              code, with "They match" and "They don't match", which
	              forgets that server. "They match" gathers the six digits
	              into the ∴ where the code was, and hands its place to the
	              route (`onpaired(at)`), which flies it to the sidebar as the
	              window opens around it. This is the moment right after pairing
	              here. A device that was paired before opens on where, above.
	              When the server took the code but this device's side failed
	              (another copy of Virtues holds the port), the page says what
	              to do and Setup waits there.

	TWO PATHS. A computer reaches this step one of two ways. Install comes
	from Welcome's question and opens on where (`via` "install"), with the
	sidebar beside it. Connect, from Welcome's "Connect to my server" or the
	sidebar's "Connect to my server instead", opens on finding the server
	(`via` "connect", `pairFirst` or `pairInstead()`). The route draws that
	path without the sidebar, as "Pair this Mac", and its Back returns to
	Welcome's two ways to start (`onstart`). A phone always connects, and
	"I don't have a server yet" takes it to waiting.

	The page names no model of computer: the server for macOS is not
	released, and the second choice is where it will appear. It never says
	either choice is more private: both are computers the person owns.
-->
<script lang="ts">
	import { onMount, tick } from "svelte";
	import { reducedMotion } from "$lib/stores/motion.svelte";
	import { copyText } from "$lib/utils/clipboard";
	import { playSound } from "$lib/utils/sounds";
	import Button from "$lib/components/Button.svelte";
	import TextAction from "$lib/components/TextAction.svelte";
	import Icon from "$lib/components/Icon.svelte";
	import SetupChoices, { type Choice } from "$lib/components/setup/SetupChoices.svelte";
	import SetupSplit from "$lib/components/setup/SetupSplit.svelte";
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
		pairFirst = false,
		via = $bindable<"install" | "connect">("install"),
		onstart,
		oncontinue,
		onpairing,
		onpaired,
	}: {
		/** This device already has a server: where Virtues runs says so,
		 *  with Continue in place of "Find my server". */
		paired?: boolean;
		/** Open on finding the server, for someone who has one. */
		pairFirst?: boolean;
		/** Which path the step is on, for the route to draw. */
		via?: "install" | "connect";
		/** Back from the connect path, to Welcome's two ways to start. */
		onstart?: () => void;
		/** Continue, on a device that is already paired. */
		oncontinue?: () => void;
		/** Pairing has started: the route keeps this step on screen through
		 *  the paired moment, though the device is no longer unpaired. */
		onpairing?: () => void;
		/** Paired. After a typed code, `at` is the middle of the ∴ the code
		 *  gathered into, in the window's coordinates. */
		onpaired: (at?: { x: number; y: number }) => Promise<void> | void;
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
	/** Where a phone sends someone with no server: the page with the apps
	 *  for each computer and the install line. */
	const DOWNLOADS_URL = "https://virtues.com/downloads";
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

	/** The choice on a computer: a mini computer, or this one for now. */
	let where = $state<Where>("mini");

	type Where = "mini" | "here";
	/** Whether this computer can be offered as the server: not a phone. */
	const offerHere = !phone;
	/** The cards, in order. A phone cannot be the server, so it has no card
	 *  for itself. Someone who already has a server goes on from the band
	 *  under the cards. */
	const whereChoices: Choice[] = [
		{ id: "mini", title: "A separate server", tag: "Recommended", line: "A mini computer at home that stays on." },
		...(offerHere
			? [
					{
						id: "here" as const,
						title: `${ThisComputer}, for now`,
						line: "The quickest start. Move it to a mini computer anytime.",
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

	/** Where this device's server is, when the page knows: the address it
	 *  paired with in this launch, or the page's own host where the server
	 *  serves it. A loopback address says nothing to the person (an install
	 *  on this Mac pairs with 127.0.0.1), so neither one is shown. */
	const knownAt = $derived(
		(prePair.pairedAt ? servedFrom(`http://${prePair.pairedAt}`, "") : null) ??
			(typeof location === "undefined" ? null : servedFrom(location.href, getBackendOrigin())),
	);

	type Phase = "where" | "command" | "installing" | "waiting" | "scan" | "looking" | "choose" | "address" | "pairing" | "paired";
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
	/** The server id the pasted QR line carried, if any (`splitPasted`). It
	 *  pins the address it came with, `pinnedAddress`, and nothing else. */
	let serverId = $state<string | undefined>(undefined);
	let pinnedAddress = "";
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
			await copyText(INSTALL_LINE);
		} catch (e) {
			console.error("[setup] could not copy the install line", e);
			return;
		}
		copied = true;
		clearTimeout(copiedTimer);
		copiedTimer = setTimeout(() => (copied = false), 1600);
	}
	const nothing = $derived(network.length === 0);
	/** The server picked on "Which server is yours?": the first found until
	 *  you pick another. */
	let picked = $state<string | null>(null);
	const pick = $derived(network.some((n) => n.origin === picked) ? picked : (network[0]?.origin ?? null));
	const serverChoices = $derived<Choice[]>(
		network.map((n) => ({
			id: n.origin,
			title: serverLabel(n.name),
			line: n.origin.replace(/^https?:\/\//, ""),
			mono: true,
			meta: n.claimed === true ? "Set up" : n.claimed === false ? "New" : undefined,
		})),
	);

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

	/** The page opened while an install runs, after the sidebar left the step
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

	/** While the list shows, search again every few seconds, so a server
	 *  that comes up appears here without anyone asking. */
	async function keepLooking(my: number) {
		while (my === gen && phase === "choose") {
			await new Promise((r) => setTimeout(r, 4000));
			if (my !== gen || phase !== "choose") return;
			const found = await prePair.serversOnNetwork();
			if (my !== gen || phase !== "choose") return;
			// The list keeps its order, so the picked row never moves: a new
			// server joins at the end, and one this round missed stays.
			const known = new Set(network.map((n) => n.origin));
			network = [
				...network.map((n) => found.find((f) => f.origin === n.origin) ?? n),
				...found.filter((f) => !known.has(f.origin)),
			];
		}
	}

	/** On from where Virtues runs, to the line that installs a separate
	 *  server. */
	function toCommand() {
		gen++;
		error = null;
		phase = "command";
	}

	/** From the install line back to Where, with this computer picked, for
	 *  someone with no mini computer yet. Installing still waits for its
	 *  own button there. */
	function startHere() {
		gen++;
		error = null;
		where = "here";
		phase = "where";
	}

	/** On from the install line, to find the server they have. */
	function haveServer() {
		if (scanFirst) phase = "scan";
		else void look();
	}

	/** The connect path, from the sidebar's "Connect to my server instead". */
	export function pairInstead() {
		gen++;
		error = null;
		tried = false;
		via = "connect";
		haveServer();
	}

	/** The way back to where Virtues runs. A phone opened on connecting, so
	 *  there it is the way on for someone with no server. */
	const backLabel = phone ? "I don't have a server yet" : "Back";

	/** Back to where Virtues runs, for someone who has no server yet. A phone
	 *  goes to its waiting page instead: it can never be the server. */
	function toWhere() {
		gen++;
		error = null;
		tried = false;
		via = "install";
		if (phone) {
			network = [];
			phase = "waiting";
			void waitForServer(gen);
			return;
		}
		phase = "where";
	}

	/** While the waiting page shows, search the network every few seconds,
	 *  so the server the computer's Setup installs appears here by itself. */
	async function waitForServer(my: number) {
		while (my === gen && phase === "waiting") {
			const found = await prePair.serversOnNetwork();
			if (my !== gen || phase !== "waiting") return;
			network = found;
			await new Promise((r) => setTimeout(r, 4000));
		}
	}

	/** The server the waiting page offers to connect to: a new one first,
	 *  since that is the one the computer just installed. */
	const waitingFound = $derived(network.find((n) => n.claimed === false) ?? network[0] ?? null);

	/** The downloads link was copied, where the share sheet isn't there. */
	let linkCopied = $state(false);
	/** Send the downloads page to a computer: the share sheet where there is
	 *  one (AirDrop, Messages, Mail), else a copy to paste. */
	async function sendLink() {
		if (typeof navigator !== "undefined" && typeof navigator.share === "function") {
			try {
				await navigator.share({ title: "Virtues", text: "Set up Virtues on this computer.", url: DOWNLOADS_URL });
				return;
			} catch (e) {
				// Closing the sheet is a choice, not a failure.
				if (e instanceof DOMException && e.name === "AbortError") return;
				console.info("[setup] the share sheet did not open, copying the link instead", e);
			}
		}
		try {
			await copyText(DOWNLOADS_URL);
		} catch (e) {
			console.error("[setup] could not copy the downloads link", e);
			return;
		}
		linkCopied = true;
		clearTimeout(copiedTimer);
		copiedTimer = setTimeout(() => (linkCopied = false), 1600);
	}

	/** Back from finding the server: on the connect path of a computer, to
	 *  Welcome's two ways to start; otherwise to where Virtues runs. */
	function backFromFind() {
		if (via === "connect" && !phone && onstart) {
			gen++;
			onstart();
			return;
		}
		toWhere();
	}

	/** The address and code form, filled in with `origin` when one was picked. */
	async function toAddress(origin = "") {
		gen++;
		error = null;
		address = origin;
		serverId = undefined;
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
		pinnedAddress = line.address;
		return true;
	}

	/** Typing in the address field: a whole line fills both fields, and an
	 *  address edited away from the pasted one loses that line's server id,
	 *  which would otherwise refuse the server now named. */
	function onAddressInput() {
		error = null;
		if (takeLine(address)) {
			pairWhenWhole();
			return;
		}
		if (serverId && address.trim() !== pinnedAddress) serverId = undefined;
	}

	/** The code field: once it holds six digits and the address is there,
	 *  pair, with no button to press. */
	function onCodeInput() {
		error = null;
		pairWhenWhole();
	}
	function pairWhenWhole() {
		if (phase === "address" && codeOk && address.trim()) void pairHere();
	}
	/** The code field has focus, so its next box shows the caret. */
	let codeFocused = $state(false);
	/** The name a found server goes by, beside its address. */
	const foundName = $derived.by(() => {
		const found = network.find((n) => n.origin === address.trim());
		return found ? serverLabel(found.name) : null;
	});
	/** The fingerprint is up on the code's page, waiting to be compared. */
	const checking = $derived(phase === "paired" && !!fingerprint);

	let boxesEl = $state<HTMLElement | null>(null);
	/** "They match" pressed: where each digit's dot goes, from its box. */
	let gather = $state<{ x: number; y: number }[] | null>(null);
	/** How long the dots take to gather, with the spring's settle. */
	const GATHER_MS = 700;
	/** The ∴, 40px, as the sidebar draws it at 14px: its three dots from the
	 *  middle, with the inner pair of digits on top and the outer pairs below. */
	const MARK = 40 / 24;
	const SPOTS: [number, number][] = [
		[-6.5, 5.5],
		[-6.5, 5.5],
		[0, -6],
		[0, -6],
		[6.5, 5.5],
		[6.5, 5.5],
	];
	function theyMatch() {
		if (gather) return;
		const boxes = boxesEl ? [...boxesEl.querySelectorAll<HTMLElement>(".code-box")] : [];
		if (reducedMotion() || boxes.length !== 6) {
			void onpaired();
			return;
		}
		const row = boxesEl!.getBoundingClientRect();
		const at = { x: row.left + row.width / 2, y: row.top + row.height / 2 };
		gather = boxes.map((b, i) => {
			const r = b.getBoundingClientRect();
			return { x: at.x + SPOTS[i][0] * MARK - (r.left + r.width / 2), y: at.y + SPOTS[i][1] * MARK - (r.top + r.height / 2) };
		});
		setTimeout(() => void onpaired(at), GATHER_MS);
	}

	function onPaste(e: ClipboardEvent) {
		if (!takeLine(e.clipboardData?.getData("text") ?? "")) return;
		e.preventDefault();
		error = null;
		pairWhenWhole();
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
				playSound("connected");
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
		playSound("connected");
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
		// Someone who has a server opens on finding it, and a phone, which
		// is nearly always joining a server that exists, does too: the scan
		// where it can, else the search. The choice of where Virtues runs is
		// one press away.
		if ((pairFirst || phone) && !paired) pairInstead();
		else {
			via = "install";
			if (!phone) void resumeInstall();
		}
		return () => {
			gen++;
			clearTimeout(copiedTimer);
		};
	});

	const title = $derived(
		phase === "waiting"
			? "Virtues starts on a computer"
			: phase === "where"
			? "Where should Virtues run?"
			: phase === "command"
				? "Install Virtues on your server"
			: phase === "installing"
				? `Installing Virtues on ${thisComputer}`
				: phase === "address" || phase === "pairing" || checking
				? "Enter your code"
				: phase === "paired"
				? `${cap(here)} is paired with ${pairedName === "Your server" ? "your server" : pairedName}`
				: phase === "scan"
					? "Scan your server's code"
						: phase === "choose" && !nothing
							? "Which server is yours?"
							: "Find your server",
	);
	/** Where a computer can get a code besides `virtues pair`: a device that
	 *  already uses the server makes one from its Devices page. */
	const fromAnotherDevice =
		"If your iPhone already uses your server, it can make a code for you. In Virtues on the iPhone, open Devices and choose Add a device.";
	/** The one sentence under the title. */
	const subtitle = $derived(
		phase === "waiting"
			? `Your server runs on a computer that stays on, and ${here} connects to it. Set it up there first.`
			: phase === "where"
			? paired
				? `${cap(here)} is paired with your server${knownAt ? ` at ${knownAt}` : ""}.`
				: "Pick the computer your server lives on. You can move it later."
			: phase === "command"
				? "This puts Virtues on your mini computer, which stays on and keeps writing your days."
			: phase === "installing"
				? `${asks} asks for your password once, and the install takes a few minutes.`
				: phase === "address" || phase === "pairing" || checking
					? "Your server shows its address and a six-digit code when you run virtues pair."
				: phase === "paired"
					? "Only the devices you pair can reach it, and any program on a paired computer."
					: phase === "scan"
						? "Your server printed a QR code when it finished installing."
							: phase === "looking"
								? `${cap(here)} is looking for your server on this network.`
								: nothing
									? "Enter the address and code that virtues pair printed on your server."
									: "These are on your network. Pick yours, then enter the code it gives you.",
	);
</script>

<StepFrame {title} {subtitle} ownBack>
	{#if phase === "waiting"}
		<div class="server-waiting">
			<ol class="server-steps">
				<li>
					<span class="server-step-n">1</span>
					<span>Send yourself the link, then open it on your computer and get Virtues there.</span>
				</li>
				<li>
					<span class="server-step-n">2</span>
					<span>Its Setup installs your server. Keep {here} nearby.</span>
				</li>
				<li>
					<span class="server-step-n">3</span>
					<span>When it reaches Add your phone, scan the code it shows.</span>
				</li>
			</ol>
			<p class="server-waiting-status" aria-live="polite">
				{#if waitingFound}
					<Icon icon="mynaui:check-circle-solid" width="16" height="16" class="server-waiting-found" />
					<span>{serverLabel(waitingFound.name)} is on this network.</span>
				{:else}
					<span class="server-waiting-dot" aria-hidden="true"></span>
					<span>Looking for your server on this network</span>
				{/if}
			</p>
		</div>
	{:else if phase === "where"}
		<SetupSplit>
			{#snippet choices()}
				<SetupChoices label="Where Virtues runs" name="server" choices={whereChoices} value={where} onchange={(id) => (where = id as Where)} />
			{/snippet}
			{#snippet detail()}
		<div class="server-detail">
			<div class="server-pic"><ServerPicture kind={where} on /></div>
			{#if where === "mini"}
				<p class="server-why">
					It stays on, so your days get written and your phone can reach your server at any hour.
				</p>
				<p class="setup-quiet">
					<TextAction inline href={SERVER_GUIDE_URL} onclick={openGuide}>Need one? See recommended servers</TextAction>
				</p>
			{:else}
				<p class="server-why">
					While {thisComputer} sleeps, your days aren't written and your phone can't reach your server.
				</p>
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
			{/snippet}
		</SetupSplit>
	{:else if phase === "command"}
		<div class="server-command">
			<div class="server-install-line">
				<pre><code>{INSTALL_LINE}</code></pre>
				<Button variant="secondary" class="server-copy" onclick={copyInstallLine}>{copied ? "Copied" : "Copy"}</Button>
			</div>
			<ol class="server-steps">
				<li>
					<span class="server-step-n">1</span>
					<span>On your mini computer, open a terminal window. On a Mac, that's the Terminal app.</span>
				</li>
				<li>
					<span class="server-step-n">2</span>
					<span>Copy the line here, paste it there and press Return. When it asks, type the password you log in with.</span>
				</li>
				<li>
					<span class="server-step-n">3</span>
					<span>Leave it running. When it finishes, it shows a code. Choose Find my server and enter it.</span>
				</li>
			</ol>
			<aside class="server-none">
				<Icon icon="mynaui:servers" width="20" height="20" class="server-none-icon" />
				<span class="server-none-title">No mini computer yet?</span>
				<span class="server-none-line">Any small computer that stays on works.</span>
				<TextAction inline href={SERVER_GUIDE_URL} onclick={openGuide}>See the ones we recommend</TextAction>
				{#if offerHere}<TextAction inline onclick={startHere}>Start on {thisComputer} instead</TextAction>{/if}
			</aside>
		</div>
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
	{:else if phase === "paired" && !checking}
		{#if knownAt}
			<p>Your server is at {knownAt}.</p>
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
		<div class="server-found">
			<SetupChoices
				label="Servers on your network"
				name="found"
				choices={serverChoices}
				value={pick}
				onchange={(id) => (picked = id)}
			/>
			<p class="server-looking" role="status">
				<Icon icon="mynaui:spinner" width="14" height="14" class="server-spin" />Still looking on your network
			</p>
			<p class="server-instead"><TextAction quiet onclick={() => toAddress()}>Enter an address instead</TextAction></p>
		</div>
	{:else if phase === "address" || phase === "pairing" || checking}
		<!-- Raw fields, not Input: pairing needs their elements for focus, a
		     paste handler, inputmode, maxlength, autocapitalize and spellcheck,
		     and Input exposes none of them. setup.css sizes them for touch.
		     The code is one field under six boxes that draw it. -->
		<form id="setup-pair" class="pair" class:pair-gathered={!!gather} onsubmit={(e) => (e.preventDefault(), pairHere())}>
			<label class="pair-server">
				Server
				<span class="pair-server-row">
					<input
						type="text"
						autocomplete="off"
						autocapitalize="off"
						spellcheck="false"
						placeholder="For example, http://192.168.1.20:8000"
						bind:this={addressEl}
						bind:value={address}
						disabled={phase !== "address"}
						oninput={onAddressInput}
						onpaste={onPaste}
					/>
					{#if foundName}<span class="pair-found">{foundName}</span>{/if}
				</span>
			</label>
			<div class="pair-code">
				<span class="pair-code-label" id="pair-code-label">Code</span>
				<div class="code-boxes" class:code-off={phase !== "address"} bind:this={boxesEl}>
					{#each [0, 1, 2, 3, 4, 5] as i (i)}
						{#if i === 3}<span class="code-gap" aria-hidden="true"></span>{/if}
						<span
							class="code-box"
							data-s={i < digits.length ? "full" : codeFocused && i === Math.min(digits.length, 5) ? "cur" : "empty"}
							aria-hidden="true"
						>
							{#key digits[i]}<span class="code-digit">{digits[i] ?? ""}</span>{/key}
							<span class="code-caret"></span>
							<span class="code-dot" style:--gx="{gather?.[i].x ?? 0}px" style:--gy="{gather?.[i].y ?? 0}px"></span>
						</span>
					{/each}
					<input
						class="code-in"
						type="text"
						inputmode="numeric"
						autocomplete="one-time-code"
						maxlength="7"
						aria-labelledby="pair-code-label"
						bind:this={codeEl}
						bind:value={code}
						disabled={phase !== "address"}
						oninput={onCodeInput}
						onpaste={onPaste}
						onfocus={() => (codeFocused = true)}
						onblur={() => (codeFocused = false)}
					/>
				</div>
			</div>
			<div class="pair-check" role="group" aria-label="Check your server" data-done={checking}>
				<span class="pair-check-line" aria-live="polite">
					{checking
						? "Check that these match the letters beside your code. If they don't, this isn't your server."
						: "Letters to check come up here once the code is complete."}
				</span>
				<span class="pair-check-words">
					{#each (fingerprint ?? "0000 0000 0000").split(" ") as w, i (i)}<span style="--i: {i}">{w}</span>{" "}{/each}
				</span>
			</div>
			{#if !checking}
				<p class="setup-quiet">If you paste the whole line from <code>virtues pair</code>, both fields fill in. A code works once, for a short while.</p>
				{#if !phone}
					<p class="setup-quiet">{fromAnotherDevice}</p>
				{/if}
			{/if}
		</form>
	{/if}

	{#if phase !== "paired" && phase !== "where" && phase !== "command" && phase !== "installing"}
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
		{#if checking && !gather}
			<TextAction quiet onclick={notMyServer}>They don't match</TextAction>
			<Button onclick={theyMatch}>They match</Button>
		{:else if phase === "waiting" && waitingFound}
			<TextAction quiet onclick={haveServer}>Scan a code</TextAction>
			<Button onclick={() => toAddress(waitingFound.origin)}>Connect</Button>
		{:else if phase === "waiting"}
			<TextAction quiet onclick={haveServer}>I have a server</TextAction>
			<Button onclick={sendLink}>{linkCopied ? "Link copied" : "Send the link"}</Button>
		{:else if phase === "where" && paired}
			<Button onclick={() => oncontinue?.()}>Continue</Button>
		{:else if phase === "where" && where === "mini"}
			<Button onclick={toCommand}>Continue</Button>
		{:else if phase === "command"}
			<TextAction quiet onclick={toWhere}>Back</TextAction>
			<Button onclick={haveServer}>Find my server</Button>
		{:else if phase === "where" && where === "here"}
			<Button disabled={!canInstall} onclick={installHere}>Install on {thisComputer}</Button>
		{:else if phase === "installing" && installError}
			<TextAction quiet onclick={toWhere}>{backLabel}</TextAction>
			<Button onclick={installHere}>Try again</Button>
		{:else if phase === "scan"}
			<TextAction quiet onclick={backFromFind}>{backLabel}</TextAction>
		{:else if phase === "looking"}
			<TextAction quiet onclick={backFromFind}>{backLabel}</TextAction>
		{:else if phase === "choose" && nothing}
			<TextAction quiet onclick={backFromFind}>{backLabel}</TextAction>
			<Button onclick={() => toAddress()}>Enter address and code</Button>
		{:else if phase === "choose"}
			<TextAction quiet onclick={backFromFind}>{backLabel}</TextAction>
			<Button onclick={() => pick && toAddress(pick)} disabled={!pick}>Continue</Button>
		{:else if phase === "address" || phase === "pairing"}
			<TextAction quiet onclick={backFromFind} disabled={phase === "pairing"}>{backLabel}</TextAction>
			<TextAction quiet onclick={look} disabled={phase === "pairing"}>Find it on this network</TextAction>
			<!-- The form's own submit button, so Return in either field pairs. -->
			<Button type="submit" form="setup-pair" loading={phase === "pairing"}>Connect</Button>
		{/if}
	{/snippet}
</StepFrame>

<style>
	/* The picture of the picked answer heads its detail. */
	.server-pic {
		display: flex;
		justify-content: center;
		margin-bottom: 20px;
		padding: 8px;
		border-radius: var(--radius-xl);
		background: var(--color-background);
	}
	.server-pic :global(.server-picture) {
		width: min(280px, 100%);
		height: auto;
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
	/* The address and code, and the letters to check under them. */
	.pair {
		display: flex;
		flex-direction: column;
		gap: 28px;
		max-width: 640px;
	}
	.pair > p {
		margin: -12px 0 0;
		font-size: var(--text-small);
		line-height: 20px;
	}
	.pair > p + p {
		margin-top: -24px;
	}
	.pair-server-row {
		display: flex;
		align-items: center;
		gap: 12px;
	}
	.pair-server-row input {
		max-width: 360px;
	}
	.server-found {
		max-width: 640px;
	}
	.server-looking {
		display: flex;
		align-items: center;
		gap: 8px;
		margin: 16px 0 0;
		font-size: var(--text-small);
		color: var(--color-foreground-subtle);
	}
	.server-looking :global(.server-spin) {
		animation: server-turn 1s linear infinite;
	}
	.server-instead {
		margin: 12px 0 0;
	}
	@keyframes server-turn {
		to {
			transform: rotate(360deg);
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.server-looking :global(.server-spin) {
			animation-duration: 3s;
		}
	}
	.pair-found {
		margin-top: 4px;
		font-size: var(--text-small);
		color: var(--color-foreground-subtle);
		white-space: nowrap;
	}
	.pair-code {
		display: flex;
		flex-direction: column;
		gap: 8px;
	}
	.pair-code-label {
		font-size: var(--text-small);
		color: var(--color-foreground-muted);
	}
	/* Six boxes draw the one field laid over them, which takes the typing,
	   the paste and the code a phone offers from a message. */
	.code-boxes {
		position: relative;
		display: flex;
		gap: 8px;
		width: max-content;
	}
	.code-gap {
		width: 8px;
	}
	.code-box {
		position: relative;
		display: flex;
		align-items: center;
		justify-content: center;
		box-sizing: border-box;
		width: 44px;
		height: 52px;
		border-radius: var(--radius-md);
		border: 1px solid var(--color-border-field);
		background: var(--color-surface);
		font-family: var(--font-mono); /* design-ok: the code as virtues pair prints it, read digit by digit */
		font-size: 22px;
		color: var(--color-foreground);
		transition: border-color 150ms var(--ease-premium);
	}
	.code-box[data-s="cur"] {
		border-color: var(--color-border-focus);
	}
	.code-off .code-box {
		color: var(--color-foreground-muted);
	}
	.code-box[data-s="full"] .code-digit {
		animation: code-in 180ms var(--ease-premium) both;
	}
	.code-caret {
		position: absolute;
		left: 50%;
		top: 14px;
		width: 1px;
		height: 24px;
		background: var(--color-foreground);
		opacity: 0;
	}
	.code-box[data-s="cur"] .code-caret {
		animation: code-blink 1.06s steps(1) infinite;
	}
	.code-boxes .code-in {
		position: absolute;
		inset: 0;
		width: 100%;
		max-width: none;
		height: 100%;
		margin: 0;
		padding: 0;
		border: 0;
		opacity: 0;
		cursor: text;
		/* 16px, so iOS does not zoom into the field. */
		font-size: 16px;
	}
	.pair-check {
		display: flex;
		flex-direction: column;
		gap: 6px;
		box-sizing: border-box;
		padding: 20px 24px;
		border-radius: var(--radius-xl);
		border: 1px solid var(--color-border);
		background: var(--desk);
	}
	.pair-check-line {
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.pair-check-words {
		font-family: var(--font-mono); /* design-ok: letters compared one by one with what the server printed */
		font-size: 28px;
		line-height: 36px;
		letter-spacing: 0.08em;
		color: var(--color-foreground);
	}
	.pair-check-words > span {
		display: inline-block;
		opacity: 0;
	}
	.pair-check[data-done="true"] .pair-check-words > span {
		animation: code-in 320ms var(--ease-premium) calc(var(--i) * 70ms) both;
	}
	@keyframes code-in {
		from {
			opacity: 0;
			transform: translateY(4px);
		}
		to {
			opacity: 1;
			transform: translateY(0);
		}
	}
	@keyframes code-blink {
		0% {
			opacity: 1;
		}
		50% {
			opacity: 0;
		}
	}
	/* "They match": the rest of the form fades, the boxes and digits go,
	   and a dot from each box springs to its place in the ∴. */
	.code-dot {
		position: absolute;
		left: 50%;
		top: 50%;
		width: 7.33px; /* design-ok: the ∴'s dot at 40px, 2.2 of its 24 units */
		height: 7.33px; /* design-ok: as above */
		margin: -3.67px 0 0 -3.67px; /* design-ok: centered */
		border-radius: var(--radius-full);
		background: var(--color-foreground);
		opacity: 0;
		transform: scale(0.4);
		pointer-events: none;
	}
	.pair-gathered .code-dot {
		opacity: 1;
		transform: translate(var(--gx), var(--gy));
		transition:
			transform 560ms var(--ease-glass) 60ms,
			opacity 120ms var(--ease-premium);
	}
	.pair-gathered .code-box {
		border-color: transparent;
		background: transparent;
		transition:
			border-color 240ms var(--ease-premium),
			background-color 240ms var(--ease-premium);
	}
	/* An animation, since the digit's own arrival animation holds its opacity. */
	.pair-gathered .code-box .code-digit {
		animation: code-out 220ms var(--ease-premium) both;
	}
	@keyframes code-out {
		to {
			opacity: 0;
			transform: scale(0.3);
		}
	}
	.pair-gathered .pair-server,
	.pair-gathered .pair-code-label,
	.pair-gathered .pair-check {
		opacity: 0;
		transition: opacity 240ms var(--ease-premium);
	}
	@container (max-width: 480px) {
		.code-box {
			width: 40px;
			height: 48px;
		}
		.pair-check-words {
			font-size: 22px;
			line-height: 30px;
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.code-box[data-s="full"] .code-digit,
		.pair-check[data-done="true"] .pair-check-words > span {
			animation: none;
			opacity: 1;
		}
		.code-box[data-s="cur"] .code-caret {
			animation: none;
			opacity: 1;
		}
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
	/* The install command is quiet, so the page's main button is the one
	   filled thing on it. The line and its three steps take the left, and
	   "No mini computer yet?" stands beside them. */
	.server-command {
		display: grid;
		grid-template-columns: minmax(0, 600px) 220px;
		grid-template-areas:
			"line none"
			"steps none";
		column-gap: 40px;
		align-items: start;
		max-width: none;
	}
	.server-command > .server-install-line {
		grid-area: line;
		margin-bottom: 24px;
	}
	.server-steps {
		grid-area: steps;
		margin: 0;
		padding: 0;
		list-style: none;
		border-top: 1px solid var(--color-border-subtle);
	}
	.server-steps li {
		display: flex;
		gap: 16px;
		margin: 0;
		padding: 12px 0;
		border-bottom: 1px solid var(--color-border-subtle);
		line-height: 24px;
	}
	.server-step-n {
		flex: none;
		width: 16px;
		color: var(--color-foreground-subtle);
		font-variant-numeric: tabular-nums;
	}
	.server-none {
		grid-area: none;
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: 8px;
		padding-top: 4px;
	}
	.server-none :global(.server-none-icon) {
		color: var(--color-foreground-muted);
	}
	.server-none-title {
		margin-top: 4px;
		font-family: var(--font-serif);
		font-size: 20px;
		line-height: 24px;
	}
	.server-none-line {
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	/* A phone with no server: what to do on the computer, and the search
	   that runs meanwhile. */
	.server-waiting {
		max-width: 600px;
	}
	.server-waiting-status {
		display: flex;
		align-items: center;
		gap: 8px;
		margin: 24px 0 0;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.server-waiting-status :global(.server-waiting-found) {
		color: var(--color-success);
	}
	.server-waiting-dot {
		flex: none;
		width: 8px;
		height: 8px;
		margin: 0 4px;
		border-radius: var(--radius-full);
		background: var(--color-foreground-subtle);
		animation: server-waiting-pulse 1600ms var(--ease-in-out-quad) infinite;
	}
	@keyframes server-waiting-pulse {
		50% {
			opacity: 0.3;
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.server-waiting-dot {
			animation: none;
		}
	}
	@media (max-width: 1100px) {
		.server-command {
			grid-template-columns: minmax(0, 600px);
			grid-template-areas:
				"line"
				"steps"
				"none";
		}
		.server-none {
			margin-top: 32px;
		}
	}
	.server-install-line {
		padding: 12px 12px 12px 16px;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-xl);
		background: var(--color-background);
		color: var(--color-foreground);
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
	.server-install-line :global(.v-btn.server-copy) {
		flex: none;
	}
	.server-why {
		color: var(--color-foreground-muted);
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
		.server-install-spin,
		.server-install-part[data-state="current"]::after {
			animation: none;
		}
	}
</style>
