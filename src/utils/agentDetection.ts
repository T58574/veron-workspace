import { Terminal } from '@xterm/xterm';

export interface AgentScreenAnalysis {
  isAgentRunning: boolean;
  isPromptPresent: boolean;
  isAgentPrompt: boolean;
  hasFailure: boolean;
}

const BRAILLE_REGEX = /[\u2801-\u28FF]/;
const CANCEL_HINT_REGEX = /(?:esc|escape|ctrl\+c)\s*(?:to\s*cancel|:\s*cancel|to\s*interrupt|\s*cancel)/i;
const AGENT_KEYWORDS_REGEX = /(?:managing tasks\.\.\.|reading file\.\.\.|thinking\.\.\.|thought for \d|exploring codebase\.\.\.|editing file\.\.\.|running command\.\.\.)/i;

const FAILURE_PATTERNS = [
  'categoryinfo',
  'fullyqualifiederrorid',
  'commandnotfoundexception',
  'is not recognized as an internal or external command',
  'не является внутренней или внешней',
  'cannot find path',
  'не удается найти',
  'fatal error',
  'fatal:',
  'npm err!',
  'yarn error',
  'pnpm err',
  'error[e',
  'exited with code ',
  'exit code ',
  'command not found',
  'no such file or directory',
  'permission denied',
  'failed (ctrl+o to expand)',
];

/**
 * Scans active xterm buffer around cursor for running agents, prompts, and failure keywords.
 */
export function analyzeScreenBuffer(term: Terminal): AgentScreenAnalysis {
  const buffer = term.buffer.active;
  const absCursorY = buffer.baseY + buffer.cursorY;

  const startY = Math.max(0, absCursorY - 14);
  const endY = Math.min(
    buffer.length - 1,
    Math.max(absCursorY + 3, buffer.baseY + term.rows - 1)
  );

  let containsBrailleSpinner = false;
  let containsCancelHint = false;
  let containsActiveKeywords = false;

  for (let y = startY; y <= endY; y++) {
    const lineText = buffer.getLine(y)?.translateToString().trim() || '';
    if (!lineText) continue;

    if (BRAILLE_REGEX.test(lineText)) containsBrailleSpinner = true;
    if (CANCEL_HINT_REGEX.test(lineText)) containsCancelHint = true;
    if (AGENT_KEYWORDS_REGEX.test(lineText)) containsActiveKeywords = true;
  }

  const isAgentRunning = containsBrailleSpinner || containsCancelHint || containsActiveKeywords;

  const cursorLine = buffer.getLine(absCursorY)?.translateToString().trim() || '';
  const prevCursorLine = absCursorY > 0 ? buffer.getLine(absCursorY - 1)?.translateToString().trim() || '' : '';
  const combined = `${prevCursorLine} ${cursorLine}`.toLowerCase();

  const isAgentPrompt =
    cursorLine === '>' ||
    cursorLine === '›' ||
    cursorLine.endsWith('?') ||
    cursorLine.endsWith('›') ||
    cursorLine.endsWith('❯') ||
    cursorLine.includes('[y/n]') ||
    cursorLine.includes('(y/n)') ||
    combined.includes('confirm?') ||
    combined.includes('select an option') ||
    combined.includes('what would you like to do') ||
    combined.includes('claude is ready') ||
    combined.includes('cost:') ||
    combined.includes('agy ›') ||
    combined.includes('antigravity ›') ||
    (cursorLine.startsWith('>') && cursorLine.length <= 2);

  const isShellPrompt =
    cursorLine.endsWith('>') ||
    cursorLine.endsWith('$') ||
    cursorLine.endsWith('#') ||
    cursorLine.endsWith('%') ||
    cursorLine.endsWith('❯') ||
    cursorLine.endsWith('➜') ||
    cursorLine.endsWith('›') ||
    cursorLine.endsWith('→') ||
    cursorLine.endsWith('▶');

  const isPromptPresent = isAgentPrompt || isShellPrompt;

  let hasFailure = false;
  for (let y = startY; y <= absCursorY; y++) {
    const rowText = buffer.getLine(y)?.translateToString().trim() || '';
    if (!rowText) continue;
    const lowerRow = rowText.toLowerCase();

    if (
      lowerRow.startsWith('error:') ||
      lowerRow.startsWith('err:') ||
      FAILURE_PATTERNS.some((pat) => lowerRow.includes(pat))
    ) {
      hasFailure = true;
      break;
    }
  }

  return {
    isAgentRunning,
    isPromptPresent,
    isAgentPrompt,
    hasFailure,
  };
}

/**
 * Triggers desktop notification when a terminal command completes in background.
 */
export function triggerDesktopNotification(sessionName: string, status: 'success' | 'error'): void {
  if (document.visibilityState === 'hidden' && 'Notification' in window && Notification.permission === 'granted') {
    try {
      new Notification('Veron Terminal', {
        body: `${sessionName}: ${status === 'error' ? 'Command failed' : 'Task finished'}`,
        silent: true,
      });
    } catch {}
  }
}
