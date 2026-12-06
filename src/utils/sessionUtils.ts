export const FRIENDLY_SESSION_NAMES = [
  'James', 'Anne', 'Margo', 'Sam', 'Leo', 'Maya', 'Felix', 'Elena',
  'Lucas', 'Clara', 'Victor', 'Diana', 'Oscar', 'Sofia', 'Marcus', 'Chloe',
  'Roman', 'Eva', 'David', 'Iris', 'Oliver', 'Emma', 'Liam', 'Nora',
  'Arthur', 'Stella', 'Henry', 'Luna', 'Julian', 'Grace',
];

export function generateUniqueSessionName(existingSessions: { name?: string }[]): string {
  const used = new Set(existingSessions.map((s) => s.name?.trim() || '').filter(Boolean));

  for (const name of FRIENDLY_SESSION_NAMES) {
    if (!used.has(name)) {
      return name;
    }
  }

  let counter = 2;
  while (true) {
    for (const name of FRIENDLY_SESSION_NAMES) {
      const candidate = `${name} ${counter}`;
      if (!used.has(candidate)) {
        return candidate;
      }
    }
    counter++;
  }
}

const SHELL_NAMES = new Set([
  'powershell',
  'powershell.exe',
  'windows powershell',
  'windowspowershell',
  'pwsh',
  'pwsh.exe',
  'cmd',
  'cmd.exe',
  'command prompt',
  'командная строка',
  'bash',
  'bash.exe',
  'zsh',
  'zsh.exe',
  'sh',
  'fish',
  'csh',
  'tcsh',
  'dash',
  'ksh',
  'wsl',
  'wsl.exe',
  'wslhost',
  'wslhost.exe',
  'conhost',
  'conhost.exe',
  'openconsole',
  'openconsole.exe',
  'terminal',
  'windows terminal',
  'wt',
  'wt.exe',
  'veron',
  'alacritty',
  'kitty',
  'wezterm',
  'tmux',
  'screen',
]);

export function cleanProcessName(raw?: string | null): string | null {
  if (!raw) return null;
  const s = raw.trim();
  if (!s) return null;

  const normalized = s.replace(/\\/g, '/');
  const lower = normalized.toLowerCase();
  const filename = lower.split('/').pop() || lower;
  const base = filename.replace(/\.(exe|cmd|bat)$/i, '');

  if (
    SHELL_NAMES.has(base) ||
    SHELL_NAMES.has(filename) ||
    SHELL_NAMES.has(lower) ||
    lower.startsWith('powershell') ||
    lower.startsWith('pwsh') ||
    lower.startsWith('mingw') ||
    lower.startsWith('msys') ||
    lower.startsWith('cygwin')
  ) {
    return null;
  }

  if (base.includes('@') || base.includes(':') || base.includes('~') || base.includes('>') || base.includes('$')) {
    return null;
  }

  if (!/[a-z]/i.test(base)) {
    return null;
  }

  return base;
}

export function extractActiveProcess(title?: string | null): string | null {
  if (!title) return null;
  const t = title.trim();
  if (!t) return null;

  // Split on " - " or " : " commonly used by ConPTY and shells
  const candidate = t.includes(' - ')
    ? t.split(' - ').pop()!.trim()
    : t.includes(' : ')
    ? t.split(' : ').pop()!.trim()
    : t;

  const noAdmin = candidate.replace(/^(?:administrator|администратор):\s*/i, '').trim();
  const lowerAll = noAdmin.toLowerCase();

  // 1. Direct shell window title checks
  if (
    SHELL_NAMES.has(lowerAll) ||
    lowerAll.startsWith('powershell') ||
    lowerAll.startsWith('pwsh') ||
    lowerAll.startsWith('mingw') ||
    lowerAll.startsWith('msys') ||
    lowerAll.startsWith('cygwin')
  ) {
    return null;
  }

  // 2. Shell prompt checks (e.g. "alice@hostname: ~" or "PS C:\Users\username>")
  if (
    (noAdmin.includes('@') && (noAdmin.includes(':') || noAdmin.includes('~'))) ||
    (lowerAll.startsWith('ps ') && noAdmin.includes('>')) ||
    noAdmin.startsWith('~') ||
    noAdmin === '>' ||
    noAdmin === '$' ||
    noAdmin === '#' ||
    noAdmin === '%'
  ) {
    return null;
  }

  // 3. Directory path checks (e.g. "C:\Users\username" or "/home/username/dev")
  const isWindowsDrive = /^[a-z]:[\\/]/i.test(noAdmin);
  if (isWindowsDrive || noAdmin.startsWith('/') || noAdmin.startsWith('\\')) {
    if (!noAdmin.includes(' ')) {
      const norm = noAdmin.replace(/\\/g, '/');
      const filename = norm.split('/').pop()?.toLowerCase() || '';
      if (/\.(exe|cmd|bat)$/i.test(filename)) {
        return cleanProcessName(filename);
      }
      return null;
    }
  }

  const words = noAdmin.split(/\s+/).filter(Boolean);
  if (words.length === 0) return null;

  if (words[0].includes('@') || words[0].startsWith('~')) {
    return null;
  }

  const firstWordClean = cleanProcessName(words[0]);
  if (!firstWordClean) {
    return null;
  }

  if (
    words.length > 2 &&
    (firstWordClean === 'npm' || firstWordClean === 'pnpm' || firstWordClean === 'yarn' || firstWordClean === 'bun') &&
    words[1] === 'run' &&
    !words[2].startsWith('-')
  ) {
    return `${firstWordClean} run ${words[2]}`;
  }

  if (words.length > 1 && !words[1].startsWith('-') && !words[1].startsWith('/')) {
    return `${firstWordClean} ${words[1]}`;
  }
  return firstWordClean;
}

/**
 * Formats a byte count into a human-readable string (B, KB, MB, GB, TB).
 * Safe against NaN, negative, infinite values and overflow.
 */
export function formatFileSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  const k = 1024;
  const sizes = ['B', 'KB', 'MB', 'GB', 'TB'];
  const i = Math.min(Math.floor(Math.log(bytes) / Math.log(k)), sizes.length - 1);
  return parseFloat((bytes / Math.pow(k, i)).toFixed(1)) + ' ' + sizes[i];
}

