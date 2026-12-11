/**
 * Pairing another device: a code is minted, the page waits for it to be
 * redeemed, and whatever nobody redeemed is undone.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const api = vi.hoisted(() => ({
	initiatePairing: vi.fn(),
	getPairingStatus: vi.fn(),
	listDevices: vi.fn(),
	pairDeny: vi.fn(async () => {}),
	revokeDevice: vi.fn(async () => {}),
}));
vi.mock('$lib/api/client', () => api);

const bridge = vi.hoisted(() => ({
	openPairDoor: vi.fn(async () => ({ origin: 'http://192.168.1.30:7120' })),
	closePairDoor: vi.fn(async () => {}),
	createPairHandoff: vi.fn(async () => ({ kind: 'ok', handoff: { qrSvg: '<svg/>', nodeId: 'n1', deviceId: 'dev_1' } })),
}));
vi.mock('$lib/tauri/bridge', () => bridge);

const { DevicePairing } = await import('./pairing.svelte');

beforeEach(() => {
	vi.useFakeTimers();
	vi.clearAllMocks();
	api.initiatePairing.mockResolvedValue({ source_id: 'tok_1', token: '123456', pair_url: 'http://192.168.1.20:8000/pair#t=x' });
	api.getPairingStatus.mockResolvedValue({ status: 'pending' });
	api.listDevices.mockResolvedValue({ devices: [{ id: 'dev_1', last_seen_at: null }] });
});
afterEach(() => vi.useRealTimers());

describe('pairing a phone', () => {
	it('shows the door, the code and the handoff QR', async () => {
		const p = new DevicePairing(() => {});
		await p.start('ios', 'iPhone');
		expect(p.phase).toBe('waiting');
		expect(p.address).toBe('http://192.168.1.30:7120');
		expect(p.code).toBe('123456');
		expect(p.handoffQr).toBe('<svg/>');
		p.cancel();
	});

	it('succeeds when the handoff device dials in, and denies only the unused code', async () => {
		const paired = vi.fn();
		const p = new DevicePairing(paired);
		await p.start('ios', 'iPhone');
		api.listDevices.mockResolvedValue({ devices: [{ id: 'dev_1', last_seen_at: '2026-01-01T00:00:00Z' }] });
		await vi.advanceTimersByTimeAsync(2000);
		expect(paired).toHaveBeenCalledWith('dev_1');
		expect(p.phase).toBe('idle');
		p.cancel();
		expect(api.pairDeny).toHaveBeenCalledWith('tok_1');
		expect(api.revokeDevice).not.toHaveBeenCalled();
	});

	it('revokes the key shown as a QR when the phone types the code instead', async () => {
		const paired = vi.fn();
		const p = new DevicePairing(paired);
		await p.start('ios', 'iPhone');
		api.getPairingStatus.mockResolvedValue({ status: 'active' });
		await vi.advanceTimersByTimeAsync(2000);
		expect(paired).toHaveBeenCalledWith('tok_1');
		expect(api.revokeDevice).toHaveBeenCalledWith('dev_1');
		expect(api.pairDeny).not.toHaveBeenCalled();
		p.cancel();
		expect(api.revokeDevice).toHaveBeenCalledTimes(1);
	});

	it('denies the code when cancelled, and revokes the handoff device a minute later if no phone came', async () => {
		const p = new DevicePairing(() => {});
		await p.start('ios', 'iPhone');
		p.cancel();
		expect(api.pairDeny).toHaveBeenCalledWith('tok_1');
		expect(bridge.closePairDoor).toHaveBeenCalled();
		expect(p.phase).toBe('idle');
		expect(api.revokeDevice).not.toHaveBeenCalled();
		await vi.advanceTimersByTimeAsync(60_000);
		expect(api.revokeDevice).toHaveBeenCalledWith('dev_1');
	});

	it('keeps the handoff device of a phone that arrived after the sheet closed', async () => {
		const p = new DevicePairing(() => {});
		await p.start('ios', 'iPhone');
		p.cancel();
		api.listDevices.mockResolvedValue({ devices: [{ id: 'dev_1', last_seen_at: '2026-01-01T00:00:00Z' }] });
		await vi.advanceTimersByTimeAsync(60_000);
		expect(api.revokeDevice).not.toHaveBeenCalled();
	});

	it('expires when the server does, and undoes the code', async () => {
		const p = new DevicePairing(() => {});
		await p.start('ios', 'iPhone');
		await vi.advanceTimersByTimeAsync(294_000);
		expect(p.phase).toBe('waiting');
		expect(p.secondsLeft).toBe(1);
		await vi.advanceTimersByTimeAsync(1_000);
		expect(p.phase).toBe('expired');
		expect(api.pairDeny).toHaveBeenCalledWith('tok_1');
		expect(api.revokeDevice).not.toHaveBeenCalled();
		await vi.advanceTimersByTimeAsync(60_000);
		expect(api.revokeDevice).toHaveBeenCalledWith('dev_1');
	});

	it('still succeeds for a phone that scanned just before the code expired', async () => {
		const paired = vi.fn();
		const p = new DevicePairing(paired);
		await p.start('ios', 'iPhone');
		await vi.advanceTimersByTimeAsync(295_000);
		expect(p.phase).toBe('expired');
		api.listDevices.mockResolvedValue({ devices: [{ id: 'dev_1', last_seen_at: '2026-01-01T00:00:00Z' }] });
		await vi.advanceTimersByTimeAsync(2_000);
		expect(paired).toHaveBeenCalledWith('dev_1');
		await vi.advanceTimersByTimeAsync(60_000);
		expect(api.revokeDevice).not.toHaveBeenCalled();
	});

	it('counts down by the clock, so a computer that slept shows what is left', async () => {
		const p = new DevicePairing(() => {});
		await p.start('ios', 'iPhone');
		expect(p.secondsLeft).toBe(295);
		vi.setSystemTime(Date.now() + 200_000);
		await vi.advanceTimersByTimeAsync(1_000);
		expect(p.secondsLeft).toBe(94);
		p.cancel();
	});

	it('says when this computer cannot reach the server', async () => {
		const p = new DevicePairing(() => {});
		await p.start('ios', 'iPhone');
		api.listDevices.mockRejectedValue(new Error('offline'));
		await vi.advanceTimersByTimeAsync(4_000);
		expect(p.unreachable).toBe(false);
		await vi.advanceTimersByTimeAsync(2_000);
		expect(p.unreachable).toBe(true);
		api.listDevices.mockResolvedValue({ devices: [{ id: 'dev_1', last_seen_at: null }] });
		await vi.advanceTimersByTimeAsync(2_000);
		expect(p.unreachable).toBe(false);
		p.cancel();
	});

	it('undoes a code minted after it was cancelled', async () => {
		let mint: (v: unknown) => void = () => {};
		api.initiatePairing.mockReturnValue(new Promise((r) => (mint = r)));
		const p = new DevicePairing(() => {});
		const started = p.start('ios', 'iPhone');
		p.cancel();
		mint({ source_id: 'tok_2', token: '654321' });
		await started;
		expect(api.pairDeny).toHaveBeenCalledWith('tok_2');
		expect(p.phase).toBe('idle');
		expect(p.code).toBeNull();
	});
});

describe('pairing a Mac', () => {
	it('shows the server address and succeeds when the code is redeemed', async () => {
		const paired = vi.fn();
		const p = new DevicePairing(paired);
		await p.start('mac', 'Mac');
		expect(bridge.openPairDoor).not.toHaveBeenCalled();
		expect(p.address).toBe('http://192.168.1.20:8000');
		api.getPairingStatus.mockResolvedValue({ status: 'active' });
		await vi.advanceTimersByTimeAsync(2000);
		expect(paired).toHaveBeenCalledWith('tok_1');
	});
});
