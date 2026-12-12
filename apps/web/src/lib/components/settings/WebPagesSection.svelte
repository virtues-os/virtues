<script lang="ts">
	/**
	 * Settings · This Mac · Web pages: the Mac app as your default browser,
	 * and browser extensions (agents/plan/mac-browser-plan.md, slices 6 and 7).
	 * Both live in the Mac app, so they are set here, not on your server.
	 */
	import { onMount } from 'svelte';
	import Button from '$lib/components/Button.svelte';
	import TextAction from '$lib/components/TextAction.svelte';
	import SettingRow from '$lib/components/settings/SettingRow.svelte';
	import Switch from '$lib/components/settings/Switch.svelte';
	import { webPages } from '$lib/stores/webPages.svelte';
	import { webPage } from '$lib/tauri/webPages';

	let address = $state('');
	const ext = $derived(webPages.extensions);

	onMount(() => {
		void webPage({ cmd: 'default_browser' });
		void webPage({ cmd: 'extensions_list' });
		// macOS asks you to confirm in its own dialog; check again after it.
		const again = () => void webPage({ cmd: 'default_browser' });
		window.addEventListener('focus', again);
		return () => window.removeEventListener('focus', again);
	});

	function add() {
		if (!address.trim()) return;
		webPages.addExtension(address.trim());
		address = '';
	}
</script>

<section class="group" id="setting-web-pages">
	<h2 class="settings-label">Web pages</h2>
	<SettingRow
		id="default-browser"
		label="Default browser"
		help={webPages.isDefaultBrowser
			? 'Links you open in other apps open here as web pages.'
			: 'Links you open in other apps open in another browser.'}
	>
		{#if webPages.isDefaultBrowser}
			<span class="answer">Virtues</span>
		{:else}
			<Button variant="secondary" onclick={() => void webPage({ cmd: 'make_default_browser' })}>
				Make Virtues your default browser
			</Button>
		{/if}
	</SettingRow>
	<SettingRow
		id="web-extensions"
		label="Extensions"
		help={ext.unavailable
			? 'Extensions need macOS 15.4 or later.'
			: 'Chrome Web Store extensions, for web pages you open after turning them on.'}
	>
		<Switch
			checked={ext.on}
			label="Extensions"
			disabled={ext.unavailable}
			onchange={(on) => webPages.setExtensions(on)}
		/>
	</SettingRow>
	{#if ext.on}
		<SettingRow
			id="web-extensions-add"
			label="Add an extension"
			help="Open an extension's page in the Chrome Web Store and choose Add to Virtues, or paste its address here. You see what it asks to do before it is added. Updates come in on their own; one that asks for more waits for you."
			forId="extension-address"
			block
		>
			<p class="get">
				<TextAction onclick={() => webPages.openNew('https://chromewebstore.google.com/category/extensions')}
					>Get extensions</TextAction
				>
			</p>
			<form
				class="add"
				onsubmit={(e) => {
					e.preventDefault();
					add();
				}}
			>
				<input
					id="extension-address"
					class="field"
					bind:value={address}
					placeholder="chromewebstore.google.com/detail/…"
					spellcheck="false"
					autocapitalize="off"
				/>
				<Button variant="secondary" type="submit" disabled={!address.trim()}>Add</Button>
			</form>
			{#if webPages.extensionError}<p class="note">{webPages.extensionError}</p>{/if}
			{#each ext.list as x (x.id)}
				<div class="ext">
					{#if x.icon}<img src={x.icon} alt="" width="16" height="16" />{/if}
					<span class="ext-name">{x.name}</span>
					{#if x.version}<span class="ext-version">{x.version}</span>{/if}
					{#if x.update}
						<TextAction onclick={() => webPages.addExtension(x.id)}>Update to {x.update}</TextAction>
					{/if}
					<TextAction onclick={() => void webPage({ cmd: 'extension_remove', ext: x.id })}>Remove</TextAction>
				</div>
			{/each}
		</SettingRow>
	{/if}
</section>

<style>
	.answer {
		color: var(--color-foreground-muted);
		font-size: 13px;
	}

	.add {
		display: flex;
		gap: 8px;
		align-items: center;
	}

	.field {
		flex: 1;
		min-width: 0;
		height: 32px;
		padding: 0 8px;
		border: 1px solid var(--color-border);
		border-radius: var(--radius-md);
		background: var(--surface-elevated, var(--surface));
		color: var(--color-foreground);
		font-size: 13px;
	}

	.note {
		margin: 8px 0 0;
		font-size: 13px;
		color: var(--color-foreground-muted);
	}

	.get {
		margin: 0 0 8px;
		font-size: 13px;
	}

	.ext-name {
		flex: 1;
		min-width: 0;
	}

	.ext-version {
		color: var(--color-foreground-muted);
	}

	.ext {
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 8px 0;
		font-size: 13px;
		border-bottom: 1px solid var(--color-border);
	}
</style>
