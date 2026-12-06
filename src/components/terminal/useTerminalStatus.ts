import { useState, useRef, useCallback, useEffect } from 'react';
import { Terminal } from '@xterm/xterm';
import { SessionInfo } from '../../types';
import { IndicatorStatus } from '../VeronStatusIndicator';
import { playStatusSound } from '../../services/sound';
import { analyzeScreenBuffer, triggerDesktopNotification } from '../../utils/agentDetection';
import { useLatest } from '../../hooks/useLatest';

interface UseTerminalStatusProps {
  session: SessionInfo | undefined;
  isAntigravity?: boolean;
  onStatusChange?: (sessionId: string, status: IndicatorStatus) => void;
  onActiveProcessChange?: (sessionId: string, activeProcess: string | null) => void;
}

export function useTerminalStatus({
  session,
  isAntigravity = false,
  onStatusChange,
  onActiveProcessChange,
}: UseTerminalStatusProps) {
  const sessionId = session?.id;
  const sessionName = session?.name;
  const sessionStatusProp = session?.status as IndicatorStatus | undefined;
  const sessionActiveProcess = session?.active_process;

  const [isBelling, setIsBelling] = useState(false);
  const [isAwaitingInput, setIsAwaitingInput] = useState(false);
  const [sessionStatus, setSessionStatus] = useState<IndicatorStatus>(
    (session?.status as IndicatorStatus) || 'idle'
  );
  const sessionStatusRef = useRef<IndicatorStatus>(
    (session?.status as IndicatorStatus) || 'idle'
  );
  const [activeProcessTitle, setActiveProcessTitle] = useState<string | null>(
    session?.active_process || null
  );
  const activeProcessTitleRef = useRef<string | null>(
    session?.active_process || null
  );

  const onStatusChangeRef = useLatest(onStatusChange);

  const onActiveProcessChangeRef = useLatest(onActiveProcessChange);

  const isAntigravityRef = useLatest(isAntigravity);

  const isExecutingRef = useRef<boolean>(false);
  const executionStartRef = useRef<number>(0);
  const [isStatusFading, setIsStatusFading] = useState<boolean>(false);
  const fadeTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const autoDismissTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const lastChimeRef = useRef(0);
  const prevAwaitingInputRef = useRef(false);

  const startFadeOut = useCallback(() => {
    if (fadeTimerRef.current) return;
    if (autoDismissTimerRef.current) {
      clearTimeout(autoDismissTimerRef.current);
      autoDismissTimerRef.current = null;
    }
    setIsStatusFading(true);
    fadeTimerRef.current = setTimeout(() => {
      setSessionStatus('idle');
      sessionStatusRef.current = 'idle';
      setIsStatusFading(false);
      fadeTimerRef.current = null;
      if (sessionId) {
        onStatusChangeRef.current?.(sessionId, 'idle');
      }
    }, 450);
  }, [sessionId, onStatusChangeRef]);

  const handleDismissStatus = useCallback(() => {
    if (sessionStatusRef.current === 'completed' || sessionStatusRef.current === 'failed') {
      if (autoDismissTimerRef.current) {
        clearTimeout(autoDismissTimerRef.current);
        autoDismissTimerRef.current = null;
      }
      if (fadeTimerRef.current) {
        clearTimeout(fadeTimerRef.current);
        fadeTimerRef.current = null;
      }
      setIsStatusFading(false);
      setSessionStatus('idle');
      sessionStatusRef.current = 'idle';
      if (sessionId) {
        onStatusChangeRef.current?.(sessionId, 'idle');
      }
    }
  }, [sessionId, onStatusChangeRef]);

  const updateSessionStatus = useCallback(
    (newStatus: IndicatorStatus) => {
      if (sessionStatusRef.current === newStatus && !isStatusFading) return;
      if (autoDismissTimerRef.current) {
        clearTimeout(autoDismissTimerRef.current);
        autoDismissTimerRef.current = null;
      }
      if (fadeTimerRef.current) {
        clearTimeout(fadeTimerRef.current);
        fadeTimerRef.current = null;
      }
      setIsStatusFading(false);
      setSessionStatus(newStatus);
      sessionStatusRef.current = newStatus;
      if (sessionId) {
        onStatusChangeRef.current?.(sessionId, newStatus);
      }
      if (newStatus === 'completed' || newStatus === 'failed') {
        autoDismissTimerRef.current = setTimeout(() => {
          startFadeOut();
        }, 12000);
      }
    },
    [sessionId, isStatusFading, startFadeOut, onStatusChangeRef]
  );

  const updateSessionStatusRef = useLatest(updateSessionStatus);

  useEffect(() => {
    if (sessionStatusProp && sessionStatusProp !== sessionStatusRef.current) {
      setSessionStatus(sessionStatusProp);
      sessionStatusRef.current = sessionStatusProp;
    }
  }, [sessionStatusProp]);

  useEffect(() => {
    if (sessionActiveProcess !== undefined) {
      const val = sessionActiveProcess || null;
      if (val !== activeProcessTitleRef.current) {
        setActiveProcessTitle(val);
        activeProcessTitleRef.current = val;
      }
    }
  }, [sessionActiveProcess]);

  const triggerCompletionChime = useCallback((status: 'success' | 'error' = 'success') => {
    const now = Date.now();
    if (now - lastChimeRef.current < 2000) return;
    lastChimeRef.current = now;
    playStatusSound(status);
    if (sessionName) {
      triggerDesktopNotification(sessionName, status);
    }
  }, [sessionName]);

  const checkAwaitingInputOrCompletion = useCallback((term: Terminal) => {
    try {
      const { isAgentRunning, isPromptPresent, isAgentPrompt, hasFailure } = analyzeScreenBuffer(term);

      if (isAgentRunning) {
        isExecutingRef.current = true;
        if (!executionStartRef.current) {
          executionStartRef.current = Date.now();
        }
        updateSessionStatusRef.current('busy');
        if (isAntigravityRef.current) {
          prevAwaitingInputRef.current = false;
          setIsAwaitingInput(false);
        }
        return;
      }

      if (isAntigravityRef.current) {
        const awaiting = Boolean(isAgentPrompt && !isAgentRunning);
        if (awaiting && !prevAwaitingInputRef.current) {
          playStatusSound('prompt');
        }
        prevAwaitingInputRef.current = awaiting;
        setIsAwaitingInput(awaiting);
      }

      if (isPromptPresent && (isExecutingRef.current || sessionStatusRef.current === 'busy')) {
        isExecutingRef.current = false;
        const now = Date.now();
        const duration = executionStartRef.current > 0 ? now - executionStartRef.current : 0;
        executionStartRef.current = 0;

        const nextStatus: IndicatorStatus = hasFailure ? 'failed' : duration < 300 ? 'idle' : 'completed';
        updateSessionStatusRef.current(nextStatus);
        if (activeProcessTitleRef.current !== null) {
          activeProcessTitleRef.current = null;
          setActiveProcessTitle(null);
          if (sessionId) {
            onActiveProcessChangeRef.current?.(sessionId, null);
          }
        }

        if (duration > 2000) {
          triggerCompletionChime(hasFailure ? 'error' : 'success');
        }
      }
    } catch {}
  }, [sessionId, triggerCompletionChime, updateSessionStatusRef, onActiveProcessChangeRef, isAntigravityRef]);

  return {
    isBelling,
    setIsBelling,
    isAwaitingInput,
    sessionStatus,
    activeProcessTitle,
    activeProcessTitleRef,
    setActiveProcessTitle,
    isStatusFading,
    handleDismissStatus,
    checkAwaitingInputOrCompletion,
  };
}
