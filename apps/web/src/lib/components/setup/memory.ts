/**
 * What this device remembers about Setup that no server row can say, kept in
 * localStorage with one record per pairing.
 *
 * A record is keyed by the id the server gave this device when it paired
 * (`is_current` in the device list, `device_id` in `/auth/session`). Every
 * new pairing gets a new id: pairing another server, pairing the same one
 * again, or pairing after Settings › Devices › Start over, which revokes
 * every device. So a new pairing starts with nothing remembered, and a step
 * left by Continue for an old pairing never reads as done for a new one.
 *
 * Before this device has a server there is no id yet, and what Setup's first
 * half remembers (Welcome passed) goes in the unpaired record. The first
 * pairing takes it over (`adoptUnpaired`).
 *
 * The module has no runtime imports, so the app's gate and the pairing code
 * can read it without loading Setup.
 */

/** Every key Setup keeps in localStorage starts with this. */
const PREFIX = 'virtues-setup';
const RECORD = `${PREFIX}:`;
const UNPAIRED = `${RECORD}unpaired`;
/** Keys from before records were kept per pairing. They are dropped, not
 *  read: they could belong to any pairing this device ever had. */
const LEGACY = ['virtues-setup-passed', 'virtues-setup-continued', 'virtues-setup-export-asked'];

export interface SetupMemory {
	/** The steps this device moved past. */
	passed: string[];
	/** Of those, the ones it left by Continue rather than by Skip. */
	continued: string[];
	/** This device paired to a server whose Setup was already under way on
	 *  another device. Its own step is its whole Setup. */
	joined: boolean;
	/** This joining device finished its own step. The app's gate lets it in
	 *  while the Setup it joined stays open on the other device. */
	joinedDone: boolean;
	/** Settings' "Run the introduction again" is walking every step here. */
	replay: boolean;
	/** When an export was asked for, by chat site. */
	exportsAsked: Record<string, string>;
}

function empty(): SetupMemory {
	return { passed: [], continued: [], joined: false, joinedDone: false, replay: false, exportsAsked: {} };
}

function keyFor(deviceId: string | null | undefined): string {
	return deviceId ? `${RECORD}${deviceId}` : UNPAIRED;
}

const strings = (v: unknown): string[] => (Array.isArray(v) ? v.filter((x): x is string => typeof x === 'string') : []);

function parse(raw: string | null): SetupMemory {
	if (!raw) return empty();
	try {
		const v = JSON.parse(raw) as Partial<SetupMemory> | null;
		if (!v || typeof v !== 'object') return empty();
		const asked = v.exportsAsked && typeof v.exportsAsked === 'object' ? v.exportsAsked : {};
		return {
			passed: strings(v.passed),
			continued: strings(v.continued),
			joined: v.joined === true,
			joinedDone: v.joinedDone === true,
			replay: v.replay === true,
			exportsAsked: Object.fromEntries(Object.entries(asked).filter(([, at]) => typeof at === 'string')),
		};
	} catch {
		return empty();
	}
}

/** The record for this pairing, or the unpaired one when `deviceId` is null. */
export function readMemory(deviceId: string | null | undefined): SetupMemory {
	try {
		return parse(localStorage.getItem(keyFor(deviceId)));
	} catch {
		return empty();
	}
}

export function writeMemory(deviceId: string | null | undefined, m: SetupMemory): void {
	try {
		localStorage.setItem(keyFor(deviceId), JSON.stringify(m));
	} catch {
		/* the steps show again on the next visit; nothing else is lost */
	}
}

/** This device now knows its pairing: what it remembered before it had one
 *  joins that pairing's record, and the unpaired record goes. */
export function adoptUnpaired(deviceId: string): SetupMemory {
	const mine = readMemory(deviceId);
	const before = readMemory(null);
	const union = (a: string[], b: string[]) => [...a, ...b.filter((x) => !a.includes(x))];
	const m: SetupMemory = {
		passed: union(mine.passed, before.passed),
		continued: union(mine.continued, before.continued),
		joined: mine.joined || before.joined,
		joinedDone: mine.joinedDone || before.joinedDone,
		replay: mine.replay || before.replay,
		exportsAsked: { ...before.exportsAsked, ...mine.exportsAsked },
	};
	writeMemory(deviceId, m);
	try {
		localStorage.removeItem(UNPAIRED);
	} catch {
		/* read again and merged again next time */
	}
	return m;
}

/** Whether the app's gate lets this device in while the server's Setup is
 *  still open: it joined that Setup and finished its own step. */
export function joinedDone(deviceId: string | null | undefined): boolean {
	return !!deviceId && readMemory(deviceId).joinedDone;
}

/** Drop the keys from before records were kept per pairing. */
export function dropLegacyMemory(): void {
	try {
		for (const k of LEGACY) localStorage.removeItem(k);
	} catch {
		/* nothing to drop */
	}
}

/**
 * Forget everything this device remembers about Setup, for every pairing:
 * after Start over, or when this device forgets its server. Welcome's answer
 * still waiting for a server goes too, so it is never sent to the next one.
 */
export function forgetSetupMemory(): void {
	try {
		const keys: string[] = [];
		for (let i = 0; i < localStorage.length; i++) {
			const k = localStorage.key(i);
			if (k?.startsWith(PREFIX)) keys.push(k);
		}
		for (const k of keys) localStorage.removeItem(k);
	} catch {
		/* each pairing's record is its own, so a new pairing starts clean anyway */
	}
}
