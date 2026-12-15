import { useState } from 'react';
import {
  CapturePathFormat,
  CapturesInfo,
  SystemInfo,
  VeronSettings,
  Workspace,
} from '../types';
import { fetchWorkspaces, updateSettings } from '../services/api';
import {
  loadCapturePathFormat,
  loadDefaultCwd,
  saveCapturePathFormat,
  saveDefaultCwd,
} from '../services/preferences';
import { useI18n } from '../i18n';

interface UseAppPreferencesProps {
  showToast: (msg: string) => void;
  /** The default cwd belongs to the default workspace, so it changes with it. */
  onWorkspacesRefreshed: (workspaces: Workspace[]) => void;
}

/**
 * The preferences of the app: the default working directory,
 * the format of the capture paths and the information the server reports.
 */
export function useAppPreferences({
  showToast,
  onWorkspacesRefreshed,
}: UseAppPreferencesProps) {
  const { t, interpolate } = useI18n();

  const [appSettings, setAppSettings] = useState<VeronSettings>(() => ({
    default_cwd: loadDefaultCwd(),
  }));

  const [systemInfo, setSystemInfo] = useState<SystemInfo | null>(null);
  const [capturesInfo, setCapturesInfo] = useState<CapturesInfo | null>(null);

  const [capturePathFormat, setCapturePathFormat] = useState<CapturePathFormat>(() =>
    loadCapturePathFormat()
  );

  const handleSaveDefaultCwd = async (newCwd: string) => {
    try {
      const updated = await updateSettings({ default_cwd: newCwd });
      setAppSettings(updated);
      if (updated.default_cwd) {
        saveDefaultCwd(updated.default_cwd);
      }
      const ws = await fetchWorkspaces().catch(() => null);
      if (ws && ws.length > 0) {
        onWorkspacesRefreshed(ws);
      }
      showToast(interpolate(t.toasts.defaultCwdUpdated, { path: newCwd }));
    } catch (e) {
      showToast(t.toasts.defaultCwdUpdateFailed);
      throw e;
    }
  };

  const handleSetCapturePathFormat = (format: CapturePathFormat) => {
    setCapturePathFormat(format);
    saveCapturePathFormat(format);
    showToast(interpolate(t.toasts.pathFormatSet, { format: format.toUpperCase() }));
  };

  const handleUpdateSettings = async (patch: Partial<VeronSettings>) => {
    try {
      const updated = await updateSettings(patch);
      setAppSettings(updated);
      showToast(t.common.saved);
    } catch {
      showToast('Failed to update settings');
    }
  };

  return {
    appSettings,
    setAppSettings,
    systemInfo,
    setSystemInfo,
    capturesInfo,
    setCapturesInfo,
    capturePathFormat,
    handleSaveDefaultCwd,
    handleSetCapturePathFormat,
    handleUpdateSettings,
  };
}

export type AppPreferences = ReturnType<typeof useAppPreferences>;
