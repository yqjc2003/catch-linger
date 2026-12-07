import { describe, expect, it } from 'vitest';
import { readAiDiagnosticsPreference, shouldCaptureAiTrace } from '../../src/ai-diagnostics-preference.mjs';

describe('AI 诊断设置', () => {
  it('默认关闭，仅显式启用后恢复', () => {
    expect(readAiDiagnosticsPreference({ getItem: () => null })).toBe(false);
    expect(readAiDiagnosticsPreference({ getItem: () => 'false' })).toBe(false);
    expect(readAiDiagnosticsPreference({ getItem: () => 'true' })).toBe(true);
    expect(readAiDiagnosticsPreference({ getItem: () => { throw new Error('不可用'); } })).toBe(false);
  });
  it('关闭时丢弃调用事件，启用时只处理带标识的事件', () => {
    expect(shouldCaptureAiTrace(false, { id: 'request' })).toBe(false);
    expect(shouldCaptureAiTrace(true, { id: 'request' })).toBe(true);
    expect(shouldCaptureAiTrace(true, {})).toBe(false);
  });
});
