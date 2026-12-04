import { describe, expect, it } from 'vitest';
import { initialBackupProvider, canSyncBackup } from '../src/backup-provider.mjs';

describe('backup provider selection', () => {
  it('keeps an explicit manual choice even when Baidu is connected', () => {
    expect(initialBackupProvider('manual', true)).toBe('manual');
    expect(canSyncBackup('manual', true, false)).toBe(false);
  });

  it('continues using an existing connection when there is no saved choice', () => {
    expect(initialBackupProvider(null, true)).toBe('baidu');
    expect(initialBackupProvider(null, false)).toBe('manual');
    expect(canSyncBackup('baidu', true, false)).toBe(true);
    expect(canSyncBackup('baidu', true, true)).toBe(false);
  });
});
