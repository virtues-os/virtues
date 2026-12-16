/**
 * API Client for Rust Core Library
 *
 * All calls to /api/* are proxied to Rust backend (localhost:8000)
 * via Vite proxy (see vite.config.ts).
 */

import type { BookmarkPiece } from '$lib/bookmarks/api';
import type { Morning } from '$lib/morning/morning';
import { sanitizeUrl } from '$lib/utils/urlUtils';

import { noteRequestId } from '$lib/log';
import { backendUrl } from '$lib/config/backend';
import { isTauri } from '$lib/utils/platform';
import { shellSupports } from '$lib/tauri/bridge';
import { boxApiVersion } from '$lib/boxApi';

const API_BASE = '/api';

// ============================================================================
// Shared request layer
// ============================================================================

/**
 * Error thrown by the shared `request()` helper when a response is not ok.
 * Carries the HTTP `status` so callers can branch on it (e.g. 402 = wallet
 * expired / subscription lapsed, 401 = unknown key) instead of parsing a
 * stringified statusText. `body` holds the parsed JSON error payload when the
 * server returned one.
 */
export class ApiError extends Error {
	readonly status: number;
	readonly body: unknown;
	/**
	 * The box's `x-request-id` for the request that failed.
	 *
	 * This is the join. The box stamps every request with an id, puts it on a
	 * span so all of its own log lines inherit it, and returns it in this
	 * header. Carrying it on the error means a client report about a failure
	 * and the server-side lines that explain it end up on the same key —
	 * without it, the two halves of an incident can only be matched by
	 * guessing from timestamps.
	 */
	readonly requestId?: string;
	constructor(status: number, message: string, body?: unknown, requestId?: string) {
		super(message);
		this.name = 'ApiError';
		this.status = status;
		this.body = body;
		this.requestId = requestId;
	}
}

type QueryValue = string | number | boolean | null | undefined;

/**
 * A signal that aborts after `ms`, as `AbortSignal.timeout` does. That one is
 * missing before Safari 16, and the app still runs on iOS 15 and older macOS.
 */
export function deadline(ms: number): AbortSignal {
	if (typeof AbortSignal.timeout === 'function') return AbortSignal.timeout(ms);
	const c = new AbortController();
	setTimeout(() => c.abort(new DOMException('The operation timed out.', 'TimeoutError')), ms);
	return c.signal;
}

/**
 * How long a GET may take when the caller passes no signal of its own. A
 * request stalled on the relay otherwise never settles, and a poll that waits
 * on it (an `inflight` latch) stops for good. POSTs have no default: some wait
 * on a model for longer than this.
 */
const GET_DEADLINE_MS = 30_000;

/** A response read to text, so callers sharing one fetch each parse their own copy. */
interface ReadResponse {
	ok: boolean;
	status: number;
	statusText: string;
	requestId?: string;
	text: string;
}

/**
 * GETs in flight, by URL. Components and stores that mount together ask for
 * the same endpoint at once (the profile, the assistant profile), and each
 * used to pay a round trip. A second identical GET while the first is out
 * waits on it instead. Only the text is shared: each caller parses its own
 * object, so one store changing its copy cannot reach another's.
 */
const inflightGets = new Map<string, Promise<ReadResponse>>();

/**
 * GETs started ahead of need by {@link prefetchGet}, by URL. Every identical
 * GET through `request()` in the next `PREFETCH_TTL_MS` takes the answer: a
 * hover card and the page it opens can both ask for the same record. Each
 * entry is deleted when that time runs out, so rows hovered and never opened
 * leave nothing behind, and any write clears them all, for the same reason a
 * write ends `inflightGets` sharing.
 */
const prefetchedGets = new Map<string, Promise<ReadResponse>>();
const PREFETCH_TTL_MS = 5_000;

function apiUrl(path: string, query?: Record<string, QueryValue>): string {
	let url = `${API_BASE}${path}`;
	if (query) {
		const qs = new URLSearchParams();
		for (const [key, value] of Object.entries(query)) {
			if (value !== undefined && value !== null) qs.set(key, String(value));
		}
		const q = qs.toString();
		if (q) url += `?${q}`;
	}
	return url;
}

/**
 * Start a GET that a view is about to make, so its answer is waiting when the
 * view asks (see `$lib/tabs/prefetch`). Only GETs: a write must happen when
 * the person acts, never on a hover. Does nothing when the same GET was
 * prefetched within the last few seconds. Errors are dropped here; the
 * view's own request sees them.
 */
export function prefetchGet(path: string, query?: Record<string, QueryValue>): void {
	const url = apiUrl(path, query);
	if (prefetchedGets.has(url)) return;
	// A GET already out (a hover card's) is kept as the prefetch, so the page
	// it opens can still use its answer after it settles.
	const pending = inflightGets.get(url) ?? readResponse(url, { signal: deadline(GET_DEADLINE_MS) });
	prefetchedGets.set(url, pending);
	const forget = () => {
		if (prefetchedGets.get(url) === pending) prefetchedGets.delete(url);
	};
	setTimeout(forget, PREFETCH_TTL_MS);
	// A failed answer is not kept: the next GET asks the server again.
	pending.then((res) => {
		if (!res.ok) forget();
	}, forget);
}

async function readResponse(url: string, init?: RequestInit): Promise<ReadResponse> {
	const res = await fetch(url, init);
	// Remember it whether or not this request failed: an error thrown LATER,
	// or an uncaught exception with no request of its own, still wants the
	// most recent one as a hint. See `noteRequestId`.
	const requestId = res.headers.get('x-request-id') ?? undefined;
	if (requestId) noteRequestId(requestId);
	let text = '';
	try {
		text = res.status === 204 ? '' : await res.text();
	} catch (e) {
		// A body that failed to read is a failed request when it was meant to
		// succeed; an error response keeps its status either way.
		if (res.ok) throw e;
	}
	return { ok: res.ok, status: res.status, statusText: res.statusText, requestId, text };
}

/**
 * Core fetch wrapper for JSON endpoints under `/api`. Serializes an optional
 * query object, throws {@link ApiError} (with status) on non-2xx, and returns
 * the parsed JSON body (or `undefined` for empty/204 responses).
 *
 * A GET without its own signal gets a 30s deadline, and joins an identical GET
 * already in flight (see `inflightGets`) or one {@link prefetchGet} started a
 * moment ago.
 *
 * Not for binary/blob endpoints or progress-tracked uploads — those keep their
 * own `fetch`/XHR (see uploadMedia, downloadDriveFile).
 */
export async function request<T>(
	path: string,
	init?: RequestInit & { query?: Record<string, QueryValue> },
): Promise<T> {
	const url = apiUrl(path, init?.query);

	const { query: _query, ...fetchInit } = init ?? {};
	const isGet = (fetchInit.method ?? 'GET').toUpperCase() === 'GET';
	let res: ReadResponse;
	// A write ends sharing: a GET that starts after it must not take the
	// answer of one that started before it and read the old state.
	if (!isGet) {
		inflightGets.clear();
		prefetchedGets.clear();
	}
	if (isGet && !fetchInit.signal && fetchInit.body == null) {
		// Headers would make two GETs differ; the shared ones are header-free.
		const shareable = fetchInit.headers == null;
		let pending = shareable ? inflightGets.get(url) : undefined;
		if (!pending) {
			pending =
				(shareable ? prefetchedGets.get(url) : undefined) ??
				readResponse(url, { ...fetchInit, signal: deadline(GET_DEADLINE_MS) });
			if (shareable) {
				inflightGets.set(url, pending);
				const forget = () => {
					if (inflightGets.get(url) === pending) inflightGets.delete(url);
				};
				pending.then(forget, forget);
			}
		}
		res = await pending;
	} else {
		res = await readResponse(url, fetchInit);
	}

	if (!res.ok) {
		let body: unknown;
		let message = res.statusText || `HTTP ${res.status}`;
		if (res.text) {
			try {
				body = JSON.parse(res.text);
				const parsed = body as { error?: string; message?: string };
				message = parsed?.error || parsed?.message || message;
			} catch {
				body = res.text;
				message = res.text;
			}
		}
		throw new ApiError(res.status, message, body, res.requestId);
	}

	return (res.text ? JSON.parse(res.text) : undefined) as T;
}

/**
 * GET a JSON endpoint, with an optional query object. `priority: 'low'` is for
 * what no first screen shows: the browser opens at most six connections to the
 * box (and to the apps' loopback proxy), so on a cold start over the relay a
 * request waits its turn, and a low one waits behind the sidebar's and the
 * chat's.
 */
export function apiGet<T>(
	path: string,
	query?: Record<string, QueryValue>,
	opts?: { priority?: RequestPriority },
): Promise<T> {
	return request<T>(path, { query, priority: opts?.priority });
}

/** Send a JSON body (POST/PUT/PATCH/DELETE) and parse the JSON response. */
export function apiSend<T>(method: string, path: string, jsonBody?: unknown): Promise<T> {
	return request<T>(path, {
		method,
		headers: jsonBody !== undefined ? { 'Content-Type': 'application/json' } : undefined,
		body: jsonBody !== undefined ? JSON.stringify(jsonBody) : undefined,
	});
}

// ============================================================================
// Owner proof (virtues-core/src/api/owner_proof.rs)
// ============================================================================

/**
 * A few routes need a fresh signature from the Virtues app itself, because any
 * process on a paired Mac reaches the box as that Mac through the app's
 * loopback port, and only the app holds the device's key: revealing a password
 * or a key, adding a device or minting a pair code, changing the AI key or auto
 * top-up, and the terminal. {@link apiSendProven} and {@link requestProven}
 * call the ordinary routes; the terminal socket takes {@link ownerProof}
 * directly.
 *
 * The box issues a one-time nonce, and the app signs it with the method and
 * path (`plugin:reach|owner_proof_sign`); the key never reaches this page.
 * Outside the app, in a browser on `make dev`, nothing can sign and no header
 * goes out, and the box's console needs none. A server too old to issue a
 * nonce answers 404 and does not ask for a proof.
 *
 * An app too old to sign gets an error saying to update it, and nothing goes
 * to the box. Sent unsigned, the request would only come back refused.
 *
 * `path` is the whole path the box sees, such as `/ws/terminal`. The result is
 * the proof's value, or null when no proof goes out.
 */
export async function ownerProof(method: string, path: string): Promise<string | null> {
	if (!isTauri) return null;
	let nonce: string;
	try {
		({ nonce } = await apiSend<{ nonce: string }>('POST', '/owner-proof/nonce'));
	} catch (e) {
		if (e instanceof ApiError && e.status === 404) return null;
		throw e;
	}
	const { invoke } = await import('@tauri-apps/api/core');
	try {
		return await invoke<string>('plugin:reach|owner_proof_sign', { method, path, nonce });
	} catch (e) {
		// The surface is asked only after the signing failed, so an app that
		// signs is never told to update. That includes a shell that cannot
		// report its surface (Android's capabilities don't allow the command).
		if (!(await shellSupports(OWNER_PROOF_SURFACE))) {
			throw new ApiError(403, "Update the Virtues app to do this. This version can't sign the check your server asks for.");
		}
		throw new Error(e instanceof Error ? e.message : String(e));
	}
}

/**
 * The owner proof header for `method` on `path` under `/api`, or none where
 * {@link ownerProof} returns none.
 */
async function ownerProofHeaders(method: string, path: string): Promise<Record<string, string>> {
	const proof = await ownerProof(method, `${API_BASE}${path}`);
	return proof ? { 'X-Virtues-Owner-Proof': proof } : {};
}

/** The surface that added `owner_proof_sign` (lib.rs `COMMAND_SURFACE_VERSION`). */
const OWNER_PROOF_SURFACE = 15;

/**
 * A server from before the owner proof still asks for a `virtues sudo`
 * approval on the AI key and on imports, and this app no longer sends one.
 * The owner sees what to do; the server's own words stay on `body` with the
 * request id, for support.
 */
function explainOldServer(e: unknown): unknown {
	if (!(e instanceof ApiError) || !/sudo/i.test(e.message)) return e;
	return new ApiError(
		e.status,
		'Your server is older than this app and still asks for an approval at its command line. Update your server, then try again.',
		e.body,
		e.requestId,
	);
}

/** {@link apiSend} for a route that needs the app's owner proof. */
export function apiSendProven<T>(method: string, path: string, jsonBody?: unknown): Promise<T> {
	return requestProven<T>(method, path, {
		headers: jsonBody !== undefined ? { 'Content-Type': 'application/json' } : {},
		body: jsonBody !== undefined ? JSON.stringify(jsonBody) : undefined,
	});
}

/** {@link request} for a route that needs the app's owner proof, with any body. */
export async function requestProven<T>(
	method: string,
	path: string,
	init: { headers?: Record<string, string>; body?: BodyInit } = {},
): Promise<T> {
	const send = async (): Promise<{ result: T } | { error: unknown; proved: boolean }> => {
		const headers = { ...init.headers, ...(await ownerProofHeaders(method, path)) };
		try {
			const result = await request<T>(path, { method, headers, body: init.body });
			return { result };
		} catch (error) {
			return { error, proved: 'X-Virtues-Owner-Proof' in headers };
		}
	};
	let sent = await send();
	// A signed proof refused once is most often a nonce the server lost when
	// it restarted. One fresh try settles it; a real refusal repeats.
	if ('error' in sent && sent.proved && isOwnerProofRefusal(sent.error)) sent = await send();
	if ('error' in sent) throw explainOldServer(sent.error);
	return sent.result;
}

function isOwnerProofRefusal(e: unknown): boolean {
	return (
		e instanceof ApiError &&
		e.status === 403 &&
		(e.body as { code?: string } | undefined)?.code === 'owner_proof_required'
	);
}

// ============================================================================
// Actions — new schema (post cutover + PR 2 endpoints)
// ============================================================================

export type SkillTrigger = 'cron' | 'manual' | 'tool' | 'api' | 'webhook' | 'message' | 'data' | 'after';

/** A data trigger: the skill starts on rows in one of your data tables. */
export interface SkillWatch {
	table: string;
	/** `new` rows, a time `before` each row starts, or a time after it ends. */
	kind: 'new' | 'before' | 'after_end';
	minutes: number;
	/** The table as a person says it, "calendar events". */
	label: string;
}

export interface SkillRun {
	id: string;
	skill_id: string | null;
	/** `budget_exceeded` is not a failure: a spend ceiling the owner set in
	 *  `config.limits` was reached, so the run stopped deliberately. It stays
	 *  out of the needs-attention strip for that reason. */
	status: 'running' | 'success' | 'error' | 'cancelled' | 'skipped' | 'budget_exceeded';
	started_at: string;
	completed_at: string | null;
	records_processed: number;
	error: string | null;
	trigger: SkillTrigger;
	result_summary: string | null;
	/** What the user said, for `message` runs. This plus `result_summary` is
	 *  the exchange — the conversation lives on the run, not in a chat. */
	message: string | null;
	/** What this run spent with the model, in micros-USD — summed from the
	 *  gateway's authoritative per-call figures. Zero for runs that called no
	 *  model, and for every run recorded before spend was attributed. */
	cost_micros: number;
	/** What the run reached through its egress proxy, one entry per host.
	 *  Empty for a run with no network. */
	requests: HostRequests[];
	created_at: string;
}

/** Requests to one host through a skill run's egress proxy. */
export interface HostRequests {
	host: string;
	requests: number;
	/** How many the proxy refused. */
	refused: number;
	sent_bytes: number;
	received_bytes: number;
}

export interface SkillLastRun {
	status: string;
	started_at: string | null;
	completed_at?: string | null;
	records_processed: number | null;
	error: string | null;
	summary?: string | null;
}

/**
 * Which of the four things made this skill — the facet lists and filters use.
 *
 * Derived server-side, not stored: `owner` is the write-authority field
 * (reconcile overwrites and GCs `system` rows, leaves `user`/`ai` alone), and
 * every source fan-out row is `system` under it. Faceting on `owner` therefore
 * files a Gmail sync with the embedding indexer; `origin` splits them.
 */
export type SkillOrigin = 'source' | 'system' | 'user' | 'ai';

/**
 * What the server calls a skill's row. The app asks only whether it is
 * `server_task` (`isServerTask` in lib/skills/kind.ts). `site` is what the
 * server sends for a skill with a view, which the app reads through `hasView`.
 */
export type SkillKind = 'site' | 'server_task' | 'skill';

export interface Skill {
	id: string;
	owner: 'system' | 'user' | 'ai';
	name: string;
	/** The skill's one-sentence intent, from its SKILL.md — what it is for,
	 *  in the user's terms. The list row's plain-English line and the detail
	 *  headline. */
	description: string | null;
	agent: string | null;
	schedule: string | null;
	enabled: boolean;
	config: Record<string, unknown>;
	triggers: SkillTrigger[];
	/** Its data trigger, when its file has one. */
	watch?: SkillWatch | null;
	memory: string | null;
	/** Set when the skill is one source connection's fan-out (OAuth/API-key). */
	credential_id: string | null;
	/** Set when the skill is one paired device's ingest webhook (iOS/Mac). */
	device_id: string | null;
	origin: SkillOrigin;
	/** The server's word for the row. Read it through `isServerTask`. */
	kind: SkillKind;
	/** Polyglot escape: explicit argv to spawn instead of resolving a Cargo
	 *  binary by `function_name`. Null when the action uses the function_name
	 *  shortcut. */
	command: string[] | null;
	/** A shipped skill you changed: its prompt or schedule is yours, kept
	 *  apart from the shipped file so a shipped fix still reaches the rest.
	 *  `reset` in a patch returns it to what ships. */
	has_override?: boolean;
	/** The parts of that change that could not apply, one sentence each.
	 *  The rest of the change still applies. */
	override_notes?: string[];
	/** Lifecycle: null = forever · "once" = archive after first success ·
	 *  anything else = SQL boolean checked after each success. */
	until: string | null;
	/** Set when the lifecycle completed; archived skills are disabled. */
	archived_at: string | null;
	/** The scheduled slot this skill currently owes. Null when it has no
	 *  schedule, or the scheduler has not seen it yet. Far enough in the past
	 *  means it was expected and didn't run. */
	next_due_at: string | null;
	/** The last scheduled slot actually handled — fired, or consciously
	 *  skipped. Not the same as the last run's `started_at`: a catch-up run at
	 *  07:12 handles the 06:00 slot. */
	last_slot_at: string | null;
	/** Whether the skill has a view (`view.html`, or the older `face/` folder), as every server sends it. Read it through `hasView`. */
	has_face: boolean;
	/** The same fact under its current name, from a server at API version 28 or above. Read it through `hasView`. */
	has_view?: boolean;
	/** The named keys the skill declares (`secrets` in its manifest), each
	 *  with whether the owner has set it. Names only. On the one-skill
	 *  response; absent from list rows and from boxes older than the field. */
	secrets?: { name: string; is_set: boolean }[];
	/** What a person can set on the skill (`settings` in its file), each with
	 *  its own value or null. On the one-skill response only. */
	settings?: SkillSettingField[];
	/** One sentence for each stored setting value the skill no longer uses. */
	settings_notes?: string[];
	/** The last 10 run statuses, newest first — the card's pulse. Comes with
	 *  the row so the list does not fetch it per skill. */
	pulse: SkillRun['status'][];
	/** What the latest run that left something said. For a prompt, the
	 *  model's answer; for a program, the summary it wrote. */
	last_success_summary: string | null;
	/** The title of the page that run wrote, when it wrote one. */
	last_success_page?: string | null;
	/** LLM spend charged to this skill over the last 7 days, in micros-USD.
	 *  0 for everything deterministic, which is most of them. `null` means the
	 *  box could not read it — NOT that it was free; render those differently
	 *  from a real zero or the column quietly reassures. */
	spend_week_micros: number | null;
	created_at: string;
	updated_at: string;
	last_run: SkillLastRun | null;
}

export interface SkillDetail extends Skill {
	recent_runs?: SkillRun[];
}

/**
 * A token for one skill's view. `surface` is where the view is shown, as
 * `virtues.surface` says it: empty in the app's pane, `background` behind a
 * new chat. A token for the pane may also write the skill's own tables
 * (API 30). `links` are the websites the view may open (API 29).
 */
export async function mintViewToken(
	skillId: string,
	surface: '' | 'background'
): Promise<{ token: string; expires_in_seconds: number; links?: string[] }> {
	return request(`/skills/${encodeURIComponent(skillId)}/view-token`, { query: { surface } });
}

/**
 * A server from before `/api/skills` listed skills answers this path with the
 * composer menu, an object, and a 200. Every caller filters the result, so
 * anything but a list is a failed request here.
 */
export async function listSkills(): Promise<Skill[]> {
	const list = await apiGet<unknown>('/skills');
	if (!Array.isArray(list)) {
		throw new Error('Your server sent no list of skills. It may be older than this app.');
	}
	return list as Skill[];
}

export function getSkill(id: string): Promise<Skill> {
	return apiGet<Skill>(`/skills/${encodeURIComponent(id)}`);
}

// ─────────────────────────────────────────────────────────────────────────────
// Local content search (⌘K)
// ─────────────────────────────────────────────────────────────────────────────

/** One content hit — a matched chunk inside an indexed record. */
export interface LocalSearchHit {
	ontology: string;
	record_id: string;
	score: number;
	title: string | null;
	preview: string | null;
	author: string | null;
	timestamp: string | null;
}

export interface LocalSearchResponse {
	hits: LocalSearchHit[];
	/** Echoed back so callers can drop responses that lost a race. */
	query: string;
}

/**
 * Content search across everything the box has indexed. Never leaves the box —
 * `searchWeb` (Exa) is the separate, explicit thing.
 *
 * POST, not GET: the query is what someone is searching their own life for, and
 * a GET would put it in the URL, browser history, and every access log along the
 * way.
 */
export function searchLocal(
	q: string,
	opts: { limit?: number; signal?: AbortSignal } = {},
): Promise<LocalSearchResponse> {
	return request<LocalSearchResponse>('/search/local', {
		method: 'POST',
		headers: { 'Content-Type': 'application/json' },
		body: JSON.stringify({ q, limit: opts.limit }),
		signal: opts.signal,
	});
}

/** Settings → Search. Mirrors `api::search_status::SearchStatus`. */
export interface SearchStatus {
	mode: 'bundled' | 'manual' | 'unknown' | string;
	embed_url: string;
	/** Whether the embedding server is on your network. A public one receives
	 *  the text of everything your server indexes. */
	embed_locality: 'local' | 'public' | 'unknown';
	index_model: string | null;
	index_dims: number | null;
	/** A move to another model, built in the background while search keeps
	 *  using the current one. `done` of `total` chunks have new vectors. */
	model_change: { model: string; done: number; total: number } | null;
	records_searchable: number;
	chunks: number;
	last_indexed_at: string | null;
	reachable: boolean;
	/** No answer within the probe's limit: busy (often indexing), not down. */
	busy: boolean;
	probe_ms: number | null;
	probe_error: string | null;
	accelerator: string | null;
	accelerator_guide: string | null;
}

export function getSearchStatus(): Promise<SearchStatus> {
	return apiGet<SearchStatus>('/search/status');
}

// ─────────────────────────────────────────────────────────────────────────────
// Server updates (Settings → Updates and network)
// ─────────────────────────────────────────────────────────────────────────────

/** A release already downloaded, verified and preflighted on the box. */
export interface StagedRelease {
	/** Slot directory name, e.g. `v0.3.1-a1b2c3d`. */
	slot_id: string;
	/** Version from the release's own BUILD.json, when it carries one. */
	version: string | null;
	/** Commit the release was built from, when known. */
	sha: string | null;
}

export interface UpdateStatus {
	/** The BUILD COUNTER (crate version). Not what the box is running — see
	 *  `running_version`. Kept because it is the compat coordinate. */
	current: string;
	/** The stored update PREFERENCE: what the box will be offered next. */
	channel: string;
	/** RELEASE IDENTITY — what this box is actually running, from the baked
	 *  build tag: `edge`, `staging.4`, `v0.3.0`, `dev`. */
	running_version: string;
	/** Channel of the running BUILD: `stable` | `staging` | `edge` | `dev`. */
	running_channel: string;
	/** The running build is off a later track than the channel being followed,
	 *  so that channel's newest tag is probably behind this box. */
	running_ahead: boolean;
	latest: string | null;
	update_available: boolean;
	/**
	 * Set when the box has already fetched the update. Installing it is then a
	 * restart plus migrations rather than a download — seconds, not minutes —
	 * which is the difference the UI has to tell the truth about.
	 */
	staged: StagedRelease | null;
	check_error: string | null;
}

export function getUpdateStatus(): Promise<UpdateStatus> {
	return apiGet<UpdateStatus>('/system/update');
}

export async function setUpdateChannel(channel: 'stable' | 'prerelease'): Promise<void> {
	await apiSend('PUT', '/system/update/channel', { channel });
}

export interface ReopenOnboardingResponse {
	devices: number;
}

/**
 * Revoke every paired device, keeping data, sources, subscription and box
 * identity. The server becomes unclaimed and pairs with its standing code
 * again (`virtues pair` prints it).
 *
 * This device is revoked too — the caller loses its own session, by design.
 */
export function reopenOnboarding(): Promise<ReopenOnboardingResponse> {
	return apiSendProven<ReopenOnboardingResponse>('POST', '/pair/reopen-onboarding');
}

export interface ApplyUpdateResponse {
	unit: string;
	/** Whether this activated an already-downloaded release (fast) or had to
	 *  fetch one first (slow). */
	staged: boolean;
	detail: string;
}

/**
 * Start an upgrade. Resolves as soon as the box has *accepted* the job (202),
 * not when it finishes — the upgrade restarts the box, so there is no response
 * to wait for. Watch `boxReachable` for the box going away and coming back.
 *
 * The error text is the box's own (request() surfaces its `error`/`message`),
 * because "update failed" with nothing behind it is what sends someone to SSH
 * in to find out why.
 */
export function applyUpdate(): Promise<ApplyUpdateResponse> {
	return apiSend<ApplyUpdateResponse>('POST', '/system/update/apply');
}

// ─────────────────────────────────────────────────────────────────────────────
// Sidebar pins (api/pins.rs)
// ─────────────────────────────────────────────────────────────────────────────

/**
 * A pin as your server resolves it (PinView): the URL, plus what it points
 * at now. `title`, `icon` and `color` are the thing's; `label` is the pin's
 * own and names only a pin with no record behind it.
 */
export interface Pin {
	id: string;
	url: string;
	/** `chat`, `page`, `project`, a wiki kind, `web`, or `route`. */
	kind?: string;
	/** The thing's name now. */
	title?: string;
	label: string | null;
	icon: string | null;
	sort_order: number;
	pinned_at: string;
	color: string | null;
}

export function listPins(): Promise<Pin[]> {
	return apiGet<Pin[]>('/pins');
}

export function createPin(req: { url: string; label?: string | null; icon?: string | null }): Promise<Pin> {
	return apiSend<Pin>('POST', '/pins', req);
}

export async function deletePin(id: string): Promise<void> {
	await apiSend('DELETE', `/pins/${encodeURIComponent(id)}`);
}

export async function reorderPins(urls: string[]): Promise<void> {
	await apiSend('PUT', '/pins/reorder', { urls });
}

// ─────────────────────────────────────────────────────────────────────────────
// Skills
// ─────────────────────────────────────────────────────────────────────────────

/** POST /api/admin/reconcile — re-reads manifests and upserts skill rows. */
export function adminReconcile(): Promise<{ upserted: number }> {
	return apiSend<{ upserted: number }>('POST', '/admin/reconcile');
}

/** One setting a skill declares, as its page shows it. */
export type SkillSettingField = {
	name: string;
	/** The person's own value; null when they set none or it no longer fits. */
	value: number | string | null;
	/** Null makes the setting required. */
	default: number | string | null;
	required: boolean;
	/** Required and without a value, so the skill does not run. */
	missing: boolean;
} & (
	| { type: 'number'; min: number | null; max: number | null }
	| { type: 'text' }
	| { type: 'choice'; options: string[] }
);

export interface PatchSkillBody {
	name?: string;
	agent?: string | null;
	schedule?: string | null;
	enabled?: boolean;
	config?: Record<string, unknown>;
	triggers?: SkillTrigger[];
	memory?: string | null;
	/** Remove your changes to a shipped skill. */
	reset?: boolean;
	/** Settings values by name; null returns one to its default. */
	settings?: Record<string, number | string | null>;
}

export function patchSkill(id: string, patch: PatchSkillBody): Promise<Skill> {
	return apiSend<Skill>('PATCH', `/skills/${encodeURIComponent(id)}`, patch);
}

/** The owner opened a skill's page, which clears its "new" Inbox item. */
export async function markSkillSeen(id: string): Promise<void> {
	await request(`/skills/${encodeURIComponent(id)}/seen`, { method: 'POST' });
}

export async function deleteSkill(id: string, dropData = false): Promise<void> {
	await request(`/skills/${encodeURIComponent(id)}`, {
		method: 'DELETE',
		query: { drop_data: dropData ? 'true' : undefined },
	});
}

/** One line of a skill's log: consecutive runs that shared an outcome,
 *  counted. `occurrences > 1` means the skill repeated itself — which on a
 *  real box is most of history, since a poll that finds nothing still records
 *  a run. An agent's output varies, so its entries never group. */
export interface SkillLogEntry {
	run_id: string | null;
	status: SkillRun['status'];
	trigger: SkillTrigger | null;
	summary: string | null;
	/** What the user said, for `message` runs. */
	message: string | null;
	error: string | null;
	occurrences: number;
	first_at: string | null;
	last_at: string | null;
	cost_micros: number;
	/** Summed per host across the runs this line stands for. */
	requests: HostRequests[];
	/** What the line's latest run made. */
	made?: RunMade[];
}

/** One thing a run made or changed: a page, the rows it wrote into a table, a task. */
export interface RunMade {
	kind: 'page' | 'rows' | 'task';
	/** The page or task id, or the table's name. */
	ref_id: string;
	title: string | null;
	count: number;
	/** `changed` for a page or task that was already there. */
	change: 'made' | 'changed';
}

/** A page a skill's runs wrote, with the last time one of them did. */
export interface SkillPage {
	page_id: string;
	title: string;
	written_at: string;
	run_id: string;
}

/** The pages a skill wrote, most recently written first. */
export function getSkillPages(id: string): Promise<SkillPage[]> {
	return apiGet<SkillPage[]>(`/skills/${encodeURIComponent(id)}/pages`);
}

export function getSkillLog(id: string, limit = 50): Promise<SkillLogEntry[]> {
	return apiGet<SkillLogEntry[]>(`/skills/${encodeURIComponent(id)}/log`, { limit });
}

/** Say something to a skill — the `message` wake. Returns once the run row
 *  exists; the agent turn continues detached. */
export function messageSkill(id: string, message: string): Promise<{ run_id: string | null; status: string }> {
	return apiSend('POST', `/skills/${encodeURIComponent(id)}/message`, { message });
}

/** The private tables a skill owns — shown on the delete confirm so the user
 *  can choose whether to also drop its data. Empty when it owns none. */
export interface SkillData {
	schema: string | null;
	tables: string[];
}

export function getSkillData(id: string): Promise<SkillData> {
	return apiGet<SkillData>(`/skills/${encodeURIComponent(id)}/data`);
}

export interface TriggerActionResponse {
	run_id: string | null;
	skill_id: string;
	status: string;
	summary: string;
	error: string | null;
}

export async function runSkill(
	id: string,
	payload?: Record<string, unknown>
): Promise<TriggerActionResponse> {
	const res = await fetch(`${API_BASE}/skills/${encodeURIComponent(id)}/run`, {
		method: 'POST',
		headers: { 'Content-Type': 'application/json' },
		body: JSON.stringify(payload ? { payload } : {})
	});
	if (!res.ok && res.status !== 500) {
		const err = await res.json().catch(() => ({ error: res.statusText }));
		throw new Error(err.error || `Your server didn't start it: ${res.statusText}`);
	}
	return res.json();
}

// ── Skill source ───────────────────────────────────────────────────────────
// Reading the code that ran. Every skill, whatever its provenance.

export interface SkillSourceFile {
	path: string;
	size: number;
	/** False for binary or oversized files — don't offer to open them. */
	readable: boolean;
}

export interface SkillSourceListing {
	dir: string;
	/** Which root the folder resolved in — `shipped` came with the box. */
	origin_root: 'shipped' | 'state';
	/** `<origin>@<version>` the folder was copied from, when its manifest records it. */
	forked_from: string | null;
	files: SkillSourceFile[];
	truncated: boolean;
}

export async function getSkillSource(id: string): Promise<SkillSourceListing> {
	return apiGet<SkillSourceListing>(`/skills/${encodeURIComponent(id)}/source`);
}

/**
 * Copy a shipped skill onto this box so it can be changed. Reverting is
 * deleting the copy; the shipped version is never touched.
 */
export async function forkSkill(id: string): Promise<{ status: string; dir: string }> {
	return apiSend<{ status: string; dir: string }>(
		'POST',
		`/skills/${encodeURIComponent(id)}/fork`
	);
}

export async function getSkillSourceFile(
	id: string,
	path: string
): Promise<{ path: string; text: string }> {
	const safe = path.split('/').map(encodeURIComponent).join('/');
	return apiGet<{ path: string; text: string }>(
		`/skills/${encodeURIComponent(id)}/source/${safe}`
	);
}

export function listRuns(opts?: {
	limit?: number;
	status?: string;
	skill_id?: string;
}): Promise<SkillRun[]> {
	// `||` keeps the old rule: an empty status/skill_id is left off the query.
	return apiGet<SkillRun[]>('/runs', {
		limit: opts?.limit,
		status: opts?.status || undefined,
		skill_id: opts?.skill_id || undefined,
	});
}

// ============================================================================
// Credentials
// ============================================================================

export interface DeviceInfo {
	device_id: string;
	device_name: string;
	device_model: string;
	os_version: string;
	app_version: string | null;
}

/**
 * Mirrors the CHECK constraint on `credentials.status`. `reauth_required` and
 * `error` are the states most worth surfacing — a Plaid `ITEM_LOGIN_REQUIRED`
 * arrives as one — and they were missing here, so the two rows that need a
 * Reconnect button were the two that rendered as unstyled raw text.
 */
export type CredentialStatus =
	| 'pending'
	| 'active'
	| 'revoked'
	| 'reauth_required'
	| 'error';

export interface Credential {
	id: string;
	provider: string;
	name: string;
	auth_type: string;
	status: CredentialStatus;
	/** The provider's own words for why a broken credential broke, when we
	 *  have them. Absent on healthy rows. */
	status_reason?: string | null;
	is_active: boolean;
	device_info: DeviceInfo | null;
	last_seen_at: string | null;
	created_at: string;
	skill_count: number;
	/** Tier-2 init-sync lifecycle for active credentials:
	 *  'connected' → 'backfilling' → 'live'. Absent for pending/revoked. */
	sync_state?: 'connected' | 'backfilling' | 'live';
}

export function listCredentials(): Promise<Credential[]> {
	return apiGet<Credential[]>('/credentials');
}

export async function renameCredential(id: string, name: string): Promise<void> {
	await apiSend('PATCH', `/credentials/${encodeURIComponent(id)}`, { name });
}

export async function revokeCredential(id: string): Promise<void> {
	await apiSend('DELETE', `/credentials/${encodeURIComponent(id)}`);
}

// Keys (api/keys.rs)

/** A named key a skill can be given (`OPENAI_API_KEY`). Names only. */
export interface KeyItem {
	name: string;
	is_set: boolean;
	/** When the value last changed; null for a declared key not yet set. */
	updated_at: string | null;
	/** The skills that declare it, by name. */
	used_by: string[];
}

export interface KeysOverview {
	sign_ins: Credential[];
	keys: KeyItem[];
}

export function getKeys(): Promise<KeysOverview> {
	return apiGet<KeysOverview>('/keys');
}

export async function setKey(name: string, value: string): Promise<void> {
	await apiSend('PUT', `/keys/${encodeURIComponent(name)}`, { value });
}

export async function deleteKey(name: string): Promise<void> {
	await apiSend('DELETE', `/keys/${encodeURIComponent(name)}`);
}

/** A key's value, fetched only when the owner asks to see it, with the
 *  owner proof. */
export async function revealKey(name: string): Promise<string> {
	const { value } = await apiSendProven<{ value: string }>(
		'GET',
		`/keys/${encodeURIComponent(name)}/value`,
	);
	return value;
}

// Passwords (api/passwords.rs)
//
// Saved logins in Drive. The list carries no passwords; `revealLogin` fetches
// one when the owner opens a login.

export interface LoginItem {
	id: string;
	/** The site's origin, `https://example.com`. */
	site: string;
	name: string;
	/** Empty when `unreadable`. */
	username: string;
	updated_at: string;
	/** The server's key does not open this login. It can be removed, not
	 *  opened or edited. Absent from servers that predate the flag. */
	unreadable?: boolean;
}

/** A new login, or an edit. On an edit, an empty `password` keeps the saved
 *  one and a missing `notes` keeps the saved notes. */
export interface LoginInput {
	site: string;
	name?: string;
	username: string;
	password?: string;
	notes?: string;
}

export function getLogins(): Promise<LoginItem[]> {
	return apiGet<LoginItem[]>('/passwords');
}

export function createLogin(input: LoginInput): Promise<LoginItem> {
	return apiSend<LoginItem>('POST', '/passwords', input);
}

export function updateLogin(id: string, input: LoginInput): Promise<LoginItem> {
	return apiSend<LoginItem>('PUT', `/passwords/${encodeURIComponent(id)}`, input);
}

export async function deleteLogin(id: string): Promise<void> {
	await apiSend('DELETE', `/passwords/${encodeURIComponent(id)}`);
}

/** A login's password and notes, with the owner proof. */
export function revealLogin(id: string): Promise<{ password: string; notes: string }> {
	return apiSendProven('GET', `/passwords/${encodeURIComponent(id)}/secret`);
}

// Source catalog
//
// One tile per [[source]] in actions/templates.toml. Drives the Sources tab grid.
// `auth_kind` tells the UI which connect flow to dispatch on click.
export type SourceAuthKind = 'self_issued_bearer' | 'via_proxy' | 'api_key';


export interface SourceCatalogItem {
	id: string;
	name: string;
	icon: string | null;
	description: string | null;
	auth_kind: SourceAuthKind;
	credential_count: number;
	/** Secret names an `api_key` source expects, in manifest order. Empty for
	 *  every other auth kind. */
	fields: string[];
	/** Where this source's code can be read. Provenance only — the collectors
	 *  ship through the App Store and update themselves; no git ref installs
	 *  them. Null when the code is entirely the box's. */
	repo?: string | null;
	repo_ref?: string | null;
	/** Record types this source can produce, by display name — what connecting it
	 *  would actually give you. */
	provides?: string[];
	/** The life-domains those fall in (`health`, `financial`, …). */
	domains?: string[];
	/** Connect by logging in instead of pasting: the app opens `url`, and once
	 *  every cookie in `cookies` is set it fills the fields from the cookie jar.
	 *  `jar_field` set: that one field gets the whole jar as a Cookie header.
	 *  Absent from boxes older than the field. */
	login?: SourceLogin | null;
}

export interface SourceLogin {
	url: string;
	cookies: string[];
	jar_field?: string | null;
	/** Other domains the sign-in sets cookies on (ChatGPT's openai.com). */
	domains?: string[];
}

/**
 * Fetch the source catalog (one tile per `[[source]]` in templates.toml).
 */
export function listSourceCatalog(): Promise<SourceCatalogItem[]> {
	return apiGet<SourceCatalogItem[]>('/sources');
}

/** One ingest stream's freshness. `status` is worst-first from the API. */
export interface StreamHealth {
	name: string;
	display_name: string;
	/** never = source never connected · live = data in last 24h ·
	 *  stalled = was flowing this week, silent for a day · idle = nothing in 7d ·
	 *  blocked = the skill writing this stream is failing, so the emptiness has
	 *  a known cause and must not be drawn as quiet. */
	status: 'never' | 'live' | 'stalled' | 'idle' | 'blocked';
	total: number;
	count_24h: number;
	count_7d: number;
	last_event: string | null;
	last_ingest: string | null;
	/** Sources that declare they write this stream, by display name. */
	provided_by: string[];
	/** At least one of those sources is connected. Distinguishes "nothing
	 *  provides this" from "provided, but switched off or not yet delivering". */
	connected: boolean;
	/** Why the stream is `blocked`, from the failing skill's last run. */
	blocked_reason?: string | null;
	/** No source writes it, yet rows exist — the box computes it from other
	 *  streams, so "connect something" is the wrong advice. */
	derived: boolean;
	/** Stays only: this week's hours at a place, against the hours the phone
	 *  was reporting. Absent from servers that predate it. */
	coverage?: { stay_hours: number; tracked_hours: number } | null;
}

/**
 * Per-stream ingest freshness, worst-first. The signal that was missing while
 * messages, the calendar sync, and finance each went dark unnoticed.
 */
/** One stream's arrivals, one entry per day, oldest first and zero-filled. */
export interface StreamDays {
	name: string;
	display_name: string;
	/** The provider that actually wrote these rows (`source_provider` on the
	 *  data), not the manifest's claim. One entry per (stream, provider). */
	provider: string;
	days: number[];
}

/**
 * Daily arrival counts per stream. A scalar "last seen" cannot show whether
 * streams stopped *together* — nineteen rows reading the same date is one
 * event, not nineteen — and on a day axis that becomes a visible cliff.
 */
export interface StreamDaysResponse {
	/** UTC date that `days[0]` refers to. Labels come from this, not from a
	 *  local `new Date()` — deriving them locally shifts every tick by a day for
	 *  anyone west of UTC in the evening. */
	start: string;
	days: number;
	streams: StreamDays[];
}

export async function getStreamDays(days = 84): Promise<StreamDaysResponse> {
	return apiGet<StreamDaysResponse>(`/streams/days?days=${days}`);
}

export async function getStreamHealth(): Promise<StreamHealth[]> {
	return apiGet<StreamHealth[]>('/streams/health');
}

/** One thing that needs the owner (`api/attention.rs`). `key` stays the same
 *  while the condition holds; the item goes when the server sees it fixed. */
export interface AttentionItem {
	key: string;
	/** `key` | `update` | `disk` | `backup` | `source` | `connection` |
	 *  `stream` | `skill` | `skill_new`, most urgent first. */
	kind: string;
	title: string;
	body: string;
	/** The in-app page that shows or fixes it. */
	route: string;
	/** How it can be hidden: `later` for a while, `off` until its condition
	 *  changes. Absent when it can't be, and from servers before this. */
	hide?: ('later' | 'off')[];
	/** What the button that opens `route` says, when it has a better word than Open. */
	action?: string;
}

/** What your server noticed about your tasks and projects (`api/notes.rs`).
 *  Worked out on each read, so a note goes once its condition clears. */
export interface Note {
	key: string;
	/** `clash` | `unplanned`. */
	kind: string;
	/** The note, in one sentence. */
	text: string;
	/** The note in a few words, for a row in a list. An older server sends none. */
	title?: string;
	/** What it is about (`/project/…`, `/task/…`); the first is the one it is listed under. */
	subjects: string[];
	/** The first subject's name. */
	about: string;
	/** When it matters, in words. */
	when: string;
	/** The one thing to do about it, and where. */
	action: string;
	action_route: string;
	/** When its moment passes and it leaves on its own. */
	until: string;
}

/** A calendar entry a note rests on, with the project it is filed in. */
export interface NoteEvent {
	id: string;
	title: string;
	started_at: string;
	ended_at: string;
	project_id: string;
	project_name: string;
	project_icon: string | null;
	project_color: string | null;
}

/** One note and what it rests on, for its page (`GET /api/notes/:key`). */
export interface NoteDetail extends Note {
	is_dismissed: boolean;
	/** "A calendar clash", "No time set aside". */
	kind_label: string;
	/** Why it was raised, in one sentence. */
	why: string;
	/** How it was found. */
	found_by: string;
	events: NoteEvent[];
	task: { id: string; title: string; due_on: string; project_id: string; project_name: string } | null;
	/** What acting on it would change, under a heading ("If you move it"). */
	remedy_title: string;
	remedy: string;
	/** When your server first worked it out. */
	raised_at: string | null;
	/** What happened to it, oldest first. */
	history: { kind: 'raised' | 'set_aside' | 'brought_back'; occurred_at: string }[];
	/** "Fewer like this" is on for its kind and projects. */
	is_muted: boolean;
	/** The "Fewer like this" choice, in words. */
	mute_label: string;
	/** The home time zone its sentences are written in (IANA), for showing its times the same way. */
	time_zone: string;
}

export function getNote(key: string): Promise<NoteDetail> {
	return apiGet<NoteDetail>(`/notes/${encodeURIComponent(key)}`);
}

/** The notes raised now, or with `setAside` the ones set aside with "Not now" whose condition still holds. */
export function getNotes(opts?: { setAside?: boolean }): Promise<Note[]> {
	return apiGet<Note[]>('/notes', opts?.setAside ? { set_aside: 'true' } : {});
}

/** Not now: set a note aside until its condition changes. */
export function dismissNote(key: string): Promise<void> {
	return apiSend<void>('POST', `/notes/${encodeURIComponent(key)}/dismiss`);
}

/** Bring a set-aside note back. */
export function restoreNote(key: string): Promise<void> {
	return apiSend<void>('DELETE', `/notes/${encodeURIComponent(key)}/dismiss`);
}

/** Fewer like this: stop raising this kind of note for its projects, or start again. */
export function setNoteMuted(key: string, muted: boolean): Promise<void> {
	return apiSend<void>(muted ? 'POST' : 'DELETE', `/notes/${encodeURIComponent(key)}/mute`);
}

/** One turn of a message conversation, oldest first. */
export interface WaitingTurn {
	from_me: boolean;
	body: string;
	occurred_at: string;
}

/**
 * Something that waits on you and has no row of its own: a message or an
 * email that asks something of you, or an invite you have not answered
 * (`GET /api/inbox/waiting`). It leaves once you answer it anywhere your
 * server can see.
 */
export interface Waiting {
	/** `message:…`, `email:…` or `invite:…`; a new message is a new key. */
	key: string;
	kind: 'message' | 'email' | 'invite';
	who: string;
	person_id: string | null;
	/** The sender as the message carries it: a number, a handle or an address. */
	sender: string;
	/** Their last message, an email's subject, or an invite's title. */
	title: string;
	/** When the last message arrived, or when the event starts. */
	occurred_at: string;
	/** The active project the person is linked to. */
	project_id: string | null;
	/** Why it is here, in one sentence. */
	why: string;
	/** Here only because you asked to bring mail from its sender. */
	brought: boolean;
	/** Where to answer it: Messages, Gmail or the calendar. */
	open_url: string | null;
	turns: WaitingTurn[];
	preview: string | null;
	ended_at: string | null;
	/** An invite that lasts all day: `occurred_at` is midnight UTC of its date. */
	all_day: boolean;
	location: string | null;
}

export function getWaiting(): Promise<Waiting[]> {
	return apiGet<Waiting[]>('/inbox/waiting');
}

/** Your server's Inbox items that were showing at your last look. */
export interface InboxSeen {
	keys: string[];
	seen_at: string;
}

/**
 * GET /api/inbox/seen — your last look at the Inbox, null if you have not
 * opened it since your server began keeping it. A server below API 17 has
 * no route and answers 404.
 */
export function getInboxSeen(): Promise<InboxSeen | null> {
	return apiGet<InboxSeen | null>('/inbox/seen');
}

/** PUT /api/inbox/seen — you opened the Inbox, and these keys showed. */
export function putInboxSeen(keys: string[]): Promise<void> {
	return apiSend<void>('PUT', '/inbox/seen', { keys });
}

/** Done: you answered it somewhere your server cannot see. */
export function markWaitingDone(key: string): Promise<void> {
	return apiSend<void>('POST', `/inbox/waiting/${encodeURIComponent(key)}/done`);
}

/** Later: out of the Inbox until `when`. */
export function setWaitingLater(key: string, when: Date): Promise<void> {
	return apiSend<void>('POST', `/inbox/waiting/${encodeURIComponent(key)}/later`, { remind_at: when.toISOString() });
}

/** Undo Done or Later. */
export function unmarkWaiting(key: string): Promise<void> {
	return apiSend<void>('DELETE', `/inbox/waiting/${encodeURIComponent(key)}/mark`);
}

/**
 * What you told your Inbox: don't bring this kind of item, from this person
 * or sender, or for this project. With none of the three it covers the kind.
 */
export interface InboxRule {
	id: string;
	kind: Waiting['kind'];
	person_id: string | null;
	sender: string | null;
	project_id: string | null;
	/** Bring this person's mail, rather than keep it out. Mail only, from one person or sender. */
	bring: boolean;
	/** "Don't bring messages from Maya", "Bring mail from David Okafor". */
	sentence: string;
	created_at: string;
}

export type NewInboxRule = Pick<InboxRule, 'kind'> & Partial<Pick<InboxRule, 'person_id' | 'sender' | 'project_id' | 'bring'>>;

export function getInboxRules(): Promise<InboxRule[]> {
	return apiGet<InboxRule[]>('/inbox/rules');
}

export function addInboxRule(rule: NewInboxRule): Promise<InboxRule> {
	return apiSend<InboxRule>('POST', '/inbox/rules', rule);
}

export function removeInboxRule(id: string): Promise<void> {
	return apiSend<void>('DELETE', `/inbox/rules/${encodeURIComponent(id)}`);
}

export async function getAttention(): Promise<AttentionItem[]> {
	return apiGet<AttentionItem[]>('/attention');
}

/** Hide an item from the list: `later` for a while, `off` until its condition changes. */
export function hideAttention(key: string, how: 'later' | 'off'): Promise<void> {
	return apiSend<void>('POST', '/attention/hide', { key, how });
}


// ─────────────────────────────────────────────────────────────────────────────
// Source-connect flows (drive the 5 thin handlers in virtues-core/src/api/source_auth.rs)
// ─────────────────────────────────────────────────────────────────────────────

// ─── Unified pairing (`/api/pair/*`) ─────────────────────────────────────────
// One token mechanism for every device: the owner's authenticated session mints
// a token, the new device redeems it at `/api/pair/consume`. In the apps the
// person types the server's address and the token; a collector takes the token
// directly. The response's `scan_qr_svg` is the server's QR of the line
// `virtues pair` prints, which the iPhone app pairs from by scanning.

export interface PairMintResponse {
	id: string;
	token: string;
	pair_url: string;
	/** Absent from an older server, whose QR held a link nothing pairs from. */
	scan_qr_svg?: string;
	expires_at: string;
	/** The server's fingerprint, to show beside the code. Absent from an
	 *  older server. */
	server_fingerprint?: string | null;
}

/** POST /api/pair/mint — auth'd, with the owner proof. Mint a token to add a
 *  device. */
function pairMint(intendedKind?: string): Promise<PairMintResponse> {
	return apiSendProven<PairMintResponse>('POST', '/pair/mint', { intended_kind: intendedKind ?? null });
}

/** DELETE /api/devices/:id — best-effort, no confirmation.
 *
 *  For rows WE created that the user never completed — the handoff enrolls a
 *  device before the phone has scanned anything, so an abandoned sheet would
 *  otherwise leave a live allowlisted key on the box. The interactive path is
 *  `revokeDeviceFlow`, which confirms and reports; this one is cleanup and
 *  stays quiet (409 on a last-remaining device is a legitimate refusal here,
 *  not something to surface). */
export async function revokeDevice(id: string): Promise<void> {
	await apiSend('DELETE', `/devices/${encodeURIComponent(id)}`).catch(() => {
		/* benign — the row may already be gone */
	});
}

/** POST /api/pair/deny/:id — auth'd. Cancel an outstanding token (e.g. modal close). */
export async function pairDeny(id: string): Promise<void> {
	await apiSend('POST', `/pair/deny/${encodeURIComponent(id)}`).catch(() => {
		/* benign — token may have already been consumed/expired */
	});
}

export interface PairStatusResponse {
	status: string; // pending | authorized | consumed | denied | expired
	consumed_by_device: string | null;
	consumed_by_label: string | null;
}

/** GET /api/pair/status/:id — auth'd. Poll for the new device redeeming. */
function pairStatus(id: string): Promise<PairStatusResponse> {
	return apiGet<PairStatusResponse>(`/pair/status/${encodeURIComponent(id)}`);
}

export interface ImportResponse {
	/** `running` once the import has started in the background. */
	status: 'running' | 'success' | 'skipped' | 'error' | 'budget_exceeded';
	summary: string | null;
	error: string | null;
	run_id: string | null;
}

/**
 * POST /api/chat-import/upload — multipart upload of a chat export: the zip
 * Claude or ChatGPT emails, or the conversations.json inside it. The server
 * reads which site each chat came from. Returns as soon as the import has
 * started; follow `run_id` in `listRuns({ skill_id: 'chat-import' })`
 * for the result. `chat-import.ts` does both. `onProgress` reports the
 * upload as a percentage; an export can be gigabytes.
 */
export function uploadChatImport(
	file: File,
	onProgress?: (percent: number) => void
): Promise<ImportResponse> {
	const form = new FormData();
	form.append('file', file);
	return postFormWithProgress<ImportResponse>('/chat-import/upload', form, onProgress);
}

/**
 * POST /api/imports/:source/upload — multipart upload of a service's data
 * download (`spotify`, `amazon`, `discord`, `slack`). `fields` are text
 * fields the source asks for (Slack's `email`); they go before the file,
 * because the server reads them only until the file starts. Returns as soon
 * as the import has started; `imports.ts` follows the run.
 */
export function uploadImport(
	source: string,
	file: File,
	onProgress?: (percent: number) => void,
	fields: Record<string, string> = {}
): Promise<ImportResponse> {
	const form = new FormData();
	for (const [k, v] of Object.entries(fields)) form.append(k, v);
	form.append('file', file);
	return postFormWithProgress<ImportResponse>(`/imports/${encodeURIComponent(source)}/upload`, form, onProgress);
}

/** One chat site's history on the server: the months with messages, oldest first. */
export interface ChatHistory {
	provider: 'chatgpt' | 'claude' | 'gemini' | 'grok' | string;
	months: { month: string; messages: number }[];
}

/** GET /api/chat-import/status — what has arrived from other AI chat sites, by site and month. */
export function getChatHistory(): Promise<ChatHistory[]> {
	return apiGet<ChatHistory[]>('/chat-import/status');
}

export interface MintCollectorResponse {
	token: string;
	expires_at: string;
}

/**
 * POST /api/pair/mint-collector — auth'd, with the owner proof. Mint a token
 * for installing the local collector on THIS machine (handed to
 * `installCollector(token)` via the Tauri bridge).
 */
export function mintCollectorToken(): Promise<MintCollectorResponse> {
	return apiSendProven<MintCollectorResponse>('POST', '/pair/mint-collector');
}

export interface OauthStartResponse {
	redirect_url: string;
}

/** POST /api/connect/:source_id/start — sign state, return proxy redirect URL. */
export function oauthStart(
	source_id: string,
	opts: { existing_credential_id?: string; return_url?: string } = {}
): Promise<OauthStartResponse> {
	return apiSend<OauthStartResponse>('POST', `/connect/${encodeURIComponent(source_id)}/start`, opts);
}

export interface ApiKeyCompleteResponse {
	credential_id: string;
}

/** POST /api/connect/:source_id/complete — encrypt + store a pasted token.
 *  With `credentialId`, replace that credential's secrets (reconnecting). */
export function apikeyComplete(
	source_id: string,
	name: string,
	fields: Record<string, unknown>,
	credentialId?: string
): Promise<ApiKeyCompleteResponse> {
	return apiSend<ApiKeyCompleteResponse>(
		'POST',
		`/connect/${encodeURIComponent(source_id)}/complete`,
		{ name, fields, credential_id: credentialId }
	);
}

// Device Pairing
import type { PairingInitResponse, PairingStatus } from '$lib/types/device-pairing';

/**
 * Initiate device pairing via the unified `/api/pair/mint` flow.
 *
 * Returns a `PairingInitResponse` whose `source_id` is the pair-token id (polled
 * via {@link getPairingStatus}), the `token` the new device types, and the
 * `pair_url` the sheet takes the server's address from.
 *
 * @param deviceType - "ios" → `mobile_app`, otherwise `desktop_app`.
 * @param _name - Display name (the device labels itself at consume time).
 */
export async function initiatePairing(
	deviceType: string,
	_name: string
): Promise<PairingInitResponse> {
	const intendedKind = deviceType === 'ios' ? 'mobile_app' : 'desktop_app';
	const minted = await pairMint(intendedKind);
	return {
		source_id: minted.id,
		token: minted.token,
		pair_url: minted.pair_url,
		server_fingerprint: minted.server_fingerprint ?? null,
		// Empty when the server could not draw it.
		scan_qr_svg: minted.scan_qr_svg || null
	};
}

/**
 * Poll pairing status by the token id. Maps the unified token lifecycle onto
 * the modal's `pending | active | revoked` shape: `consumed` → active (the new
 * device redeemed), `denied`/`expired` → revoked, everything else → pending.
 */
export async function getPairingStatus(sourceId: string): Promise<PairingStatus> {
	const s = await pairStatus(sourceId);
	if (s.status === 'consumed') {
		return {
			status: 'active',
			device_info: {
				device_id: s.consumed_by_device ?? '',
				device_name: s.consumed_by_label ?? '',
				device_model: '',
				os_version: ''
			}
		};
	}
	if (s.status === 'denied' || s.status === 'expired') {
		return { status: 'revoked' };
	}
	return { status: 'pending' };
}


// Profile
export interface Profile {
	/** First and last, as the person gave it. */
	full_name?: string | null;
	preferred_name?: string | null;
	/** `"YYYY-MM-DD"` — serde's NaiveDate wire form, same as an HTML date input. */
	birth_date?: string | null;
	occupation?: string | null;
	employer?: string | null;
	theme?: string | null;
	update_check_hour?: number | null;
	home_timezone?: string | null;
	/** The units the owner reads in (Settings · Profile). */
	units?: 'us' | 'metric';
	/** Days audio recordings are kept (30, 90, 365); null keeps them forever. */
	keep_recordings_days?: number | null;
	/** What brings you to Virtues, from Setup's Welcome; null when you have
	 *  not said (`$lib/settings/startWith`). */
	start_with?: 'insights' | 'days' | 'threads' | 'numbers' | 'ownership' | null;
	home_place_id?: string | null;
	/** Which wiki_people row is the owner (migration 0080). */
	self_person_id?: string | null;
	home_city?: string | null;
	home_country?: string | null;
	onboarding_status?: string | null;
	/** Getting-started sections dismissed from Home. Send the whole array —
	 *  the box remembers it verbatim; the client owns the merge. */
	getting_started_dismissed?: string[];
	/** The sidebar's doors as the owner arranged them, by door id. Null is the
	 *  shipped arrangement. Send the whole value. */
	sidebar_doors?: { order: string[]; hidden: string[] } | null;
}

export function getProfile(): Promise<Profile> {
	return apiGet<Profile>('/profile');
}

export function updateProfile(profile: Partial<Profile>): Promise<Profile> {
	return apiSend<Profile>('PUT', '/profile', profile);
}

// =============================================================================
// Chapters - the person's own named eras (wiki_chapters)
// =============================================================================

export type DatePrecision = 'year' | 'month' | 'day';

/** One chapter as the box stores it. Dates are `"YYYY-MM-DD"`. */
export interface LifeChapter {
	id: string;
	kind: 'chapter' | 'unknown';
	title: string | null;
	started_at: string;
	ended_at: string | null;
	is_current: boolean;
	started_precision: DatePrecision;
	ended_precision: DatePrecision | null;
	changepoint: string | null;
	summary: string | null;
}

/** One band from the timeline editor. The last may run to now (`ended_at: null`);
 *  every other band must end exactly where the next begins. */
export interface LifeChapterInput {
	title: string;
	started_at: string;
	started_precision?: DatePrecision;
	ended_at: string | null;
	ended_precision?: DatePrecision | null;
}

/** `GET /api/wiki/chapters`, oldest first. Throws on failure, unlike the
 *  wiki's `getChapters`, so a caller can tell "none yet" from "unreachable". */
export async function listLifeChapters(): Promise<LifeChapter[]> {
	const body = await apiGet<{ chapters: LifeChapter[] }>('/wiki/chapters');
	return body?.chapters ?? [];
}

/** `PUT /api/wiki/chapters` - replace every chapter with this list, in one
 *  transaction. The box refuses (400) once the chapters have pages of their
 *  own; the error message says so in words. */
export async function replaceLifeChapters(chapters: LifeChapterInput[]): Promise<LifeChapter[]> {
	const body = await apiSend<{ chapters: LifeChapter[] }>('PUT', '/wiki/chapters', { chapters });
	return body?.chapters ?? [];
}

/** A rule the assistant obeys (`<rules>` in its prompt): a subject it never
 *  raises unless the person does. */
export interface NarrativeRule {
	id: string;
	rule: string;
	kind: 'avoid';
	active: boolean;
}

/** `GET /api/narrative/rules`: the rules in force, and the ones heard in the
 *  interview that wait for the person to confirm them. */
export async function getNarrativeRules(): Promise<{ rules: NarrativeRule[]; proposed: NarrativeRule[] }> {
	const body = await apiGet<{ rules?: NarrativeRule[]; proposed?: NarrativeRule[] }>('/narrative/rules');
	return { rules: body?.rules ?? [], proposed: body?.proposed ?? [] };
}

/** `POST /api/narrative/rules`: replace the whole set with exactly these.
 *  The interview's pending proposals are dropped unless `keepProposed`, which
 *  Settings always sends: it edits the rules in force, and proposals belong to
 *  the interview's close. */
export async function saveNarrativeRules(
	rules: { rule: string; kind: 'avoid' }[],
	{ keepProposed = false }: { keepProposed?: boolean } = {},
): Promise<void> {
	await apiSend('POST', '/narrative/rules', { rules, keep_proposed: keepProposed });
}

// =============================================================================
// Drive - Personal File Storage
// =============================================================================

export interface DriveFile {
	id: string;
	path: string;
	filename: string;
	mime_type: string | null;
	size_bytes: number;
	is_folder: boolean;
	parent_id: string | null;
	sha256_hash: string | null;
	/** Universal-extraction state: pending | extracting | done | no_text | failed | skipped */
	extraction_status: string;
	deleted_at: string | null;
	created_at: string;
	updated_at: string;
}

/** Queue a file for (re-)extraction (retry after a failure, or after
 * installing a missing extractor). */
export function reextractDriveFile(fileId: string): Promise<DriveFile> {
	return apiSend<DriveFile>('POST', `/drive/files/${fileId}/reextract`);
}

// ── Annotations (document highlights + margin notes, agents/record/researcher.md D2) ──

export interface AnnotationRect {
	x: number;
	y: number;
	w: number;
	h: number;
}

export interface Annotation {
	id: string;
	file_id: string;
	page_num: number | null;
	quote_text: string;
	quote_prefix: string;
	quote_suffix: string;
	rects: AnnotationRect[];
	color: string;
	note_md: string;
	created_at: string;
	updated_at: string;
}

export function listAnnotations(fileId: string): Promise<Annotation[]> {
	return apiGet<Annotation[]>('/annotations', { file_id: fileId });
}

/** A highlight enriched with its file's name, for the project Highlights tab. */
/** A file's highlights as markdown (blockquote + citation ref each). */
export async function exportFileAnnotations(fileId: string): Promise<string> {
	const res = await fetch(`${API_BASE}/annotations/export?file_id=${encodeURIComponent(fileId)}`);
	if (!res.ok) throw new Error(`Failed to export annotations: ${res.statusText}`);
	return res.text();
}

/** Trigger a client-side download of markdown text. */
export function downloadMarkdown(filename: string, markdown: string): void {
	const url = URL.createObjectURL(new Blob([markdown], { type: 'text/markdown' }));
	const a = document.createElement('a');
	a.href = url;
	a.download = filename.endsWith('.md') ? filename : `${filename}.md`;
	a.click();
	URL.revokeObjectURL(url);
}

export function createAnnotation(body: {
	file_id: string;
	page_num?: number | null;
	quote_text: string;
	quote_prefix?: string;
	quote_suffix?: string;
	rects?: AnnotationRect[];
	color?: string;
	note_md?: string;
}): Promise<Annotation> {
	return apiSend<Annotation>('POST', '/annotations', body);
}

export function updateAnnotation(
	id: string,
	body: { color?: string; note_md?: string }
): Promise<Annotation> {
	return apiSend<Annotation>('PATCH', `/annotations/${id}`, body);
}

export async function deleteAnnotation(id: string): Promise<void> {
	await apiSend('DELETE', `/annotations/${id}`);
}

export interface DriveUsage {
	/** Total bytes used (drive_bytes + data_lake_bytes) */
	total_bytes: number;
	/** User-uploaded files in /home/user/drive/ */
	drive_bytes: number;
	/** ELT archives in /home/user/data-lake/ */
	data_lake_bytes: number;
	/** Total capacity of the box's disk */
	quota_bytes: number;
	/** Free space actually left on that disk (other data lives there too) */
	available_bytes: number;
	/** Number of user files */
	file_count: number;
	/** Number of user folders */
	folder_count: number;
	/** Usage percentage (total_bytes / quota_bytes * 100) */
	usage_percent: number;
}

/**
 * Get drive storage usage and quota information
 */
export function getDriveUsage(): Promise<DriveUsage> {
	return apiGet<DriveUsage>('/drive/usage');
}

export interface BackupVolumeStatus {
	id: string;
	name: string;
	/** Whether the drive is plugged in right now, resolved live. */
	attached: boolean;
	last_ok_at: string | null;
	age_seconds: number | null;
	last_error: string | null;
}

export interface BackupStatus {
	/** none | never | ok | stale | failing */
	state: string;
	/** Seconds since the newest successful backup on any volume. */
	age_seconds: number | null;
	volumes: BackupVolumeStatus[];
}

/**
 * Backup freshness. The one number that matters is `age_seconds` — if the box
 * died now, that is how much would be lost.
 */
export function getBackupStatus(): Promise<BackupStatus> {
	return apiGet<BackupStatus>('/backup/status');
}

/**
 * List files in a directory
 * @param path - Directory path (empty string for root)
 */
export function listDriveFiles(path: string = ''): Promise<DriveFile[]> {
	return apiGet<DriveFile[]>('/drive/files', { path: path || undefined });
}

/**
 * Get file metadata by ID
 */
export function getDriveFile(fileId: string): Promise<DriveFile> {
	return apiGet<DriveFile>(`/drive/files/${fileId}`);
}

/** One raw life-graph record (the data viewer / citation target). */
export interface TypedRecord {
	ontology: string;
	record_id: string;
	display_name: string;
	table_name: string;
	timestamp_column: string;
	/** The full row as a plain object (all columns). */
	row: Record<string, unknown>;
}

/** Fetch a single raw record by record type + id — backs the data viewer. */
export function getRecord(ontology: string, recordId: string): Promise<TypedRecord> {
	return apiGet<TypedRecord>(
		`/records/${encodeURIComponent(ontology)}/${encodeURIComponent(recordId)}`
	);
}

/**
 * POST a multipart form to `path` (under `API_BASE`), reporting upload
 * progress as a percentage. XMLHttpRequest, because fetch reports no upload
 * progress; it bypasses the fetch rewrite, so the box's origin is spelled
 * out.
 */
function postFormWithProgress<T>(
	path: string,
	form: FormData,
	onProgress?: (percent: number) => void
): Promise<T> {
	return new Promise((resolve, reject) => {
		const xhr = new XMLHttpRequest();
		xhr.open('POST', backendUrl(`${API_BASE}${path}`));

		xhr.upload.onprogress = (e) => {
			if (e.lengthComputable && onProgress) {
				onProgress(Math.round((e.loaded / e.total) * 100));
			}
		};

		xhr.onload = () => {
			if (xhr.status >= 200 && xhr.status < 300) {
				resolve(JSON.parse(xhr.responseText));
			} else {
				try {
					const error = JSON.parse(xhr.responseText);
					reject(new Error(error.error || `Upload failed: ${xhr.statusText}`));
				} catch {
					reject(new Error(`Upload failed: ${xhr.statusText}`));
				}
			}
		};

		xhr.onerror = () => reject(new Error('Upload failed: network error'));
		xhr.send(form);
	});
}

/**
 * Upload a file to drive
 * @param path - Target folder path
 * @param file - File to upload
 * @param onProgress - Optional progress callback (0-100)
 */
export async function uploadDriveFile(
	path: string,
	file: File,
	onProgress?: (percent: number) => void
): Promise<DriveFile> {
	const formData = new FormData();
	formData.append('file', file);
	formData.append('path', path);
	formData.append('filename', file.name);

	return postFormWithProgress<DriveFile>('/drive/upload', formData, onProgress);
}

/**
 * A message the assistant is sending as the owner, as the box's outbox holds
 * it (`virtues-core/src/outbox.rs`). `pending` can still be cancelled.
 */
export interface OutboxMessage {
	id: string;
	person_id: string | null;
	recipient: string;
	/** Empty for a group chat, which is reached by its thread alone. */
	handle: string;
	thread_id: string | null;
	body: string;
	send_at: string;
	state: "pending" | "sending" | "sent" | "delivered" | "failed" | "cancelled";
	error: string | null;
	sent_at: string | null;
	delivered_at: string | null;
	/** Files sent after the text, by reference; the bytes stay on the box. */
	attachments: OutboxAttachment[];
}

export interface OutboxAttachment {
	/** `/drive/<id>` or `/api/messages/<id>/attachments/<n>`. */
	ref: string;
	filename: string;
	mime_type: string;
	size_bytes: number;
}

export async function getOutboxMessage(id: string): Promise<OutboxMessage> {
	return request<OutboxMessage>(`/messages/outbox/${encodeURIComponent(id)}`);
}

/** Answers with the row: `cancelled`, or the state it had already reached. */
export async function cancelOutboxMessage(id: string): Promise<OutboxMessage> {
	return request<OutboxMessage>(`/messages/outbox/${encodeURIComponent(id)}/cancel`, { method: "POST" });
}

/**
 * Download a file from drive
 */
export async function downloadDriveFile(fileId: string): Promise<{ file: DriveFile; blob: Blob }> {
	const res = await fetch(`${API_BASE}/drive/files/${fileId}/download`);
	if (!res.ok) {
		const error = await res.json().catch(() => ({ error: res.statusText }));
		throw new Error(error.error || `Failed to download file: ${res.statusText}`);
	}

	// Get filename from Content-Disposition header
	const contentDisposition = res.headers.get('Content-Disposition');
	let filename = 'download';
	if (contentDisposition) {
		const match = contentDisposition.match(/filename="?([^";\n]+)"?/);
		if (match) filename = match[1];
	}

	const blob = await res.blob();
	return {
		file: { filename } as DriveFile,
		blob
	};
}

/**
 * Delete a file or folder
 */
export async function deleteDriveFile(fileId: string): Promise<void> {
	await apiSend('DELETE', `/drive/files/${fileId}`);
}

/**
 * Create a folder
 */
export function createDriveFolder(path: string, name: string): Promise<DriveFile> {
	return apiSend<DriveFile>('POST', '/drive/folders', { path, name });
}

/**
 * Move or rename a file/folder
 */
export function moveDriveFile(fileId: string, newPath: string): Promise<DriveFile> {
	return apiSend<DriveFile>('PUT', `/drive/files/${fileId}/move`, { new_path: newPath });
}

/**
 * List files in trash
 */
export function listDriveTrash(): Promise<DriveFile[]> {
	return apiGet<DriveFile[]>('/drive/trash');
}

/**
 * Restore a file from trash
 */
export function restoreDriveFile(fileId: string): Promise<DriveFile> {
	return apiSend<DriveFile>('POST', `/drive/files/${fileId}/restore`);
}

/**
 * Permanently delete a file (skip trash)
 */
export async function purgeDriveFile(fileId: string): Promise<void> {
	await apiSend('DELETE', `/drive/files/${fileId}/purge`);
}

// ============================================================================
// Recently deleted — chats, pages and projects (`api::trash` on the box)
// ============================================================================

export type TrashKind = 'chat' | 'page' | 'project';

export interface TrashItem {
	kind: TrashKind;
	id: string;
	title: string;
	icon: string | null;
	deleted_at: string;
	/** When the box will purge it; computed server-side so every client agrees. */
	expires_at: string;
}

/** GET /api/trash — every trashed chat, page and project, newest deletion first. */
export function listTrash(): Promise<TrashItem[]> {
	return apiGet<TrashItem[]>('/trash');
}

/** POST /api/trash/:kind/:id/restore */
export function restoreTrashed(kind: TrashKind, id: string): Promise<void> {
	return apiSend<void>('POST', `/trash/${kind}/${encodeURIComponent(id)}/restore`);
}

/** DELETE /api/trash/:kind/:id — delete forever. The box refuses anything not in the trash. */
export function purgeTrashed(kind: TrashKind, id: string): Promise<void> {
	return apiSend<void>('DELETE', `/trash/${kind}/${encodeURIComponent(id)}`);
}

/** POST /api/trash/empty — purge every trashed chat, page and project. */
export function emptyTrash(): Promise<{ deleted_count: number }> {
	return apiSend<{ deleted_count: number }>('POST', '/trash/empty');
}

// ============================================================================
// Visits — the frecency log behind ⌘K (`api::visits` on the box)
// ============================================================================

/** What a visit can be of: everything ⌘K finds. The box's `api::visits::KINDS` names the same set. */
export type VisitKind =
	| 'chat'
	| 'page'
	| 'project'
	| 'skill'
	| 'person'
	| 'place'
	| 'org'
	| 'object'
	| 'day'
	| 'bookmark'
	| 'photo'
	| 'record'
	| 'setting'
	| 'command';

export interface Frecency {
	kind: VisitKind;
	record_id: string;
	score: number;
}

/** POST /api/visits — the owner opened this themselves. 204; the box dedupes a minute. */
export function recordVisit(kind: VisitKind, recordId: string): Promise<void> {
	return apiSend<void>('POST', '/visits', { kind, record_id: recordId });
}

export interface RecentVisit {
	kind: VisitKind;
	record_id: string;
	last_visited_at: string;
}

/** GET /api/visits/recent — each chat, page, project or skill's last visit, newest first. */
export function getRecentVisits(): Promise<RecentVisit[]> {
	return apiGet<RecentVisit[]>('/visits/recent', undefined, { priority: 'low' });
}

/** The chats and pages related to one item (virtues-core/src/api/related.rs). */
export interface Related {
	/** `/chat/<id>` and `/page/<id>` routes: linked first, then the item's projects, then a shared person. */
	routes: string[];
}

/**
 * GET /api/related — the chats and pages related to the item at `route`,
 * which Recents lists first while that item is in the main view. A route
 * that names no item, such as `/inbox`, has none.
 */
export function getRelated(route: string, signal?: AbortSignal): Promise<Related> {
	return request<Related>('/related', { query: { route }, priority: 'low', signal });
}

/** GET /api/visits/frecency — every visited record's score, highest first. */
export function getFrecency(): Promise<Frecency[]> {
	return apiGet<Frecency[]>('/visits/frecency');
}

/** A typed text in ⌘K and the row chosen for it, scored like frecency. */
export interface SearchPick {
	query: string;
	kind: VisitKind;
	record_id: string;
	score: number;
}

/** POST /api/visits/picks — the owner chose this row in ⌘K after typing `query`. 204. */
export function recordPick(query: string, kind: VisitKind, recordId: string): Promise<void> {
	return apiSend<void>('POST', '/visits/picks', { query, kind, record_id: recordId });
}

/** GET /api/visits/picks — every typed text and choice, highest first. */
export function getPicks(): Promise<SearchPick[]> {
	return apiGet<SearchPick[]>('/visits/picks', undefined, { priority: 'low' });
}

/**
 * Empty entire trash (permanently delete all trashed files)
 */
export function emptyDriveTrash(): Promise<{ deleted_count: number }> {
	return apiSend<{ deleted_count: number }>('POST', '/drive/trash/empty');
}

// =============================================================================
// Media - Content-addressed storage for page-embedded media
// =============================================================================

export interface MediaFile {
	id: string;
	url: string;
	filename: string;
	mime_type: string | null;
	size_bytes: number;
	width: number | null;
	height: number | null;
	deduplicated: boolean;
}

/**
 * Upload a media file (image, video, audio) for embedding in pages.
 * Uses content-addressed storage - duplicate uploads return existing file.
 */
export async function uploadMedia(
	file: File,
	onProgress?: (percent: number) => void
): Promise<MediaFile> {
	const formData = new FormData();
	formData.append('file', file);
	formData.append('filename', file.name);

	return postFormWithProgress<MediaFile>('/media/upload', formData, onProgress);
}

/**
 * Why a page file's upload stopped (`sendPageFile`). `status` is the
 * server's answer, 0 when none came. `refusedAnyway`: refused whatever the
 * status, as a file stored under another address is.
 */
export class UploadError extends Error {
	constructor(
		message: string,
		readonly status: number,
		private readonly refusedAnyway = false,
	) {
		super(message);
		this.name = 'UploadError';
	}

	/** The server refused it (a file too large, an address taken): sending it again would be refused again. */
	get refused(): boolean {
		return this.refusedAnyway || (this.status >= 400 && this.status < 500 && this.status !== 408 && this.status !== 429);
	}
}

/**
 * Upload a file a block page already shows, to the Drive id its block's
 * address names (`/drive/<id>`, made in the browser: `mintFileId`). The id
 * is the form's first field, so the server knows the upload by it before
 * the bytes arrive (`GET /api/media/uploads`). Sending the same file to the
 * same id again is answered with the file already stored.
 *
 * Stored is only stored at that id: a server from before page files took
 * their id stores the bytes under one of its own and answers 201 all the
 * same, which leaves the block's address naming nothing. That is a refusal.
 */
export function sendPageFile(
	id: string,
	file: File,
	onProgress?: (sent: number, total: number) => void,
): Promise<MediaFile> {
	const form = new FormData();
	form.append('id', id);
	form.append('filename', file.name);
	form.append('size', String(file.size));
	form.append('file', file);
	return new Promise((resolve, reject) => {
		const xhr = new XMLHttpRequest();
		// XHR bypasses the fetch rewrite, so the box's origin is spelled out.
		xhr.open('POST', backendUrl(`${API_BASE}/media/upload`));
		xhr.upload.onprogress = (e) => {
			if (e.lengthComputable) onProgress?.(Math.min(e.loaded, file.size), file.size);
		};
		xhr.onload = () => {
			if (xhr.status >= 200 && xhr.status < 300) {
				let stored: MediaFile | null = null;
				try {
					stored = JSON.parse(xhr.responseText) as MediaFile;
				} catch {
					/* no file in the answer: not stored at this address */
				}
				if (stored?.id === id) {
					resolve(stored);
					return;
				}
				reject(
					new UploadError(
						`Your server stored ${file.name} somewhere this page can't find it. Update your server, then add the file again.`,
						xhr.status,
						true,
					),
				);
				return;
			}
			let message = `Your server couldn't store ${file.name} (${xhr.status}).`;
			try {
				const body = JSON.parse(xhr.responseText) as { error?: string };
				if (body.error) message = body.error;
			} catch {
				/* the status says it */
			}
			reject(new UploadError(message, xhr.status));
		};
		xhr.onerror = () => reject(new UploadError(`Couldn't reach your server to upload ${file.name}.`, 0));
		xhr.send(form);
	});
}

/** What the server knows of a page file's upload (`GET /api/media/uploads`). */
export type PageFileState =
	| { state: 'done' }
	| { state: 'uploading'; filename: string; received: number; total: number | null }
	/**
	 * `refused`: the server refused the file, so the device holding it does not send it again.
	 * `stopped_ms_ago`: how long before this answer the upload stopped.
	 */
	| { state: 'failed'; filename: string; reason: string; refused: boolean; stopped_ms_ago: number }
	| { state: 'missing' };

/** What the server knows of each of these files' uploads: up to 100 ids, each answered. */
export function getMediaUploads(ids: string[]): Promise<Record<string, PageFileState>> {
	return apiGet<Record<string, PageFileState>>('/media/uploads', { ids: ids.join(',') });
}

/**
 * Tell the server these page files are coming, before a request can carry
 * their bytes: up to 100. Each reads as arriving until its bytes begin
 * (`POST /api/media/uploads`).
 */
export function announcePageFiles(files: { id: string; filename: string; size: number }[]): Promise<void> {
	return apiSend<void>('POST', '/media/uploads', { files });
}

/** Whether any page names each of these files, as the server has every page now: up to 100 ids, each answered. */
export function getNamedUploads(ids: string[]): Promise<Record<string, boolean>> {
	return apiGet<Record<string, boolean>>('/media/uploads/named', { ids: ids.join(',') });
}

// =============================================================================
// Chats - Chat Management
// =============================================================================

export interface ChatMessage {
	role: 'user' | 'assistant' | 'system';
	content: string;
	timestamp: string;
}

/**
 * Update a chat (title and/or icon)
 */
export function updateChat(
	chatId: string,
	updates: {
		title?: string;
		icon?: string | null;
		icon_color?: string | null;
		threadId?: string | null;
	}
): Promise<{
	conversation_id: string;
	title: string;
	icon?: string | null;
	icon_color?: string | null;
	updated_at: string;
}> {
	return apiSend('PATCH', `/chats/${chatId}`, updates);
}

/**
 * Delete a chat
 */
export function deleteChat(chatId: string): Promise<{ deleted: boolean }> {
	return apiSend<{ deleted: boolean }>('DELETE', `/chats/${chatId}`);
}

// =============================================================================
// Projects API — the "room" a chat lives in
//
// A project is something unresolved in the person's life that can be finished
// and takes more than one step. It ends finished or archived, and can sit under
// a thing. It gathers entities, chats, and pages as URL-native members and
// carries an icon, a color and a brief (`instructions`).
// A chat lives in at most one project (see `updateChat`'s `threadId`).
// =============================================================================

/** Core Project row (no counts). Returned by create/update. */
export interface Project {
	id: string;
	name: string;
	icon: string | null;
	accent_color: string | null;
	/** A cover picture's url, as a page has. Absent from a box below API 7. */
	cover_url?: string | null;
	instructions: string | null;
	/** What the project aims for: the first day of a day, week, month or season, `YYYY-MM-DD`. Absent from a box below API 8. */
	target_on?: string | null;
	/** Which span `target_on` starts. Set whenever `target_on` is. */
	target_span?: ProjectTargetSpan | null;
	/** The main link: the subject the project is mainly about, as its ref url. It is the one you chose, or else the first subject linked; absent on a project with no links. Absent from a server below API 11. */
	main_subject_url?: string | null;
	sort_order: number;
	/** When you archived the project: kept, out of the working view. Not the trash. A project has no other state. */
	archived_at: string | null;
	/** How far a chat in the project reaches: 0 only its items, 1 everything, 0.5 everything with its items first. */
	answers_from?: number;
	/** What the project aims for, in your words. Absent from a server below API 13. */
	goal?: string | null;
	/** Virtues Tracking. On only with a goal (below API 16, a goal and a target). Nothing on the server reads it yet. */
	is_tracking?: boolean;
	/** The look back your server was asked for when the project was made: `year`. Null on a project made before look backs. Absent from a server below API 19. */
	look_back?: string | null;
	/** When the look back finished. Null with `look_back` set is a look back that is running or waiting for search. */
	looked_back_at?: string | null;
	created_at: string;
	updated_at: string;
}

/** The span a project's target covers (`$lib/projects/target`). */
export type ProjectTargetSpan = 'day' | 'week' | 'month' | 'season';

/** List-view summary — adds member and chat counts. */
export interface ProjectSummary extends Project {
	item_count: number;
	chat_count: number;
	/** Every subject linked, as ref urls in the order added. Absent from a server below API 14. */
	link_urls?: string[];
	/** Tracking is on and your server filed something in after you last opened the page. Absent below API 17. */
	has_unseen?: boolean;
}

/** A subject whose whole name a new project's name matches. */
export interface SubjectMatch {
	url: string;
	kind: 'person' | 'place' | 'organization' | 'object';
	name: string;
}

/** GET /api/subjects/match — the subjects you already have under this name. */
export function matchSubjectName(name: string): Promise<SubjectMatch[]> {
	return apiGet<SubjectMatch[]>('/subjects/match', { name });
}

/**
 * What a member is to the project.
 *  - `library`    grounds chat (the default for anything you add)
 *  - `manuscript` yours to write — kept out of retrieval, so a draft is never
 *                 cited back at you as if it were a source
 *  - `pin`        nav-only shortcut
 */
export type ProjectItemRole = 'library' | 'manuscript' | 'pin';

/** A single URL-native member of a Project. */
export interface ProjectItem {
	url: string;
	sort_order: number;
	role: ProjectItemRole;
	added_at: string;
	/** `user` (you filed it), `magnet`, or `model` (filed into a project set to Adding: Automatic). Absent from an older box. */
	added_by?: 'user' | 'magnet' | 'model';
	/** Why the model filed it, one line. */
	reason?: string | null;
	/** Resolved by the server with the project. Absent from a box older than the field. */
	title?: string;
	kind?: string;
	/** Drive files only: `extraction_status` as stored. */
	status?: string;
	/** Records only: when it happened, so a project's line puts it on its own day. */
	occurred_at?: string;
	/** Where it opens when that is not `url`: a recorded conversation opens on its day's page. */
	open_url?: string;
}

/** One entity referenced across a project's members. */
export interface ProjectGraphNode {
	/** Ref URL, e.g. `/person/pe_abc` — also the node's identity. */
	url: string;
	entity_type: string;
	name: string;
	/** Member urls referencing this entity; drives click-to-filter. */
	item_urls: string[];
}

/** Two entities that share at least one member. */
export interface ProjectGraphEdge {
	source: string;
	target: string;
	weight: number;
}

export interface ProjectGraph {
	nodes: ProjectGraphNode[];
	edges: ProjectGraphEdge[];
}

/** GET /api/projects/:id — a Project plus its ordered members. */
/** A chat filed in a project, as the project's own detail lists it. */
export interface ProjectChat {
	id: string;
	title: string;
	icon: string | null;
	message_count: number;
	last_message_at: string;
	/** When the chat began. Absent from a box below API 6. */
	created_at?: string;
}

export interface ProjectDetail extends Project {
	items: ProjectItem[];
	/** Every chat filed here. Absent from a box older than the field. */
	chats?: ProjectChat[];
	/** Its open tasks, and open tasks homed elsewhere that are also about it. */
	tasks?: Task[];
	tasks_also_about?: Task[];
}

/** One day of a project's week: minutes spent and minutes ahead. */
export interface ProjectWeekDay {
	date: string;
	done_minutes: number;
	ahead_minutes: number;
}

/** An active project's week, day by day. */
export interface ProjectWeek {
	id: string;
	name: string;
	icon: string | null;
	accent_color: string | null;
	days: ProjectWeekDay[];
}

/** GET /api/projects/week — each active project's time over seven days. */
export interface Week {
	start: string;
	today: string;
	threads: ProjectWeek[];
	/** Recorded minutes in no project, one per day. */
	unfiled_minutes: number[];
}

/** The week from `start` (`YYYY-MM-DD`), or the owner's current week. */
export function getProjectWeek(start?: string): Promise<Week> {
	return apiGet<Week>('/projects/week', start ? { start } : {});
}

/** GET /api/projects — all Projects with counts. */
export async function listProjects(opts?: {
	includeArchived?: boolean;
	/** Only the projects holding this member url (a page asking where it is filed). */
	member?: string;
}): Promise<{ threads: ProjectSummary[] }> {
	return apiGet<{ threads: ProjectSummary[] }>('/projects', {
		include_archived: opts?.includeArchived ? 'true' : undefined,
		member: opts?.member,
	});
}

/** PUT /api/projects/reorder — your order of projects, most significant first. */
export async function reorderProjects(ids: string[]): Promise<void> {
	await apiSend('PUT', '/projects/reorder', { ids });
}

/**
 * POST /api/projects/:id/archive — archive a project. Reversible; no confirm
 * needed. With no body, every box archives it.
 */
export function archiveProject(id: string): Promise<void> {
	return apiSend<void>('POST', `/projects/${encodeURIComponent(id)}/archive`);
}

/** POST /api/projects/:id/seen — you opened the project's page. Below API 17 the route is missing. */
export function markProjectSeen(id: string): Promise<void> {
	return apiSend<void>('POST', `/projects/${encodeURIComponent(id)}/seen`);
}

/** POST /api/projects/:id/unarchive — unarchive it. */
export function unarchiveProject(id: string): Promise<void> {
	return apiSend<void>('POST', `/projects/${encodeURIComponent(id)}/unarchive`);
}

/** GET /api/projects/:id — a Project with its ordered members. */
export async function getProject(id: string): Promise<ProjectDetail> {
	const p = await apiGet<ProjectDetail>(`/projects/${encodeURIComponent(id)}`);
	return { ...p, tasks: p.tasks?.map(taskIn), tasks_also_about: p.tasks_also_about?.map(taskIn) };
}

/** POST /api/projects — create a Project. */
export function createProject(body: {
	name: string;
	icon?: string | null;
	accent_color?: string | null;
	/** A subject to link it to from the start, as its ref url. */
	main_subject_url?: string | null;
	/** What it aims for. */
	goal?: string | null;
}): Promise<Project> {
	return apiSend<Project>('POST', '/projects', body);
}

/**
 * PUT /api/projects/:id — update a Project. For the nullable fields
 * (`icon`/`accent_color`/`instructions`): omit the key to leave
 * unchanged, send `null` to clear, send a value to set.
 */
export function updateProject(
	id: string,
	patch: {
		name?: string;
		icon?: string | null;
		accent_color?: string | null;
		cover_url?: string | null;
		instructions?: string | null;
		/** A day inside the target's span; null removes the target. */
		target_on?: string | null;
		target_span?: ProjectTargetSpan;
		main_subject_url?: string | null;
		sort_order?: number;
		answers_from?: number;
		/** null removes the goal, which also turns tracking off. A goal on a project that had none turns tracking on. */
		goal?: string | null;
		/** Virtues Tracking. True needs a goal. */
		is_tracking?: boolean;
	}
): Promise<Project> {
	return apiSend<Project>('PUT', `/projects/${encodeURIComponent(id)}`, patch);
}

/** The first words of one thing in a project: a page's opening lines, a file's first text, a link's title and description, a chat's first question and reply. */
export interface ItemPreview {
	title?: string;
	question?: string;
	text: string;
	/** A kept piece of a page. Its `title` is the page's and its `text` your reason for keeping it. */
	piece?: BookmarkPiece;
}

/** GET /api/projects/:id/previews — previews keyed by the item's url. A thing with no text has no entry. */
export function getProjectPreviews(id: string): Promise<Record<string, ItemPreview>> {
	return apiGet<Record<string, ItemPreview>>(`/projects/${encodeURIComponent(id)}/previews`);
}

/** One span of time spent in the app on a project's tabs. */
export interface ProjectTimeSpan {
	project_id: string;
	started_at: string;
	ended_at: string;
}

/** POST /api/projects/time — spans the week counts as time spent. */
export function recordProjectTime(device_id: string, spans: ProjectTimeSpan[]): Promise<{ stored: number }> {
	return apiSend<{ stored: number }>('POST', '/projects/time', { device_id, spans });
}

/** DELETE /api/projects/:id */
export async function deleteProject(id: string): Promise<void> {
	await apiSend('DELETE', `/projects/${encodeURIComponent(id)}`);
}

// =============================================================================
// View Entity (sidebar smart-section rows — resolved client-side from
// /api/chats and listPages; the folder/view CRUD API was removed.)
// =============================================================================

export interface ViewEntity {
	id: string;
	name: string;
	namespace: string;
	icon: string;
	updated_at?: string;
}

// =============================================================================
// Developer SQL API
// =============================================================================


// =============================================================================
// Project Items API — the URL-native members of a Project
//
// (Listing comes back inside `getProject(id)` as `ProjectDetail.items`; there is
// no separate GET.)
// =============================================================================

/** POST /api/projects/:id/items — add a member URL to a Project. */
export function addProjectItem(projectId: string, url: string): Promise<ProjectItem> {
	return apiSend<ProjectItem>('POST', `/projects/${encodeURIComponent(projectId)}/items`, {
		url: sanitizeUrl(url),
	});
}

/** DELETE /api/projects/:id/items — remove a member URL from a Project. */
export async function removeProjectItem(projectId: string, url: string): Promise<void> {
	await apiSend('DELETE', `/projects/${encodeURIComponent(projectId)}/items`, { url });
}

/** PUT /api/projects/:id/items/reorder — set the member order by URL. */
export async function reorderProjectItems(projectId: string, urls: string[]): Promise<void> {
	await apiSend('PUT', `/projects/${encodeURIComponent(projectId)}/items/reorder`, { urls });
}

/** PUT /api/projects/:id/items/role — set what a member is to the project. */
export function setProjectItemRole(
	projectId: string,
	url: string,
	role: ProjectItemRole
): Promise<ProjectItem> {
	return apiSend<ProjectItem>('PUT', `/projects/${encodeURIComponent(projectId)}/items/role`, {
		url,
		role,
	});
}

/**
 * GET /api/projects/:id/graph — entities referenced across the members.
 * Built only from things explicitly filed or linked (`[@ref]`); nothing is
 * inferred, so an entity merely mentioned inside a PDF will not appear.
 */
export function getProjectGraph(projectId: string): Promise<ProjectGraph> {
	return apiGet<ProjectGraph>(`/projects/${encodeURIComponent(projectId)}/graph`);
}

// =============================================================================
// Pages API
// =============================================================================

/**
 * How a page holds its text: `tree`, a Yjs XML tree under the document
 * contract (`crates/virtues-document`) for the block editor, or `markdown`
 * in a Y.Text, for a page the server has not moved to blocks yet, which
 * this app shows read only.
 */
export type PageFormat = 'markdown' | 'tree';

export interface Page {
	id: string;
	title: string;
	/** Markdown either way: for a block page, the export of its tree. */
	content: string;
	project_id: string | null;
	icon: string | null;
	/** `--cat-*` token key ('orange', 'emerald'), never a hex. Migration 0079. */
	icon_color: string | null;
	cover_url: string | null;
	tags: string | null; // JSON array string: '["tag1", "tag2"]'
	created_at: string;
	updated_at: string;
	/** Absent from a server older than block pages, where every page is markdown. */
	format?: PageFormat;
	/**
	 * The document contract the page is written under (`GET /api/pages/:id`
	 * only); null when the server could not read the page's document, absent
	 * from a server older than the contract.
	 */
	contract?: number | null;
	/** The newest contract the server reads (`GET /api/pages/:id` only). */
	box_contract?: number;
	/** `screen`, or a printable sheet. Absent from a server older than page layout. */
	paper?: PagePaper;
	/** One column or two; two is drawn only on paper. */
	column_count?: 1 | 2;
	/** A report's header, when it has one. */
	masthead?: Masthead | null;
	/**
	 * `page` or `article` (`GET /api/pages/:id` only): an article's markdown
	 * reads as an article, its footnotes, figures and veils included. Absent
	 * from a server older than articles in blocks.
	 */
	kind?: 'page' | 'article';
	/**
	 * Which copy of a block page's document the server holds
	 * (`GET /api/pages/:id` only): this device keeps its copy under it. Null
	 * for a markdown page and a block page from before lineages; absent from
	 * an older server.
	 */
	lineage?: string | null;
}

export interface PageSummary {
	id: string;
	title: string;
	/** The first line of text after the title, plain. Empty when the page has no text. */
	excerpt: string;
	/** The open projects that hold this page. A page can be in several. */
	threads: { id: string; name: string }[];
	icon: string | null;
	icon_color: string | null;
	cover_url: string | null;
	tags: string | null; // JSON array string: '["tag1", "tag2"]'
	created_at: string;
	updated_at: string;
}

export interface PageListResponse {
	pages: PageSummary[];
	total: number;
	limit: number;
	offset: number;
}

// ============================================================================
// Tasks — the owner's to-do list (/api/tasks)
// ============================================================================

export type TaskActor = 'owner' | 'assistant';
export type TaskStatus = 'open' | 'active' | 'done' | 'dismissed';
export type RecurUnit = 'day' | 'week' | 'month' | 'year';

/** Something a task is about: a project or a subject. */
/** A time you asked to be reminded of a task, and when you asked. */
export interface TaskReminder {
	id: string;
	remind_at: string;
	created_at: string;
}

export interface TaskLink {
	kind: 'project' | 'person' | 'place' | 'org' | 'object';
	id: string;
}

export interface Task {
	id: string;
	title: string;
	notes: string | null;
	status: TaskStatus;
	/** The deadline, a day, `YYYY-MM-DD`. */
	due_on: string | null;
	/** When it is planned to start, on the calendar. With `duration_minutes`
	 *  it is the block the task fills. Independent of `due_on`. */
	planned_at: string | null;
	/** Its home, one at most of these five. Absent fields: a box older than them. */
	project_id: string | null;
	object_id?: string | null;
	person_id?: string | null;
	place_id?: string | null;
	org_id?: string | null;
	/** What else it is about, besides its home. */
	also_about?: TaskLink[];
	/**
	 * How long it takes, in minutes, and whether your server filled that in
	 * as an estimate. Absent from a server older than the fields.
	 */
	duration_minutes?: number | null;
	is_duration_estimated?: boolean;
	/**
	 * You said the task is fine with no project and no day, so the Inbox's
	 * Triage section leaves it out. Absent from a server older than the field.
	 */
	is_triaged?: boolean;
	/** Low, medium or high, or null when it has none. Absent from a server older than the field. */
	priority?: TaskPriority | null;
	/**
	 * The times you asked to be reminded of it, earliest first, past ones
	 * included. Absent from a server older than the field.
	 */
	reminders?: TaskReminder[];
	/**
	 * It recurs every `recur_every` `recur_unit`s, counted from the day it is
	 * finished. Both null: once. Absent from a box older than the fields.
	 */
	recur_every?: number | null;
	recur_unit?: RecurUnit | null;
	/** The occurrence this one followed, for a task that recurred. */
	recurred_from_id?: string | null;
	/** Who created it: typed into the list, asked for in chat, or the assistant's own. */
	origin: 'owner' | 'chat' | 'assistant';
	/** An app URL (`/page/page_…`) the task came from. */
	source_url: string | null;
	sort_order: number;
	closed_at: string | null;
	created_at: string;
	updated_at: string;
}

/** A task's priority (`lib/tasks/priority.ts`). */
export type TaskPriority = 'low' | 'medium' | 'high';

/** What your server guessed about a task being typed: each field null when it has no guess. */
export interface TaskGuess {
	project_id: string | null;
	/** A person's ref url, `/person/{id}`. */
	person_url: string | null;
	person_name: string | null;
	minutes: number | null;
}

/** POST /api/tasks/guess — the project, person and length of a task being typed. One lite-slot call; nothing is saved. A server without the route answers 404. */
export function guessTask(text: string): Promise<TaskGuess> {
	return apiSend<TaskGuess>('POST', '/tasks/guess', { text });
}

export interface TaskEvent {
	id: number;
	task_id: string;
	author: TaskActor;
	kind: 'created' | 'edited' | 'status' | 'note';
	body: Record<string, unknown>;
	chat_id: string | null;
	created_at: string;
}

export interface NewTask {
	title: string;
	notes?: string | null;
	due_on?: string | null;
	planned_at?: string | null;
	project_id?: string | null;
	object_id?: string | null;
	person_id?: string | null;
	place_id?: string | null;
	org_id?: string | null;
	also_about?: TaskLink[];
	recur_every?: number | null;
	recur_unit?: RecurUnit | null;
	duration_minutes?: number | null;
	priority?: TaskPriority | null;
}

/**
 * A partial edit: `null` clears a field, an absent key leaves it. Recurrence
 * is set or cleared as a pair. Giving a task one new home takes it out of the
 * old one, and `also_about` replaces the whole list.
 */
export type TaskPatch = Partial<
	Pick<
		Task,
		| 'title'
		| 'notes'
		| 'status'
		| 'due_on'
		| 'planned_at'
		| 'project_id'
		| 'object_id'
		| 'person_id'
		| 'place_id'
		| 'org_id'
		| 'also_about'
		| 'recur_every'
		| 'recur_unit'
		| 'sort_order'
		| 'duration_minutes'
		| 'is_triaged'
		| 'priority'
	>
>;

/** The API version from which a task's planned time is `planned_at` (`api_version.rs`, 12). */
const PLANNED_AT_API = 12;

/**
 * A task as this app reads it. A server below API version 12 sends the
 * planned time as `due_at`.
 * TODO(2026-11-28): migrate: drop once MIN_BOX_API reaches 12.
 */
export function taskIn<T extends Task>(t: T): T {
	if (t.planned_at !== undefined) return t;
	const { due_at, ...rest } = t as T & { due_at?: string | null };
	return { ...rest, planned_at: due_at ?? null } as T;
}

/** What to send for a new task or a change: a server below API version 12 takes the planned time as `due_at`. */
async function taskOut<T extends { planned_at?: string | null }>(body: T): Promise<object> {
	if (!('planned_at' in body)) return body;
	const version = await boxApiVersion();
	if (version === null || version >= PLANNED_AT_API) return body;
	const { planned_at, ...rest } = body;
	return { ...rest, due_at: planned_at };
}

export async function listTasks(
	status: 'open' | 'closed' | 'all' = 'open',
	filter: { project_id?: string; object_id?: string } = {},
): Promise<Task[]> {
	return (await apiGet<Task[]>('/tasks', { status, ...filter })).map(taskIn);
}

/** POST /api/tasks/:id/reminders — remind you of the task at a time still to come. */
export async function addTaskReminder(id: string, remind_at: string): Promise<Task> {
	return taskIn(await apiSend<Task>('POST', `/tasks/${encodeURIComponent(id)}/reminders`, { remind_at }));
}

/** DELETE /api/tasks/:id/reminders/:reminder_id — take one reminder off. */
export async function removeTaskReminder(id: string, reminderId: string): Promise<Task> {
	return taskIn(await apiSend<Task>('DELETE', `/tasks/${encodeURIComponent(id)}/reminders/${encodeURIComponent(reminderId)}`));
}

export async function getTask(id: string): Promise<Task> {
	return taskIn(await apiGet<Task>(`/tasks/${encodeURIComponent(id)}`));
}

export async function createTask(task: NewTask): Promise<Task> {
	return taskIn(await apiSend<Task>('POST', '/tasks', await taskOut(task)));
}

export async function updateTask(id: string, patch: TaskPatch): Promise<Task> {
	return taskIn(await apiSend<Task>('PATCH', `/tasks/${id}`, await taskOut(patch)));
}

/** DELETE /api/tasks/:id — delete a task for good, with its history. */
export async function deleteTask(id: string): Promise<void> {
	await apiSend('DELETE', `/tasks/${encodeURIComponent(id)}`);
}

export function addTaskNote(id: string, text: string): Promise<TaskEvent> {
	return apiSend('POST', `/tasks/${id}/notes`, { text });
}

export interface RefSearchResult {
	id: string;
	name: string;
	entity_type: string;
	icon: string;
	url: string;
	mime_type?: string;
	/** The line under the name, by kind: how you know a person, a place's
	 *  address, an organization's relationship or type, the project a page or
	 *  chat is in. A box older than this field omits it. */
	detail?: string | null;
	/** A person's picture as stored, usually a box path. A box older than this field omits it. */
	picture?: string | null;
	/** When the row was written (RFC 3339). A box older than this field omits it. */
	created_at?: string;
	/** When the row last changed (RFC 3339). A box older than this field omits it. */
	updated_at?: string;
}

/** A skill `/name` starts, as the composer's `/` menu lists it
 *  (`GET /api/composer/skills`). */
export interface SkillSummary {
	name: string;
	description: string;
	icon?: string | null;
	source: "shipped" | "authored";
	/** The skill behind it. A server from before the field leaves it out. */
	skill_id?: string;
}

export interface SkillList {
	skills: SkillSummary[];
	/** The skill that writes skills: the menu's pinned create row. */
	create?: SkillSummary | null;
}

/** The skills the `/` menu offers: shipped first, then the person's own. */
export function listSkillMenu(): Promise<SkillList> {
	return apiGet<SkillList>("/composer/skills");
}

/** One part of a day in the chat sky (`api::sky::Moment`). Hours count from
 *  the day's local midnight in its own zone; last night starts below zero. */
export interface SkyMoment {
	id: string;
	kind: "stay" | "event" | "workout" | "sleep";
	start_hour: number;
	end_hour: number;
	label: string;
	place_id: string | null;
	/** A calendar item that has not started yet. */
	planned: boolean;
	/** The record the moment is mentioned by, when it has one row. */
	url: string | null;
	/** What clicking the dot offers to mention. */
	links: SkyLink[];
	/** How unusual its place is for its hour and weekday, 0 (always there
	 *  then) to 1 (never), or null when there is nothing to compare yet. */
	novelty: number | null;
}

/** A place, a person or a purchase a moment opens to (`api::sky::SkyLink`). */
export interface SkyLink {
	url: string;
	label: string;
	kind: "place" | "person" | "purchase";
}

export interface SkyDay {
	date: string;
	zone: string;
	/** Hours since local midnight, when the day is today. */
	now_hour: number | null;
	moments: SkyMoment[];
	weather: { temperature_c: number | null; condition: string } | null;
	/** The day's conversations, in week reads only (`api::sky::SkyConversation`). */
	conversations?: SkyConversation[];
}

/** A message thread's day, an email thread or a voice conversation, as the Graph draws it. */
export interface SkyConversation {
	id: string;
	kind: 'message' | 'email' | 'voice';
	start_hour: number;
	end_hour: number;
	label: string;
	/** `/conversation/<id>`. */
	url: string;
	/** The first open project it is filed in. */
	project: { id: string; name: string } | null;
	/** The people and places it is about, people first. */
	links: SkyLink[];
}

/** A local day (`YYYY-MM-DD`) as the chat sky draws it. */
export function getSkyDay(date: string): Promise<SkyDay> {
	return apiGet<SkyDay>(`/sky/day/${encodeURIComponent(date)}`);
}

/** The Monday-to-Sunday week holding a day (`api::sky::SkyWeek`). */
export interface SkyWeek {
	/** The Monday, `YYYY-MM-DD`. */
	start: string;
	days: SkyDay[];
	/** What the week's moments belong to, each moment as `date|id`. */
	threads: SkyThread[];
}

export function getSkyWeek(date: string): Promise<SkyWeek> {
	return apiGet<SkyWeek>(`/sky/week/${encodeURIComponent(date)}`);
}

/** One calendar entry on a local day (`api::calendar::CalendarEntry`). */
export interface CalendarEntry {
	id: string;
	title: string;
	/** Hours since the day's local midnight, cut to the day. An all-day entry is 0 to 24. */
	start_hour: number;
	end_hour: number;
	is_all_day: boolean;
	calendar_name: string | null;
	location_name: string | null;
	/** The record it opens. */
	url: string;
	/** The project it is filed in, itself or through a person on it. */
	project_id: string | null;
}

export interface CalendarDay {
	date: string;
	zone: string;
	/** All-day entries first, then by start. */
	events: CalendarEntry[];
}

/** The Monday-to-Sunday week holding a day, every entry still on (`api::calendar::CalendarWeek`). */
export interface CalendarWeek {
	/** The Monday, `YYYY-MM-DD`. */
	start: string;
	days: CalendarDay[];
}

export function getCalendarWeek(date: string): Promise<CalendarWeek> {
	return apiGet<CalendarWeek>(`/calendar/week/${encodeURIComponent(date)}`);
}

/** One thing inside a moment, at its hour on the moment's band (`api::sky::Piece`). */
export interface SkyPiece {
	id: string;
	kind: "arrive" | "leave" | "message" | "voice" | "purchase";
	hour: number;
	label: string;
	detail: string | null;
	url: string | null;
}

export interface SkyMomentDetail {
	date: string;
	now_hour: number | null;
	moment: SkyMoment;
	pieces: SkyPiece[];
}

/** A moment of a day (its id in `SkyDay`) and what happened inside it. */
export function getSkyMoment(date: string, id: string): Promise<SkyMomentDetail> {
	return apiGet<SkyMomentDetail>(`/sky/moment/${encodeURIComponent(date)}?id=${encodeURIComponent(id)}`);
}

/** A project, page or chat a day's moments belong to (`api::sky::Thread`). */
export interface SkyThread {
	url: string;
	label: string;
	kind: "project" | "page" | "chat";
	/** The ids of the moments it links to. */
	moments: string[];
}

export interface SkyContext {
	date: string;
	threads: SkyThread[];
}

export function getSkyContext(date: string): Promise<SkyContext> {
	return apiGet<SkyContext>(`/sky/context/${encodeURIComponent(date)}`);
}


export interface RefSearchResponse {
	results: RefSearchResult[];
}

/**
 * List all pages with optional pagination and workspace filter
 */
export function listPages(limit?: number, offset?: number): Promise<PageListResponse> {
	return apiGet<PageListResponse>('/pages', { limit, offset });
}

/**
 * Get a single page by ID
 */
export function getPage(id: string): Promise<Page> {
	return apiGet<Page>(`/pages/${id}`);
}

/**
 * Create a new page
 */
export function createPage(
	title: string,
	content: string = '',
	project_id: string | null = null,
	options?: { icon?: string; cover_url?: string; tags?: string }
): Promise<Page> {
	return apiSend<Page>('POST', '/pages', { title, content, threadId: project_id, ...options });
}

/**
 * Update an existing page
 */
export type PagePaper = 'screen' | 'a4' | 'letter';

/** A report's header: the label above the title, the byline, the last day its records cover, its subjects as app routes, and its abstract. */
export interface Masthead {
	label?: string;
	byline?: string;
	/** `YYYY-MM-DD`. */
	records_through?: string;
	subjects?: string[];
	abstract?: string;
	/** Kept but not drawn: the page's Report header is off. */
	hidden?: boolean;
}

/** How a page is laid out. What is left out keeps its value; `masthead: null` takes the header off. */
export interface PageLayout {
	paper?: PagePaper;
	column_count?: 1 | 2;
	masthead?: Masthead | null;
}

/** PUT /api/pages/:id/layout */
export function setPageLayout(id: string, layout: PageLayout): Promise<Page> {
	return apiSend<Page>('PUT', `/pages/${encodeURIComponent(id)}/layout`, layout);
}

export function updatePage(
	id: string,
	updates: {
		title?: string;
		content?: string;
		project_id?: string | null;
		icon?: string | null;
		icon_color?: string | null;
		cover_url?: string | null;
		tags?: string | null;
	}
): Promise<Page> {
	return apiSend<Page>('PUT', `/pages/${id}`, updates);
}

// ============================================================================
// A page's chart block (virtues-core/src/api/page_charts.rs)
// ============================================================================

/** A chart a block holds: what an update reads again and a change starts from. */
export interface KeptChart {
	chart: string | null;
	sql: string;
	/** The `show` result the block keeps, parsed. */
	data?: unknown;
}

/** A drawn chart, for the block to keep. */
export interface DrawnChart {
	chart: string | null;
	sql: string;
	/** The `show` result, as a chat keeps it. */
	data: unknown;
	/** When the rows were read, RFC 3339. */
	drawn_at: string;
}

/** POST /api/pages/charts/draw: a chart from the person's words, or a change to the one the block holds. */
export function drawPageChart(
	req: { question: string; page_text?: string; previous?: KeptChart; change?: string },
	signal?: AbortSignal,
): Promise<DrawnChart> {
	return request<DrawnChart>('/pages/charts/draw', {
		method: 'POST',
		headers: { 'Content-Type': 'application/json' },
		body: JSON.stringify(req),
		signal,
	});
}

/** POST /api/pages/charts/update: the kept query read again, with no model. */
export function updatePageChart(kept: KeptChart): Promise<DrawnChart> {
	return apiSend<DrawnChart>('POST', '/pages/charts/update', kept);
}

/**
 * Delete a page by ID
 */
export async function deletePage(id: string): Promise<void> {
	await apiSend('DELETE', `/pages/${id}`);
}

/**
 * Search entities for an `@` mention. `kinds` keeps only those entity types,
 * `createdAfter` only rows created at or after it; `limit` is capped at 50.
 */
export function searchRefs(
	query: string,
	opts: { kinds?: string[]; createdAfter?: Date; limit?: number; signal?: AbortSignal } = {},
): Promise<RefSearchResponse> {
	return request<RefSearchResponse>('/pages/search/refs', {
		query: {
			q: query,
			kinds: opts.kinds?.join(','),
			created_after: opts.createdAfter?.toISOString(),
			limit: opts.limit,
		},
		signal: opts.signal,
	});
}

/**
 * Append a markdown block to a page THROUGH Yjs (agents/record/researcher.md D4).
 *
 * Safe when the page is open in an editor: the server applies the insert to the
 * authoritative Yjs doc and broadcasts it, so an open editor merges the block
 * instead of being clobbered by a content replace.
 */
export function appendToPage(pageId: string, markdown: string): Promise<{ content: string }> {
	return apiSend<{ content: string }>('POST', `/pages/${encodeURIComponent(pageId)}/append`, {
		markdown,
	});
}

// ============================================================================
// Backlinks / References API
// ============================================================================

/** A page that links TO the queried page (an inbound reference). */
export interface Backlink {
	id: string;
	title: string;
	icon: string | null;
	/** One-line plain-text snippet of the surrounding context. */
	snippet: string;
	updated_at: string;
}

/** Get inbound references (pages that link to the given page). */
export async function getPageBacklinks(pageId: string): Promise<Backlink[]> {
	const data = await apiGet<{ backlinks?: Backlink[] }>(`/pages/${pageId}/backlinks`);
	return data.backlinks ?? [];
}

// ============================================================================
// Setup state API
// ============================================================================

export interface SetupStep {
	id: string;
	title: string;
	done: boolean;
	/** Server-authored copy for the step's current state — render verbatim. */
	detail?: string;
	/**
	 * Cosmetic hint only (e.g. "ipv6_direct", "byo", or a network class).
	 * Behavior must key off `done`; unknown/missing kinds render like today.
	 */
	kind?: string;
}

/** A collector that is paired and running but missing a permission it needs. */
export interface DegradedCollector {
	device_id: string;
	label?: string | null;
	/** Capability names the collector reports NOT having, e.g. "full_disk_access". */
	denied: string[];
	stale: boolean;
	checked_at?: string | null;
}

export interface SetupState {
	setup: SetupStep[];
	/** The server is up: claimed by its first device. */
	setup_complete: boolean;
	onboarding: SetupStep[];
	/** The box has something to keep a record of — at least one source. */
	onboarding_complete: boolean;
	/** Collectors running with a denied permission — a ✓ over one of these lies. */
	degraded?: DegradedCollector[];
	/** The interview has an answer but no document yet — show "underway". */
	interview_started?: boolean;
	/** `new` | `onboarding` | `active`. `active` means finished OR dismissed —
	 *  both stop the redirect. Backed by app_user_profile.onboarding_status,
	 *  which already tracked this life stage before a second flag was added. */
	onboarding_status: string;
}

/**
 * Remember that onboarding was declined — or offer it again with `false`.
 *
 * The app routes on this, so a skip that wasn't persisted would put the same
 * page back in front of someone on every launch.
 */
export async function skipOnboarding(skipped = true): Promise<void> {
	await apiSend('POST', '/setup/skip-onboarding', { skipped });
}

// ---- Getting started: one room, one derived truth (api/getting_started.rs) ----

export type GettingStartedStepId = 'connect_ai' | 'introductions' | 'connect_world' | 'timeline' | 'interview';

export interface GettingStartedStep {
	id: GettingStartedStepId;
	title: string;
	status: 'done' | 'open' | 'skipped';
	/** How a done step got done, where it matters ("subscription" | "byo" |
	 *  "chatgpt_plan"). */
	via?: string;
	/** Server-authored copy for the step's current state — render verbatim. */
	detail?: string;
	/** Started but not done (the interview has begun, no document yet). */
	underway?: boolean;
	/** The person moved past this step themselves (skip/continue). */
	acknowledged?: boolean;
	/** Integrations in place — on the step that counts them. */
	connected?: number;
	/** What is actually feeding the record, named. */
	sources?: string[];
}

export interface GettingStartedState {
	ai_connected: boolean;
	steps: GettingStartedStep[];
	first_day: string | null;
	graduated: boolean;
	/** The interview has begun inside the room, at this instant (ISO). */
	interview_started_at: string | null;
}

/** Raw fetch on purpose: the store reads "unsupported" off `404|Not Found` in
 *  this message, which request()'s server-supplied text would not carry. */
export async function getGettingStarted(): Promise<GettingStartedState> {
	const res = await fetch(`${API_BASE}/getting-started`);
	if (!res.ok) throw new Error(`Failed to get getting-started state: ${res.statusText}`);
	return res.json();
}

/** Skip (or un-skip) one step. Answers with the new state. */
export function skipGettingStartedStep(
	step: GettingStartedStepId,
	skipped = true
): Promise<GettingStartedState> {
	return apiSend<GettingStartedState>('POST', '/getting-started/skip', { step, skipped });
}

export function getSetupState(): Promise<SetupState> {
	return apiGet<SetupState>('/setup/state');
}


// ============================================================================
// Tier 2 wrappers — routed through the shared request() layer (ApiError + status).
// Inputs are typed precisely; outputs use a generic passthrough (<T = unknown>)
// so each call site reuses the response type it already declares locally.
// ============================================================================

// ── Assistant profile ────────────────────────────────────────────────────────
export function getAssistantProfile<T = unknown>(): Promise<T> {
	return apiGet<T>('/assistant-profile');
}
export function updateAssistantProfile<T = unknown>(patch: Record<string, unknown>): Promise<T> {
	return apiSend<T>('PUT', '/assistant-profile', patch);
}

/**
 * Change some of your UI preferences, keeping the rest. The server replaces
 * `ui_preferences` whole, so this reads them first; a failed read throws
 * rather than writing, because writing the patch alone would erase every
 * other preference.
 */
// One write at a time: each reads the stored preferences and writes them back
// merged, so two that overlapped (a theme click during a background change)
// would each drop the other's key.
let uiPreferencesWrite: Promise<void> = Promise.resolve();

export function updateUiPreferences(patch: Record<string, unknown>): Promise<void> {
	const write = uiPreferencesWrite.then(async () => {
		const profile = await getAssistantProfile<{ ui_preferences?: Record<string, unknown> }>();
		await updateAssistantProfile({ ui_preferences: { ...(profile?.ui_preferences ?? {}), ...patch } });
	});
	uiPreferencesWrite = write.catch(() => {});
	return write;
}

/** Yesterday's page and today's calendar, for the Mac's morning card (`server/api/morning.rs`). */
export function getMorning(): Promise<Morning> {
	return apiGet<Morning>('/api/morning');
}

// ── Changed lately (Settings) ────────────────────────────────────────────────
/** One change on the Settings page's Changed lately list
 *  (`api/settings_changes.rs`): a setting you changed, or a device you paired. */
export interface SettingsChange {
	/** `setting:<id>` or `paired:<id>`. */
	id: string;
	kind: 'setting' | 'paired';
	/** The setting's id in `lib/settings`, for a setting. */
	setting_id: string | null;
	/** The stored field it wrote, for a setting. */
	field: string | null;
	old_value: unknown;
	new_value: unknown;
	/** The device's name, for a pairing. */
	label: string | null;
	actor: 'owner' | 'assistant' | null;
	occurred_at: string;
	can_undo: boolean;
}

export interface SettingsLately {
	/** Changes and pairings in the last four weeks, newest first. */
	changes: SettingsChange[];
}

export function getSettingsChanges(): Promise<SettingsLately> {
	return apiGet<SettingsLately>('/settings/changes');
}

/** Write a setting change's old value back. `id` is the number in `setting:<id>`. */
export function undoSettingsChange(id: number): Promise<{ ok: boolean }> {
	return apiSend<{ ok: boolean }>('POST', `/settings/changes/${id}/undo`);
}

/** One thing the assistant can do, as the owner switched it (`api/capabilities.rs`). */
export interface Capability {
	id: 'web_search' | 'browser' | 'skills' | 'pages' | 'email' | 'calendar';
	on: boolean;
}

export function getCapabilities(): Promise<Capability[]> {
	return apiGet<Capability[]>('/settings/capabilities');
}

/** Turn one on or off. Returns them all. */
export function setCapability(id: Capability['id'], on: boolean): Promise<Capability[]> {
	return apiSend<Capability[]>('PUT', `/settings/capabilities/${id}`, { on });
}

/** A sample reply in the style notes being typed (`api/style_preview.rs`). */
export interface StylePreview {
	question: string;
	reply: string;
}

export function previewStyle(notes: string, signal?: AbortSignal): Promise<StylePreview> {
	return request<StylePreview>('/settings/style-preview', {
		method: 'POST',
		headers: { 'Content-Type': 'application/json' },
		body: JSON.stringify({ notes }),
		signal,
	});
}

/** One change the settings agent proposes, in stored form (`api/settings_draft.rs`). */
export interface SettingsDraftChange {
	setting_id: string;
	field: string;
	old_value: unknown;
	new_value: unknown;
	/** Appearance: the page applies it, not the server. */
	in_app: boolean;
	/** What happens that you should know before applying, in a sentence. */
	consequence: string | null;
	/** False when what it does can't be put back. */
	can_undo: boolean;
}

/** The settings agent's card for what was typed. `kind` says which card. */
export interface SettingsDraft {
	kind: 'change' | 'choose' | 'open' | 'answer' | 'none';
	changes: SettingsDraftChange[];
	/** For `choose`: one change per option. */
	options: SettingsDraftChange[];
	/** For `open`: the page to send you to, and why. `{name}` is the assistant's name. */
	open: { setting_id: string; reason: string } | null;
	answer: string | null;
	/** For `answer`: the settings it is about. */
	about: string[];
	/** One sentence, shown when nothing else came back. */
	note: string | null;
}

/** The appearance values this browser has, which the server can't see. */
export interface AppearanceValues {
	theme: string;
	accent: string;
	glass: boolean;
	text_size: string;
	reading_font: string;
	reduce_motion: boolean;
}

/** Ask the settings agent for a card from what was typed. Saves nothing. */
export function draftSettings(text: string, app: AppearanceValues): Promise<SettingsDraft> {
	return apiSend<SettingsDraft>('POST', '/settings/draft', { text, app });
}

/** Save drafted changes the owner accepted, recorded as the assistant's. */
/** `old_value` is what the draft said the setting held; the server refuses the draft if it no longer does. */
export function applySettingsDraft(changes: { field: string; new_value: unknown; old_value?: unknown }[]): Promise<{ ok: boolean }> {
	return apiSend<{ ok: boolean }>('POST', '/settings/draft/apply', { changes });
}

// ── Billing / wallet ─────────────────────────────────────────────────────────
export function getBillingLinkStatus<T = unknown>(): Promise<T> {
	return apiGet<T>('/billing/link/status');
}
export function startBillingLink<T = unknown>(): Promise<T> {
	return apiSend<T>('POST', '/billing/link/start');
}
export function openBillingPortal<T = unknown>(): Promise<T> {
	return apiSend<T>('POST', '/billing/portal');
}
/** A Stripe Checkout URL for the account this box is linked to. */
export function subscribeBilling<T = unknown>(): Promise<T> {
	return apiSend<T>('POST', '/billing/subscribe');
}
export function getBillingState<T = unknown>(): Promise<T> {
	return apiGet<T>('/billing/state');
}
/** Needs the app's owner proof: turning it on charges the owner's card. */
export function setBillingAutoTopup<T = unknown>(enabled: boolean): Promise<T> {
	return apiSendProven<T>('POST', '/billing/auto-topup', { enabled });
}
export function getBillingUsage<T = unknown>(): Promise<T> {
	return apiGet<T>('/billing/usage');
}
export function getByoKey<T = unknown>(): Promise<T> {
	return apiGet<T>('/settings/byo-key');
}
/** Save the AI key, with the owner proof. */
export function setByoKey<T = unknown>(body: Record<string, unknown>): Promise<T> {
	return apiSendProven<T>('POST', '/settings/byo-key', body);
}
/** Remove the AI key, with the owner proof. The box reads no body. The empty
 *  object makes a server that still asks for `virtues sudo` answer about that,
 *  rather than about a missing body. */
export function deleteByoKey<T = unknown>(): Promise<T> {
	return apiSendProven<T>('DELETE', '/settings/byo-key', {});
}

// ── Chats (extras beyond createChat/updateChat/deleteChat above) ──────────────
export function listChats<T = unknown>(): Promise<T> {
	return apiGet<T>('/chats');
}
/** A chat and its stored transcript. `signal` lets a view abandon the load
 *  when it navigates away mid-fetch. */
export function getChat<T = unknown>(id: string, signal?: AbortSignal): Promise<T> {
	return request<T>(`/chats/${encodeURIComponent(id)}`, { signal });
}
export function getChatUsage<T = unknown>(id: string): Promise<T> {
	return apiGet<T>(`/chats/${encodeURIComponent(id)}/usage`);
}
/** One piece of the next message's request: a prompt section, a tool, or a
 *  message as it replays. `tokens` is an estimate (four characters a token). */
export interface NextTurnPart {
	name: string;
	tokens: number;
	/** Prompt sections only: before the cache breakpoint. */
	cached?: boolean;
	text?: string;
}
/** One of the chat's latest model calls and what it read from cache. */
export interface CallReading {
	at: string;
	step: number;
	prompt_tokens: number;
	cache_read_tokens: number;
	/** The most the cache could have served: the longest earlier request
	 *  this one started with. */
	reusable_tokens: number;
	/** Where this call first left the one before it; empty when it only
	 *  added to it. */
	diverged_at: string;
}
export interface NextTurnContext {
	model: string;
	mode: string;
	sections: NextTurnPart[];
	tools: NextTurnPart[];
	messages: NextTurnPart[];
	recent_calls: CallReading[];
}
/** What the chat's next message would be sent with, built by the send's own
 *  code (`chat::next_turn_preview`). `inputs` is what the composer would send
 *  beside the message (`chatInstances.turnInputs`). */
export function getNextTurnContext(id: string, inputs: object): Promise<NextTurnContext> {
	return apiSend<NextTurnContext>('POST', `/chats/${encodeURIComponent(id)}/context`, inputs);
}
/** What a URL's thing is called and wears now (`refs::resolve_identities`). */
export interface RefIdentity {
	url: string;
	kind: string;
	title: string;
	icon: string | null;
	color: string | null;
	state: 'live' | 'trashed' | 'gone' | 'unknown';
}
export function resolveRefs(urls: string[]): Promise<{ refs: RefIdentity[] }> {
	return apiSend('POST', '/refs/resolve', { urls });
}


/** The chats with a turn running on the box right now, from any device. */
export function listLiveChats(): Promise<{ running: string[] }> {
	return apiGet('/chats/live');
}
/** The person has this chat on screen: every reply in it so far is read. */
export function markChatSeen(id: string): Promise<unknown> {
	return apiSend('POST', `/chats/${encodeURIComponent(id)}/seen`, {});
}
export function setChatTitle<T = unknown>(body: Record<string, unknown>): Promise<T> {
	return apiSend<T>('POST', '/chats/title', body);
}
/** Say no to the project your server suggested for this chat. It is never suggested for it again. */
export function declineProjectSuggestion(chatId: string): Promise<unknown> {
	return apiSend('POST', `/chats/${encodeURIComponent(chatId)}/project-suggestion/decline`, {});
}
export function cancelChat<T = unknown>(chatId: string): Promise<T> {
	return apiSend<T>('POST', '/chat/cancel', { chatId });
}
export function compactChat<T = unknown>(id: string, force = true): Promise<T> {
	return apiSend<T>('POST', `/chats/${encodeURIComponent(id)}/compact`, { force });
}
export function getChatPermissions<T = unknown>(id: string): Promise<T> {
	return apiGet<T>(`/chats/${encodeURIComponent(id)}/permissions`);
}
export function addChatPermission<T = unknown>(id: string, body: { entity_id: string } & Record<string, unknown>): Promise<T> {
	return apiSend<T>('POST', `/chats/${encodeURIComponent(id)}/permissions`, body);
}
export function removeChatPermission<T = unknown>(id: string, entityId: string): Promise<T> {
	return apiSend<T>(
		'DELETE',
		`/chats/${encodeURIComponent(id)}/permissions/${encodeURIComponent(entityId)}`,
	);
}

// ── Models ───────────────────────────────────────────────────────────────────
export function listModels<T = unknown>(): Promise<T> {
	return apiGet<T>('/models', undefined, { priority: 'low' });
}
export function getModel<T = unknown>(id: string): Promise<T> {
	return apiGet<T>(`/models/${encodeURIComponent(id)}`);
}
export function getRecommendedModels<T = unknown>(): Promise<T> {
	return apiGet<T>('/models/recommended');
}

// ── Block pages (the document contract) ─────────────────────────────────────

/** Something the contract's converter changed or could not carry over. */
export interface DocumentNote {
	at: string;
	message: string;
}

/** A page's text as markdown, live from the server's copy, whatever its format. */
export function getPageMarkdown(
	pageId: string,
): Promise<{ format: 'markdown' | 'tree'; markdown: string }> {
	return apiGet(`/pages/${encodeURIComponent(pageId)}/markdown`);
}

// ── Page versions (yjs history) ──────────────────────────────────────────────

/** One version of a page, as `GET /api/pages/versions/:id` returns it. */
export interface PageVersionDetail {
	id: string;
	page_id: string;
	version_number: number;
	/**
	 * The whole Yjs state, base64, for a markdown page's browser restore;
	 * null for a block page's version, which the server restores.
	 */
	snapshot: string | null;
	content_preview: string | null;
	created_at: string;
	created_by: 'user' | 'ai' | 'auto';
	description?: string | null;
	/** What the snapshot holds; absent from a server older than block pages. */
	format?: PageFormat;
	/** The version as markdown, either format. */
	markdown?: string;
	/** A block version's canonical HTML, without block ids. */
	html?: string | null;
}

/** What putting a version back did: the version it recorded, and what converting changed. */
export interface RestoredVersion {
	/**
	 * The version "Put back vN" became; null when the page already matched,
	 * or when History could not take the entry (the page is put back either way).
	 */
	version_number: number | null;
	/** Whether the page changed; false when it already read as the version. */
	changed?: boolean;
	notes: DocumentNote[];
}

export function listPageVersions<T = unknown>(pageId: string, limit?: number): Promise<T> {
	return apiGet<T>(`/pages/${encodeURIComponent(pageId)}/versions`, { limit });
}
export function getPageVersion<T = PageVersionDetail>(versionId: string): Promise<T> {
	return apiGet<T>(`/pages/versions/${encodeURIComponent(versionId)}`);
}

/**
 * Put a block page back as `versionId` left it. The server keeps the page as
 * it stands first, writes only the blocks that differ, and records the result
 * as "Put back vN".
 */
export function restorePageVersionRequest(pageId: string, versionId: string): Promise<RestoredVersion> {
	return apiSend<RestoredVersion>(
		'POST',
		`/pages/${encodeURIComponent(pageId)}/versions/${encodeURIComponent(versionId)}/restore`,
		{},
	);
}

/**
 * Send a copy this device kept of a block page that is not the page's
 * document (its Yjs state, base64): one from before the page moved to
 * blocks, or one of an earlier document of it, with the `lineage` it was
 * kept under (null when its store named none). The server keeps it as a
 * version when it holds typing the page never had, and says which; `kept`
 * is null when it held none.
 */
export function sendDeviceCopy(
	pageId: string,
	state: string,
	lineage: string | null = null,
): Promise<{ kept: { version_number: number } | null }> {
	return apiSend('POST', `/pages/${encodeURIComponent(pageId)}/device-copy`, lineage === null ? { state } : { state, lineage });
}

// ── Setup (extras beyond getSetupState) ──────────────────────────────────────
export function setupLinkPoll<T = unknown>(): Promise<T> {
	return apiSend<T>('POST', '/setup/link/poll');
}
export function setupLoginStart<T = unknown>(email: string): Promise<T> {
	return apiSend<T>('POST', '/setup/login/start', { email });
}

// ── Data lake ────────────────────────────────────────────────────────────────
export function getLakeStreams<T = unknown>(): Promise<T> {
	return apiGet<T>('/lake/streams');
}

// ── System / telemetry / usage ───────────────────────────────────────────────
/** One row of the box-local AI-call log. Metadata only — never content. */
export interface AiCallRow {
	id: string;
	created_at: string;
	feature: string | null;
	model: string | null;
	prompt_tokens: number;
	completion_tokens: number;
	reasoning_tokens: number;
	/**
	 * Micros-USD, authoritative ONLY when `route === 'wallet'`. Our gateway is
	 * the only upstream that reports a price, so a BYO row is 0-as-unknown —
	 * render it as "your key", never as "$0.00".
	 */
	cost_micros: number;
	/** `wallet` | `byo` — which purse paid. */
	route: string;
}

/** GET /api/telemetry/ai-calls — one page of the call log, newest first. */
export function getAiCallsPage(opts: {
	offset: number;
	limit: number;
	search?: string;
	dir?: 'asc' | 'desc';
}): Promise<{ items: AiCallRow[]; total: number }> {
	return apiGet<{ items: AiCallRow[]; total: number }>('/telemetry/ai-calls', {
		offset: opts.offset,
		limit: opts.limit,
		search: opts.search,
		dir: opts.dir
	});
}
export function getUsageSummary<T = unknown>(): Promise<T> {
	return apiGet<T>('/usage/summary');
}
export function getSubscription<T = unknown>(fresh = false): Promise<T> {
	return apiGet<T>('/subscription', fresh ? { fresh: 1 } : undefined, { priority: 'low' });
}

// ── Narrative identity (wiki) ────────────────────────────────────────────────
// Read-only: the document is edited on its page. (The PUT died with the
// retired abridged copy, 2026-09-01.)
export function getNarrativeIdentity<T = unknown>(): Promise<T> {
	return apiGet<T>('/wiki/narrative-identity');
}

// ── Devices / pairing (extras beyond pairMint/pairDeny/pairStatus) ────────────
export function listDevices<T = unknown>(): Promise<T> {
	return apiGet<T>('/devices');
}

// ── Misc singletons ──────────────────────────────────────────────────────────
export function getDeveloperTables<T = unknown>(): Promise<T> {
	return apiGet<T>('/developer/tables');
}
export function getDriveMedia<T = unknown>(): Promise<T> {
	return apiGet<T>('/drive/media');
}
export function searchUnsplash<T = unknown>(body: Record<string, unknown>): Promise<T> {
	return apiSend<T>('POST', '/unsplash/search', body);
}

// ============================================================================
// Publications — pages the owner shared through the door (api::publications)
// ============================================================================

/** What a link shares: a skill's view or a page. */
export type ShareProducer = { kind: 'skill' | 'page' | 'chat'; id: string };

function producerParams(p: ShareProducer): Record<string, string> {
	return { [`${p.kind}_id`]: p.id };
}

/** One shared link. `link` is null until the door has started, and after revoke. */
export interface Publication {
	id: string;
	producer_kind: 'skill' | 'page' | 'chat';
	producer_id: string;
	title: string;
	size_bytes: number;
	card_title: string | null;
	created_at: string;
	updated_at: string;
	expires_at: string | null;
	revoked_at: string | null;
	open_count: number;
	last_opened_at: string | null;
	/** Asks your server for its data each time it is opened. */
	is_live: boolean;
	link: string | null;
}

/** A query a shared page runs, with what it returns right now. */
export interface SharedQuery {
	sql: string;
	row_count: number;
	sample: Record<string, unknown>[];
}

/** What sharing a skill's page would send, before anything leaves. */
export interface SharePreview {
	title: string;
	/** The page as it will appear, or null when it cannot be shared as it is. */
	html: string | null;
	/** Why it cannot be shared, and what to change. */
	problem: string | null;
	size_bytes: number;
	image_count: number;
	links: string[];
	looks_private: string[];
	/** People, places and things a page names; only the names leave. */
	names: string[];
	/** Images not stored in Drive (from another site, or a file that never arrived), left out of the shared copy. */
	images_left_out: number;
	/**
	 * A block page's skills, audio, video and files, which stay on the
	 * server. Absent from a server older than block pages.
	 */
	embeds_left_out?: number;
	/** A chat: messages that go, and attachments that stay on the server. */
	message_count: number;
	attachments_left_out: number;
	/** The page reads data, so it can be shared as a snapshot or live. */
	reads_data: boolean;
	queries: SharedQuery[];
}

export function listPublications(): Promise<Publication[]> {
	return apiGet<Publication[]>('/publications');
}

export function previewPublication(producer: ShareProducer): Promise<SharePreview> {
	return apiGet<SharePreview>('/publications/preview', producerParams(producer));
}

/**
 * `expiresInDays`: 0 never expires; omitted uses the server's default (30).
 * `live`: for a page that reads data, ask the server when opened instead of
 * carrying a snapshot.
 */
export function createPublication(
	producer: ShareProducer,
	expiresInDays?: number,
	live = false
): Promise<Publication> {
	return apiSend<Publication>('POST', '/publications', {
		...producerParams(producer),
		expires_in_days: expiresInDays,
		live
	});
}

export function updatePublication(id: string): Promise<Publication> {
	return apiSend<Publication>('POST', `/publications/${encodeURIComponent(id)}/update`);
}

export function revokePublication(id: string): Promise<Publication> {
	return apiSend<Publication>('DELETE', `/publications/${encodeURIComponent(id)}`);
}

// ── Meet yourself (Setup's close) ────────────────────────────────────────────
// The setup pass runs once, on the server. Setup asks for it as the person
// leaves Connections and again at Meet yourself, and the server starts it
// only the first time. It writes the last two weeks of day pages, computes
// findings against the person's own history, and suggests projects, in one
// list (`suggestions.ordinary`; the server's `sensitive` is always empty).

export type SetupPassState = 'not_started' | 'running' | 'done';

/** A day of the last two weeks. Days without enough to write from are left out. */
export interface SetupMeetDay {
	/** `YYYY-MM-DD`, the server's local day. */
	date: string;
	state: 'waiting' | 'writing' | 'written';
	title: string | null;
	abstract: string | null;
	route: string | null;
}

export interface SetupFindingChart {
	kind: 'bars';
	unit: string;
	series: { label: string; value: number }[];
}

/** A finding the server computed in code against the person's own history. */
export interface SetupFinding {
	id: string;
	sentence: string;
	/** How it was computed, in one line. */
	method: string;
	chart: SetupFindingChart | null;
}

export interface SetupMeet {
	/** `stopped_at_limit`: on the wallet, the pass's own AI spend reached the
	 *  server's setup limit, and it left the rest of its days to the hourly
	 *  day writer. `stopped_for_wallet`: the wallet was empty, so the pass
	 *  stopped and the hourly writer writes the rest once it is topped up. A
	 *  server older than either leaves it out. */
	pass: {
		state: SetupPassState;
		started_at: string | null;
		stopped_at_limit?: boolean;
		stopped_for_wallet?: boolean;
	};
	/** Newest first. */
	days: SetupMeetDay[];
	findings: SetupFinding[];
	/** The wall's cards your server reads from its own tables, and how far
	 *  it has read each source. A server older than the wall sends none. */
	wall?: SetupMeetWall;
	/** What the compose step wrote, once: the first read, a pull quote and
	 *  the skill's discoveries. A server older than the wall sends none. */
	compose?: SetupMeetCompose;
}

export type SetupSourceId = 'messages' | 'calendar' | 'health' | 'places' | 'browser' | 'mail' | 'photos';

export interface SetupMeetWall {
	coming_up: { title: string; starts_at: string; all_day: boolean; route: string }[];
	places: { name: string; route: string | null; lat: number; lon: number }[];
	people: { name: string; route: string }[];
	/** Favorite photos from any year, newest first. `when` is "Nov 26" this
	 *  year and the year alone before. A server before favorites from any
	 *  year sends `caption` only. */
	photos: SetupMeetPhoto[];
	/** `progress` 0 to 1, or null when your server can't tell how far along
	 *  a source is. */
	sources: { id: SetupSourceId; label: string; state: 'reading' | 'read'; progress: number | null }[];
	/** Each night of the week beside your usual range (the middle half of
	 *  the nights before), or null with too few nights. */
	sleep?: { nights: { date: string; hours: number }[]; usual: { low: number; high: number } | null } | null;
	/** The week on your calendar: each day's timed events, in minutes from
	 *  that day's midnight. Null with no timed events in the week. */
	week?: { date: string; blocks: { start_min: number; end_min: number; title: string; route: string }[] }[] | null;
	/** The hours of the day you sent messages, 24 shares of the busiest
	 *  hour (0 to 1). Null with too few to draw. */
	hours?: number[] | null;
	/** The people who wrote to you in the week, by name, each with their
	 *  latest message. */
	talked?: { name: string; receipt: SetupReceipt }[];
	/** The week the reading draws, oldest day first. A server older than the
	 *  reading sends none. */
	reading?: SetupReadingDay[];
}

/** One kind of record on one day of the reading: how many there are, and
 *  when they happened in minutes from that day's midnight, earliest first.
 *  A busy day sends at most 120 times, spread through its records. */
export interface SetupReadingKind {
	count: number;
	minutes: number[];
}

export interface SetupReadingDay {
	/** `YYYY-MM-DD`, the server's local day. */
	date: string;
	messages: SetupReadingKind;
	events: SetupReadingKind;
	places: SetupReadingKind;
	heart: SetupReadingKind;
}

/** A record, as a card shows it beside what rests on it. */
export interface SetupReceipt {
	/** "Message · Tue 6:42 pm", "Mail", "Day page · Friday". */
	label: string;
	/** The record's own words, cut short; empty when the label says it all. */
	text: string;
	route: string;
}

export interface SetupMeetPhoto {
	caption: string | null;
	place?: string | null;
	when?: string;
	src: string;
	route: string;
}

/** Your longer history: people you have messaged for years, by the year it
 *  started, and calendar places you go back to, said in words. */
export interface SetupMeetYears {
	people: { name: string; route: string; since: number }[];
	places: { name: string; when: string }[];
}

export interface SetupDiscovery {
	id: string;
	title: string;
	line: string;
	routes: string[];
}

export interface SetupMeetCompose {
	state: 'waiting' | 'running' | 'done' | 'skipped';
	/** "Right now you're …": your life this week, in one sentence. */
	now_line?: string | null;
	/** The records that sentence rests on. */
	now_receipts?: SetupReceipt[];
	/** "For years: …": what runs through your longer history. */
	always_line?: string | null;
	first_read: { title: string; route: string; lede: string } | null;
	quote: { text: string; route: string; label: string } | null;
	discoveries: SetupDiscovery[];
	years?: SetupMeetYears;
}

/** POST /api/setup/pass: start the setup pass. Idempotent. */
export function startSetupPass(): Promise<{ started_at: string }> {
	return apiSend('POST', '/setup/pass');
}

/** GET /api/setup/meet: what the setup pass has found so far. */
export function getSetupMeet(): Promise<SetupMeet> {
	return apiGet<SetupMeet>('/setup/meet');
}

/** Whether Meet yourself has enough to read: at least three of the last
 *  seven days have enough for a page, and which sources have sent anything
 *  (the wall's source ids, and `bank`). */
export interface SetupReadiness {
	enough_days: boolean;
	sources: string[];
}

/** GET /api/setup/readiness: asked before the setup pass starts. */
export function getSetupReadiness(): Promise<SetupReadiness> {
	return apiGet<SetupReadiness>('/setup/readiness');
}

/** What Meet the assistant fills in first, each with where it came from.
 *  Nothing is saved until the step saves it. */
export interface SetupGuesses {
	/** From the mail you send most, else your profile's full name. */
	name: { value: string; from: 'mail' | 'profile' } | null;
	/** The city of the place you sleep most, and its IANA zone. */
	home: { city: string; zone: string; from: 'places' } | null;
}

/** GET /api/setup/guesses. */
export function getSetupGuesses(): Promise<SetupGuesses> {
	return apiGet<SetupGuesses>('/setup/guesses');
}

/**
 * Something your server raises for you: a task it would add, which accepting
 * adds, or a question. It never suggests filing a record in a project or
 * archiving one.
 */
export interface Suggestion {
	id: string;
	/** `who` is a question: who a first name several people share means. It is answered with a choice. `description` (from API 20) asks whether to stop adding records like a few you took out of a project. */
	kind: 'task' | 'who' | 'description';
	/** The project it is about. A task your server was unsure you asked for has none. */
	project_id: string | null;
	project_name: string | null;
	sentence: string;
	evidence: { text: string; route: string }[];
	payload: {
		title?: string;
		due_on?: string;
		route?: string;
		/** For `who`: the first name asked about. */
		word?: string;
		/** For `who`: the people who have it, each with their strongest tie to the person the conversation was with. */
		options?: { person_id: string; name: string; why: string }[];
	};
	/** When it stops mattering, if it does. */
	until: string | null;
	created_at: string;
}

/** GET /api/suggestions: the open suggestions the Inbox lists. */
export function listSuggestions(): Promise<Suggestion[]> {
	return apiGet<Suggestion[]>('/suggestions');
}

/** Answer a `who` question: the person the name means, or null for someone else. */
export function answerSuggestion(id: string, personId: string | null): Promise<{ person_id: string | null; read_again: number }> {
	return apiSend('POST', `/suggestions/${encodeURIComponent(id)}/answer`, { person_id: personId });
}

/** Accept: your server does what the suggestion says. */
export function acceptSuggestion(id: string): Promise<{ kind: Suggestion['kind']; task_id?: string; project_id: string }> {
	return apiSend('POST', `/suggestions/${encodeURIComponent(id)}/accept`);
}

/** Not now: set the suggestion aside. Your server does not make it again. */
/** DELETE /api/suggestions/:id — delete it; your server keeps only what stops it coming back. */
export function deleteSuggestion(id: string): Promise<{ ok: boolean }> {
	return apiSend('DELETE', `/suggestions/${encodeURIComponent(id)}`);
}

export function dismissSuggestion(id: string): Promise<{ ok: boolean }> {
	return apiSend('POST', `/suggestions/${encodeURIComponent(id)}/dismiss`);
}
