import React, { Suspense, lazy, useCallback } from 'react';
import { AppView } from './AppRail';
import type { SettingsTabId } from './settings/SettingsNav';
import { CapturesInfo, CapturePathFormat, SystemInfo, VeronSettings, Workspace } from '../types';
import { SavedCustomTheme, ThemeSettings, VeronTheme } from '../services/theme';
import {
  clearCaptures,
  cleanupCaptures,
  openCapturesFolder,
  fetchCapturesInfo,
  clearServerCaptures,
} from '../services/api';
import { loadServers } from '../services/serverRegistry';

const SettingsView = lazy(() =>
  import('./settings').then((m) => ({ default: m.SettingsView }))
);
const CapturesGalleryView = lazy(() =>
  import('./CapturesGalleryView').then((m) => ({ default: m.CapturesGalleryView }))
);
const ConfigsView = lazy(() =>
  import('./ConfigsView').then((m) => ({ default: m.ConfigsView }))
);
const FileTransferModal = lazy(() =>
  import('./FileTransferModal').then((m) => ({ default: m.FileTransferModal }))
);
const RemoteModal = lazy(() =>
  import('./RemoteModal').then((m) => ({ default: m.RemoteModal }))
);

export interface AppOverlayViewsProps {
  activeView: AppView;
  onBackToTerminal: () => void;
  onSelectView: (view: AppView) => void;
  activeTheme: VeronTheme;
  themeSettings: ThemeSettings;
  onSelectTheme: (id: string) => void;
  onSaveCustomTheme: (theme: Omit<SavedCustomTheme, 'id'> & { id?: string }) => void;
  onDeleteCustomTheme: (id: string) => void;
  onSetFontSize: (size: number) => void;
  onSetLineHeight: (height: number) => void;
  onResetTypography: () => void;
  capturesInfo: CapturesInfo | null;
  setCapturesInfo: React.Dispatch<React.SetStateAction<CapturesInfo | null>>;
  capturePathFormat: CapturePathFormat;
  onSetCapturePathFormat: (format: CapturePathFormat) => void;
  systemInfo: SystemInfo | null;
  isRemoteModalOpen: boolean;
  setIsRemoteModalOpen: (open: boolean) => void;
  defaultCwd: string;
  onSaveDefaultCwd: (cwd: string) => Promise<void>;
  appSettings?: VeronSettings;
  onUpdateSettings?: (patch: Partial<VeronSettings>) => Promise<void>;
  onToast: (msg: string) => void;
  isFileTransferModalOpen: boolean;
  setIsFileTransferModalOpen: (open: boolean) => void;
  workspaces: Workspace[];
  transferTargetWsId: string;
  activeWsId: string;
  settingsInitialTab?: SettingsTabId | null;
  settingsBridgeServerId?: string | null;
}

export const AppOverlayViews: React.FC<AppOverlayViewsProps> = ({
  activeView,
  onBackToTerminal,
  onSelectView,
  activeTheme,
  themeSettings,
  onSelectTheme,
  onSaveCustomTheme,
  onDeleteCustomTheme,
  onSetFontSize,
  onSetLineHeight,
  onResetTypography,
  capturesInfo,
  setCapturesInfo,
  capturePathFormat,
  onSetCapturePathFormat,
  systemInfo,
  isRemoteModalOpen,
  setIsRemoteModalOpen,
  defaultCwd,
  onSaveDefaultCwd,
  appSettings,
  onUpdateSettings,
  onToast,
  isFileTransferModalOpen,
  setIsFileTransferModalOpen,
  workspaces,
  transferTargetWsId,
  activeWsId,
  settingsInitialTab,
  settingsBridgeServerId,
}) => {
  const handleClearCaptures = async () => {
    try {
      const count = await clearCaptures();
      setCapturesInfo({ count: 0, size_bytes: 0, size_formatted: '0 KB' });
      onToast(`Deleted ${count} screenshot files`);
    } catch {
      onToast('Failed to clear screenshots');
    }
  };

  const handleOpenCapturesFolder = async () => {
    try {
      await openCapturesFolder();
      onToast('Opened captures in Windows Explorer');
    } catch {
      onToast('Failed to open captures folder');
    }
  };

  const handleCleanupCaptures = async (days?: number, maxMb?: number) => {
    try {
      const res = await cleanupCaptures(days, maxMb);
      const info = await fetchCapturesInfo();
      setCapturesInfo(info);
      const freedMb = (res.freed_bytes / (1024 * 1024)).toFixed(1);
      onToast(`Cleaned ${res.deleted_count} captures (${freedMb} MB freed)`);
    } catch {
      onToast('Failed to clean up captures');
    }
  };

  const handleClearVpsCaptures = async () => {
    try {
      const srvs = await loadServers();
      if (srvs.length === 0) {
        onToast('Нет подключенных серверов VPS');
        return;
      }
      onToast('Очистка снимков на VPS серверах...');
      const results = await Promise.all(
        srvs.map(async (server) => {
          try {
            const res = await clearServerCaptures(server.id);
            return res.deleted_count;
          } catch (err) {
            console.warn(`Failed to clear captures on server ${server.name}:`, err);
            return 0;
          }
        })
      );
      const totalDeleted = results.reduce((sum, count) => sum + count, 0);
      if (totalDeleted > 0) {
        onToast(`Удалено с серверов VPS: ${totalDeleted} снимков`);
      } else {
        onToast('На серверах VPS нет снимков для удаления');
      }
    } catch {
      onToast('Ошибка очистки снимков на VPS');
    }
  };

  const fetchCapturesData = useCallback(async () => {
    try {
      const info = await fetchCapturesInfo();
      setCapturesInfo(info);
    } catch {
      // ignore
    }
  }, [setCapturesInfo]);

  return (
    <Suspense fallback={null}>
      {/* Dedicated Full-Screen Settings View */}
      {activeView === 'settings' && (
        <SettingsView
          onBackToTerminal={onBackToTerminal}
          activeTheme={activeTheme}
          themeSettings={themeSettings}
          onSelectTheme={onSelectTheme}
          onSaveCustomTheme={onSaveCustomTheme}
          onDeleteCustomTheme={onDeleteCustomTheme}
          onSetFontSize={onSetFontSize}
          onSetLineHeight={onSetLineHeight}
          onResetTypography={onResetTypography}
          capturesInfo={capturesInfo}
          onClearCaptures={handleClearCaptures}
          onCleanupCaptures={handleCleanupCaptures}
          onOpenCapturesFolder={handleOpenCapturesFolder}
          onOpenGallery={() => onSelectView('captures')}
          onClearVpsCaptures={handleClearVpsCaptures}
          capturePathFormat={capturePathFormat}
          onSetCapturePathFormat={onSetCapturePathFormat}
          defaultCwd={defaultCwd}
          onSaveDefaultCwd={onSaveDefaultCwd}
          systemInfo={systemInfo}
          appSettings={appSettings}
          onUpdateSettings={onUpdateSettings}
          onToast={onToast}
          initialTab={settingsInitialTab}
          initialBridgeServerId={settingsBridgeServerId}
          onOpenConfigs={() => onSelectView('configs')}
        />
      )}

      {/* Dedicated Full-Screen Captures Gallery View */}
      {activeView === 'captures' && (
        <CapturesGalleryView
          onBackToTerminal={onBackToTerminal}
          capturesInfo={capturesInfo}
          onRefreshCapturesInfo={fetchCapturesData}
          onToast={onToast}
        />
      )}

      {/* Dedicated Full-Screen Named Configs & Built-in Editor View */}
      {activeView === 'configs' && (
        <ConfigsView
          onBackToTerminal={onBackToTerminal}
          onToast={onToast}
          fontSize={themeSettings.fontSize}
          lineHeight={themeSettings.lineHeight}
        />
      )}

      {/* File & Archive Transfer Modal */}
      {isFileTransferModalOpen && (
        <FileTransferModal
          isOpen={isFileTransferModalOpen}
          onClose={() => setIsFileTransferModalOpen(false)}
          workspaces={workspaces}
          activeWorkspaceId={transferTargetWsId || activeWsId}
        />
      )}

      {/* Local Wi-Fi Remote Modal */}
      {isRemoteModalOpen && (
        <RemoteModal
          isOpen={isRemoteModalOpen}
          onClose={() => setIsRemoteModalOpen(false)}
          systemInfo={systemInfo}
        />
      )}
    </Suspense>
  );
};
