/**
 * Use your ChatGPT plan: the server's sign-in with ChatGPT and the plan it
 * connects. The server makes each attempt and keeps the tokens; the Mac app
 * only relays OpenAI's redirect (`chatGptSignIn` in `$lib/tauri/bridge`).
 *
 * Starting, finishing and signing out change where the server's AI calls go,
 * so they carry the app's owner proof, as saving the AI key does. Recording
 * the one-time confirmation is a write to the same row, and carries it too.
 */

import { apiGet, apiSendProven } from './client';

/** Whether Setup and Settings offer the ChatGPT plan's sign-in. The owner
 *  hid it on 2026-11-29 until it is ready to offer again. A server already
 *  signed in, or whose sign-in ended, still shows the plan in Settings, with
 *  Sign out. Tests turn it on to cover the sign-in. */
export const chatgptPlanOffer = { shown: false };

/** ChatGPT's usage settings, where a person sees and changes their plan's
 *  limits. OpenAI's guidelines name it as the Manage usage link. */
export const CHATGPT_USAGE_URL = 'https://chatgpt.com/settings/usage';

/** The plan's model for one text role, as the model picker names it. */
export interface ChatGptPlanModel {
	slug: string;
	name: string;
}

/**
 * `GET /api/ai/chatgpt`. `models` are the ones the person's plan includes,
 * and `slot_models` the one each text role (`lite`, `standard`, `deep`)
 * uses. `sign_in_ended` is true while a plan whose sign-in ended still holds
 * the text work, refusing it until the person signs in again or signs out.
 * `confirmation_due` is true while the person is signed in and nobody has
 * dismissed the one-time "You're using your ChatGPT plan" confirmation on
 * this server. A server from before it was added leaves it out.
 */
export interface ChatGptPlanStatus {
	connected: boolean;
	sign_in_ended: boolean;
	email: string | null;
	plan: string | null;
	models: string[];
	slot_models: Partial<Record<string, ChatGptPlanModel>>;
	confirmation_due?: boolean;
}

/** `POST /api/ai/chatgpt/start`: where the browser signs in, and the
 *  attempt's `state`, which the server keeps for 10 minutes. */
export interface ChatGptSignInStart {
	auth_url: string;
	state: string;
}

/** `POST /api/ai/chatgpt/finish`. */
export interface ChatGptSignInDone {
	connected: true;
	email: string | null;
	plan: string | null;
	confirmation_due?: boolean;
}

/** What the page posts to finish: the callback's `state`, with its `code`
 *  and, on a first sign-in, the client id OpenAI issued. A callback that
 *  carried an OAuth `error` in place of a code posts that instead, so the
 *  server ends the attempt and, when OpenAI no longer accepts the client it
 *  saved, forgets it so the next sign-in registers again. */
export type ChatGptSignInFinish =
	| { code: string; state: string; client_id?: string }
	| { state: string; error: string; error_description?: string };

export function getChatGptPlan(): Promise<ChatGptPlanStatus> {
	return apiGet<ChatGptPlanStatus>('/ai/chatgpt');
}

export function startChatGptSignIn(): Promise<ChatGptSignInStart> {
	return apiSendProven<ChatGptSignInStart>('POST', '/ai/chatgpt/start', {});
}

export function finishChatGptSignIn(body: ChatGptSignInFinish): Promise<ChatGptSignInDone> {
	return apiSendProven<ChatGptSignInDone>('POST', '/ai/chatgpt/finish', body);
}

/** `DELETE /api/ai/chatgpt`. `warning` says OpenAI did not confirm the
 *  sign-out; the server deleted the tokens either way. */
export interface ChatGptSignedOut {
	warning?: string;
}

export function signOutChatGpt(): Promise<ChatGptSignedOut> {
	return apiSendProven<ChatGptSignedOut>('DELETE', '/ai/chatgpt', {});
}

/** `POST /api/ai/chatgpt/confirmation`: the person chose Got it on the
 *  one-time confirmation, so no device shows it again. */
export function confirmChatGptPlan(): Promise<Record<string, never>> {
	return apiSendProven<Record<string, never>>('POST', '/ai/chatgpt/confirmation', {});
}
