<script lang="ts">
	/**
	 * DevicePairModal - the Sources "Add" sheet for an iPhone or a computer.
	 * iOS: a handoff QR when this computer's app can make one, and an address
	 * and pair code to type.
	 * Mac: a pair code to type into the app on that computer.
	 * The pairing itself (mint, wait, undo) is `DevicePairing`, which Setup's
	 * device steps run too.
	 */
	import { onDestroy } from "svelte";
	import Modal from "$lib/components/Modal.svelte";
	import Icon from "$lib/components/Icon.svelte";
	// Each from its own file: the `$lib` barrel re-exports Markdown and the
	// rest, and this modal loads with the first paint (the getting-started room).
	import Button from "$lib/components/Button.svelte";
	import TextAction from "$lib/components/TextAction.svelte";
	import { openExternal } from "$lib/tauri/bridge";
	import { DevicePairing, DOWNLOADS_URL, handoffReason, unreachableLine } from "$lib/devices/pairing.svelte";

	interface Props {
		deviceType: "ios" | "mac";
		displayName: string;
		open: boolean;
		onClose: () => void;
		onSuccess: (sourceId: string) => void;
	}

	let { deviceType, displayName, open, onClose, onSuccess }: Props = $props();

	/** The device that paired. The sheet stays open on a paired state until
	 *  it is closed, so the fingerprint can still be compared with the one the
	 *  new device shows after it pairs. */
	let pairedId = $state<string | null>(null);
	/** The fingerprint shown with the code, kept after the pairing ends. */
	let shownFingerprint = $state<string | null>(null);
	$effect(() => {
		if (session.fingerprint) shownFingerprint = session.fingerprint;
	});

	const session = new DevicePairing((id) => {
		showManual = false;
		pairedId = id;
	});

	// Start pairing when the sheet opens.
	$effect(() => {
		if (open && !pairedId && session.phase === "idle") void session.start(deviceType, displayName);
	});

	/** The typed-address fallback, unfolded. Only meaningful while a handoff
	 *  QR is up — with no QR the door always shows. */
	let showManual = $state(false);

	function retry() {
		void session.start(deviceType, displayName);
	}

	function formatTime(seconds: number): string {
		const mins = Math.floor(seconds / 60);
		const secs = seconds % 60;
		return `${mins}:${secs.toString().padStart(2, "0")}`;
	}

	function handleClose() {
		if (pairedId) {
			const id = pairedId;
			pairedId = null;
			onSuccess(id);
			onClose();
			return;
		}
		// Undoes the unused code and closes the door, which is bound to the
		// LAN, rather than waiting out its own timer. An unused handoff key is
		// revoked a minute later, unless a phone arrived with it.
		session.cancel();
		showManual = false;
		onClose();
	}

	// A parent unmounting this sheet (route change, window close) must not
	// leave a door bound to the LAN, nor an enrolled device for a phone that
	// never arrived.
	onDestroy(() => session.cancel());
</script>

{#snippet getTheApp(device: string)}
	<!-- A code is meaningless without the app to type it into, so it leads. -->
	<p class="text-sm text-foreground-muted mb-4">
		<span class="step-n">1</span> Install Virtues on your {device} from
		<TextAction inline onclick={() => void openExternal(DOWNLOADS_URL)}>
			virtues.com/downloads
		</TextAction>
	</p>
{/snippet}

<!-- "Computer", not "Mac": this sheet is served to any device, and a PC
     user can reach it. -->
<Modal open={open} onClose={handleClose} title={deviceType === "mac" ? "Add your computer" : `Add your ${displayName || "iPhone"}`} width="md">
	{#if pairedId}
		<div class="text-center py-6">
			<p class="font-serif text-lg text-foreground mb-2">
				Your {deviceType === "mac" ? "computer" : displayName || "iPhone"} is paired
			</p>
			{#if shownFingerprint}
				<p class="text-sm text-foreground-muted mb-1">Your server's fingerprint is</p>
				<p class="door-value mb-3">{shownFingerprint}</p>
				<p class="text-xs text-foreground-subtle mb-6">
					If you typed the code, the new device shows a fingerprint too. If the two don't match, remove that device in Settings, Devices.
				</p>
			{/if}
			<Button variant="primary" onclick={handleClose}>Done</Button>
		</div>
	{:else if deviceType === "ios"}
		<!-- iOS flow: the handoff QR when this computer can make one, and the
		     address and code to type -->
		<div class="space-y-5">

			{#if session.phase === "expired"}
				<!-- Expired state -->
				<div class="text-center py-6">
					<p class="font-serif text-lg text-foreground mb-2">Code expired</p>
					<p class="text-sm text-foreground-muted mb-6">
						The code expired before your iPhone used it.
					</p>
					<div class="flex justify-center gap-4">
						<Button variant="ghost" onclick={handleClose}>Cancel</Button>
						<Button variant="primary" onclick={retry}>Generate a new code</Button>
					</div>
				</div>

			{:else}
				<!-- Pairing -->
				<div class="flex flex-col items-center text-center">
					{@render getTheApp('iPhone')}
					<div class="mb-5">
						<p class="text-sm leading-relaxed text-foreground-muted">
							{#if session.scanQr}
								<span class="step-n">2</span> Open it, tap
								<strong class="text-foreground">Begin Setup</strong>, then
								<strong class="text-foreground">Open the camera</strong>, and point it here
							{:else}
								<span class="step-n">2</span> Open it, tap
								<strong class="text-foreground">Begin Setup</strong>, then
								<strong class="text-foreground">Type the address and code</strong>
							{/if}
						</p>
					</div>

					{#if session.phase === "starting"}
						<!-- No code yet: the server's code could show before this
						     Mac's own, and swap under the camera. -->
						<p class="text-sm text-foreground-muted mb-5">Making a pairing code…</p>
					{:else if session.scanQr}
						<!-- This Mac app's handoff code, which needs nothing of the
						     network, else the server's own, which works on its network
						     (DevicePairing.scanQr). -->
						<div class="qr-frame mb-5">
							<span class="qr-corner qr-corner--tl"></span>
							<span class="qr-corner qr-corner--tr"></span>
							<span class="qr-corner qr-corner--bl"></span>
							<span class="qr-corner qr-corner--br"></span>
							<div class="rounded-xl bg-white p-4">
								<!-- eslint-disable-next-line svelte/no-at-html-tags -->
								<div class="w-[232px] h-[232px] [&>svg]:w-full [&>svg]:h-full">
									{@html session.scanQr}
								</div>
							</div>
						</div>
					{/if}

					{#if session.handoffUnavailable && session.phase === "waiting"}
						<!-- The scan-anywhere option is missing and the person is entitled
						     to know why. Silence here reads as "no such feature", and leaves
						     someone on a client-isolating network with only an address their
						     phone cannot reach. The command's own text goes to the console
						     (createPairHandoff). -->
						<div class="notice mb-5">
							<p class="notice-title">
								{session.scanQr ? "This code works only on your server's network" : "There's no code to scan"}
							</p>
							<p class="notice-body">{handoffReason(session.handoffUnavailable)}</p>
						</div>
					{/if}

					{#if session.doorOrigin}
						<!-- The address is THIS computer, not the box. Pairing has to be
						     plain HTTP (a device can't use iroh until it's allowlisted, and
						     allowlisting is what pairing does), so a phone away from home
						     can't reach the box at all — but it can reach this machine,
						     which is already paired and holds a door open onto the box's
						     pair endpoint for as long as this sheet is up.

						     Folded behind a link while a QR is up: the scan is the whole
						     flow for almost everyone, and an address+code block sitting
						     beside it read as a third simultaneous instruction. With no
						     QR, typing IS the flow, so the door shows itself. -->
						{#if session.handoffQr && !showManual}
							<!-- The spacing sits on a wrapper, not on the action: the
							     primitive declares `margin: 0` from a scoped rule, which
							     outranks a forwarded Tailwind `mb-*` and would silently
							     eat it. -->
							<div class="mb-5">
								<TextAction quiet onclick={() => (showManual = true)}>
									Can't scan? Type an address instead
								</TextAction>
							</div>
						{:else}
							<div class="door mb-5">
								<div class="door-row">
									<span class="door-label">Address</span>
									<span class="door-value">{session.doorOrigin}</span>
								</div>
								<div class="door-row">
									<span class="door-label">Code</span>
									<span class="door-value">{session.code ?? "…"}</span>
								</div>
								{#if session.fingerprint}
									<div class="door-row">
										<span class="door-label">Fingerprint</span>
										<span class="door-value">{session.fingerprint}</span>
									</div>
								{/if}
								<p class="door-note">
									{#if session.handoffQr}
										In the app, choose Type the address and code and enter these. Your
										iPhone needs to be on this computer's network.
									{:else}
										Works anywhere this computer and your iPhone share a network. Your
										server doesn't have to be on it.
									{/if}
								</p>
							</div>
						{/if}
					{/if}

					<!-- THE ADDRESS AND CODE, when there is neither a scan code nor a
					     door: a plain browser, or an app too old to make either. The
					     server's own code may be up above it, and this is what the
					     person types instead: the server's origin, taken from the
					     mint's `pair_url`, and the code. -->
					{#if !session.doorOrigin && !session.handoffQr}
						<div class="door mb-5">
							{#if session.phase === "starting"}
								<Icon icon="mynaui:spinner" width="20" class="animate-spin text-neutral-400" />
							{:else if session.pairing}
								<div class="door-row">
									<span class="door-label">Address</span>
									<span class="door-value">{session.address ?? "…"}</span>
								</div>
								<div class="door-row">
									<span class="door-label">Code</span>
									<span class="door-value">{session.code ?? "…"}</span>
								</div>
								{#if session.fingerprint}
									<div class="door-row">
										<span class="door-label">Fingerprint</span>
										<span class="door-value">{session.fingerprint}</span>
									</div>
								{/if}
								<p class="door-note">Your iPhone needs to be on the same network as your server.</p>
							{:else}
								<p class="text-sm text-error">Your server couldn't make a pairing code. Close this and try again.</p>
							{/if}
						</div>
					{/if}

					<!-- Status -->
					{#if session.phase === "waiting"}
						<div class="flex items-center gap-2.5 rounded-full bg-surface-elevated px-3.5 py-1.5 text-sm text-foreground-muted">
							<span class="relative flex h-2 w-2">
								<span class="absolute inline-flex h-full w-full animate-ping rounded-full bg-primary opacity-60"></span>
								<span class="relative inline-flex h-2 w-2 rounded-full bg-primary"></span>
							</span>
							<span>Waiting for your device…</span>
							<span class="font-mono text-xs tabular-nums text-foreground-subtle">{formatTime(session.secondsLeft)}</span>
						</div>
						{#if session.unreachable}
							<p class="text-xs text-foreground-muted mt-3 max-w-xs" role="alert">{unreachableLine("iPhone")}</p>
						{/if}
					{/if}
				</div>

				{#if session.error}
					<div class="p-3 bg-error-subtle border border-error rounded-lg">
						<p class="text-sm text-error">{session.error}</p>
					</div>
				{/if}

				<!-- Cancel -->
				<div class="flex justify-end pt-2 border-t border-border">
					<Button variant="ghost" onclick={handleClose}>Cancel</Button>
				</div>
			{/if}
		</div>

	{:else}
		<!-- Mac Flow: Pairing Code (unchanged) -->
		<div class="text-center py-4">
			{#if session.error}
				<p class="text-sm text-error mb-4">{session.error}</p>
			{/if}

			{#if session.phase === "starting"}
				<p class="text-foreground-muted py-8">Generating pairing code...</p>
			{:else if session.phase === "expired"}
				<div class="py-4">
					<p class="font-serif text-lg text-foreground mb-2">Code expired</p>
					<p class="text-sm text-foreground-muted mb-6">
						The pairing code expired. No device connected.
					</p>
					<div class="flex justify-center gap-4">
						<Button variant="ghost" onclick={handleClose}>Cancel</Button>
						<Button variant="primary" onclick={retry}>Try again</Button>
					</div>
				</div>
			{:else if session.pairing}
				<div class="space-y-6">
					{@render getTheApp('computer')}
					<div>
						<p class="text-sm text-foreground-muted mb-4">
							<span class="step-n">2</span> Enter this code in Virtues on that computer:
						</p>
						<div class="font-mono text-2xl font-medium tracking-[0.3em] text-foreground py-4 break-all">
							{session.code ?? "…"}
						</div>
						<p class="text-xs text-foreground-subtle mb-2">
							Expires in {formatTime(session.secondsLeft)}
						</p>
					</div>

					{#if session.phase === "waiting"}
						<p class="text-sm text-foreground-muted">Waiting for your device…</p>
						{#if session.unreachable}
							<p class="text-xs text-foreground-muted mt-2" role="alert">{unreachableLine("computer")}</p>
						{/if}
					{/if}

					<!-- The app switches collection on itself as part of pairing
					     (src-tauri/ui/pair.html). Kept as a quiet fallback rather
					     than a numbered step: it is what to do if that best-effort
					     install didn't take, not part of the two-beat flow. -->
					<p class="text-xs text-foreground-subtle">
						The app turns on collecting by itself. If it doesn't, open
						Sources → This Mac in that app.
					</p>

					<div class="pt-4">
						<Button variant="ghost" onclick={handleClose}>Cancel</Button>
					</div>
				</div>
			{/if}
		</div>
	{/if}
</Modal>

<style>
	/* The pairing door's address + code. Monospace and generously spaced
	   because these are read off one screen and typed into another — the
	   failure mode is a misread character, not a slow read. */
	.door {
		width: 100%;
		max-width: 20rem;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-xl);
		padding: 0.75rem 0.875rem;
		text-align: left;
	}

	/* Same frame as .door, deliberately: this is an explanation of what is
	   missing, sitting directly above the fallback it makes you use. Warning
	   color on the title only — the body is instruction, not alarm. */
	.notice {
		width: 100%;
		max-width: 20rem;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-xl);
		padding: 0.75rem 0.875rem;
		text-align: left;
	}

	.notice-title {
		font-size: 0.8125rem;
		font-weight: 500;
		color: var(--color-warning);
	}

	.notice-body {
		margin-top: 0.25rem;
		font-size: 0.75rem;
		line-height: 1.5;
		color: var(--color-foreground-muted);
	}

	.door-row {
		display: flex;
		align-items: baseline;
		justify-content: space-between;
		gap: 1rem;
		padding: 0.3rem 0;
	}

	.door-label {
		font-size: 12px;
		color: var(--color-foreground-muted);
	}

	.door-value {
		font-family: var(--font-sans, system-ui);
		font-variant-numeric: tabular-nums;
		font-size: 15px;
		color: var(--color-foreground);
		user-select: all;
	}

	.door-note {
		margin-top: 0.5rem;
		padding-top: 0.5rem;
		border-top: 1px solid var(--color-border);
		font-size: 12px;
		line-height: 1.45;
		color: var(--color-foreground-muted);
	}

	/* Numbered steps, so the two-beat shape reads before the words do. */
	.step-n {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 1.125rem;
		height: 1.125rem;
		margin-right: 0.375rem;
		border-radius: 50%;
		background: color-mix(in srgb, var(--wash-ink) 8%, transparent);
		font-size: 0.6875rem;
		font-weight: 600;
		color: var(--color-foreground);
	}
	@reference "../../../app.css";

	/* Scan-target frame: white QR plate with four hairline corner brackets.
	   Reads as "aim here" rather than a bare clip-art square. */
	.qr-frame {
		position: relative;
		padding: 10px;
	}

	.qr-corner {
		position: absolute;
		width: 16px;
		height: 16px;
		border-color: var(--color-foreground);
		opacity: 0.85;
	}
	.qr-corner--tl {
		top: 0;
		left: 0;
		border-top: 2px solid;
		border-left: 2px solid;
		border-top-left-radius: var(--radius-md);
	}
	.qr-corner--tr {
		top: 0;
		right: 0;
		border-top: 2px solid;
		border-right: 2px solid;
		border-top-right-radius: var(--radius-md);
	}
	.qr-corner--bl {
		bottom: 0;
		left: 0;
		border-bottom: 2px solid;
		border-left: 2px solid;
		border-bottom-left-radius: var(--radius-md);
	}
	.qr-corner--br {
		bottom: 0;
		right: 0;
		border-bottom: 2px solid;
		border-right: 2px solid;
		border-bottom-right-radius: var(--radius-md);
	}
</style>
