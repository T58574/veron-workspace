import { describe, it, expect } from 'vitest';
import {
  cleanProcessName,
  extractActiveProcess,
  formatFileSize,
  generateUniqueSessionName,
  FRIENDLY_SESSION_NAMES,
} from './sessionUtils';

describe('generateUniqueSessionName', () => {
  it('returns the first unused friendly name', () => {
    expect(generateUniqueSessionName([])).toBe(FRIENDLY_SESSION_NAMES[0]);
  });

  it('skips names that are already taken', () => {
    const existing = [{ name: FRIENDLY_SESSION_NAMES[0] }, { name: FRIENDLY_SESSION_NAMES[1] }];
    expect(generateUniqueSessionName(existing)).toBe(FRIENDLY_SESSION_NAMES[2]);
  });

  it('compares names case sensitively but trims whitespace', () => {
    const existing = [{ name: `  ${FRIENDLY_SESSION_NAMES[0]}  ` }];
    expect(generateUniqueSessionName(existing)).toBe(FRIENDLY_SESSION_NAMES[1]);
  });

  it('falls back to a numbered name when every friendly name is taken', () => {
    const existing = FRIENDLY_SESSION_NAMES.map((name) => ({ name }));
    expect(generateUniqueSessionName(existing)).toBe(`${FRIENDLY_SESSION_NAMES[0]} 2`);
  });

  it('never returns a name that is already in use', () => {
    const existing = FRIENDLY_SESSION_NAMES.map((name) => ({ name }));
    existing.push({ name: `${FRIENDLY_SESSION_NAMES[0]} 2` });
    expect(generateUniqueSessionName(existing)).toBe(`${FRIENDLY_SESSION_NAMES[1]} 2`);
  });
});

describe('cleanProcessName', () => {
  it('rejects shell processes', () => {
    expect(cleanProcessName('powershell.exe')).toBeNull();
    expect(cleanProcessName('bash')).toBeNull();
    expect(cleanProcessName('cmd.exe')).toBeNull();
    expect(cleanProcessName('C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe')).toBeNull();
  });

  it('keeps the base name of a real process', () => {
    expect(cleanProcessName('node.exe')).toBe('node');
    expect(cleanProcessName('C:\\Program Files\\nodejs\\node.exe')).toBe('node');
    expect(cleanProcessName('/usr/bin/python3')).toBe('python3');
  });

  it('rejects empty and non-alphabetic values', () => {
    expect(cleanProcessName('')).toBeNull();
    expect(cleanProcessName('   ')).toBeNull();
    expect(cleanProcessName(null)).toBeNull();
    expect(cleanProcessName('12345')).toBeNull();
  });
});

describe('extractActiveProcess', () => {
  it('extracts a simple process name', () => {
    expect(extractActiveProcess('node')).toBe('node');
  });

  it('takes the last segment of a ConPTY title', () => {
    expect(extractActiveProcess('alice - node')).toBe('node');
    expect(extractActiveProcess('alice : python')).toBe('python');
  });

  it('strips the administrator prefix', () => {
    expect(extractActiveProcess('Administrator: node')).toBe('node');
    expect(extractActiveProcess('администратор: node')).toBe('node');
  });

  it('ignores shell prompts', () => {
    expect(extractActiveProcess('PS C:\\Users\\example>')).toBeNull();
    expect(extractActiveProcess('alice@hostname: ~')).toBeNull();
    expect(extractActiveProcess('~')).toBeNull();
    expect(extractActiveProcess('$')).toBeNull();
    expect(extractActiveProcess('#')).toBeNull();
  });

  it('ignores plain shell window titles', () => {
    expect(extractActiveProcess('Windows PowerShell')).toBeNull();
    expect(extractActiveProcess('cmd.exe')).toBeNull();
  });

  it('ignores bare directory paths', () => {
    expect(extractActiveProcess('C:\\Users\\example')).toBeNull();
    expect(extractActiveProcess('/home/example/dev')).toBeNull();
  });

  it('keeps a package manager script', () => {
    expect(extractActiveProcess('npm run dev')).toBe('npm run dev');
    expect(extractActiveProcess('pnpm run build')).toBe('pnpm run build');
  });

  it('keeps a process with an argument', () => {
    expect(extractActiveProcess('python script.py')).toBe('python script.py');
  });

  it('drops the argument when it is a flag', () => {
    expect(extractActiveProcess('node --version')).toBe('node');
  });

  it('returns null for empty input', () => {
    expect(extractActiveProcess('')).toBeNull();
    expect(extractActiveProcess('   ')).toBeNull();
    expect(extractActiveProcess(null)).toBeNull();
    expect(extractActiveProcess(undefined)).toBeNull();
  });
});

describe('formatFileSize', () => {
  it('formats the usual units', () => {
    expect(formatFileSize(0)).toBe('0 B');
    expect(formatFileSize(512)).toBe('512 B');
    expect(formatFileSize(1024)).toBe('1 KB');
    expect(formatFileSize(1536)).toBe('1.5 KB');
    expect(formatFileSize(1024 * 1024)).toBe('1 MB');
    expect(formatFileSize(1024 * 1024 * 1024)).toBe('1 GB');
  });

  it('is safe against invalid input', () => {
    expect(formatFileSize(-1)).toBe('0 B');
    expect(formatFileSize(NaN)).toBe('0 B');
    expect(formatFileSize(Infinity)).toBe('0 B');
  });

  it('does not overflow past the largest unit', () => {
    expect(formatFileSize(1024 ** 5)).toContain('TB');
  });
});
