export const AI_DIAGNOSTICS_PREFERENCE = 'ai-diagnostics-enabled';

export function readAiDiagnosticsPreference(storage) {
  try { return storage.getItem(AI_DIAGNOSTICS_PREFERENCE) === 'true'; }
  catch { return false; }
}

export function shouldCaptureAiTrace(enabled, payload) {
  return enabled === true && typeof payload?.id === 'string' && payload.id.length > 0;
}
