/**
 * Pairing a phone or a computer from a device that is already paired.
 *
 * The server mints a pair code (`/api/pair/mint`), this page waits for the
 * new device to redeem it (`/api/pair/status/:id`), and anything nobody
 * redeemed is undone (`/api/pair/deny/:id`). Setup's phone and Mac steps and
 * the Sources "Add" sheet (DevicePairModal) each run one of these, so what
 * pairing does cannot differ between them.
 *
 * For a phone, this computer's app also does two things a browser cannot:
 *
 *   - It opens a pairing door on its own LAN address for as long as the code
 *     lasts (`openPairDoor`). Pairing is plain HTTP to the server, so a phone
 *     that is not on the server's network types this computer's address.
 *   - It makes a handoff QR (`createPairHandoff`): this computer enrolls the
 *     phone's identity with the server and puts it in the code, so the phone
 *     pairs by scanning, on any network. The code carries a private key, so it
 *     is shown for this session only, and an unused one is revoked.
 *
 * The server also draws a QR of the line `virtues pair` prints (address,
 * server id and code), which a phone on the server's network pairs from by
 * scanning. `scanQr` is the handoff code when there is one, since it works on
 * any network, and the server's otherwise, so there is a code to scan in a
 * browser too.
 *
 * Success is the token being redeemed, or, for the handoff, the enrolled
 * device reporting a `last_seen_at`. Enrollment leaves that column NULL; if
 * pairing ever reports success the moment it starts, check that column first.
 *
 * A phone that scanned stores its pairing before its first request reaches
 * the server, and over the relay that request can take 10 to 20 seconds. So a
 * handoff key the sheet lets go of (closed, expired, replaced) is revoked only
 * after ARRIVAL_GRACE_MS, and only if its phone never arrived. Revoking it at
 * once stranded a phone that was still arriving.
 */
import * as api from '$lib/api/client';
import { closePairDoor, createPairHandoff, openPairDoor, type HandoffOutcome } from '$lib/tauri/bridge';
import type { PairingInitResponse } from '$lib/types/device-pairing';

/** The app download page (agents/build/deployment.md). */
export const DOWNLOADS_URL = 'https://virtues.com/downloads';

/** Why this Mac app has no code that works on any network, in the page's
 *  words. The command's own text goes to the console (`createPairHandoff`). */
export function handoffReason(u: Exclude<HandoffOutcome, { kind: 'ok' | 'no-shell' }>): string {
	if (u.kind === 'too-old') return 'Update Virtues on this Mac for a code that works on any network.';
	const e = u.error.toLowerCase();
	if (e.includes('not paired') || e.includes('not connected')) {
		return "This Mac isn't connected to your server through Virtues, so it can't make a code for any network.";
	}
	if (e.includes('refused') || e.includes('owner_proof') || e.includes('403')) {
		return "Your server didn't let this Mac make a code for any network.";
	}
	if (e.includes('too large')) return 'The code for any network was too large to draw.';
	return "This Mac couldn't make a code for any network.";
}

/** What a pairing page says while `unreachable` is set. */
export function unreachableLine(device: string): string {
	return `This computer can't reach your server right now. Your ${device} can still pair, but this page won't see it.`;
}

/** How long a code lasts, in seconds. The server expires a code minted from
 *  an app after AUTHORIZED_REDEEM_TTL_MIN (five minutes, api/pair.rs), so the
 *  countdown and the door last as long. */
const CODE_SECS = 300;

/** The countdown ends this much before the server's expiry, which started a
 *  request's trip earlier, at mint. */
const EXPIRY_MARGIN_MS = 5_000;

/** How long a handoff key the sheet let go of stays allowed for a phone that
 *  is still arriving. If this never runs (the app quit), the server revokes
 *  enrolled keys that never connected after 15 minutes. */
const ARRIVAL_GRACE_MS = 60_000;

/** Failed status checks in a row before the sheet says this computer can't
 *  reach the server. Checks run every two seconds. */
const UNREACHABLE_AFTER = 3;

type DeviceList = { devices?: { id: string; last_seen_at?: string | null }[] };

/** Whether the server has seen `deviceId`. Null when it couldn't be asked. */
async function arrived(deviceId: string): Promise<boolean | null> {
	const list = await api.listDevices<DeviceList>().catch(() => null);
	if (!list) return null;
	return !!list.devices?.find((d) => d.id === deviceId)?.last_seen_at;
}

/** Revoke a handoff key after the grace, unless its phone has arrived. Not
 *  tied to any sheet, so it still runs after the sheet is gone. */
function revokeUnlessArrived(deviceId: string): void {
	setTimeout(async () => {
		if ((await arrived(deviceId)) !== true) void api.revokeDevice(deviceId);
	}, ARRIVAL_GRACE_MS);
}

/** idle: nothing minted · starting: minting · waiting: the code is out ·
 *  expired: nobody used it in time · failed: `error` says why. */
export type PairPhase = 'idle' | 'starting' | 'waiting' | 'expired' | 'failed';

export class DevicePairing {
	phase = $state<PairPhase>('idle');
	error = $state<string | null>(null);
	pairing = $state<PairingInitResponse | null>(null);
	secondsLeft = $state(CODE_SECS);
	/** This computer's LAN address, while its pairing door is open. */
	doorOrigin = $state<string | null>(null);
	/** The handoff code, as SVG. */
	handoffQr = $state<string | null>(null);
	/** Why there is no handoff code where there could be one. Null where it
	 *  was never on offer (a browser, a phone). Anything else must be said:
	 *  without it, someone on a network that keeps the two devices apart reads
	 *  the missing code as a missing feature. */
	handoffUnavailable = $state<Exclude<HandoffOutcome, { kind: 'ok' | 'no-shell' }> | null>(null);
	/** The last few status checks failed: this computer can't reach the
	 *  server. The phone may still pair. */
	unreachable = $state(false);

	/** The device the handoff enrolled, revoked if the phone never dials in. */
	private handoffDeviceId: string | null = null;
	private timer: ReturnType<typeof setInterval> | null = null;
	private poll: ReturnType<typeof setInterval> | null = null;
	/** Ends the wait for a phone that scanned just before the code expired. */
	private grace: ReturnType<typeof setTimeout> | null = null;
	/** When the code stops working, in this computer's clock. */
	private deadline = 0;
	private failedChecks = 0;
	/** Bumped by `cancel`, so a start still awaiting the server stops there. */
	private run = 0;

	constructor(private onPaired: (id: string) => void) {}

	/** Where the new device points: this computer's door, else the server's
	 *  own origin from the mint's `pair_url`. */
	get address(): string | null {
		if (this.doorOrigin) return this.doorOrigin;
		const url = this.pairing?.pair_url;
		if (!url) return null;
		try {
			return new URL(url).origin;
		} catch {
			return url;
		}
	}

	/** The code to scan: the handoff's, else the server's. */
	get scanQr(): string | null {
		return this.handoffQr ?? this.pairing?.scan_qr_svg ?? null;
	}

	/** The code to scan works only on the server's network. */
	get scanNeedsServerNetwork(): boolean {
		return !this.handoffQr && !!this.pairing?.scan_qr_svg;
	}

	get code(): string | null {
		return this.pairing?.token ?? null;
	}

	/** The server's fingerprint, to show beside the code. */
	get fingerprint(): string | null {
		return this.pairing?.server_fingerprint ?? null;
	}

	/** Mint a code for a new device, undoing any earlier one. */
	async start(deviceType: 'ios' | 'mac', displayName: string): Promise<void> {
		this.cancel();
		const run = this.run;
		this.phase = 'starting';
		try {
			const pairing = await api.initiatePairing(deviceType, displayName);
			if (run !== this.run) return this.undo(pairing.source_id, null);
			// The server's five minutes started at mint, not when the door
			// and the handoff code below are ready.
			this.deadline = Date.now() + CODE_SECS * 1000 - EXPIRY_MARGIN_MS;
			this.pairing = pairing;
			if (deviceType === 'ios') {
				const door = await openPairDoor(CODE_SECS);
				if (run !== this.run) return this.undo(pairing.source_id, null);
				this.doorOrigin = door?.origin ?? null;
				const outcome = await createPairHandoff(displayName);
				const enrolled = outcome.kind === 'ok' ? outcome.handoff.deviceId : null;
				if (run !== this.run) return this.undo(pairing.source_id, enrolled);
				this.handoffUnavailable = outcome.kind === 'ok' || outcome.kind === 'no-shell' ? null : outcome;
				this.handoffQr = outcome.kind === 'ok' ? outcome.handoff.qrSvg : null;
				this.handoffDeviceId = enrolled;
			}
			this.phase = 'waiting';
			this.startTimer();
			this.poll = setInterval(() => void this.check(), 2000);
			void this.check();
		} catch (e) {
			if (run !== this.run) return;
			this.error = e instanceof Error ? e.message : 'Failed to initiate pairing';
			this.phase = 'failed';
		}
	}

	/** Stop, and undo whatever nobody redeemed. Safe to call at any time. A
	 *  handoff key gets the grace for a phone still arriving. */
	cancel(): void {
		this.run++;
		this.stop();
		this.undo(this.pairing?.source_id ?? null, null);
		if (this.handoffDeviceId) revokeUnlessArrived(this.handoffDeviceId);
		this.reset();
	}

	private async check(): Promise<void> {
		const run = this.run;
		try {
			// The handoff enrolls the phone directly and leaves the token
			// alone, so its own signal is checked first.
			if (this.handoffDeviceId) {
				const id = this.handoffDeviceId;
				const seen = await arrived(id);
				if (run !== this.run) return;
				if (seen === null) return this.failedCheck();
				if (seen) return this.succeed(id);
			}
			// After expiry only a phone that already scanned can still arrive.
			const sourceId = this.phase === 'waiting' ? this.pairing?.source_id : null;
			if (!sourceId) return this.reached();
			const status = await api.getPairingStatus(sourceId);
			if (run !== this.run) return;
			this.reached();
			if (status.status === 'active') this.succeed(sourceId);
			else if (status.status === 'revoked') {
				this.stop();
				this.error = 'Pairing was cancelled';
				this.phase = 'failed';
			}
		} catch (e) {
			console.error('Failed to check pairing status:', e);
			if (run === this.run) this.failedCheck();
		}
	}

	private failedCheck(): void {
		this.failedChecks++;
		if (this.failedChecks >= UNREACHABLE_AFTER) this.unreachable = true;
	}

	private reached(): void {
		this.failedChecks = 0;
		this.unreachable = false;
	}

	/** One way in was used, so the other is undone: a phone that typed the
	 *  code leaves the key enrolled for the QR unused, and that key is
	 *  revoked; a phone that scanned leaves the code, which is denied. The
	 *  door has done its job either way. */
	private succeed(id: string): void {
		this.run++;
		this.stop();
		const viaHandoff = id === this.handoffDeviceId;
		this.undo(viaHandoff ? (this.pairing?.source_id ?? null) : null, viaHandoff ? null : this.handoffDeviceId);
		this.reset();
		this.onPaired(id);
	}

	/** Counts down to `deadline` by the clock, so a computer that slept
	 *  shows what is really left. */
	private startTimer(): void {
		const tick = () => {
			this.secondsLeft = Math.max(0, Math.ceil((this.deadline - Date.now()) / 1000));
			if (this.secondsLeft > 0) return;
			// Don't leave a code live because someone walked away. A phone
			// that scanned just now keeps being looked for, through the grace.
			if (this.timer) clearInterval(this.timer);
			this.timer = null;
			this.undo(this.pairing?.source_id ?? null, null);
			this.phase = 'expired';
			const id = this.handoffDeviceId;
			if (!id) return this.stop();
			this.grace = setTimeout(() => {
				this.stop();
				this.handoffDeviceId = null;
				void arrived(id).then((seen) => {
					if (seen !== true) void api.revokeDevice(id);
				});
			}, ARRIVAL_GRACE_MS);
		};
		tick();
		this.timer = setInterval(tick, 1000);
	}

	private stop(): void {
		if (this.timer) clearInterval(this.timer);
		if (this.poll) clearInterval(this.poll);
		if (this.grace) clearTimeout(this.grace);
		this.timer = this.poll = this.grace = null;
	}

	/** Deny an unredeemed code, revoke an unused handoff device, and close
	 *  the door, which is bound to the LAN. Each is idempotent. */
	private undo(sourceId: string | null, deviceId: string | null): void {
		if (sourceId) void api.pairDeny(sourceId);
		if (deviceId) void api.revokeDevice(deviceId);
		void closePairDoor();
	}

	private reset(): void {
		this.phase = 'idle';
		this.error = null;
		this.pairing = null;
		this.secondsLeft = CODE_SECS;
		this.doorOrigin = null;
		this.handoffQr = null;
		this.handoffUnavailable = null;
		this.handoffDeviceId = null;
		this.unreachable = false;
		this.failedChecks = 0;
	}
}
