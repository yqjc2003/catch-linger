export function isBackupProvider(value) {
  return value === 'manual' || value === 'baidu' || value === 'webdav';
}

export function initialBackupProvider(saved, connected) {
  return isBackupProvider(saved) ? saved : connected ? 'baidu' : 'manual';
}

export function canSyncBackup(provider, connected, running) {
  return provider === 'baidu' && connected && !running;
}
