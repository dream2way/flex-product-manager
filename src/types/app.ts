export type PageId =
  | "home"
  | "panels"
  | "addons"
  | "fix"
  | "permissions"
  | "settings"
  | "help";

export type PanelTab = "flex" | "other";
export type AddonFilter = "all" | "models" | "plugins" | "apps" | "runtimes";
export type PillTone = "neutral" | "ok" | "warn" | "bad" | "accent";

export interface AppSettings {
  cep_debug_mode: boolean;
  stt_models_dir: string;
  active_python_path: string | null;
  confirmed_permissions: Record<string, boolean>;
  show_all_whisper: boolean;
  last_page: PageId;
  technical_drawer_open: boolean;
  catalog_server_url: string | null;
  trusted_public_key_b64: string | null;
}

export interface StorageInfo {
  settings_path: string;
  persisted_on_disk: boolean;
  settings: AppSettings;
}

export interface RuntimeEnvInfo {
  os: string;
  arch: string;
  app_version: string;
  mode: string;
}

export interface LogEntry {
  id: string;
  timestamp: string;
  level: "info" | "warn" | "error";
  message: string;
}

export interface BusyJob {
  id: string;
  targetId?: string;
  stage: string;
  pct: number;
  gotBytes?: number;
  totalBytes?: number;
  done?: boolean;
  cancellable?: boolean;
}

export interface BackendProgressEvent {
  job_id: string;
  target_id: string | null;
  stage: string;
  pct: number;
  got_bytes: number | null;
  total_bytes: number | null;
  done: boolean;
}

export interface ProductEntitlementMock {
  id: string;
  initials: string;
  name: string;
  host: string;
  latest_version: string;
  installed_version: string | null;
  installed: boolean;
  owned: boolean;
  update_available: boolean;
  receipt_valid: boolean;
  receipt_note: string;
  lease_active: boolean;
  lease_days_left: number;
  license_key_masked: string | null;
  requires_evidence_note: string;
}

export interface InstalledPanelMock {
  target_key: string;
  name: string;
  hosts: string;
  version: string;
  scope: "user" | "shared";
  is_flex: boolean;
  is_backup: boolean;
  receipt_checked: boolean;
  receipt_valid: boolean;
  receipt_note?: string;
  note?: string;
}

export interface SttEngineMock {
  id: string;
  group: "top" | "india";
  rank?: number;
  label: string;
  maker: string;
  figures: string;
  size_label: string;
  gated: boolean;
  ready: boolean;
}

export interface ModelAssetMock {
  id: string;
  group: "whisper" | "rembg" | "diffusion" | "bin";
  label: string;
  detail: string;
  size_label: string;
  recommended?: boolean;
  primary_list?: boolean;
  installed: boolean;
}

export interface CatalogAddonMock {
  id: string;
  kind: "plugin" | "app";
  name: string;
  description: string;
  version?: string;
  tag?: string;
  installed: boolean;
  installed_version?: string;
  update_available?: boolean;
  needs_key?: boolean;
  manual_install?: boolean;
}

export interface PythonRuntimeGroupMock {
  id: string;
  label: string;
  detail: string;
  packages: string[];
  ready: boolean;
  missing_pkgs: string[];
}

export interface PythonInterpreterMock {
  version: string;
  executable: string;
  panel_default: boolean;
}

export interface DiagnosticCheckMock {
  id: string;
  title: string;
  detail: string;
  status: "ok" | "warn" | "bad";
  fixable: boolean;
  fix_label?: string;
}

export interface ToolPermissionMock {
  id: string;
  name: string;
  needs: string[];
  what: string;
  asks_itself: string;
  guide_steps: string[];
}

export interface ProductCompatibility {
  os_targets: string[];
  min_app_version: string | null;
  adobe_hosts: string[];
}

export interface ProductVersionEntry {
  version: string;
  released_at: string;
  sha256: string;
  size_bytes: number;
  changelog: string;
  package_url: string;
  package_signature_b64: string | null;
}

export interface CatalogProduct {
  id: string;
  initials: string;
  name: string;
  description: string;
  category: string;
  bundle_id: string;
  install_dir_name: string;
  host: string;
  latest_version: string;
  available?: boolean;
  requires_license?: boolean;
  compatibility?: ProductCompatibility | null;
  versions?: ProductVersionEntry[];
}

export interface ProductStatusView {
  id: string;
  initials: string;
  name: string;
  description: string;
  category: string;
  bundle_id: string;
  install_dir_name: string;
  host: string;
  latest_version: string;
  available: boolean;
  requires_license: boolean;
  compatibility: ProductCompatibility | null;
  versions: ProductVersionEntry[];
  remote_synced: boolean;
  installed: boolean;
  installed_version: string | null;
  install_path: string | null;
  install_source: string | null;
  update_available: boolean;
  status_note: string;
}

export interface CatalogSnapshot {
  catalog_path: string;
  source: string;
  remote_backend_status: string;
  remote_synced_at_unix: number | null;
  products: ProductStatusView[];
}

export interface DeviceIdentityStatus {
  status: string;
  device_id_masked: string | null;
  device_binding_hash: string | null;
  registry_source: string;
  privacy_explanation: string;
  error: string | null;
}

export interface LeaseVerificationView {
  product_id: string;
  lease_path: string;
  status: string;
  valid: boolean;
  license_key_masked: string | null;
  lease_id: string | null;
  issued_at_unix: number | null;
  expires_at_unix: number | null;
  max_devices: number | null;
  active_devices: number | null;
  reason: string;
}

export interface DeactivateResult {
  product_id: string;
  server_deactivated: boolean;
  local_removed: boolean;
  message: string;
}

export interface CepDeployResult {
  product_id: string;
  bundle_id: string;
  version: string;
  scope: string;
  install_path: string;
  receipt_status: string;
  rollback_created: boolean;
  package_sha256: string;
}

export interface CepUninstallResult {
  target_path: string;
  product_id: string | null;
  scope: string;
  removed: boolean;
  message: string;
}

export interface CsxsDebugEntry {
  version: string;
  registry_path: string;
  value: string | null;
  enabled: boolean;
}

export interface ScannedRootInfo {
  scope: string;
  path: string;
  exists: boolean;
  writable: boolean;
  is_reparse_point: boolean;
  entry_count: number;
  error: string | null;
}

export interface CepExtensionInfo {
  target_key: string;
  bundle_id: string;
  name: string;
  version: string;
  hosts: string[];
  scope: string;
  folder_name: string;
  install_path: string;
  is_flex: boolean;
  is_backup: boolean;
  is_reparse_point: boolean;
  has_manifest: boolean;
  has_client_index: boolean;
  csxs_required_runtime: string | null;
  main_path: string | null;
  manifest_error: string | null;
  receipt_status: string;
  receipt_note: string;
  receipt_product_id: string | null;
  rollback_available: boolean;
}

export interface PanelsScanResult {
  panels: CepExtensionInfo[];
  scanned_roots: ScannedRootInfo[];
  cep_debug_enabled: boolean;
  cep_debug_keys: CsxsDebugEntry[];
}

export interface PackageManifest {
  id: string;
  name: string;
  version: string;
  description: string;
  kind: string;
  host: string | null;
  entry_point: string | null;
}

export interface InstalledPackageInfo {
  id: string;
  name: string;
  version: string;
  description: string;
  kind: string;
  host: string | null;
  install_path: string;
  sha256: string | null;
  file_count: number;
  total_bytes: number;
  source_zip: string | null;
}

export interface PackageValidationResult {
  valid: boolean;
  zip_path: string;
  sha256: string;
  manifest: PackageManifest | null;
  entry_count: number;
  total_uncompressed_bytes: number;
  error: string | null;
}

export interface CacheDirStatus {
  id: string;
  label: string;
  path: string;
  exists: boolean;
  file_count: number;
  total_bytes: number;
  truncated: boolean;
  sample_files: string[];
  creatable: boolean;
}

export interface AddonsInventory {
  packages_dir: string;
  packages: InstalledPackageInfo[];
  caches: CacheDirStatus[];
}

export interface DiagnosticItem {
  id: string;
  title: string;
  kind: "issue" | "recommendation" | "ok";
  category: string;
  detail: string;
  recommended_action: string | null;
  fixable: boolean;
  fix_action: string | null;
}

export interface PythonInterpreterInfo {
  version: string;
  executable: string;
  on_path: boolean;
  has_pip: boolean;
  has_ssl: boolean;
}

export interface DuplicateCopyInfo {
  target_key: string;
  bundle_id: string;
  name: string;
  scope: string;
  folder_name: string;
  version: string;
  install_path: string;
  receipt_status: string;
  writable: boolean;
  is_reparse_point: boolean;
}

export interface DuplicateCepGroup {
  bundle_id: string;
  copies: DuplicateCopyInfo[];
}

export interface QuarantineEntrySummary {
  quarantine_id: string;
  bundle_id: string;
  name: string;
  version: string;
  original_scope: string;
  install_dir_name: string;
  original_path: string;
  receipt_status: string;
  quarantined_at_unix: number;
  file_count: number;
  integrity_ok: boolean;
}

export interface QuarantineActionResult {
  quarantine_id: string;
  bundle_id: string;
  original_path: string;
  original_scope: string;
  file_count: number;
  quarantine_dir: string;
  message: string;
}

export interface RestoreQuarantineResult {
  quarantine_id: string;
  bundle_id: string;
  restored_path: string;
  scope: string;
  file_count: number;
  message: string;
}

export interface CepLogFileSummary {
  filename: string;
  size_bytes: number;
  modified_unix: number;
  truncated: boolean;
  error_lines: string[];
  unreadable_reason: string | null;
}

export interface CepLogsInspection {
  logs_dir: string | null;
  exists: boolean;
  is_reparse_point: boolean;
  total_files: number;
  inspected_files: CepLogFileSummary[];
  total_error_lines: number;
  flex_log_note: string;
}

export interface RemediationPreviewItem {
  step_id: string;
  action: string;
  title: string;
  target: string;
  detail: string;
  requires_manual_selection: boolean;
}

export interface RemediationBatchPlan {
  steps: RemediationPreviewItem[];
  auto_fixable_count: number;
  manual_choice_count: number;
  summary: string;
}

export type RemediationActionRequest =
  | { kind: "enable_csxs_debug" }
  | { kind: "quarantine_duplicate"; bundle_id: string; target_path: string }
  | {
      kind: "rollback_managed_cep";
      product_id: string;
      install_dir_name: string;
      scope: string;
    };

export interface RemediationStepResult {
  step_id: string;
  action: string;
  target: string;
  status: "succeeded" | "failed" | "skipped";
  detail: string;
  verified_resolved: boolean;
}

export interface RemediationBatchResult {
  confirmed: boolean;
  steps: RemediationStepResult[];
  pre_issue_count: number;
  post_issue_count: number;
  all_verified: boolean;
}

export type PythonFeatureReadinessState =
  | "ready"
  | "missing"
  | "version_mismatch"
  | "environment_unavailable"
  | "mapping_unverified"
  | "inspection_failed";

export interface PythonFeatureModuleReadiness {
  id: string;
  import_name: string;
  pip_name: string;
  display_name: string;
  requires_64bit: boolean;
  readiness: PythonFeatureReadinessState;
  installed: boolean;
  import_ok: boolean;
  installed_version: string | null;
  note: string | null;
}

export interface PythonFeatureGroupReadiness {
  id: string;
  label: string;
  description: string;
  package_mappings_verified: boolean;
  verification_note: string;
  readiness: PythonFeatureReadinessState;
  functional: boolean;
  ready_module_count: number;
  total_module_count: number;
  module_ids: string[];
}

export interface PythonFeatureReadinessReport {
  env_id: string | null;
  environment_path: string | null;
  environment_status: string | null;
  env_readiness: PythonFeatureReadinessState;
  package_health: string | null;
  requires_verification: boolean;
  any_mappings_verified: boolean;
  summary: string;
  inspection_error: string | null;
  modules: PythonFeatureModuleReadiness[];
  groups: PythonFeatureGroupReadiness[];
}

export interface FixVerificationNotice {
  action: string;
  target: string;
  verifiedResolved: boolean;
  detail: string;
}

export interface DiagnosticsSnapshot {
  checks: DiagnosticItem[];
  interpreters: PythonInterpreterInfo[];
  csxs_keys: CsxsDebugEntry[];
  cep_logs_dir: string | null;
  cep_log_count: number;
  adobe_cep_present: boolean;
  issue_count: number;
  recommendation_count: number;
  scanned_roots: ScannedRootInfo[];
  duplicate_groups: DuplicateCepGroup[];
  quarantined_ceps: QuarantineEntrySummary[];
  cep_logs_inspection: CepLogsInspection;
  remediation_plan: RemediationBatchPlan;
  python_feature_readiness?: PythonFeatureReadinessReport;
}

export interface FolderPermissionStatus {
  id: string;
  label: string;
  scope: string;
  path: string;
  exists: boolean;
  writable: boolean;
  requires_elevation: boolean;
  note: string;
}

export interface WindowsConsentEntry {
  capability: string;
  label: string;
  registry_path: string;
  state: string;
  desktop_apps_allowed: string | null;
  privacy_uri: string;
}

export interface PermissionsSnapshot {
  folders: FolderPermissionStatus[];
  consent_entries: WindowsConsentEntry[];
  csxs_keys: CsxsDebugEntry[];
  csxs_debug_enabled: boolean;
}

export interface DirectoryValidation {
  path: string;
  valid: boolean;
  exists: boolean;
  writable: boolean;
  error: string | null;
}

export interface BackupEntry {
  filename: string;
  path: string;
  size_bytes: number;
  modified_unix: number;
}

export interface EnvironmentInfo {
  app_name: string;
  app_version: string;
  mode: string;
  os: string;
  arch: string;
  windows_product_name: string;
  windows_display_version: string;
  windows_build: string;
  config_dir: string;
  packages_dir: string;
  cep_panel_count: number;
  installed_package_count: number;
  python_count: number;
}

export interface DiagnosticReportResult {
  path: string;
  size_bytes: number;
  content: string;
}

export interface PythonCommandError {
  code: string;
  message: string;
  recoverable: boolean;
  recovery_hint: string | null;
}

export type PythonCompatibilityStatus = "ready" | "limited" | "unsupported";

export interface ManagedPythonInterpreter {
  version: string;
  major: number;
  minor: number;
  patch: number;
  arch_bits: number;
  machine: string;
  executable: string;
  base_prefix: string | null;
  is_venv: boolean;
  on_path: boolean;
  sources: string[];
  has_pip: boolean;
  pip_version: string | null;
  has_venv: boolean;
  has_ensurepip: boolean;
  has_ssl: boolean;
  ssl_version: string | null;
  ssl_ca_count: number;
  ssl_ready: boolean;
  is_embedded_pth: boolean;
  supported_python: boolean;
  ml_compatible: boolean;
  compatibility_status: PythonCompatibilityStatus | string;
  compatibility_notes: string[];
}

export interface RejectedPythonCandidate {
  raw_path: string;
  source: string;
  is_store_stub: boolean;
  reason: string;
}

export interface PythonInterpreterDiscoveryView {
  selected_executable: string | null;
  selected_interpreter_valid: boolean | null;
  selected_interpreter_error: string | null;
  interpreters: ManagedPythonInterpreter[];
  rejected_candidates: RejectedPythonCandidate[];
}

export interface PythonInterpreterSelectionResult {
  selected_executable: string | null;
  interpreter: ManagedPythonInterpreter | null;
  settings_info: StorageInfo;
  preserved_environments_count: number;
}

export type EnvironmentStatus = "valid" | "incomplete" | "damaged" | "untrusted";

export interface VenvReceipt {
  schema_version: number;
  format: string;
  managed_by: string;
  env_id: string;
  created_at_unix: number;
  environment_path: string;
  base_interpreter_path: string;
  base_prefix: string | null;
  base_python_version: string;
  base_python_major: number;
  base_python_minor: number;
  base_python_patch: number;
  base_arch_bits: number;
  base_machine: string;
  env_python_path: string;
  env_python_sha256: string;
  creation_status: string;
  verification_status: string;
  receipt_integrity_sha256: string;
}

export interface DiskSpaceStatus {
  path: string;
  available_bytes: number;
  total_bytes: number;
  required_bytes: number;
  sufficient: boolean;
}

export interface EnvironmentInspectionResult {
  env_id: string;
  environment_path: string;
  status: EnvironmentStatus;
  receipt_present: boolean;
  receipt: VenvReceipt | null;
  env_python_path: string;
  env_python_present: boolean;
  probed_version: string | null;
  probed_arch_bits: number | null;
  probed_is_venv: boolean | null;
  probed_base_prefix: string | null;
  can_repair: boolean;
  can_remove: boolean;
  issues: string[];
  notes: string[];
}

export interface ManagedPythonEnvironmentSummary {
  env_id: string;
  environment_path: string;
  environment_status: EnvironmentStatus;
  environment_healthy: boolean;
  receipt_present: boolean;
  base_interpreter_path: string | null;
  base_python_version: string | null;
  base_arch_bits: number | null;
  probed_version: string | null;
  probed_arch_bits: number | null;
  can_repair: boolean;
  can_remove: boolean;
  issues: string[];
  notes: string[];
}

export interface CreateEnvironmentResult {
  env_id: string;
  environment_path: string;
  receipt: VenvReceipt;
  inspection: EnvironmentInspectionResult;
  disk_space: DiskSpaceStatus;
}

export interface RepairEnvironmentResult {
  env_id: string;
  environment_path: string;
  repaired: boolean;
  previous_status: EnvironmentStatus;
  receipt: VenvReceipt;
  inspection: EnvironmentInspectionResult;
  previous_preserved: boolean;
  message: string;
}

export interface RemoveEnvironmentResult {
  env_id: string;
  environment_path: string;
  removed: boolean;
  message: string;
}

export type ModuleInstallState =
  | "missing"
  | "installed"
  | "import_failed"
  | "incompatible";

export type PackageHealthStatus =
  | "healthy"
  | "verification_required"
  | "partial_failure"
  | "environment_invalid";

export type OperationOutcome =
  | "succeeded"
  | "partial_failure"
  | "failed"
  | "cancelled"
  | "timed_out";

export interface PackageFailureRecord {
  module_id: string;
  pip_name: string;
  reason: string;
}

export interface PackageModuleStatus {
  id: string;
  import_name: string;
  pip_name: string;
  display_name: string;
  requires_64bit: boolean;
  state: ModuleInstallState;
  installed: boolean;
  import_ok: boolean;
  installed_version: string | null;
  error: string | null;
  heavy_download_note: string | null;
  conflict_note: string | null;
}

export interface GroupPackageStatus {
  id: string;
  label: string;
  description: string;
  requires_64bit: boolean;
  package_mappings_verified: boolean;
  verification_note: string;
  functional: boolean;
  modules: PackageModuleStatus[];
}

export interface PackageTargetResult {
  module_id: string;
  import_name: string;
  pip_name: string;
  pip_attempted: boolean;
  pip_succeeded: boolean;
  import_verified: boolean;
  state: ModuleInstallState;
  installed_version: string | null;
  error: string | null;
}

export interface PackageOperationResult {
  env_id: string;
  environment_path: string;
  operation: string;
  group_id: string | null;
  package_mappings_verified: boolean | null;
  verification_note: string | null;
  outcome: OperationOutcome;
  all_succeeded: boolean;
  environment_healthy: boolean;
  package_operation_incomplete: boolean;
  environment_ready: boolean;
  requires_verification: boolean;
  requested_modules: string[];
  completed_modules: string[];
  failed_modules: PackageFailureRecord[];
  target_results: PackageTargetResult[];
  environment_status_after: EnvironmentStatus;
  error: string | null;
}

export interface EnvironmentPackagesOverview {
  env_id: string;
  environment_path: string;
  environment_status: EnvironmentStatus;
  environment_healthy: boolean;
  package_health: PackageHealthStatus;
  package_operation_incomplete: boolean;
  environment_ready: boolean;
  requires_verification: boolean;
  operation_in_progress: boolean;
  last_operation_status: string;
  last_verified_unix: number | null;
  requested_modules: string[];
  completed_modules: string[];
  failed_modules: PackageFailureRecord[];
  modules: PackageModuleStatus[];
  groups: GroupPackageStatus[];
  issues: string[];
}

export interface CancelPythonOperationResult {
  operation_id: string;
  found: boolean;
  cancelled: boolean;
  message: string;
}

// =========================================================================
// Phase 4B Milestone 5: Secure AI Model Management Types
// =========================================================================

export type ModelCategory = "whisper" | "rembg" | "image_diffusion";

export type ModelFileFormat =
  | "py_torch_pt"
  | "onnx"
  | "diffusers_bundle"
  | "unknown";

export type IntegrityMode =
  | "verified_sha256"
  | "signed_manifest_pending"
  | "local_import_only";

export type ModelProvenance =
  | "verified_trusted"
  | "metadata_unverified"
  | "source_unverified"
  | "checksum_unavailable"
  | "unresolved";

export type ModelMetadataStatus =
  | "verified"
  | "metadata_unverified"
  | "source_unverified"
  | "checksum_unavailable"
  | "unresolved";

export type ModelAvailability =
  | "verified_source_ready"
  | "signed_manifest_pending"
  | "local_import_only"
  | "unavailable_unresolved_source";

export type CpuArchitectureRequirement = "x64_only" | "any" | "unknown";

export type RequirementState =
  | "required"
  | "optional"
  | "not_required"
  | "unknown";

export type ModelInstallState =
  | "not_installed"
  | "partial_resumable"
  | "installed_verified"
  | "installed_unverified_source"
  | "corrupt"
  | "untrusted"
  | "incompatible";

export interface ModelCompatibility {
  python_min_version: string | null;
  python_max_version: string | null;
  required_python_modules: string[];
  optional_python_modules: string[];
  cpu_architecture: CpuArchitectureRequirement;
  gpu_requirement: RequirementState;
  cuda_requirement: RequirementState;
  min_ram_mb: number | null;
  min_storage_bytes: number | null;
  verified: boolean;
  notes: string;
}

export interface ModelSourceMetadata {
  host: string;
  https_url: string;
  supports_range: boolean | null;
  manifest_signed: boolean;
}

export interface ModelCatalogEntry {
  id: string;
  reference_id: string | null;
  display_name: string;
  category: ModelCategory;
  provider: string;
  file_format: ModelFileFormat;
  artifact_filename: string | null;
  associated_feature_id: string;
  feature_relationship_verified: boolean;
  required_python_modules: string[];
  compatibility: ModelCompatibility;
  expected_size_bytes: number | null;
  expected_sha256: string | null;
  source: ModelSourceMetadata | null;
  provenance: ModelProvenance;
  integrity_mode: IntegrityMode;
  metadata_status: ModelMetadataStatus;
  metadata_verified: boolean;
  availability: ModelAvailability;
  warnings: string[];
  notes: string;
}

export interface ModelFileHashEntry {
  rel_path: string;
  size_bytes: number;
  sha256: string;
}

export interface ModelReceipt {
  schema_version: number;
  format: string;
  managed_by: string;
  model_id: string;
  reference_id: string | null;
  category: ModelCategory;
  file_format: ModelFileFormat;
  canonical_model_dir: string;
  installed_rel_path: string;
  artifact_size_bytes: number;
  artifact_sha256: string;
  artifact_file_hashes: ModelFileHashEntry[];
  expected_size_bytes: number | null;
  expected_sha256: string | null;
  integrity_mode: IntegrityMode;
  provenance: ModelProvenance;
  metadata_status: ModelMetadataStatus;
  install_state: ModelInstallState;
  installed_at_unix: number;
  last_verified_unix: number | null;
  receipt_integrity_sha256: string;
}

export interface ModelInspectionResult {
  model_id: string;
  category: ModelCategory;
  managed_root: string;
  model_dir: string;
  install_state: ModelInstallState;
  receipt_present: boolean;
  receipt: ModelReceipt | null;
  local_digest_valid: boolean;
  trusted_provenance: boolean;
  metadata_verified: boolean;
  integrity_mode: IntegrityMode;
  provenance: ModelProvenance;
  metadata_status: ModelMetadataStatus;
  artifact_present: boolean;
  actual_size_bytes: number | null;
  actual_sha256: string | null;
  interrupted_staging_present: boolean;
  interrupted_staging_dirs: string[];
  can_delete: boolean;
  issues: string[];
  notes: string[];
}

export interface ManagedModelsScanReport {
  managed_root: string;
  root_exists: boolean;
  available_disk_bytes: number;
  total_installed_bytes: number;
  models: ModelInspectionResult[];
  orphaned_install_dirs: string[];
  interrupted_staging_dirs: string[];
  issues: string[];
}

export interface ManagedModelsDirInfo {
  managed_root: string;
  root_exists: boolean;
  installed_dir: string;
  staging_dir: string;
  available_disk_bytes: number;
  total_disk_bytes: number;
  min_required_free_bytes: number;
}

export interface InterruptedStagingEntry {
  model_id: string;
  staging_dir_name: string;
  operation: string;
  pid: number;
  bytes_written: number;
  partial_file_bytes: number;
  expected_size_bytes: number | null;
  resumable: boolean;
  created_at_unix: number;
}

export interface InterruptedModelStagingView {
  managed_root: string;
  filter_model_id: string | null;
  entries: InterruptedStagingEntry[];
  total_partial_bytes: number;
  issues: string[];
}

export interface ModelDownloadResult {
  model_id: string;
  inspection: ModelInspectionResult;
  bytes_downloaded_this_run: number;
  resumed_from_offset: number;
  total_bytes: number;
  actual_sha256: string;
  used_range_resume: boolean;
  restarted_due_to_validator_change: boolean;
  restarted_due_to_range_ignored: boolean;
  redirects_followed: number;
  sanitized_source_url: string;
  supports_range_observed: boolean | null;
}

export interface ModelDownloadIpcResult {
  operation_id: string;
  download: ModelDownloadResult;
}

export interface ModelOperationStatusView {
  operation_id: string;
  model_id: string;
  found: boolean;
  active: boolean;
  cancelled: boolean;
  stage: string | null;
  pct: number | null;
  got_bytes: number | null;
  total_bytes: number | null;
  done: boolean;
}

export interface DeleteModelResult {
  model_id: string;
  deleted: boolean;
  freed_bytes: number;
  message: string;
}

export interface CleanupStagingResult {
  model_id: string;
  removed_dirs: number;
  message: string;
}

export interface ModelOperationOutcomeRecord {
  operationId: string;
  modelId: string;
  status: "completed" | "failed" | "cancelled";
  message: string;
}

// =========================================================================
// Phase 4B Milestone 6 (Step 2): Read-only Offline Add-ons Discovery Types
// =========================================================================

export type NativePluginInstallKind = "single" | "suite" | "manual";

export type BinaryAuthenticityStatus =
  | "unverified_local_hash_only"
  | "trusted_signed_provenance"
  | "invalid_or_corrupt";

export type NativePluginInstallState =
  | "not_installed"
  | "installed_verified"
  | "installed_unverified"
  | "installed_invalid_binary"
  | "rejected_reparse_point";

export interface NativePluginReceipt {
  schema_version: number;
  format: string;
  plugin_id: string;
  aex_filename: string;
  version: string;
  payload_sha256: string;
  target_file_sha256: string;
  sanitized_source_url: string;
  manifest_format: string;
  manifest_algorithm: string;
  manifest_key_id: string;
  manifest_signature_verified: boolean;
  authenticode_verified: boolean;
  target_install_path: string;
  promoted_at_unix: number;
}

export interface DetectedAexArtifact {
  plugin_id: string | null;
  filename: string;
  install_path: string;
  size_bytes: number;
  sha256: string | null;
  pe_valid: boolean;
  machine: string | null;
  detected_version: string | null;
  authenticity_status: BinaryAuthenticityStatus;
  authenticity_note: string;
  error: string | null;
}

export interface NativePluginDiscoveryStatus {
  plugin_id: string;
  display_name: string;
  aex_filename: string | null;
  install_kind: NativePluginInstallKind;
  requires_license_key: boolean;
  install_state: NativePluginInstallState;
  installed: boolean;
  install_path: string | null;
  detected_version: string | null;
  installed_version?: string | null;
  latest_verified_version?: string | null;
  update_available?: boolean;
  rollback_available?: boolean;
  blocked_reason?: string | null;
  install_allowed?: boolean;
  update_allowed?: boolean;
  remove_allowed?: boolean;
  size_bytes: number | null;
  sha256: string | null;
  authenticity_status: BinaryAuthenticityStatus | null;
  publisher_authenticity_verified: boolean;
  receipt?: NativePluginReceipt | null;
  availability: ModelAvailability;
  provenance: ModelProvenance;
  diagnostic_note: string;
}

export interface NativePluginsScanReport {
  schema_version: number;
  target_dir: string;
  directory_exists: boolean;
  target_writable?: boolean;
  entries_examined: number;
  truncated: boolean;
  skipped_reparse_entries: number;
  acquisition_policy?: ProductionAcquisitionPolicyStatus;
  catalog_entries: NativePluginDiscoveryStatus[];
  detected_artifacts: DetectedAexArtifact[];
  unmanaged_aex_artifacts: DetectedAexArtifact[];
  scan_warnings: string[];
}

export interface NativePluginProvisionResult {
  operation_id: string;
  plugin_id: string;
  action: "install" | "update" | string;
  previous_version: string | null;
  installed_version: string;
  rollback_preserved: boolean;
  status: NativePluginDiscoveryStatus;
  message: string;
}

export interface NativePluginRemoveResult {
  plugin_id: string;
  removed: boolean;
  rollback_preserved: boolean;
  status: NativePluginDiscoveryStatus;
  message: string;
}

export interface NativePluginRollbackResult {
  plugin_id: string;
  restored_version: string | null;
  status: NativePluginDiscoveryStatus;
  message: string;
}

export interface NativePluginStagingCleanupResult {
  removed_stage_dirs: number;
  removed_mediacore_temps: number;
  message: string;
}

export interface NativePluginOutcomeRecord {
  operationId: string;
  pluginId: string;
  action: string;
  status: "completed" | "failed" | "cancelled";
  message: string;
}

export type CompanionAppAvailability =
  | "unavailable_unresolved_source"
  | "unsupported_on_current_os"
  | "signed_manifest_pending"
  | "verified_source_ready";

export type CompanionAppInstallState =
  | "not_installed"
  | "installed_verified"
  | "installed_unverified"
  | "installed_invalid_binary"
  | "unsupported_platform";

export interface CompanionAppReceipt {
  schema_version: number;
  format: string;
  app_id: string;
  executable_name: string;
  version: string;
  payload_sha256: string;
  target_file_sha256: string;
  sanitized_source_url: string;
  manifest_format: string;
  manifest_algorithm: string;
  manifest_key_id: string;
  manifest_signature_verified: boolean;
  authenticode_verified: boolean;
  target_install_path: string;
  promoted_at_unix: number;
}

export interface CompanionAppDiscoveryStatus {
  app_id: string;
  display_name: string;
  expected_windows_executable: string | null;
  macos_only: boolean;
  installable_on_current_os: boolean;
  install_state: CompanionAppInstallState;
  installed: boolean;
  install_path: string | null;
  detected_version: string | null;
  installed_version?: string | null;
  latest_verified_version?: string | null;
  update_available?: boolean;
  rollback_available?: boolean;
  blocked_reason?: string | null;
  install_allowed?: boolean;
  update_allowed?: boolean;
  launch_allowed?: boolean;
  remove_allowed?: boolean;
  size_bytes: number | null;
  sha256: string | null;
  authenticity_status: BinaryAuthenticityStatus | null;
  publisher_authenticity_verified: boolean;
  receipt?: CompanionAppReceipt | null;
  availability: CompanionAppAvailability;
  provenance: ModelProvenance;
  diagnostic_note: string;
}

export interface CompanionAppsScanReport {
  schema_version: number;
  scanned_roots: string[];
  managed_apps_root?: string | null;
  entries_examined: number;
  truncated: boolean;
  skipped_reparse_entries: number;
  acquisition_policy?: ProductionAcquisitionPolicyStatus;
  apps: CompanionAppDiscoveryStatus[];
  scan_warnings: string[];
}

export interface CompanionAppProvisionResult {
  operation_id: string;
  app_id: string;
  action: "install" | "update" | string;
  previous_version: string | null;
  installed_version: string;
  rollback_preserved: boolean;
  status: CompanionAppDiscoveryStatus;
  message: string;
}

export interface CompanionAppLaunchResult {
  app_id: string;
  executable_path: string;
  process_id: number;
  verified_version: string;
  message: string;
}

export interface CompanionAppRemoveResult {
  app_id: string;
  removed: boolean;
  rollback_preserved: boolean;
  status: CompanionAppDiscoveryStatus;
  message: string;
}

export interface CompanionAppRollbackResult {
  app_id: string;
  restored_version: string | null;
  status: CompanionAppDiscoveryStatus;
  message: string;
}

export interface CompanionAppStagingCleanupResult {
  removed_stage_dirs: number;
  removed_app_temps: number;
  message: string;
}

export interface CompanionAppOutcomeRecord {
  operationId: string;
  appId: string;
  action: string;
  status: "completed" | "failed" | "cancelled";
  message: string;
}

export type HelperBinaryInstallState =
  | "not_installed"
  | "installed_verified"
  | "installed_unverified"
  | "installed_invalid_binary"
  | "probe_timed_out";

export interface HelperBinaryReceipt {
  schema_version: number;
  format: string;
  helper_id: string;
  executable_name: string;
  version: string;
  payload_sha256: string;
  target_file_sha256: string;
  sanitized_source_url: string;
  manifest_format: string;
  manifest_algorithm: string;
  manifest_key_id: string;
  manifest_signature_verified: boolean;
  authenticode_verified: boolean;
  promoted_at_unix: number;
}

export interface ProductionAcquisitionPolicyStatus {
  availability: "download_unavailable" | "verified_manifest_ready";
  production_downloads_enabled: boolean;
  trusted_manifest_public_key_configured: boolean;
  approved_release_hosts_configured: boolean;
  authenticode_verification_enforced: boolean;
  reason: string;
}

export interface HelperBinaryDiscoveryStatus {
  helper_id: string;
  display_name: string;
  executable_name: string;
  feature_relationship: string;
  install_state: HelperBinaryInstallState;
  installed: boolean;
  install_path: string | null;
  detected_version_output: string | null;
  installed_version?: string | null;
  latest_verified_version?: string | null;
  update_available?: boolean;
  rollback_available?: boolean;
  blocked_reason?: string | null;
  install_allowed?: boolean;
  update_allowed?: boolean;
  remove_allowed?: boolean;
  probe_exit_code: number | null;
  probe_timed_out: boolean;
  size_bytes: number | null;
  sha256: string | null;
  authenticity_status: BinaryAuthenticityStatus | null;
  publisher_authenticity_verified: boolean;
  receipt?: HelperBinaryReceipt | null;
  availability: ModelAvailability;
  provenance: ModelProvenance;
  diagnostic_note: string;
}

export interface HelperBinariesScanReport {
  schema_version: number;
  tools_root: string;
  root_exists: boolean;
  probe_timeout_ms: number;
  acquisition_policy?: ProductionAcquisitionPolicyStatus;
  helpers: HelperBinaryDiscoveryStatus[];
  scan_warnings: string[];
}

export interface HelperProvisionResult {
  operation_id: string;
  helper_id: string;
  action: "install" | "update" | string;
  previous_version: string | null;
  installed_version: string;
  rollback_preserved: boolean;
  status: HelperBinaryDiscoveryStatus;
  message: string;
}

export interface HelperRemoveResult {
  helper_id: string;
  removed: boolean;
  rollback_cleared: boolean;
  status: HelperBinaryDiscoveryStatus;
  message: string;
}

export interface HelperRollbackResult {
  helper_id: string;
  restored_version: string;
  status: HelperBinaryDiscoveryStatus;
  message: string;
}

export interface HelperOutcomeRecord {
  operationId: string;
  helperId: string;
  status: "completed" | "blocked" | "cancelled" | "failed";
  message: string;
}

export type SttEngineDiscoveryState =
  | "provisioning_not_implemented"
  | "gated_access_unavailable"
  | "existing_cache_detected_unverified";

export interface SttEngineDiscoveryStatus {
  engine_id: string;
  display_name: string;
  provider: string;
  gated: boolean;
  terms_url: string | null;
  huggingface_repos: string[];
  discovery_state: SttEngineDiscoveryState;
  ready_for_inference: boolean;
  provisioning_enabled: boolean;
  huggingface_auth_supported: boolean;
  expected_cache_dir: string;
  cache_dir_exists: boolean;
  detected_cache_file_count: number;
  provenance: ModelProvenance;
  availability: ModelAvailability;
  diagnostic_note: string;
}

export interface SttDiscoveryReport {
  schema_version: number;
  stt_models_dir: string;
  stt_models_dir_exists: boolean;
  python_envs_root: string;
  valid_managed_env_count: number;
  truncated: boolean;
  skipped_reparse_entries: number;
  engines: SttEngineDiscoveryStatus[];
  scan_warnings: string[];
}

// =========================================================================
// Phase 4B Milestone 6 - Step 4C: STT Provisioning & Multi-Dimensional Readiness
// =========================================================================

export type SttEngineTier = "top" | "india";
export type SttEngineStack = "qwen" | "moonshine" | "hf";
export type SttTorchPolicy = "cpu_only_baseline";

export type SttEnvironmentIntegrityState =
  | "missing"
  | "valid"
  | "incomplete"
  | "damaged"
  | "untrusted";

export type SttDependencyVerificationState =
  | "verified_ready"
  | "dependency_unverified";

export type SttPackageInstallState =
  | "not_installed"
  | "verified"
  | "incomplete"
  | "failed";

export type SttModelDownloadState =
  | "not_downloaded"
  | "metadata_pending"
  | "interrupted"
  | "downloaded"
  | "failed";

export type SttModelIntegrityState =
  | "missing"
  | "verified"
  | "invalid"
  | "corrupt";

export type SttGatedAccessState = "not_required" | "unavailable_gated";

export type SttActionOutcomeKind =
  | "completed"
  | "blocked_dependency_unverified"
  | "blocked_gated_access"
  | "blocked_metadata_pending"
  | "cancelled"
  | "timed_out"
  | "failed";

export interface SttInstalledDependencyRecord {
  pip_name: string;
  version: string;
}

export interface SttVerifiedArtifactRecord {
  relative_path: string;
  size_bytes: number;
  sha256: string;
}

export interface SttProvisioningReceipt {
  schema_version: number;
  format: string;
  engine_id: string;
  environment_id: string;
  package_spec_version: number;
  installed_dependencies: SttInstalledDependencyRecord[];
  torch_policy: string;
  model_repository: string | null;
  model_revision: string | null;
  artifacts: SttVerifiedArtifactRecord[];
  total_size_bytes: number;
  verification_status:
    | "verified"
    | "metadata_pending"
    | "dependency_unverified"
    | "integrity_failed";
  created_at_unix: number;
  verified_at_unix: number | null;
  integrity_sha256: string;
}

export interface SttEngineProvisioningStatus {
  engine_id: string;
  environment_id: string;
  display_name: string;
  provider: string;
  tier: SttEngineTier;
  stack: SttEngineStack;
  gated: boolean;
  terms_url: string | null;
  huggingface_repos: string[];
  torch_policy: SttTorchPolicy;
  verified_pinned_packages: SttInstalledDependencyRecord[];
  unresolved_packages: string[];
  environment_integrity: SttEnvironmentIntegrityState;
  environment_path: string | null;
  dependency_verification: SttDependencyVerificationState;
  package_installation: SttPackageInstallState;
  model_download: SttModelDownloadState;
  model_integrity: SttModelIntegrityState;
  gated_access: SttGatedAccessState;
  engine_ready: boolean;
  package_install_allowed: boolean;
  prefetch_allowed: boolean;
  repair_allowed: boolean;
  remove_allowed: boolean;
  model_dir: string;
  model_dir_exists: boolean;
  receipt: SttProvisioningReceipt | null;
  issues: string[];
  recovery_hint: string | null;
}

export interface SttProvisioningInventoryReport {
  schema_version: number;
  managed_stt_root: string;
  managed_stt_root_exists: boolean;
  python_envs_root: string;
  active_python_path: string | null;
  active_python_ready: boolean;
  engines: SttEngineProvisioningStatus[];
  warnings: string[];
}

export interface SttProvisionActionResult {
  operation_id: string;
  engine_id: string;
  executed: boolean;
  outcome: SttActionOutcomeKind;
  message: string;
  status: SttEngineProvisioningStatus;
}

export interface SttPrefetchActionResult {
  operation_id: string;
  engine_id: string;
  executed: boolean;
  outcome: SttActionOutcomeKind;
  message: string;
  prefetch: {
    engine_id: string;
    environment_id: string;
    promoted_model_dir: string;
    total_size_bytes: number;
    redirects_followed: number;
    runner_verified: boolean;
    receipt: SttProvisioningReceipt;
  } | null;
  status: SttEngineProvisioningStatus;
}

export interface SttRemoveEngineResult {
  engine_id: string;
  environment_id: string;
  env_removed: boolean;
  models_removed: boolean;
  message: string;
  status: SttEngineProvisioningStatus;
}

export interface SttOperationStatusView {
  operation_id: string;
  engine_id: string;
  operation_kind: string;
  found: boolean;
  active: boolean;
  cancelled: boolean;
  stage: string | null;
  pct: number | null;
  got_bytes: number | null;
  total_bytes: number | null;
  done: boolean;
  error: string | null;
}

export type SubtitleFormat = "srt" | "vtt";
export type TranscriptionLanguage = "ta" | "ta-en" | "en";

export interface VideoInputInspection {
  path: string;
  filename: string;
  extension: string;
  format_label: string;
  size_bytes: number;
  valid: boolean;
  notes: string[];
}

export interface ExtractedAudioInfo {
  path: string;
  filename: string;
  container: string;
  audio_format_code: number;
  channels: number;
  sample_rate_hz: number;
  byte_rate: number;
  bits_per_sample: number;
  data_bytes: number;
  size_bytes: number;
  duration_seconds: number;
  sha256: string;
}

export interface ManagedFfmpegStatus {
  available: boolean;
  install_state: HelperBinaryInstallState;
  executable_path: string | null;
  detected_version: string | null;
  publisher_authenticity_verified: boolean;
  tools_root: string;
  note: string;
}

export interface MediaSttReadinessReport {
  any_usable_stt_runtime: boolean;
  ready_engine_ids: string[];
  ready_whisper_model_ids: string[];
  python_captions_verified: boolean;
  active_python_path: string | null;
  hma_legal_blocked_note: string;
  blocker_summary: string;
}

export interface MediaSubtitleReadinessSnapshot {
  default_output_dir: string;
  supported_video_extensions: string[];
  supported_subtitle_formats: SubtitleFormat[];
  ffmpeg: ManagedFfmpegStatus;
  stt: MediaSttReadinessReport;
}

export interface AudioExtractionResult {
  video: VideoInputInspection;
  audio: ExtractedAudioInfo;
  ffmpeg_path: string;
  ffmpeg_authenticity_note: string;
  collision_resolved: boolean;
  message: string;
}

export interface SubtitleSegment {
  index: number;
  start_ms: number;
  end_ms: number;
  text: string;
}

export interface SubtitleTranscriptionResult {
  engine_id: string;
  language: string;
  audio_path: string;
  segments: SubtitleSegment[];
  warnings: string[];
  message: string;
}

export interface ExportedSubtitlesResult {
  output_path: string;
  format: SubtitleFormat;
  segment_count: number;
  bytes_written: number;
  sha256: string;
  collision_resolved: boolean;
  message: string;
}
