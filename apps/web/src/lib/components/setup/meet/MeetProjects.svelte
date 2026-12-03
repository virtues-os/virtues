<!--
	Start with these projects: the step after Meet yourself's wall. Each
	ordinary project your server suggested, with what it rests on and a box to
	start it. A project you check shows its first tasks (from the compose
	step, each from a record in the project's evidence), all kept until you
	uncheck one.

	Nothing becomes a project until you check it. "Open Virtues" starts each
	checked project with the tasks you kept (POST /api/project-suggestions/:id/
	accept with `task_ids`), then goes into the app on Projects. A project you
	leave unchecked stays a suggestion in the Inbox. "Not now" goes in
	without starting any. No task here has a date or a deadline.
-->
<script lang="ts">
	import { SvelteMap, SvelteSet } from "svelte/reactivity";
	import { ApiError, acceptProjectSuggestion, type SetupTaskProposal, type ProjectSuggestion } from "$lib/api/client";

	interface Props {
		ordinary: ProjectSuggestion[];
		/** First tasks by suggestion id. */
		tasks: Record<string, SetupTaskProposal[]>;
		/** Into the app at `to`, through the Setup gate's release. */
		onenter: (to: string) => void;
		entering?: boolean;
	}

	let { ordinary, tasks, onenter, entering = false }: Props = $props();

	const picked = new SvelteSet<string>();
	/** Tasks unchecked inside a checked project. */
	const dropped = new SvelteSet<string>();
	const errors = new SvelteMap<string, string>();
	let starting = $state(false);

	function toggle(id: string, on: boolean) {
		if (on) picked.add(id);
		else picked.delete(id);
		errors.delete(id);
	}
	function toggleTask(id: string, keep: boolean) {
		if (keep) dropped.delete(id);
		else dropped.add(id);
	}

	const anyPicked = $derived(picked.size > 0);

	async function start() {
		if (starting) return;
		starting = true;
		errors.clear();
		const chosen = ordinary.filter((s) => picked.has(s.id));
		const results = await Promise.allSettled(
			chosen.map((s) =>
				acceptProjectSuggestion(
					s.id,
					(tasks[s.id] ?? []).filter((t) => !dropped.has(t.id)).map((t) => t.id),
				),
			),
		);
		results.forEach((r, i) => {
			if (r.status === "rejected") {
				const e = r.reason;
				errors.set(
					chosen[i].id,
					e instanceof ApiError && e.status === 400 && e.message ? e.message : "Your server couldn't start this project. Try again.",
				);
			}
		});
		starting = false;
		if (!errors.size) onenter(chosen.length ? "/projects" : "/chat");
		else for (const [i, r] of results.entries()) if (r.status === "fulfilled") picked.delete(chosen[i].id);
	}
</script>

{#snippet row(s: ProjectSuggestion)}
	<li class="row">
		<input
			id="meet-t-{s.id}"
			type="checkbox"
			checked={picked.has(s.id)}
			onchange={(e) => toggle(s.id, e.currentTarget.checked)}
			disabled={starting}
		/>
		<div class="row-words">
			<label class="row-name" for="meet-t-{s.id}">{s.name}</label>
			<p class="row-line">{s.brief}</p>
			{#if picked.has(s.id) && tasks[s.id]?.length}
				<div class="tasks">
					<span class="tasks-k">First tasks</span>
					<ul>
						{#each tasks[s.id] as t (t.id)}
							<li>
								<input
									id="meet-k-{t.id}"
									type="checkbox"
									checked={!dropped.has(t.id)}
									onchange={(e) => toggleTask(t.id, e.currentTarget.checked)}
									disabled={starting}
								/>
								<label for="meet-k-{t.id}">{t.title} <span class="from">· {t.from_label}</span></label>
							</li>
						{/each}
					</ul>
				</div>
			{/if}
			{#if errors.has(s.id)}<p role="alert" class="row-error">{errors.get(s.id)}</p>{/if}
		</div>
	</li>
{/snippet}

<div class="projects">
	<section class="lq sheet" aria-labelledby="meet-projects-title">
		<h1 id="meet-projects-title">Start with these projects</h1>
		<p class="lead">
			Your server found these in your last month. Start the ones you want, and keep the first tasks that help. You can start
			more later in Projects.
		</p>

		<ul class="rows">
			{#each ordinary as s (s.id)}{@render row(s)}{/each}
		</ul>

		<div class="ways">
			<button type="button" class="later" onclick={() => onenter("/chat")} disabled={entering || starting}>Not now</button>
			<button type="button" class="go" onclick={start} disabled={entering || starting}>{anyPicked ? "Start and open Virtues" : "Open Virtues"}</button>
		</div>
	</section>
</div>

<style>
	.projects {
		box-sizing: border-box;
		min-height: 100vh;
		display: flex;
		align-items: center;
		justify-content: center;
		padding: max(48px, calc(env(safe-area-inset-top) + 16px)) 16px 40px;
		color: var(--color-foreground);
	}
	.sheet {
		box-sizing: border-box;
		width: min(860px, 100%);
		padding: 40px 48px 28px;
		border-radius: var(--radius-xl);
	}
	h1 {
		margin: 0;
		font-family: var(--font-serif);
		font-weight: 400;
		font-size: 40px;
		line-height: 48px;
	}
	.lead {
		margin: 8px 0 20px;
		font-size: var(--text-label);
		line-height: 21px;
		color: var(--color-foreground-subtle);
	}
	.rows {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.row {
		display: flex;
		gap: 12px;
		padding: 16px 0;
		border-top: 1px solid color-mix(in srgb, var(--color-foreground) 9%, transparent);
	}
	.row > input,
	.tasks input {
		flex: none;
		accent-color: var(--color-foreground);
		cursor: pointer;
	}
	.row > input {
		width: 18px;
		height: 18px;
		margin: 4px 0 0;
	}
	.row-words {
		flex: 1;
		min-width: 0;
	}
	/* Setup's stylesheet gives labels a bottom margin; these sit tight. */
	.row-name,
	.tasks label {
		margin: 0;
	}
	.row-name {
		display: block;
		font-family: var(--font-serif);
		font-size: var(--text-heading);
		line-height: 28px;
		cursor: pointer;
	}
	.row-line {
		margin: 0;
		font-size: var(--text-small);
		line-height: 20px;
		color: var(--color-foreground-muted);
	}
	.tasks {
		margin-top: 8px;
	}
	.tasks-k {
		font-size: var(--text-caption);
		color: var(--color-foreground-subtle);
	}
	.tasks ul {
		margin: 4px 0 0;
		padding: 0;
		list-style: none;
	}
	.tasks li {
		display: flex;
		gap: 8px;
		align-items: flex-start;
		padding: 6px 0;
		font-size: var(--text-label);
		line-height: 20px;
	}
	.tasks input {
		width: 14px;
		height: 14px;
		margin: 4px 0 0;
	}
	.tasks label {
		cursor: pointer;
	}
	.from {
		color: var(--color-foreground-subtle);
	}
	.row-error {
		margin: 6px 0 0;
		font-size: var(--text-small);
		color: var(--color-error);
	}
	.ways {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 16px;
		margin-top: 12px;
		padding-top: 16px;
		border-top: 1px solid color-mix(in srgb, var(--color-foreground) 9%, transparent);
	}
	.later {
		padding: 0;
		border: 0;
		background: none;
		font: inherit;
		font-size: var(--text-label);
		color: var(--color-primary);
		cursor: pointer;
	}
	.go {
		min-width: 200px;
		min-height: 46px;
		padding: 0 22px;
		border: 0;
		border-radius: var(--radius-full);
		background: var(--color-foreground);
		color: var(--color-surface);
		font: inherit;
		font-size: 15px;
		cursor: pointer;
	}
	.go:disabled,
	.later:disabled {
		opacity: 0.6;
	}
	@media (max-width: 720px) {
		.sheet {
			padding: 28px 20px 20px;
		}
		h1 {
			font-size: var(--text-title);
			line-height: 44px;
		}
	}
</style>
