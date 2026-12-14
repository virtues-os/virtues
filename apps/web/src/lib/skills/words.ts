/**
 * Whether a setup call's own input says it makes a skill, read while the
 * call is still running. False when the input does not say, such as a call
 * that changes one key of something made earlier.
 */
export function setupMakesSkill(input: Record<string, unknown>): boolean {
	if (typeof input.view === 'string' && input.view) return true;
	if (typeof input.trigger === 'string' && input.trigger) return true;
	return Array.isArray(input.invoke) && input.invoke.includes('chat');
}
