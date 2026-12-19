import React, { useState } from "react";
import { HeroBanner } from "../components/HeroBanner";
import { ItemRow } from "../components/ItemRow";
import { ProgressBar } from "../components/ProgressBar";
import { StatusPill, TagBadge } from "../components/StatusPill";
import type {
  AddonFilter,
  AppSettings,
  BusyJob,
  CatalogProduct,
  CatalogSnapshot,
  CepExtensionInfo,
  LeaseVerificationView,
  ManagedModelsScanReport,
  ManagedPythonEnvironmentSummary,
  ModelCatalogEntry,
  PageId,
  PermissionsSnapshot,
  PythonInterpreterDiscoveryView,
} from "../types/app";

interface HomeScreenProps {
  snapshot: CatalogSnapshot | null;
  licenseStates: Record<string, LeaseVerificationView>;
  cepPanels: CepExtensionInfo[];
  cepPanelCount: number;
  cepDebugEnabled: boolean;
  settings: AppSettings;
  rowJobs: Record<string, BusyJob>;
  pythonDiscovery?: PythonInterpreterDiscoveryView | null;
  pythonEnvironments?: ManagedPythonEnvironmentSummary[];
  permissionsSnapshot?: PermissionsSnapshot | null;
  modelCatalog?: ModelCatalogEntry[];
  modelScanReport?: ManagedModelsScanReport | null;
  deployingLocalZip?: boolean;
  onDeployFromLocalZip?: (scope: "user" | "shared") => Promise<void> | void;
  onNavigate: (page: PageId, addonFilter?: AddonFilter) => void;
  onRefresh: () => void;
  onSaveProduct: (product: CatalogProduct) => Promise<void>;
  onRemoveProduct: (productId: string) => void;
  onCheckRemoteSync: () => Promise<void>;
  onActivateLicense: (productId: string, licenseKey: string) => Promise<void>;
  onRefreshLease: (productId: string, licenseKey: string) => Promise<void>;
  onDeactivateLicense: (
    productId: string,
    productName: string,
    licenseKey?: string
  ) => void;
  onRequestDeployCep: (params: {
    productId: string;
    productName: string;
    version?: string;
    scope: "user" | "shared";
    localZipPath?: string;
  }) => void;
  onRequestRollbackCep: (params: {
    productId: string;
    productName: string;
    installDirName: string;
    scope: "user" | "shared";
  }) => void;
  onRequestUninstallCep: (name: string, targetPath: string) => void;
  onToast: (msg: string, err?: boolean) => void;
}

const EMPTY_FORM: CatalogProduct = {
  id: "",
  initials: "",
  name: "",
  description: "",
  category: "cep-panel",
  bundle_id: "",
  install_dir_name: "",
  host: "After Effects & Premiere Pro",
  latest_version: "1.0.0",
};

function formatExpiry(unixSecs: number | null): string {
  if (!unixSecs) return "N/A";
  const ms = unixSecs * 1000;
  return new Date(ms).toISOString().slice(0, 10);
}

export const HomeScreen: React.FC<HomeScreenProps> = ({
  snapshot,
  licenseStates,
  cepPanels,
  cepPanelCount,
  cepDebugEnabled,
  settings,
  rowJobs,
  pythonDiscovery = null,
  pythonEnvironments = [],
  permissionsSnapshot = null,
  modelCatalog = [],
  modelScanReport = null,
  deployingLocalZip = false,
  onDeployFromLocalZip,
  onNavigate,
  onRefresh,
  onSaveProduct,
  onRemoveProduct,
  onCheckRemoteSync,
  onActivateLicense,
  onRefreshLease,
  onDeactivateLicense,
  onRequestDeployCep,
  onRequestRollbackCep,
  onRequestUninstallCep,
  onToast,
}) => {
  const [editorOpen, setEditorOpen] = useState(false);
  const [form, setForm] = useState<CatalogProduct>(EMPTY_FORM);
  const [saving, setSaving] = useState(false);
  const [keyOpenFor, setKeyOpenFor] = useState<string | null>(null);
  const [licenseKeys, setLicenseKeys] = useState<Record<string, string>>({});
  const [selectedVersions, setSelectedVersions] = useState<Record<string, string>>({});
  const [deployScope, setDeployScope] = useState<Record<string, "user" | "shared">>({});
  const [localZipScope, setLocalZipScope] = useState<"user" | "shared">("user");

  const products = snapshot?.products ?? [];
  const installedCount = products.filter((p) => p.installed).length;
  const updatesCount = products.filter((p) => p.installed && p.update_available).length;

  const heroTone = updatesCount > 0 ? "warn" : "accent";
  const heroTitle =
    updatesCount > 0
      ? `${updatesCount} catalog item(s) behind target version`
      : installedCount > 0
      ? `${installedCount} catalog product(s) detected locally`
      : `${products.length} catalog item(s) tracked locally`;
  const heroSubtitle = snapshot
    ? `Catalog source: ${snapshot.source} · ${cepPanelCount} Adobe CEP extension(s) on disk · API: ${snapshot.remote_backend_status}`
    : "Loading local catalog and system detection...";

  const confirmedPermCount = Object.values(settings.confirmed_permissions).filter(
    Boolean
  ).length;
  const activeCepDeployJob = Object.values(rowJobs).find(
    (j) => j.id === "cep-deploy"
  );

  // Tile 1: Python Runtime summary from backend state
  const healthyEnvCount = pythonEnvironments.filter(
    (e) => e.environment_healthy
  ).length;
  const selectedInterpreter =
    pythonDiscovery && settings.active_python_path
      ? pythonDiscovery.interpreters.find(
          (py) =>
            py.executable.toLowerCase() ===
            settings.active_python_path!.toLowerCase()
        ) ?? null
      : null;
  const primaryInterpreter =
    selectedInterpreter ?? pythonDiscovery?.interpreters[0] ?? null;
  const pythonTileStatus = !pythonDiscovery
    ? "Python interpreter & managed runtime discovery unavailable or pending."
    : pythonDiscovery.interpreters.length === 0
    ? `No Python 3 interpreter found · ${pythonEnvironments.length} managed venv(s).`
    : pythonDiscovery.selected_interpreter_valid === false
    ? `Selected Python invalid · ${pythonDiscovery.interpreters.length} detected · ${healthyEnvCount}/${pythonEnvironments.length} healthy venv(s).`
    : `${pythonDiscovery.interpreters.length} interpreter(s) (Python ${primaryInterpreter?.version}, ${primaryInterpreter?.arch_bits}-bit) · ${healthyEnvCount}/${pythonEnvironments.length} healthy venv(s).`;

  // Tile 2: Permissions summary from backend state
  const blockedSharedPerms = permissionsSnapshot
    ? permissionsSnapshot.folders.filter(
        (f) => f.exists && f.scope === "shared" && !f.writable
      ).length
    : 0;
  const permissionsTileStatus = !permissionsSnapshot
    ? `Permissions inspection unavailable or pending · CSXS Debug: ${
        cepDebugEnabled ? "On" : "Off"
      } · ${confirmedPermCount} tool guide(s) confirmed.`
    : `${
        blockedSharedPerms > 0
          ? `${blockedSharedPerms} shared folder(s) require UAC`
          : "Inspected folders writable"
      } · CSXS Debug: ${
        permissionsSnapshot.csxs_debug_enabled ? "On" : "Off"
      } · ${confirmedPermCount} tool guide(s) confirmed.`;

  // Tile 3: Local AI Models summary from backend state
  const totalCatalogModels =
    modelCatalog.length > 0
      ? modelCatalog.length
      : modelScanReport?.models.length ?? 0;
  const installedModelsCount = modelScanReport
    ? modelScanReport.models.filter(
        (m) =>
          m.install_state === "installed_verified" ||
          m.install_state === "installed_unverified_source"
      ).length
    : 0;
  const verifiedModelsCount = modelScanReport
    ? modelScanReport.models.filter((m) => m.trusted_provenance).length
    : 0;
  const corruptModelsCount = modelScanReport
    ? modelScanReport.models.filter(
        (m) => m.install_state === "corrupt" || m.install_state === "untrusted"
      ).length
    : 0;
  const allModelManifestsBlocked =
    modelCatalog.length > 0 &&
    modelCatalog.every((m) => m.availability === "signed_manifest_pending");
  const modelsTileStatus = !modelScanReport
    ? `Local AI model scan unavailable or pending (${totalCatalogModels} catalog entries).`
    : `${installedModelsCount}/${totalCatalogModels} installed locally (${verifiedModelsCount} verified provenance${
        corruptModelsCount > 0 ? `, ${corruptModelsCount} corrupt` : ""
      })${
        allModelManifestsBlocked
          ? " · Remote downloads blocked (signed manifests pending)."
          : "."
      }`;

  const openNewForm = () => {
    setForm(EMPTY_FORM);
    setEditorOpen(true);
  };

  const openEditForm = (item: CatalogProduct) => {
    setForm({ ...item });
    setEditorOpen(true);
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!form.id.trim() || !form.name.trim()) {
      onToast("Product ID and Name are required.", true);
      return;
    }
    const initials =
      form.initials.trim() ||
      form.name
        .trim()
        .split(/\s+/)
        .map((w) => w[0] || "")
        .join("")
        .slice(0, 2)
        .toUpperCase() ||
      "PR";
    setSaving(true);
    try {
      await onSaveProduct({
        ...form,
        id: form.id.trim(),
        initials: initials.slice(0, 3).toUpperCase(),
        name: form.name.trim(),
        description: form.description.trim() || "Local catalog entry.",
        bundle_id: form.bundle_id.trim() || form.id.trim(),
        install_dir_name:
          form.install_dir_name.trim() || form.bundle_id.trim() || form.id.trim(),
        host: form.host.trim() || "Windows Desktop",
        latest_version: form.latest_version.trim() || "1.0.0",
      });
      setEditorOpen(false);
    } finally {
      setSaving(false);
    }
  };

  return (
    <section className="page">
      <div className="page-head">
        <div>
          <h1>Home</h1>
          <p className="sub">
            Independent product catalog, ECDSA P-256 offline leases, and clean-room CEP deployment.
          </p>
        </div>
        <div className="grow" />
        <button type="button" onClick={openNewForm}>
          + Add catalog entry
        </button>
        <button type="button" onClick={onRefresh}>
          Refresh
        </button>
      </div>

      <div className="scroll">
        <HeroBanner
          tone={heroTone}
          icon={
            <svg viewBox="0 0 24 24">
              <path d="M5 13l4 4L19 7" />
            </svg>
          }
          title={heroTitle}
          subtitle={heroSubtitle}
          action={
            <div style={{ display: "flex", gap: 8 }}>
              <button type="button" onClick={() => void onCheckRemoteSync()}>
                {settings.catalog_server_url ? "Sync catalog API" : "Remote backend status"}
              </button>
              <button
                type="button"
                className="sm"
                onClick={() => onNavigate("settings")}
              >
                API &amp; Device Settings
              </button>
            </div>
          }
        />

        {(rowJobs["catalog-scan"] || rowJobs["panels-scan"] || activeCepDeployJob) && (
          <div className="card">
            <ProgressBar
              job={
                activeCepDeployJob ??
                rowJobs["catalog-scan"] ??
                rowJobs["panels-scan"]
              }
            />
          </div>
        )}

        {editorOpen && (
          <form className="card" onSubmit={(e) => void handleSubmit(e)}>
            <div className="sect-head" style={{ marginTop: 0 }}>
              <h2>Save local catalog product</h2>
              <div className="right">
                <button
                  type="button"
                  className="sm"
                  onClick={() => setEditorOpen(false)}
                >
                  Cancel
                </button>
              </div>
            </div>
            <div
              style={{
                display: "grid",
                gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
                gap: 10,
              }}
            >
              <input
                type="text"
                placeholder="ID (e.g. my-sample-panel)"
                value={form.id}
                onChange={(e) => setForm({ ...form, id: e.target.value })}
              />
              <input
                type="text"
                placeholder="Display Name"
                value={form.name}
                onChange={(e) => setForm({ ...form, name: e.target.value })}
              />
              <input
                type="text"
                placeholder="Target Version (e.g. 1.2.0)"
                value={form.latest_version}
                onChange={(e) => setForm({ ...form, latest_version: e.target.value })}
              />
              <input
                type="text"
                placeholder="CEP Bundle ID / Package ID"
                value={form.bundle_id}
                onChange={(e) => setForm({ ...form, bundle_id: e.target.value })}
              />
              <input
                type="text"
                placeholder="Install Folder Name"
                value={form.install_dir_name}
                onChange={(e) =>
                  setForm({ ...form, install_dir_name: e.target.value })
                }
              />
              <input
                type="text"
                placeholder="Host Applications (e.g. After Effects)"
                value={form.host}
                onChange={(e) => setForm({ ...form, host: e.target.value })}
              />
            </div>
            <div className="inline-bar" style={{ marginTop: 10 }}>
              <input
                type="text"
                placeholder="Short description"
                value={form.description}
                onChange={(e) => setForm({ ...form, description: e.target.value })}
              />
              <select
                value={form.category}
                onChange={(e) => setForm({ ...form, category: e.target.value })}
              >
                <option value="cep-panel">CEP Panel</option>
                <option value="local-package">Local Package</option>
              </select>
              <button type="submit" className="primary sm" disabled={saving}>
                {saving ? "Saving..." : "Save to catalog.json"}
              </button>
            </div>
          </form>
        )}

        <div className="sect-head">
          <h2>Product Catalog &amp; Activation</h2>
          <div className="right" style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap" }}>
            <TagBadge>{products.length} entries</TagBadge>
            <select
              aria-label="Local CEP deployment scope"
              value={localZipScope}
              onChange={(e) =>
                setLocalZipScope(e.target.value === "shared" ? "shared" : "user")
              }
            >
              <option value="user">User CEP (Default)</option>
              <option value="shared">Shared CEP (Requires Write/UAC)</option>
            </select>
            <button
              type="button"
              className="sm"
              disabled={deployingLocalZip || Boolean(activeCepDeployJob)}
              onClick={() => void onDeployFromLocalZip?.(localZipScope)}
            >
              {deployingLocalZip || activeCepDeployJob
                ? "Deploying local .zip..."
                : "Deploy from local .zip..."}
            </button>
          </div>
        </div>

        <div className="card flush">
          {products.length === 0 ? (
            <div className="empty">
              No products in catalog.json. Add an entry above or synchronize your configured catalog API.
            </div>
          ) : (
            products.map((p) => {
              const lease = licenseStates[p.id];
              const matchingPanel = cepPanels.find(
                (panel) =>
                  !panel.is_backup &&
                  (panel.bundle_id.toLowerCase() === p.bundle_id.toLowerCase() ||
                    panel.folder_name.toLowerCase() === p.install_dir_name.toLowerCase())
              );
              const chosenVersion =
                selectedVersions[p.id] ?? p.versions[p.versions.length - 1]?.version ?? p.latest_version;
              const chosenScope = deployScope[p.id] ?? "user";
              const keyInputVal = licenseKeys[p.id] ?? "";

              const statusPill = p.installed ? (
                p.update_available ? (
                  <StatusPill tone="warn">
                    v{p.installed_version} → v{p.latest_version}
                  </StatusPill>
                ) : (
                  <StatusPill tone="ok">Installed v{p.installed_version}</StatusPill>
                )
              ) : (
                <StatusPill>Not installed</StatusPill>
              );

              const leasePill = p.requires_license ? (
                lease?.valid ? (
                  <StatusPill tone="ok">
                    Lease active (exp {formatExpiry(lease.expires_at_unix)})
                  </StatusPill>
                ) : lease?.status === "expired" ? (
                  <StatusPill tone="warn">Lease expired</StatusPill>
                ) : lease?.status === "clock_rollback" ? (
                  <StatusPill tone="bad">Clock rollback detected</StatusPill>
                ) : lease?.status === "wrong_device" ||
                  lease?.status === "invalid_signature" ||
                  lease?.status === "revoked" ? (
                  <StatusPill tone="bad">Lease {lease.status}</StatusPill>
                ) : (
                  <StatusPill tone="warn">License required</StatusPill>
                )
              ) : (
                <TagBadge>No license needed</TagBadge>
              );

              const compatOs = p.compatibility?.os_targets?.join(", ") || "windows";
              const meta = `${p.host} · Latest v${p.latest_version} · OS: ${compatOs} · ID ${p.bundle_id}`;
              const deployAllowed =
                p.category === "cep-panel" &&
                p.versions.length > 0 &&
                (!p.requires_license || Boolean(lease?.valid));

              return (
                <ItemRow
                  key={p.id}
                  mark={p.initials}
                  markTone={p.installed ? "flex" : "default"}
                  title={
                    <>
                      {p.name}
                      <TagBadge>{p.category}</TagBadge>
                      {p.remote_synced && <TagBadge>api-synced</TagBadge>}
                      {!p.available && <TagBadge>unavailable</TagBadge>}
                    </>
                  }
                  meta={meta}
                  note={
                    lease && p.requires_license
                      ? `${p.status_note} · Lease: ${lease.reason}`
                      : p.status_note
                  }
                  noteTone={p.installed ? "ok" : "default"}
                  job={rowJobs[p.id]}
                  actions={
                    <>
                      {statusPill}
                      {leasePill}
                      {p.requires_license && (
                        <>
                          <button
                            type="button"
                            className="sm"
                            onClick={() =>
                              setKeyOpenFor(keyOpenFor === p.id ? null : p.id)
                            }
                          >
                            {lease?.valid ? "Manage key" : "Unlock with key"}
                          </button>
                          {lease?.valid && (
                            <button
                              type="button"
                              className="sm danger"
                              onClick={() =>
                                onDeactivateLicense(p.id, p.name, keyInputVal)
                              }
                            >
                              Deactivate
                            </button>
                          )}
                        </>
                      )}
                      {deployAllowed && (
                        <button
                          type="button"
                          className="primary sm"
                          onClick={() =>
                            onRequestDeployCep({
                              productId: p.id,
                              productName: p.name,
                              version: chosenVersion,
                              scope: chosenScope,
                            })
                          }
                        >
                          {p.installed
                            ? p.update_available
                              ? `Update v${chosenVersion}`
                              : `Reinstall v${chosenVersion}`
                            : `Deploy v${chosenVersion}`}
                        </button>
                      )}
                      {matchingPanel?.rollback_available && (
                        <button
                          type="button"
                          className="sm"
                          onClick={() =>
                            onRequestRollbackCep({
                              productId: p.id,
                              productName: p.name,
                              installDirName: matchingPanel.folder_name,
                              scope: matchingPanel.scope === "shared" ? "shared" : "user",
                            })
                          }
                        >
                          Rollback
                        </button>
                      )}
                      {matchingPanel &&
                        (matchingPanel.receipt_status === "verified" ||
                          matchingPanel.receipt_status === "local_integrity_ok") && (
                          <button
                            type="button"
                            className="sm danger"
                            onClick={() =>
                              onRequestUninstallCep(
                                p.name,
                                matchingPanel.install_path
                              )
                            }
                          >
                            Uninstall
                          </button>
                        )}
                      <button
                        type="button"
                        className="sm"
                        onClick={() =>
                          openEditForm({
                            id: p.id,
                            initials: p.initials,
                            name: p.name,
                            description: p.description,
                            category: p.category,
                            bundle_id: p.bundle_id,
                            install_dir_name: p.install_dir_name,
                            host: p.host,
                            latest_version: p.latest_version,
                          })
                        }
                      >
                        Edit
                      </button>
                      <button
                        type="button"
                        className="sm danger"
                        onClick={() => onRemoveProduct(p.id)}
                      >
                        Remove
                      </button>
                    </>
                  }
                  extra={
                    (keyOpenFor === p.id || p.versions.length > 0) && (
                      <div style={{ marginTop: 10, display: "grid", gap: 8 }}>
                        {p.versions.length > 0 && (
                          <div className="inline-bar" style={{ marginTop: 0 }}>
                            <select
                              value={chosenVersion}
                              onChange={(e) =>
                                setSelectedVersions((prev) => ({
                                  ...prev,
                                  [p.id]: e.target.value,
                                }))
                              }
                            >
                              {p.versions.map((v) => (
                                <option key={v.version} value={v.version}>
                                  v{v.version} ({v.released_at.slice(0, 10)} · {v.sha256.slice(0, 8)}…)
                                </option>
                              ))}
                            </select>
                            <select
                              value={chosenScope}
                              onChange={(e) =>
                                setDeployScope((prev) => ({
                                  ...prev,
                                  [p.id]: e.target.value === "shared" ? "shared" : "user",
                                }))
                              }
                            >
                              <option value="user">User CEP (Default)</option>
                              <option value="shared">Shared CEP (Requires Write/UAC)</option>
                            </select>
                          </div>
                        )}
                        {keyOpenFor === p.id && (
                          <div className="inline-bar" style={{ marginTop: 0 }}>
                            <input
                              type="text"
                              placeholder="Enter license key (e.g. FLEX-DEMO-1111-2222-3333)"
                              value={keyInputVal}
                              onChange={(e) =>
                                setLicenseKeys((prev) => ({
                                  ...prev,
                                  [p.id]: e.target.value,
                                }))
                              }
                            />
                            <button
                              type="button"
                              className="primary sm"
                              onClick={() => {
                                if (!keyInputVal.trim()) {
                                  onToast("Enter a license key first.", true);
                                  return;
                                }
                                void onActivateLicense(p.id, keyInputVal);
                              }}
                            >
                              Activate
                            </button>
                            <button
                              type="button"
                              className="sm"
                              onClick={() => {
                                if (!keyInputVal.trim()) {
                                  onToast("Enter your license key to refresh lease.", true);
                                  return;
                                }
                                void onRefreshLease(p.id, keyInputVal);
                              }}
                            >
                              Refresh lease
                            </button>
                            <button
                              type="button"
                              className="sm"
                              onClick={() => setKeyOpenFor(null)}
                            >
                              Close
                            </button>
                          </div>
                        )}
                      </div>
                    )
                  }
                />
              );
            })
          )}
        </div>

        <div className="callout" style={{ marginBottom: 18 }}>
          <strong>Catalog file:</strong>{" "}
          <code>{snapshot?.catalog_path ?? "initializing..."}</code>
          <br />
          Offline licenses use ECDSA P-256 signed <code>lease.json</code> verified against{" "}
          <code>HKLM\SOFTWARE\Microsoft\Cryptography\MachineGuid</code> (SHA-256 hashed, never logged raw).
          Local CEP deployment accepts clean-room <code>.zip</code> / <code>.fpmpkg.zip</code> packages only (<code>.flexbundle</code> / FXB2 unsupported).
        </div>

        <div className="sect-head">
          <h2>This computer</h2>
        </div>
        <div className="tiles">
          <div className="tile">
            <b>Python Runtime</b>
            <span>{pythonTileStatus}</span>
            <button type="button" className="sm" onClick={() => onNavigate("fix")}>
              Inspect Python &amp; Fix
            </button>
          </div>
          <div className="tile">
            <b>Permissions</b>
            <span>{permissionsTileStatus}</span>
            <button
              type="button"
              className="sm"
              onClick={() => onNavigate("permissions")}
            >
              Review Permissions
            </button>
          </div>
          <div className="tile">
            <b>Local AI Models</b>
            <span>{modelsTileStatus}</span>
            <button
              type="button"
              className="sm"
              onClick={() => onNavigate("addons", "models")}
            >
              Manage Local Models
            </button>
          </div>
        </div>
      </div>
    </section>
  );
};
