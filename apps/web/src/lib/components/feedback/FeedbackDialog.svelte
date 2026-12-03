<script lang="ts">
	/**
	 * The Feedback dialog. A note, its kind, and three things you may add: a
	 * picture you choose, your server's error log (shown before it is sent),
	 * and an email address for a reply. Nothing is added unless you add it,
	 * apart from the line under "Always sent".
	 */
	import Button from '$lib/components/Button.svelte';
	import Chip from '$lib/components/Chip.svelte';
	import Input from '$lib/components/Input.svelte';
	import Modal from '$lib/components/Modal.svelte';
	import Textarea from '$lib/components/Textarea.svelte';
	import {
		FEEDBACK_KINDS,
		MAX_PICTURE_BYTES,
		PICTURE_TYPES,
		alwaysSent,
		feedbackDialog,
		feedbackLog,
		sendFeedback,
		type FeedbackKind,
	} from '$lib/stores/feedback.svelte';

	let kind = $state<FeedbackKind>('broke');
	let note = $state('');
	let email = $state('');
	let picture = $state<File | null>(null);
	let pictureUrl = $state<string | null>(null);
	let includeLog = $state(false);
	let log = $state<string | null>(null);
	let logShown = $state(false);
	let sending = $state(false);
	let sent = $state(false);
	let err = $state<string | null>(null);
	let fileInput = $state<HTMLInputElement | null>(null);

	const always = $derived(feedbackDialog.isOpen ? alwaysSent() : null);

	// Each opening starts from an empty form. A note that was sent, or left,
	// does not come back.
	$effect(() => {
		if (!feedbackDialog.isOpen) return;
		kind = 'broke';
		note = '';
		email = '';
		setPicture(null);
		includeLog = false;
		log = null;
		logShown = false;
		sending = false;
		sent = false;
		err = null;
	});

	function setPicture(file: File | null) {
		if (pictureUrl) URL.revokeObjectURL(pictureUrl);
		picture = file;
		pictureUrl = file ? URL.createObjectURL(file) : null;
	}

	function choosePicture(e: Event) {
		const input = e.currentTarget as HTMLInputElement;
		const file = input.files?.[0] ?? null;
		input.value = '';
		if (!file) return;
		if (!PICTURE_TYPES.includes(file.type)) {
			err = 'The picture must be a PNG, JPEG or WebP image.';
			return;
		}
		if (file.size > MAX_PICTURE_BYTES) {
			err = 'The picture is larger than 5 MB. Choose a smaller one.';
			return;
		}
		err = null;
		setPicture(file);
	}

	// A picture on the clipboard (a screenshot you just took) can be pasted
	// anywhere in the dialog.
	function onPaste(e: ClipboardEvent) {
		const file = [...(e.clipboardData?.files ?? [])].find((f) => PICTURE_TYPES.includes(f.type));
		if (!file) return;
		e.preventDefault();
		if (file.size > MAX_PICTURE_BYTES) {
			err = 'The picture is larger than 5 MB. Choose a smaller one.';
			return;
		}
		err = null;
		setPicture(file);
	}

	async function showLog() {
		logShown = !logShown;
		if (!logShown || log !== null) return;
		try {
			log = await feedbackLog();
		} catch (e) {
			log = '';
			err = e instanceof Error ? e.message : 'Your server could not read its log.';
		}
	}

	async function send() {
		if (!note.trim() || sending) return;
		sending = true;
		err = null;
		try {
			await sendFeedback({ kind, note, email, picture, includeLog });
			sent = true;
		} catch (e) {
			err = e instanceof Error ? e.message : 'Your note was not sent. Try again.';
		} finally {
			sending = false;
		}
	}

	function onKey(e: KeyboardEvent) {
		if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
			e.preventDefault();
			void send();
		}
	}
</script>

<Modal open={feedbackDialog.isOpen} onClose={() => feedbackDialog.close()} title="Send feedback" width="lg">
	{#if sent}
		<p class="thanks">
			Thanks. Your note reached the team.{#if email.trim()} We will write to {email.trim()} when we have an answer.{/if}
		</p>
	{:else}
		<!-- svelte-ignore a11y_no_static_element_interactions -->
		<div class="form" onpaste={onPaste} onkeydown={onKey}>
			<p class="lede">Tell us what broke, what confused you or what you want. It goes to the Virtues team.</p>

			<div class="kinds" role="group" aria-label="What kind of note this is">
				{#each FEEDBACK_KINDS as k (k.value)}
					<Chip selected={kind === k.value} onclick={() => (kind = k.value)}>{k.label}</Chip>
				{/each}
			</div>

			<Textarea bind:value={note} label="What happened?" placeholder="A sentence is enough." rows={5} delight={false} />

			<div class="adds">
				<p class="adds-head">Add to it</p>

				<div class="add">
					<div class="add-text">
						<span>A picture</span>
						<span class="hint">Choose a screenshot, or paste one here. Look at it before you send: it goes as it is.</span>
					</div>
					{#if pictureUrl}
						<img class="thumb" src={pictureUrl} alt="What you added" />
						<Button variant="ghost" onclick={() => setPicture(null)}>Remove</Button>
					{:else}
						<Button variant="secondary" onclick={() => fileInput?.click()}>Choose</Button>
					{/if}
					<input bind:this={fileInput} class="file" type="file" accept={PICTURE_TYPES.join(',')} onchange={choosePicture} tabindex="-1" aria-hidden="true" />
				</div>

				<div class="add">
					<label class="check">
						<input type="checkbox" bind:checked={includeLog} />
						<span class="add-text">
							<span>Your server's recent errors</span>
							<span class="hint">The error lines from its log. It helps most when something broke.</span>
						</span>
					</label>
					<Button variant="ghost" onclick={() => void showLog()}>{logShown ? 'Hide' : 'See it'}</Button>
				</div>
				{#if logShown}
					<pre class="log">{log === null ? 'Reading the log...' : log || 'Your server has logged no errors lately, so nothing would be added.'}</pre>
				{/if}

				<Input bind:value={email} type="email" label="Email for a reply" placeholder="Leave empty for no reply" />
			</div>

			{#if always}
				<p class="always">
					Always sent with your note: the app version ({always.version}){#if always.page}, the kind of page you are on ({always.page}){/if} and your browser.
				</p>
			{/if}

			{#if err}<p class="err" role="alert">{err}</p>{/if}
		</div>
	{/if}

	{#snippet footer()}
		{#if sent}
			<Button variant="secondary" onclick={() => feedbackDialog.close()}>Done</Button>
		{:else}
			<Button variant="ghost" onclick={() => feedbackDialog.close()}>Cancel</Button>
			<Button onclick={() => void send()} disabled={!note.trim()} loading={sending}>Send</Button>
		{/if}
	{/snippet}
</Modal>

<style>
	.form {
		display: flex;
		flex-direction: column;
		gap: 16px;
	}

	.lede,
	.hint,
	.always {
		margin: 0;
		color: var(--color-foreground-subtle);
		font-size: var(--text-small);
		line-height: 1.45;
	}

	.kinds {
		display: flex;
		flex-wrap: wrap;
		gap: 6px;
	}

	.adds {
		display: flex;
		flex-direction: column;
		gap: 12px;
	}

	.adds-head {
		margin: 0;
		color: var(--color-foreground-muted);
		font-size: var(--text-small);
	}

	.add {
		display: flex;
		align-items: flex-start;
		gap: 12px;
	}

	.add-text {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: 4px;
		min-width: 0;
		font-size: var(--text-label);
	}

	.check {
		display: flex;
		flex: 1;
		align-items: flex-start;
		gap: 12px;
		min-width: 0;
		cursor: pointer;
	}

	.check input {
		margin: 4px 0 0;
		accent-color: var(--color-primary);
	}

	.thumb {
		width: 84px;
		height: 52px;
		flex-shrink: 0;
		border: 1px solid var(--color-border-strong);
		border-radius: var(--radius-sm);
		object-fit: cover;
	}

	.file {
		display: none;
	}

	.log {
		max-height: 160px;
		margin: 0;
		padding: 8px 12px;
		overflow: auto;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-md);
		background: var(--color-surface-elevated);
		color: var(--color-foreground-muted);
		font-family: var(--font-mono);
		font-size: var(--text-caption);
		line-height: 1.45;
		white-space: pre-wrap;
		word-break: break-word;
	}

	.always {
		padding-top: 12px;
		border-top: 1px solid var(--color-border-subtle);
		font-size: var(--text-caption);
	}

	.err {
		margin: 0;
		color: var(--color-error);
		font-size: var(--text-small);
	}

	.thanks {
		margin: 0;
		font-family: var(--font-serif);
		font-size: var(--text-lead);
		line-height: 1.45;
	}
</style>
