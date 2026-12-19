import React, { useEffect, useState } from "react";
import { HeroBanner } from "../components/HeroBanner";
import { StatusPill, TagBadge } from "../components/StatusPill";
import { ToggleSwitch } from "../components/ToggleSwitch";
import { formatDiscoveryBytes } from "../utils/milestone6Ui";
import type {
  AppSettings,
  BackupEntry,
  CacheDirStatus,
  DeviceIdentityStatus,
  DirectoryValidation,
  PageId,
  PythonInterpreterDiscoveryView,
  RuntimeEnvInfo,
} from "../types/app";

interface SettingsScreenProps {
  settings: AppSettings;
  settingsPath: string;
  persistedOnDisk: boolean;
  runtimeEnv: RuntimeEnvInfo;
  backups: BackupEntry[];
  deviceIdentity: DeviceIdentityStatus | null;
  pythonDiscovery: PythonInterpreterDiscoveryView | null;
  cacheDirs?: CacheDirStatus[];
  settingsError?: string | null;
  onRefreshDeviceIdentity: () => void;
  onClearSelectedPython: () => void;
  onOpenPythonRuntimes: () => void;
  onSaveServerConfig: (
    serverUrl: string | null,
    sessionToken: string | null,
    trustedPublicKeyB64: string | null
  ) => Promise<void>;
  onSyncCatalog: () => void;
  onToggleCepDebug: (enabled: boolean) => void;
  onValidateDir: (dirPath: string) => Promise<DirectoryValidation>;
  onPickDirectory: (initialDir?: string) => Promise<string | null>;
  onSaveSttDir: (dirPath: string) => Promise<void>;
  onExportBackup: () => Promise<void>;
  onRestoreBackup: (backupPath: string) => void;
  onRestoreFromFilePicker: () => Promise<void>;
  onResetSettings: () => void;
  onPreviewLoginGate: () => void;
  onNavigate: (page: PageId) => void;
  onOpenFolder: (path: string) => void;
}

export const SettingsScreen: React.FC<SettingsScreenProps> = ({
  settings,
  settingsPath,
  persistedOnDisk,
  runtimeEnv,
  backups,
  deviceIdentity,
  pythonDiscovery,
  cacheDirs = [],
  settingsError,
  onRefreshDeviceIdentity,
  onClearSelectedPython,
  onOpenPythonRuntimes,
  onSaveServerConfig,
  onSyncCatalog,
  onToggleCepDebug,
  onValidateDir,
  onPickDirectory,
  onSaveSttDir,
  onExportBackup,
  onRestoreBackup,
  onRestoreFromFilePicker,
  onResetSettings,
  onPreviewLoginGate,
  onNavigate,
  onOpenFolder,
}) => {
  const [editingDir, setEditingDir] = useState(false);
  const [dirDraft, setDirDraft] = useState(settings.stt_models_dir);
  const [dirValidation, setDirValidation] =
    useState<DirectoryValidation | null>(null);
  const [savingDir, setSavingDir] = useState(false);
  const [serverUrlDraft, setServerUrlDraft] = useState(
    settings.catalog_server_url ?? ""
  );
  const [sessionTokenDraft, setSessionTokenDraft] = useState("");
  const [pubKeyDraft, setPubKeyDraft] = useState(
    settings.trusted_public_key_b64 ?? ""
  );
  const [savingServer, setSavingServer] = useState(false);

  useEffect(() => {
    setDirDraft(settings.stt_models_dir);
  }, [settings.stt_models_dir]);

  useEffect(() => {
    setServerUrlDraft(settings.catalog_server_url ?? "");
  }, [settings.catalog_server_url]);

  useEffect(() => {
    setPubKeyDraft(settings.trusted_public_key_b64 ?? "");
  }, [settings.trusted_public_key_b64]);

  const handleBrowse = async () => {
    const picked = await onPickDirectory(dirDraft || settings.stt_models_dir);
    if (picked) {
      setDirDraft(picked);
      setEditingDir(true);
      const val = await onValidateDir(picked);
      setDirValidation(val);
    }
  };

  const handleCheckAndSaveDir = async () => {
    setSavingDir(true);
    try {
      const val = await onValidateDir(dirDraft);
      setDirValidation(val);
      if (val.valid) {
        await onSaveSttDir(val.path);
        setEditingDir(false);
      }
    } finally {
      setSavingDir(false);
    }
  };

  return (
    <section className="page">
      <div className="page-head">
        <div>
          <h1>Settings</h1>
          <p className="sub">
            Persistent local settings, validated directory selection, and configuration backup/restore.
          </p>
        </div>
      </div>

      <div className="scroll">
        {settingsError && (
          <HeroBanner
            tone="warn"
            icon={
              <svg viewBox="0 0 24 24">
                <circle cx="12" cy="12" r="9" />
                <path d="M12 8v5M12 16h.01" />
              </svg>
            }
            title="Settings operation failed"
            subtitle={settingsError}
            action={<StatusPill tone="bad">Error</StatusPill>}
          />
        )}

        <div className="card">
          <h2>Local Mode &amp; Future Server Adapter</h2>
          <div className="pref">
            <div className="txt">
              <b>Server Account &amp; Authentication</b>
              <span>
                Not configured in local mode. Remote endpoints are fail-closed until a verified API integration exists.
              </span>
            </div>
            <StatusPill tone="neutral">Local-only</StatusPill>
            <button type="button" className="sm" onClick={onPreviewLoginGate}>
              Login UI Preview
            </button>
          </div>
          <div className="pref">
            <div className="txt">
              <b>Runtime Environment</b>
              <span>
                v{runtimeEnv.app_version} ({runtimeEnv.os}/{runtimeEnv.arch}) · mode:{" "}
                <code>{runtimeEnv.mode}</code>
              </span>
            </div>
            <TagBadge>{persistedOnDisk ? "Persisted" : "Defaults"}</TagBadge>
          </div>
        </div>

        <div className="card">
          <div className="sect-head" style={{ marginTop: 0 }}>
            <h2>Hardware Device Identification</h2>
            <div className="right">
              <button type="button" className="sm" onClick={onRefreshDeviceIdentity}>
                Re-check MachineGuid
              </button>
            </div>
          </div>
          <div className="pref">
            <div className="txt">
              <b>Hardware Device ID</b>
              <span className="mono">
                {deviceIdentity?.device_id_masked ?? "Unavailable"} · Source:{" "}
                {deviceIdentity?.registry_source ?? "HKLM\\SOFTWARE\\Microsoft\\Cryptography\\MachineGuid (read-only)"}
              </span>
            </div>
            <StatusPill
              tone={deviceIdentity?.status === "verified" ? "ok" : "warn"}
            >
              {deviceIdentity?.status === "verified" ? "Verified" : "Unavailable"}
            </StatusPill>
          </div>
          <div className="callout" style={{ marginTop: 10, marginBottom: 0 }}>
            <strong>Privacy Notice:</strong>{" "}
            {deviceIdentity?.privacy_explanation ??
              "Reads only HKLM\\SOFTWARE\\Microsoft\\Cryptography\\MachineGuid read-only and hashes it with SHA-256 in memory. Raw GUID is never logged or persisted."}
            {deviceIdentity?.error && (
              <>
                <br />
                <span>Error: {deviceIdentity.error}</span>
              </>
            )}
          </div>
        </div>

        <div className="card">
          <div className="sect-head" style={{ marginTop: 0 }}>
            <h2>Catalog &amp; License API Connection</h2>
            <div className="right" style={{ display: "flex", gap: 8 }}>
              <button
                type="button"
                className="sm"
                onClick={() => setServerUrlDraft("http://127.0.0.1:8787")}
              >
                Use Local Dev URL
              </button>
              {settings.catalog_server_url && (
                <button type="button" className="sm" onClick={onSyncCatalog}>
                  Sync Catalog
                </button>
              )}
            </div>
          </div>
          <p className="sub" style={{ marginBottom: 10 }}>
            Production deployments require <code>https://</code>; local development permits{" "}
            <code>http://127.0.0.1:&lt;port&gt;</code>. Per-session bearer tokens are kept strictly in RAM and never written to <code>settings.json</code>.
          </p>
          <div style={{ display: "grid", gap: 8 }}>
            <input
              type="text"
              placeholder="Catalog API Base URL (e.g. http://127.0.0.1:8787 or https://...)"
              value={serverUrlDraft}
              onChange={(e) => setServerUrlDraft(e.target.value)}
            />
            <input
              type="password"
              placeholder="Per-session API Bearer Token (held in memory only)"
              value={sessionTokenDraft}
              onChange={(e) => setSessionTokenDraft(e.target.value)}
            />
            <input
              type="text"
              placeholder="Pinned ECDSA P-256 Public Verification Key SPKI (Base64)"
              value={pubKeyDraft}
              onChange={(e) => setPubKeyDraft(e.target.value)}
            />
            <div style={{ display: "flex", gap: 8 }}>
              <button
                type="button"
                className="primary sm"
                disabled={savingServer}
                onClick={() => {
                  setSavingServer(true);
                  void onSaveServerConfig(
                    serverUrlDraft.trim() || null,
                    sessionTokenDraft.trim() || null,
                    pubKeyDraft.trim() || null
                  ).finally(() => setSavingServer(false));
                }}
              >
                {savingServer ? "Saving..." : "Save API Configuration"}
              </button>
              <button
                type="button"
                className="sm"
                onClick={() => {
                  setServerUrlDraft("");
                  setSessionTokenDraft("");
                  setPubKeyDraft("");
                  void onSaveServerConfig(null, "", "");
                }}
              >
                Disconnect (Local-only)
              </button>
            </div>
          </div>
        </div>

        <div className="card">
          <h2>Adobe &amp; App Preferences</h2>
          <div className="pref">
            <div className="txt">
              <b>CEP PlayerDebugMode Preference</b>
              <span>
                Saves preference in settings.json. Applying the actual Windows HKCU registry change requires explicit confirmation in Permissions.
              </span>
            </div>
            <ToggleSwitch
              checked={settings.cep_debug_mode}
              onChange={onToggleCepDebug}
              label="Toggle CEP PlayerDebugMode preference"
            />
            <button
              type="button"
              className="sm"
              onClick={() => onNavigate("permissions")}
            >
              Registry Control…
            </button>
          </div>
        </div>

        <div className="card">
          <h2>Selected Python Base Interpreter</h2>
          <div className="pref" style={{ flexWrap: "wrap" }}>
            <div className="txt">
              <b>
                Active Python 3 Selection{" "}
                {settings.active_python_path ? (
                  pythonDiscovery?.selected_interpreter_valid === false ? (
                    <StatusPill tone="warn">Validation Failed</StatusPill>
                  ) : (
                    <StatusPill tone="ok">Selected</StatusPill>
                  )
                ) : (
                  <StatusPill tone="neutral">None Selected</StatusPill>
                )}
              </b>
              {settings.active_python_path ? (
                <>
                  <span
                    className="mono"
                    style={{
                      display: "block",
                      userSelect: "text",
                      wordBreak: "break-all",
                      marginTop: 2,
                    }}
                  >
                    {settings.active_python_path}
                  </span>
                  {pythonDiscovery?.selected_interpreter_valid === false &&
                    pythonDiscovery.selected_interpreter_error && (
                      <span
                        style={{
                          display: "block",
                          color: "var(--warn)",
                          marginTop: 4,
                        }}
                      >
                        {pythonDiscovery.selected_interpreter_error}
                      </span>
                    )}
                </>
              ) : (
                <span>
                  No base Python interpreter selected yet. Select a validated local Python 3 installation in Add-ons → Python &amp; Runtimes or Fix diagnostics.
                </span>
              )}
              <span style={{ display: "block", marginTop: 4 }}>
                Used only when creating or repairing application-managed virtual environments. Clearing this setting preserves existing managed environments and never modifies global PATH or system Python configuration.
              </span>
            </div>
            <div className="item-acts">
              <button
                type="button"
                className="sm"
                onClick={onOpenPythonRuntimes}
              >
                Manage Runtimes…
              </button>
              {settings.active_python_path && (
                <button
                  type="button"
                  className="sm ghost"
                  onClick={onClearSelectedPython}
                >
                  Clear Selection
                </button>
              )}
            </div>
          </div>
        </div>

        <div className="card">
          <h2>Validated Directory Selection</h2>
          <div className="pref" style={{ flexWrap: "wrap" }}>
            <div className="txt">
              <b>Local AI / STT Models Directory</b>
              <span className="mono">{settings.stt_models_dir}</span>
            </div>
            <button
              type="button"
              className="sm"
              onClick={() => void handleBrowse()}
            >
              Browse folder…
            </button>
            <button
              type="button"
              className="sm"
              onClick={() => {
                setDirDraft(settings.stt_models_dir);
                setDirValidation(null);
                setEditingDir(!editingDir);
              }}
            >
              {editingDir ? "Cancel" : "Edit path"}
            </button>

            {editingDir && (
              <div style={{ width: "100%", marginTop: 10 }}>
                <div className="inline-bar" style={{ marginTop: 0 }}>
                  <input
                    type="text"
                    placeholder="Enter an absolute Windows path (e.g. C:\Users\...\Models)"
                    value={dirDraft}
                    onChange={(e) => {
                      setDirDraft(e.target.value);
                      setDirValidation(null);
                    }}
                  />
                  <button
                    type="button"
                    className="sm"
                    disabled={savingDir}
                    onClick={() =>
                      void onValidateDir(dirDraft).then(setDirValidation)
                    }
                  >
                    Validate
                  </button>
                  <button
                    type="button"
                    className="primary sm"
                    disabled={savingDir}
                    onClick={() => void handleCheckAndSaveDir()}
                  >
                    {savingDir ? "Saving..." : "Validate & Save"}
                  </button>
                </div>
                {dirValidation && (
                  <div
                    className="callout"
                    style={{ marginTop: 8, marginBottom: 0 }}
                  >
                    <strong>
                      {dirValidation.valid ? "Valid path" : "Invalid path"}
                    </strong>{" "}
                    —{" "}
                    {dirValidation.error ??
                      (dirValidation.exists
                        ? "Directory exists and is writable."
                        : "Directory does not exist yet, parent directory is writable.")}
                  </div>
                )}
              </div>
            )}
          </div>

          <div className="pref">
            <div className="txt">
              <b>Local JSON Settings File</b>
              <span className="mono">
                {settingsPath} ({persistedOnDisk ? "saved on disk" : "defaults in memory"})
              </span>
            </div>
            <button
              type="button"
              className="sm"
              disabled={Math.max(settingsPath.lastIndexOf("\\"), settingsPath.lastIndexOf("/")) <= 0}
              onClick={() => {
                const idx = Math.max(
                  settingsPath.lastIndexOf("\\"),
                  settingsPath.lastIndexOf("/")
                );
                if (idx > 0) {
                  onOpenFolder(settingsPath.slice(0, idx));
                }
              }}
            >
              Open config folder
            </button>
            <button
              type="button"
              className="sm danger"
              onClick={() => {
                setEditingDir(false);
                onResetSettings();
              }}
            >
              Reset JSON
            </button>
          </div>
        </div>

        <div className="card">
          <div className="sect-head" style={{ marginTop: 0 }}>
            <h2>Cache &amp; Storage Directories</h2>
            <div className="right">
              <TagBadge>{cacheDirs.length} paths</TagBadge>
            </div>
          </div>
          <p className="sub" style={{ marginBottom: 10 }}>
            Verified local cache and storage locations inspected by the backend. Only existing non-symlink directories can be opened in File Explorer.
          </p>
          {cacheDirs.length === 0 ? (
            <div className="empty" style={{ padding: "12px 4px" }}>
              Cache directory inventory is unavailable or has not been scanned yet.
            </div>
          ) : (
            cacheDirs.map((cache) => (
              <div className="pref" key={cache.id}>
                <div className="txt">
                  <b>{cache.label}</b>
                  <span className="mono">
                    {cache.path} · {cache.file_count} file(s) ·{" "}
                    {formatDiscoveryBytes(cache.total_bytes)}
                    {cache.truncated ? " (truncated)" : ""}
                  </span>
                </div>
                <StatusPill tone={cache.exists ? "ok" : "neutral"}>
                  {cache.exists ? "Available" : "Missing"}
                </StatusPill>
                <button
                  type="button"
                  className="sm"
                  disabled={!cache.exists}
                  onClick={() => onOpenFolder(cache.path)}
                >
                  Open
                </button>
              </div>
            ))
          )}
        </div>

        <div className="card">
          <div className="sect-head" style={{ marginTop: 0 }}>
            <h2>Configuration Backup &amp; Restore</h2>
            <div className="right" style={{ display: "flex", gap: 8 }}>
              <button
                type="button"
                className="sm primary"
                onClick={() => void onExportBackup()}
              >
                Export Backup Snapshot
              </button>
              <button
                type="button"
                className="sm"
                onClick={() => void onRestoreFromFilePicker()}
              >
                Restore from File…
              </button>
            </div>
          </div>
          <p className="sub" style={{ marginBottom: 12 }}>
            Backups bundle <code>settings.json</code> and <code>catalog.json</code>{" "}
            with schema validation. Restoring automatically saves a{" "}
            <code>pre-restore</code> backup first and requires explicit confirmation.
          </p>

          {backups.length === 0 ? (
            <div className="empty" style={{ padding: "14px 4px" }}>
              No configuration backup snapshots created yet.
            </div>
          ) : (
            backups.map((b) => (
              <div className="pref" key={b.path}>
                <div className="txt">
                  <b>{b.filename}</b>
                  <span className="mono">
                    {b.path} ({b.size_bytes} bytes)
                  </span>
                </div>
                <button
                  type="button"
                  className="sm"
                  onClick={() => onRestoreBackup(b.path)}
                >
                  Restore…
                </button>
              </div>
            ))
          )}
        </div>
      </div>
    </section>
  );
};
