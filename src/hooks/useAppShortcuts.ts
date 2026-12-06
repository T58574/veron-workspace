import { useEffect, useRef } from 'react';
import { AppView } from '../components/AppRail';

export interface UseAppShortcutsOptions {
  activeView: AppView;
  setActiveView: React.Dispatch<React.SetStateAction<AppView>>;
  activePaneIndex: number;
  setActivePaneIndex: (idx: number) => void;
  maximizedPaneIndex: number | null;
  setMaximizedPaneIndex: React.Dispatch<React.SetStateAction<number | null>>;
  currentSlots: (string | null)[];
  onSplitPane: () => void;
  onCloseSession: (id: string) => void;
  onToggleBrowser: () => void;
  onToggleRemoteModal: () => void;
  showToast: (msg: string) => void;
}

export function useAppShortcuts({
  activeView,
  setActiveView,
  activePaneIndex,
  setActivePaneIndex,
  maximizedPaneIndex,
  setMaximizedPaneIndex,
  currentSlots,
  onSplitPane,
  onCloseSession,
  onToggleBrowser,
  onToggleRemoteModal,
  showToast,
}: UseAppShortcutsOptions): void {
  const activePaneIndexRef = useRef(activePaneIndex);
  const maximizedPaneIndexRef = useRef(maximizedPaneIndex);
  const currentSlotsRef = useRef(currentSlots);
  const activeViewRef = useRef(activeView);
  const onSplitPaneRef = useRef(onSplitPane);
  const onCloseSessionRef = useRef(onCloseSession);
  const onToggleBrowserRef = useRef(onToggleBrowser);
  const onToggleRemoteModalRef = useRef(onToggleRemoteModal);
  const showToastRef = useRef(showToast);

  useEffect(() => {
    activePaneIndexRef.current = activePaneIndex;
    maximizedPaneIndexRef.current = maximizedPaneIndex;
    currentSlotsRef.current = currentSlots;
    activeViewRef.current = activeView;
    onSplitPaneRef.current = onSplitPane;
    onCloseSessionRef.current = onCloseSession;
    onToggleBrowserRef.current = onToggleBrowser;
    onToggleRemoteModalRef.current = onToggleRemoteModal;
    showToastRef.current = showToast;
  });

  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      // Escape returns to terminals from non-terminal views
      if (e.key === 'Escape' && activeViewRef.current === 'captures') {
        setActiveView('terminals');
        return;
      }

      // Toggle settings session: Ctrl+,
      if ((e.ctrlKey || e.metaKey) && (e.key === ',' || e.key === 'б')) {
        e.preventDefault();
        setActiveView((prev) => (prev === 'settings' ? 'terminals' : 'settings'));
        return;
      }

      // 1. Instant Split / New Pane: Ctrl+Shift+T / Ctrl+Shift+D
      const isTKey =
        e.key.toLowerCase() === 't' ||
        e.code === 'KeyT' ||
        e.key === 'е' ||
        e.key === 'Е';
      const isDKey =
        e.key.toLowerCase() === 'd' ||
        e.code === 'KeyD' ||
        e.key === 'в' ||
        e.key === 'В';
      if ((e.ctrlKey || e.metaKey) && e.shiftKey && (isTKey || isDKey)) {
        e.preventDefault();
        onSplitPaneRef.current();
        return;
      }

      // 2. Open Veron Browser: Ctrl+Shift+B
      const isBKey =
        e.key.toLowerCase() === 'b' ||
        e.code === 'KeyB' ||
        e.key === 'и' ||
        e.key === 'И';
      if ((e.ctrlKey || e.metaKey) && e.shiftKey && isBKey) {
        e.preventDefault();
        onToggleBrowserRef.current();
        return;
      }

      // 3. Phone Remote Modal: Ctrl+Shift+R
      const isRKey =
        e.key.toLowerCase() === 'r' ||
        e.code === 'KeyR' ||
        e.key === 'к' ||
        e.key === 'К';
      if ((e.ctrlKey || e.metaKey) && e.shiftKey && isRKey) {
        e.preventDefault();
        onToggleRemoteModalRef.current();
        return;
      }

      // 4. Alt + 1..6: Switch active pane
      if (e.altKey && e.key >= '1' && e.key <= '6') {
        e.preventDefault();
        const slotIdx = parseInt(e.key, 10) - 1;
        setActivePaneIndex(slotIdx);
        if (maximizedPaneIndexRef.current !== null) {
          setMaximizedPaneIndex(slotIdx);
        }
        showToastRef.current(`Focused pane ${slotIdx + 1}`);
        return;
      }

      // 5. Alt + M / Ctrl + Shift + M: Toggle maximize active pane
      const isMKey =
        e.key.toLowerCase() === 'm' ||
        e.code === 'KeyM' ||
        e.key === 'ь' ||
        e.key === 'Ь';
      if ((e.altKey && isMKey) || ((e.ctrlKey || e.metaKey) && e.shiftKey && isMKey)) {
        e.preventDefault();
        const activeIdx = activePaneIndexRef.current;
        setMaximizedPaneIndex((prev) => (prev === activeIdx ? null : activeIdx));
        showToastRef.current(
          maximizedPaneIndexRef.current === activeIdx
            ? 'Restored layout'
            : `Maximized pane ${activeIdx + 1}`
        );
        return;
      }

      // 6. Alt + W / Ctrl + Shift + W: Close active session/browser in current slot
      const isWKey =
        e.key.toLowerCase() === 'w' ||
        e.code === 'KeyW' ||
        e.key === 'ц' ||
        e.key === 'Ц';
      if ((e.altKey && isWKey) || ((e.ctrlKey || e.metaKey) && e.shiftKey && isWKey)) {
        e.preventDefault();
        const activeIdx = activePaneIndexRef.current;
        const sid = currentSlotsRef.current[activeIdx];
        if (sid) {
          onCloseSessionRef.current(sid);
        } else {
          showToastRef.current(`No active session in pane ${activeIdx + 1}`);
        }
        return;
      }
    };

    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [setActivePaneIndex, setMaximizedPaneIndex, setActiveView]);
}
