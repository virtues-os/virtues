/**
 * Setup: the one flow, the order of its steps, and where each one stands.
 *
 * Setup runs full screen at `/onboarding`: Welcome, Server (finding and
 * pairing it), Look (how the app looks), Your AI, this Mac, your phone,
 * Your accounts (any other account), Your AI chats (history from other AI
 * assistants), Meet the assistant (its name, and yours and home), then Meet
 * yourself, which reads your last week. On a phone, in its app or its
 * browser, the phone comes before the Mac, because it is the device in hand
 * (`PHONE_IN_HAND`). Server, Your AI and Meet the assistant are required;
 * the rest can be skipped. Server through Meet the assistant are listed in
 * the sidebar beside each step (SetupSide.svelte, `SIDE_STEPS`). A new
 * server opens on Welcome; one further along resumes at its step.
 *
 * Most of a step's status is read off the server: its getting-started
 * steps, the profile, the paired devices and the streams arriving. A step
 * that is true elsewhere (a phone paired from Settings) is already done, and
 * reopening Setup lands on the first step still to do. This device also
 * remembers what no row can say, one record per pairing (`memory.ts`): which
 * steps it moved past (`passed`), which of those it left by Continue
 * (`continued`), whether it joined a Setup under way on another device
 * (`joined`), whether Settings asked for the walk again (`replaying`), and
 * which chat exports it asked for. Welcome's answer waits in localStorage
 * until a server takes it.
 *
 * The server's getting-started steps (`STEP_IDS` in
 * virtues-core/src/api/getting_started.rs) carry three of these: Meet the
 * assistant is `introductions`, Your AI is `connect_ai`, and moving past
 * Your accounts
 * acknowledges `connect_world`, which the server counts done once something
 * is also sending.
 *
 * Server is the first half, before this device has a server
 * (`prepair.svelte.ts`). It runs here from the app's own copy; anywhere
 * Setup is reached through a server it is done by design, since nothing gets
 * there without a paired device on a connected server. Opened from the list
 * on a paired device, it shows where Virtues runs and goes on with Continue.
 */
import {
	ApiError,
	updateProfile,
	getChatHistory,
	getProfile,
	getAssistantProfile,
	getStreamHealth,
	listDevices,
	type ChatHistory,
	type Profile,
	type StreamHealth,
	type GettingStartedStepId,
} from '$lib/api/client';
import { DEFAULT_ASSISTANT_NAME } from '$lib/settings';
import type { Device, DevicesResponse } from '$lib/devices/shared';
import { gettingStarted } from '$lib/stores/gettingStarted.svelte';
import { isIOS, isIPad, isMacOS, isPhoneBrowser } from '$lib/utils/platform';
import { prePair } from './prepair.svelte';
import { isStartWith, type StartWith } from '$lib/settings/startWith';
import { adoptUnpaired, dropLegacyMemory, forgetSetupMemory, readMemory, writeMemory, type SetupMemory } from './memory';

export type SetupStepId =
	| 'welcome'
	| 'server'
	| 'names'
	| 'look'
	| 'ai'
	| 'mac'
	| 'phone'
	| 'chats'
	| 'more'
	| 'meet';

export type StepStatus = 'done' | 'open' | 'skipped';

export interface SetupStep {
	id: SetupStepId;
	/** The step's name in the progress list. */
	label: string;
	status: StepStatus;
	/** Forward is strict, backward is free: a step past the first one still
	 *  open cannot be entered, because every step after it assumes it. */
	reachable: boolean;
}

/** A phone, in its app or its browser, is the device in hand. */
const PHONE_IN_HAND = isIOS || isPhoneBrowser;

/** This device's own step: the one a device that has just paired opens. */
export const OWN_STEP: SetupStepId = PHONE_IN_HAND ? 'phone' : 'mac';

/**
 * The steps, in order. Look comes straight after the server. AI comes next:
 * the Mac, the phone, the accounts and the chats all send data that the
 * server's AI reads as it arrives, so it is connected before any of them.
 * Everything that brings in your life comes before Meet yourself, so the
 * week it reads has all of it in. The chat exports arrive by email,
 * sometimes days later, so nothing waits on them. Meeting the assistant
 * closes the steps: by then the server has your accounts and your chats,
 * and it is the assistant who reads your week next. A new server's
 * assistant already has a name, so the steps before it can use it. Meet
 * yourself follows and starts the server's setup pass (StepMeet).
 */
export function orderFor(phoneInHand: boolean): SetupStepId[] {
	const devices: SetupStepId[] = phoneInHand ? ['phone', 'mac'] : ['mac', 'phone'];
	return ['welcome', 'server', 'look', 'ai', ...devices, 'more', 'chats', 'names', 'meet'];
}

export const ORDER: SetupStepId[] = orderFor(PHONE_IN_HAND);

/** Each step's name. Meet the assistant takes the assistant's name
 *  (`steps`). */
const LABELS: Record<Exclude<SetupStepId, 'names'>, string> = {
	welcome: 'Welcome',
	server: 'Server',
	look: 'Look',
	ai: 'Your AI',
	// iOS first: an iPad reports a Mac platform.
	mac: isMacOS && !isIOS ? 'This Mac' : 'Your Mac',
	phone: isIPad ? 'This iPad' : isIOS ? 'This iPhone' : 'Your phone',
	chats: 'Your AI chats',
	more: 'Your accounts',
	meet: 'Meet yourself',
};

/** The steps the sidebar lists, in its groups: what Setup needs, then what
 *  brings in your life, then meeting the assistant on its own, with no
 *  heading. Welcome and Meet yourself fill the window instead. */
export const SIDE_GROUPS: { label: string; ids: SetupStepId[] }[] = [
	{ label: 'Set up', ids: ['server', 'look', 'ai'] },
	{ label: 'Bring in your life', ids: ORDER.filter((id) => id === 'mac' || id === 'phone' || id === 'more' || id === 'chats') },
	{ label: '', ids: ['names'] },
];
export const SIDE_STEPS: SetupStepId[] = SIDE_GROUPS.flatMap((g) => g.ids);

/** In a dev build every step can be opened from the progress list, so each
 *  page can be checked without walking the steps before it. A release build
 *  keeps the rule that a step opens only once every step before it is
 *  settled, and so do the tests (vitest runs as a dev build in mode
 *  'test'). */
const OPEN_EVERY_STEP = import.meta.env.DEV && import.meta.env.MODE !== 'test';

/** The steps before a device's own step that only the device running Setup
 *  settles. Welcome and Look are done for a device that joins that Setup,
 *  and the devices come straight after Your AI. A joining device waits on
 *  these, then sets up its own step (`ownStepReady`). */
const BEFORE_OWN: SetupStepId[] = ['server', 'ai'];

export function isSetupStep(s: string | null | undefined): s is SetupStepId {
	return !!s && (ORDER as string[]).includes(s);
}

/** Step ids that were renamed, by their old id. A bookmark or an address a
 *  shell built before the rename still lands on the step (the route's
 *  +page.ts redirects it). */
const RENAMED = new Map<string, SetupStepId>([['subscription', 'ai']]);

/** The step an old id now names, or null when `s` was never renamed. */
export function renamedStep(s: string | null | undefined): SetupStepId | null {
	return (s && RENAMED.get(s)) || null;
}

/** A stream counts as arriving once anything has landed this week. */
export function arriving(streams: StreamHealth[], name: string): boolean {
	const s = streams.find((x) => x.name === name);
	return !!s && (s.status === 'live' || s.status === 'stalled' || s.count_7d > 0);
}

/** The Health streams whose arrival shows Health is on. */
export const HEALTH_STREAMS = ['health_steps', 'health_heart_rate', 'health_sleep'];

/** One kind of data a device sends: the streams that carry it, its short
 *  name (a row or a slip's label), and the words for it in a sentence. */
export interface Sent {
	streams: string[];
	name: string;
	words: string;
}

/** What each device sends. */
export const SENDS: Record<'mac' | 'phone', Sent[]> = {
	mac: [
		{ streams: ['communication_message'], name: 'Messages', words: 'your messages' },
		{ streams: ['activity_web_browsing'], name: 'Browser history', words: 'the sites you visit' },
		{ streams: ['activity_app_session'], name: 'Apps', words: 'the apps you use' },
	],
	phone: [
		{ streams: ['location_point'], name: 'Location', words: 'where you go' },
		{ streams: HEALTH_STREAMS, name: 'Health', words: 'your Health data' },
		{ streams: ['communication_transcription'], name: 'Microphone', words: 'your recordings' },
		{ streams: ['content_photo'], name: 'Photos', words: 'your photos' },
	],
};

/**
 * The paired device that collects for a source, from the server's device
 * list. For the computer it is the collector's record, the one that carries
 * `installed_by` or reported permissions: the desktop app's own pairing also
 * names `mac` and collects nothing.
 */
function collectorFor(devices: Device[], source: 'mac' | 'ios'): Device | null {
	return (
		devices.find((d) =>
			source === 'ios'
				? d.kind === 'mobile_app'
				: d.source_id === 'mac' && (d.installed_by !== null || d.permissions !== null),
		) ?? null
	);
}

/** Welcome's answer while no server has it yet: picked before this device
 *  paired (on the Mac and the iPhone, Welcome comes first), or a save still
 *  on its way. Removed once a server takes it, so the server's copy, which
 *  Settings changes, is the answer from then on. */
const START_WITH_KEY = 'virtues-setup-start-with';
/** Set while the waiting answer was picked before this device paired. Such
 *  a pick was made without knowing whose server this is, so it waits until
 *  Setup knows whether this device is running the owner's Setup or joining
 *  one (`arrive`). */
const START_WITH_BLIND_KEY = 'virtues-setup-start-with-blind';
function readPendingStartWith(): StartWith | null {
	try {
		const v = localStorage.getItem(START_WITH_KEY);
		return isStartWith(v) ? v : null;
	} catch {
		return null;
	}
}
function readPendingBlind(): boolean {
	try {
		return localStorage.getItem(START_WITH_BLIND_KEY) === '1';
	} catch {
		return false;
	}
}
function writePendingStartWith(v: StartWith | null, blind = false): void {
	try {
		if (v) localStorage.setItem(START_WITH_KEY, v);
		else localStorage.removeItem(START_WITH_KEY);
		if (v && blind) localStorage.setItem(START_WITH_BLIND_KEY, '1');
		else localStorage.removeItem(START_WITH_BLIND_KEY);
	} catch {
		/* the pick lasts until this page closes */
	}
}
/** Arrow keys walk a radio group one answer at a time, and each step is a
 *  change. The server gets the answer they stop on. */
const START_WITH_SETTLE_MS = 600;

/** The answer a server older than the Welcome question takes for each new
 *  one with the same meaning: the reverse of migration 0107, which turned
 *  `patterns` into `numbers` and kept `days` and `ownership`. `insights` and
 *  `threads` have no older answer. */
const LEGACY_START_WITH: Partial<Record<StartWith, string>> = {
	days: 'days',
	numbers: 'patterns',
	ownership: 'ownership',
};

class SetupStore {
	profile = $state<Profile | null>(null);
	assistantName = $state(DEFAULT_ASSISTANT_NAME);
	streams = $state<StreamHealth[]>([]);
	devices = $state<Device[]>([]);
	loaded = $state(false);
	/** What has arrived from other AI chat sites, by site and month. */
	chats = $state<ChatHistory[]>([]);
	/** The id the server gave this device when it paired, once a device
	 *  list has said which one is current. Null before pairing, and on a
	 *  page the server lists no device for (the console). */
	private deviceId: string | null = null;
	/** The steps this device moved past. Losing them only shows those steps
	 *  again. */
	passedSteps = $state<SetupStepId[]>([]);
	/** Of those, the ones left by Continue rather than by Skip: a device set
	 *  up here, whose data may take a minute to arrive, is not "Not now". */
	continuedSteps = $state<SetupStepId[]>([]);
	/** This device paired to a server whose Setup was already under way on
	 *  another device (`arrive`). Its own step is its whole Setup. */
	joined = $state(false);
	/** Settings' "Run the introduction again": the walk shows every step,
	 *  done or not, and closes the server's Setup at the end. */
	replaying = $state(false);
	/** When an export was asked for, by chat site (StepChats). */
	exportsAsked = $state<Record<string, string>>({});
	/** Your own key was saved on this page. The server's read can lag behind
	    the save, and this keeps the step done meanwhile. */
	aiSavedHere = $state(false);
	private pendingStartWith = $state<StartWith | null>(typeof window === 'undefined' ? null : readPendingStartWith());
	/** The waiting answer was picked before this device paired, and Setup
	 *  doesn't know yet whether this device runs the owner's Setup. */
	private pendingBlind = typeof window === 'undefined' ? false : readPendingBlind();
	/** This joining device finished its own step (`finishJoined`). */
	private joinedDoneHere = false;
	private startWithTimer: ReturnType<typeof setTimeout> | null = null;
	private startWithSaving: Promise<void> | null = null;
	/** This server refused the pending answer (one older than the Welcome
	 *  question). It is kept for this device's own Meet yourself, and not
	 *  sent again until it changes. */
	private startWithRefused = false;
	private inflight: Promise<void> | null = null;

	constructor() {
		if (typeof window === 'undefined') return;
		dropLegacyMemory();
		this.load(readMemory(null));
	}

	private load(m: SetupMemory): void {
		this.passedSteps = m.passed.filter(isSetupStep);
		this.continuedSteps = m.continued.filter(isSetupStep);
		this.joined = m.joined;
		this.joinedDoneHere = m.joinedDone;
		this.replaying = m.replay;
		this.exportsAsked = m.exportsAsked;
	}

	private save(): void {
		writeMemory(this.deviceId, {
			passed: this.passedSteps,
			continued: this.continuedSteps,
			joined: this.joined,
			joinedDone: this.joinedDoneHere,
			replay: this.replaying,
			exportsAsked: this.exportsAsked,
		});
	}

	/** The device list named this device: from now on Setup reads and
	 *  writes this pairing's record. */
	private useDevice(id: string): void {
		if (id === this.deviceId) return;
		this.deviceId = id;
		this.load(adoptUnpaired(id));
	}

	/** This device moved past `id`, by Continue (`continued`) or by Skip. */
	pass(id: SetupStepId, how: 'skipped' | 'continued' = 'skipped'): void {
		if (!this.passedSteps.includes(id)) this.passedSteps = [...this.passedSteps, id];
		if (how === 'continued' && !this.continuedSteps.includes(id)) this.continuedSteps = [...this.continuedSteps, id];
		this.save();
	}

	/**
	 * This device has just paired, and Setup has read the server. `joined`
	 * is true when another device was already set up or setting up
	 * (`joinsSetup`): this device then sets up only its own step, and a
	 * Welcome answer it picked before pairing is dropped, so it never
	 * replaces the owner's. Otherwise that answer goes to the server now.
	 */
	arrive(joined: boolean): void {
		this.joined = joined;
		this.save();
		if (this.pendingBlind) {
			if (joined) this.pendingStartWith = null;
			this.pendingBlind = false;
			writePendingStartWith(this.pendingStartWith);
		}
		void this.savePendingStartWith();
	}

	/** Set this device up as the owner's after all ("Set up on this device
	 *  instead" while another device holds Setup). */
	leaveJoined(): void {
		this.joined = false;
		this.save();
	}

	/** A joining device finished its own step. The server's Setup stays open
	 *  for the device running it; the app's gate lets this one in. */
	finishJoined(): void {
		this.joinedDoneHere = true;
		this.save();
	}

	/** Walk every step again (Settings, "Run the introduction again"). */
	startReplay(): void {
		this.replaying = true;
		this.save();
	}

	endReplay(): void {
		if (!this.replaying) return;
		this.replaying = false;
		this.save();
	}

	/** This device asked `site` for an export, at `at`. */
	askedExport(site: string, at: string): void {
		this.exportsAsked = { ...this.exportsAsked, [site]: at };
		this.save();
	}

	/** Forget what this device remembers about Setup, for every pairing:
	 *  Start over, or forgetting the server. */
	forget(): void {
		forgetSetupMemory();
		this.deviceId = null;
		this.load(readMemory(null));
		this.pendingStartWith = null;
		this.pendingBlind = false;
	}

	/** This device left `id` by Continue. */
	continued(id: SetupStepId): boolean {
		return this.continuedSteps.includes(id);
	}

	passed(id: SetupStepId): boolean {
		return this.passedSteps.includes(id);
	}

	/** Welcome's answer (`start_with`): one picked here that no server has
	 *  yet, else the server's. */
	get startWith(): StartWith | null {
		return this.pendingStartWith ?? this.profile?.start_with ?? null;
	}

	/** Welcome's answer. It waits on this device until a server takes it: a
	 *  moment after the last change, or, before pairing, at the first
	 *  `refresh` once this device has a server. */
	setStartWith(v: StartWith): void {
		this.pendingStartWith = v;
		this.pendingBlind = prePair.active;
		this.startWithRefused = false;
		writePendingStartWith(v, this.pendingBlind);
		if (this.startWithTimer) clearTimeout(this.startWithTimer);
		this.startWithTimer = setTimeout(() => {
			this.startWithTimer = null;
			void this.savePendingStartWith();
		}, START_WITH_SETTLE_MS);
	}

	/** Send the waiting answer to the server, if there is one. Saves run one
	 *  at a time, so the server ends on the last answer picked. A save that
	 *  fails to arrive keeps the answer waiting for the next `refresh`.
	 *
	 *  A server older than the Welcome question refuses its new answers with
	 *  a 400. It gets the old answer with the same meaning, when there is one
	 *  (`LEGACY_START_WITH`). An answer it can't take at all is not stored for
	 *  later: sent after the server updates, it would replace whatever the
	 *  person chose in Settings by then.
	 *
	 *  An answer picked before pairing waits for `arrive`, which says whether
	 *  this device is running the owner's Setup. */
	savePendingStartWith(): Promise<void> {
		if (prePair.active || !this.pendingStartWith || this.startWithRefused) return Promise.resolve();
		if (this.pendingBlind) return Promise.resolve();
		if (this.startWithSaving) return this.startWithSaving.then(() => this.savePendingStartWith());
		const v = this.pendingStartWith;
		const settled = () => {
			if (this.pendingStartWith === v) {
				this.pendingStartWith = null;
				this.pendingBlind = false;
				writePendingStartWith(null);
			}
		};
		this.startWithSaving = (async () => {
			try {
				await updateProfile({ start_with: v });
				if (this.profile) this.profile = { ...this.profile, start_with: v };
				settled();
			} catch (e) {
				const refused = e instanceof ApiError && e.status >= 400 && e.status < 500;
				const legacy = LEGACY_START_WITH[v];
				if (refused && legacy) {
					try {
						await updateProfile({ start_with: legacy } as Parameters<typeof updateProfile>[0]);
						settled();
						return;
					} catch (again) {
						console.warn('[setup] the server did not take the older answer either', again);
					}
				}
				// Kept on this page for this device's own Meet yourself, and no
				// longer stored, so a later launch sends nothing.
				if (refused) {
					this.startWithRefused = true;
					writePendingStartWith(null);
				}
				console.warn('[setup] the server did not take the answer to What brings you here', e);
			} finally {
				this.startWithSaving = null;
			}
		})();
		// Picked again while that save was on its way: send the newer one.
		return this.startWithSaving.then(() =>
			this.pendingStartWith && this.pendingStartWith !== v ? this.savePendingStartWith() : undefined,
		);
	}

	refresh(): Promise<void> {
		// No server yet: there is nothing to read, and every step after the
		// first half is simply still to do.
		if (prePair.active) {
			this.loaded = true;
			return Promise.resolve();
		}
		if (this.inflight) return this.inflight;
		this.inflight = (async () => {
			// Each read stands alone: a failed stream read must not hide the
			// profile, and none of them may hold the flow shut.
			const [profile, assistant, streams, devices, chats] = await Promise.allSettled([
				getProfile(),
				getAssistantProfile<{ assistant_name?: string | null }>(),
				getStreamHealth(),
				listDevices<DevicesResponse>(),
				getChatHistory(),
				gettingStarted.refresh(),
			]);
			if (profile.status === 'fulfilled') this.profile = profile.value;
			if (assistant.status === 'fulfilled') this.assistantName = assistant.value.assistant_name || DEFAULT_ASSISTANT_NAME;
			if (streams.status === 'fulfilled') this.streams = streams.value;
			if (devices.status === 'fulfilled') {
				this.devices = devices.value.devices ?? [];
				const me = this.devices.find((d) => d.is_current);
				if (me) this.useDevice(me.id);
			}
			// An answer that a save failed to deliver goes again now.
			void this.savePendingStartWith();
			// A server older than the route rejects this read; the step then
			// shows nothing as arrived, which is all it can know.
			if (chats.status === 'fulfilled') this.chats = chats.value;
			this.loaded = true;
			this.inflight = null;
		})();
		return this.inflight;
	}

	/** Whether any of these streams is arriving. */
	receiving(...names: string[]): boolean {
		return names.some((name) => arriving(this.streams, name));
	}

	/** What a device has started sending, as one sentence, or null. It names
	 *  what is arriving and never how much: setup shows no counts. `stopped`
	 *  is for a device known to have stopped sending: the sentence then says
	 *  what the server has received. */
	arrived(device: 'mac' | 'phone', stopped = false): string | null {
		const said = SENDS[device].filter((k) => this.receiving(...k.streams)).map((k) => k.words);
		if (!said.length) return null;
		const list = said.length === 1 ? said[0] : `${said.slice(0, -1).join(', ')} and ${said[said.length - 1]}`;
		return `Your server ${stopped ? 'has received' : 'is receiving'} ${list}.`;
	}

	/** The computer's collector and the phone, once paired. */
	get mac(): Device | null {
		return collectorFor(this.devices, 'mac');
	}
	get iphone(): Device | null {
		return collectorFor(this.devices, 'ios');
	}

	/** A getting-started step's status, as Setup reads it. */
	private serverStep(key: GettingStartedStepId, optional: boolean): StepStatus {
		const own = gettingStarted.step(key)?.status;
		// A required step can't be set aside. The server still keeps skips a
		// retired command once wrote against `connect_ai`, and taking one at
		// its word walked people past a step Setup never offers to skip.
		if (own === 'skipped' && !optional) return 'open';
		if (own) return own;
		// An older server with no getting-started state at all is treated as
		// set up, the way the store treats it: never strand someone on it.
		return gettingStarted.unsupported ? 'done' : 'open';
	}

	status(id: SetupStepId): StepStatus {
		switch (id) {
			// Done once passed, or once the server is past fresh. It is first
			// in the list, so it is always reachable to read again.
			// A device joining a Setup under way has nothing to answer here.
			case 'welcome':
				return this.passed('welcome') || this.joining || !this.fresh ? 'done' : 'open';
			// The first half: settled here, on this device, before any server.
			case 'server':
				return prePair.active ? 'open' : 'done';
			case 'names':
				return this.serverStep('introductions', false);
			// How the app looks is kept on this device and in the profile, and
			// has nothing to finish: done once this device moved past it. A
			// device joining a Setup under way skips it, and so does one whose
			// devices are already in, since that Setup got past this point
			// before the step existed.
			case 'look':
				return this.passed('look') || this.joining || this.status('mac') !== 'open' || this.status('phone') !== 'open'
					? 'done'
					: 'open';
			case 'ai':
				return this.aiSavedHere ? 'done' : this.serverStep('connect_ai', false);
			// A device is done once what it sends is arriving, or once it was
			// set up here and left by Continue, before its first rows land.
			case 'mac':
			case 'phone':
				return this.arrived(id) || this.continued(id) ? 'done' : this.passed(id) ? 'skipped' : 'open';
			// Done once any chats have arrived, from Setup or from Sources, or
			// once this device left it by Continue: Continue shows only once
			// something is in or an export was asked for. Set aside once this
			// device skipped it, or once Meet the assistant after it is done:
			// then Setup got past this point on another device, or before the
			// step came before it.
			case 'chats':
				if (this.chats.length || this.continued('chats')) return 'done';
				return this.passed('chats') || this.status('names') === 'done' ? 'skipped' : 'open';
			// Done once someone moved past it on any device, which is what
			// acknowledging `connect_world` records.
			case 'more':
				if (gettingStarted.step('connect_world')?.acknowledged || gettingStarted.unsupported) return 'done';
				return this.passed('more') ? 'skipped' : 'open';
			// The close: done once this device went on from it into the app.
			// It has no way to be set aside, and since Your AI and Meet the
			// assistant before it are required, it opens only once both are
			// done.
			case 'meet':
				return this.passed('meet') ? 'done' : 'open';
		}
	}

	/** The steps in order. A step is reachable while every one before it is
	 *  settled, or always in a dev build (`OPEN_EVERY_STEP`). */
	get steps(): SetupStep[] {
		let open = true;
		return ORDER.map((id) => {
			const status = this.status(id);
			const reachable = open || OPEN_EVERY_STEP;
			if (status === 'open') open = false;
			const label = id === 'names' ? `Meet ${this.assistantName}` : LABELS[id];
			return { id, label, status, reachable };
		});
	}

	/** Where setup picks up: the first step still open, else the first set
	 *  aside, else nothing: setup is finished. */
	get resumeAt(): SetupStepId | null {
		const steps = this.steps;
		return (
			steps.find((s) => s.status === 'open')?.id ?? steps.find((s) => s.status === 'skipped')?.id ?? null
		);
	}

	/** Nothing the person does in Setup has happened yet, so it opens on
	 *  Welcome. Anyone further along resumes at their step. The server says
	 *  so: no device is sending, no account is connected, and the
	 *  assistant hasn't been met.
	 *
	 *  Your AI is not part of this. It can be settled before anyone reaches
	 *  Setup (signing in before pairing links the server, and a dev server
	 *  marks it done), and keying on it sent those people past Welcome. */
	get fresh(): boolean {
		return (['mac', 'phone', 'more', 'names'] as const).every((id) => this.status(id) === 'open');
	}

	/** The steps before a device's own step are behind the device running
	 *  Setup. A device that pairs to a server in this state only needs its
	 *  own step. */
	get ownStepReady(): boolean {
		return BEFORE_OWN.every((id) => this.status(id) !== 'open');
	}

	/** This device joined a Setup under way elsewhere and is not walking it
	 *  again from Settings: its own step is the whole of its Setup. */
	get joining(): boolean {
		return this.joined && !this.replaying;
	}
}

/**
 * Whether a device that has just paired joins a Setup under way on another
 * device: another app of yours (a phone, a computer) is already paired to
 * the server, and that device is the one walking Setup, or walked it. A
 * server's first app runs Setup itself, and so does the first device after
 * Start over, which unpairs them all, even though Your AI and Meet the
 * assistant stay done.
 */
export function joinsSetup(devices: Pick<Device, 'is_current' | 'kind'>[]): boolean {
	return devices.some((d) => !d.is_current && (d.kind === 'mobile_app' || d.kind === 'desktop_app'));
}

export const setup = new SetupStore();
