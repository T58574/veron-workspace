import { useEffect, useRef, useCallback } from 'react';
import { Terminal } from '@xterm/xterm';
import { CapturePathFormat, SessionInfo } from '../../types';
import {
  copyToGlobalClipboard,
  readFromGlobalClipboard,
  readImageFromGlobalClipboard,
  uploadScreenshot,
} from '../../services/api';
import {
  optimizeImageForAi,
  extractImageFiles,
  readClipboardImagesDetailed,
  formatTokenEstimate,
} from '../../utils/imageOptimizer';
import { TerminalTransport } from './terminalTransport';
import { isKey } from './terminalKeys';

interface UseTerminalClipboardProps {
  session: SessionInfo | undefined;
  isActive: boolean;
  containerRef: React.RefObject<HTMLDivElement | null>;
  paneRef: React.RefObject<HTMLDivElement | null>;
  termRef: React.MutableRefObject<Terminal | null>;
  transportRef: React.MutableRefObject<TerminalTransport | null>;
  capturePathFormat?: CapturePathFormat;
  onToast: (msg: string) => void;
}

export function useTerminalClipboard({
  session,
  isActive,
  containerRef,
  paneRef,
  termRef,
  transportRef,
  capturePathFormat = 'absolute',
  onToast,
}: UseTerminalClipboardProps) {
  const isUploadingRef = useRef(false);
  const isPastingRef = useRef(false);
  const pasteResetTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const lastPasteTimeRef = useRef(0);
  const performPasteRef = useRef<() => Promise<void>>(() => Promise.resolve());
  const capturePathFormatRef = useRef(capturePathFormat);

  useEffect(() => {
    return () => {
      if (pasteResetTimerRef.current) {
        clearTimeout(pasteResetTimerRef.current);
        pasteResetTimerRef.current = null;
      }
    };
  }, []);

  useEffect(() => {
    capturePathFormatRef.current = capturePathFormat;
  }, [capturePathFormat]);

  const processAndUploadImage = useCallback(async (imageFile: File | Blob) => {
    if (!session || isUploadingRef.current) return;
    isUploadingRef.current = true;
    try {
      const currentFormat = capturePathFormatRef.current;
      onToast('Optimizing capture (WebP)...');

      const opt = await optimizeImageForAi(imageFile);

      const res = await uploadScreenshot(
        opt.base64,
        session.id,
        undefined,
        true,
        currentFormat,
        opt.originalSize
      );

      const targetPath = res.remote_path || res.file_path;
      const baseName = targetPath.split('/').pop() || 'screenshot.webp';
      let formattedPath = targetPath;
      if (currentFormat === 'relative') {
        formattedPath = res.relative_path || targetPath;
      } else if (currentFormat === 'markdown') {
        formattedPath = res.remote_path
          ? `![screenshot](file://${res.remote_path})`
          : `![screenshot](file:///${res.file_path.replace(/^\/+/, '')})`;
      }

      try {
        await copyToGlobalClipboard(formattedPath);
      } catch {}

      const savingsMsg = opt.savedPercent > 0 ? ` (-${opt.savedPercent}%)` : '';
      const tokenMsg = ` [${formatTokenEstimate(opt.estimatedTokens)}]`;
      const isRemote = Boolean(res.remote_path);

      onToast(`Captured & pasted${isRemote ? ' (VPS)' : ''}: ${baseName}${savingsMsg}${tokenMsg}`);
    } catch (err) {
      console.error('Failed to optimize and upload screenshot', err);
      onToast('Failed to save image');
    } finally {
      isUploadingRef.current = false;
    }
  }, [session, onToast]);

  const tryReadClipboardImage = useCallback(async (): Promise<boolean> => {
    if (!session || isUploadingRef.current) return false;
    try {
      const { files, readable, hadItems } = await readClipboardImagesDetailed();
      if (files.length > 0) {
        await processAndUploadImage(files[0]);
        return true;
      }
      if (!readable || !hadItems) {
        const backendImage = await readImageFromGlobalClipboard();
        if (backendImage) {
          await processAndUploadImage(backendImage);
          return true;
        }
      }
    } catch {}
    return false;
  }, [session, processAndUploadImage]);

  const pasteTextToTerminal = useCallback((text: string) => {
    if (!text) return;
    if (termRef.current) {
      termRef.current.paste(text);
    } else {
      transportRef.current?.sendInput(text);
    }
  }, [termRef, transportRef]);

  const performPaste = useCallback(async () => {
    const activeEl = document.activeElement as HTMLElement | null;
    if (activeEl?.closest('input, textarea, select, [contenteditable="true"]')) {
      if (!activeEl.classList.contains('xterm-helper-textarea')) {
        return;
      }
    }

    const now = Date.now();
    if (isPastingRef.current || now - lastPasteTimeRef.current < 250) {
      return;
    }
    lastPasteTimeRef.current = now;
    isPastingRef.current = true;

    try {
      const handled = await tryReadClipboardImage();
      if (handled) return;

      const text = await readFromGlobalClipboard();
      if (text) {
        pasteTextToTerminal(text);
      }
    } catch (err) {
      console.error('Failed to paste from clipboard:', err);
    } finally {
      if (pasteResetTimerRef.current) clearTimeout(pasteResetTimerRef.current);
      pasteResetTimerRef.current = setTimeout(() => {
        isPastingRef.current = false;
        pasteResetTimerRef.current = null;
      }, 100);
    }
  }, [tryReadClipboardImage, pasteTextToTerminal]);

  useEffect(() => {
    // The terminal key handler calls `performPasteRef.current()`. Keeping the
    // ref pointed at the latest function in an effect avoids writing to a ref
    // while React is rendering.
    performPasteRef.current = performPaste;
  }, [performPaste, performPasteRef]);

  useEffect(() => {
    if (!session) return;

    const handleNativePaste = async (event: ClipboardEvent) => {
      const target = event.target as HTMLElement | null;
      if (target?.closest('input:not(.xterm-helper-textarea), textarea:not(.xterm-helper-textarea), select, [contenteditable="true"]')) {
        return;
      }

      const now = Date.now();
      if (isPastingRef.current || now - lastPasteTimeRef.current < 250) {
        event.preventDefault();
        event.stopPropagation();
        return;
      }
      lastPasteTimeRef.current = now;
      isPastingRef.current = true;

      try {
        const imageFiles = extractImageFiles(event.clipboardData);
        if (imageFiles.length > 0) {
          event.preventDefault();
          event.stopPropagation();
          await processAndUploadImage(imageFiles[0]);
          return;
        }

        let text =
          event.clipboardData?.getData('text/plain') ||
          event.clipboardData?.getData('text');

        if (!text) {
          const backendImage = await readImageFromGlobalClipboard();
          if (backendImage) {
            event.preventDefault();
            event.stopPropagation();
            await processAndUploadImage(backendImage);
            return;
          }
          try {
            text = await readFromGlobalClipboard();
          } catch {}
        }

        if (text) {
          event.preventDefault();
          event.stopPropagation();
          pasteTextToTerminal(text);
          return;
        }
      } finally {
        if (pasteResetTimerRef.current) clearTimeout(pasteResetTimerRef.current);
        pasteResetTimerRef.current = setTimeout(() => {
          isPastingRef.current = false;
          pasteResetTimerRef.current = null;
        }, 100);
      }
    };

    const handleNativeDrop = async (event: DragEvent) => {
      const imageFiles = extractImageFiles(event.dataTransfer);
      if (imageFiles.length > 0) {
        event.preventDefault();
        event.stopPropagation();
        await processAndUploadImage(imageFiles[0]);
        return;
      }

      const text =
        event.dataTransfer?.getData('text/plain') ||
        event.dataTransfer?.getData('text');
      if (text) {
        event.preventDefault();
        event.stopPropagation();
        pasteTextToTerminal(text);
      }
    };

    const handleNativeDragOver = (event: DragEvent) => {
      if (event.dataTransfer && Array.from(event.dataTransfer.types).includes('Files')) {
        event.preventDefault();
      }
    };

    const handleContextMenu = (event: MouseEvent) => {
      event.preventDefault();
      event.stopPropagation();

      if (termRef.current?.hasSelection()) {
        const selection = termRef.current.getSelection();
        if (selection) {
          copyToGlobalClipboard(selection);
          termRef.current.clearSelection();
          onToast('Copied to clipboard');
        }
      } else {
        performPasteRef.current();
      }
    };

    const handleNativeCopy = (event: ClipboardEvent) => {
      if (termRef.current?.hasSelection()) {
        const selection = termRef.current.getSelection();
        if (selection) {
          if (event.clipboardData) {
            event.clipboardData.setData('text/plain', selection);
            event.preventDefault();
          }
          copyToGlobalClipboard(selection).catch(() => {});
          onToast('Copied to clipboard');
        }
      }
    };

    const handleMouseUp = () => {
      setTimeout(() => {
        if (termRef.current?.hasSelection()) {
          const selection = termRef.current.getSelection();
          if (selection && selection.length > 0) {
            copyToGlobalClipboard(selection).catch(() => {});
          }
        }
      }, 30);
    };

    const container = containerRef.current;
    if (container) {
      container.addEventListener('paste', handleNativePaste, { capture: true });
      container.addEventListener('copy', handleNativeCopy, { capture: true });
      container.addEventListener('mouseup', handleMouseUp);
      container.addEventListener('contextmenu', handleContextMenu);
    }

    const pane = paneRef.current;
    if (pane) {
      pane.addEventListener('drop', handleNativeDrop);
      pane.addEventListener('dragover', handleNativeDragOver);
    }

    const handlePanePaste = async (event: ClipboardEvent) => {
      if (!isActive) return;
      const target = event.target as HTMLElement | null;
      if (target?.closest('input, textarea, select, [contenteditable="true"]')) {
        return;
      }
      if (container && container.contains(target as Node)) {
        return;
      }
      await handleNativePaste(event);
    };

    const handlePaneCopy = (event: ClipboardEvent) => {
      if (!isActive) return;
      const target = event.target as HTMLElement | null;
      if (target?.closest('input, textarea, select, [contenteditable="true"]')) {
        return;
      }
      if (container && container.contains(target as Node)) {
        return;
      }
      handleNativeCopy(event);
    };

    const handlePaneKeyDown = (event: KeyboardEvent) => {
      if (!isActive) return;
      const target = event.target as HTMLElement | null;
      if (target?.closest('input, textarea, select, [contenteditable="true"]')) {
        return;
      }
      if (container && container.contains(target as Node)) {
        return;
      }

      const isCKey = isKey(event, 'c');

      if ((event.ctrlKey || event.metaKey) && isCKey && !event.altKey) {
        if (termRef.current?.hasSelection()) {
          const selection = termRef.current.getSelection();
          if (selection) {
            event.preventDefault();
            copyToGlobalClipboard(selection);
            onToast('Copied to clipboard');
            return;
          }
        }
      }

      const isVKey = isKey(event, 'v');
      const isPasteKey =
        ((event.ctrlKey || event.metaKey) && isVKey && !event.altKey) ||
        (event.shiftKey && event.key === 'Insert');

      if (isPasteKey) {
        event.preventDefault();
        performPasteRef.current();
      }
    };

    if (pane) {
      pane.addEventListener('paste', handlePanePaste);
      pane.addEventListener('copy', handlePaneCopy);
      pane.addEventListener('keydown', handlePaneKeyDown);
    }

    return () => {
      if (container) {
        container.removeEventListener('paste', handleNativePaste, { capture: true });
        container.removeEventListener('copy', handleNativeCopy, { capture: true });
        container.removeEventListener('mouseup', handleMouseUp);
        container.removeEventListener('contextmenu', handleContextMenu);
      }
      if (pane) {
        pane.removeEventListener('drop', handleNativeDrop);
        pane.removeEventListener('dragover', handleNativeDragOver);
        pane.removeEventListener('paste', handlePanePaste);
        pane.removeEventListener('copy', handlePaneCopy);
        pane.removeEventListener('keydown', handlePaneKeyDown);
      }
    };
  }, [session, isActive, containerRef, paneRef, termRef, onToast, processAndUploadImage, pasteTextToTerminal]);

  return {
    performPaste,
  };
}
