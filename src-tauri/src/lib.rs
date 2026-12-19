pub mod addons;
pub mod api_client;
pub mod catalog;
pub mod cep_deploy;
pub mod commands;
pub mod companion_apps;
pub mod crypto_p256;
pub mod device;
pub mod diagnostics;
pub mod helper_binaries;
pub mod licensing;
pub mod media_subtitles;
pub mod model_manager;
pub mod models;
pub mod native_plugins;
pub mod panels;
pub mod permissions;
pub mod python_environment;
pub mod python_manager;
pub mod python_packages;
pub mod remote_acquisition;
pub mod storage;
pub mod stt_provisioning;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(commands::RuntimeApiSession::default())
        .manage(commands::PythonOperationRegistry::default())
        .invoke_handler(tauri::generate_handler![
            commands::get_runtime_env,
            commands::load_settings,
            commands::save_settings,
            commands::reset_settings,
            commands::update_cep_debug,
            commands::set_stt_models_dir,
            commands::set_active_python,
            commands::confirm_tool_permission,
            commands::set_catalog_server_config,
            commands::get_device_identity,
            commands::get_catalog_snapshot,
            commands::upsert_catalog_product,
            commands::remove_catalog_product,
            commands::sync_remote_catalog,
            commands::get_license_states,
            commands::activate_product_license,
            commands::refresh_product_lease,
            commands::deactivate_product_license,
            commands::deploy_cep_product,
            commands::rollback_cep_product,
            commands::uninstall_cep_panel,
            commands::scan_panels,
            commands::scan_addons_inventory,
            commands::validate_package_zip,
            commands::install_package_zip,
            commands::remove_package,
            commands::create_sample_package_zip,
            commands::ensure_cache_folder,
            commands::open_existing_folder,
            commands::pick_zip_file,
            commands::run_system_diagnostics,
            commands::enable_csxs_debug_from_fix,
            commands::quarantine_duplicate_cep,
            commands::restore_quarantined_cep,
            commands::apply_cep_remediation_plan,
            commands::inspect_permissions,
            commands::apply_csxs_debug_registry,
            commands::open_windows_privacy,
            commands::open_python_download,
            commands::request_shared_folder_permission,
            commands::validate_directory_path,
            commands::pick_directory,
            commands::list_config_backups,
            commands::export_config_backup,
            commands::restore_config_backup,
            commands::pick_backup_json_file,
            commands::get_environment_info,
            commands::export_diagnostic_report,
            commands::export_report_to_desktop,
            commands::discover_python_interpreters,
            commands::select_python_interpreter,
            commands::clear_selected_python_interpreter,
            commands::get_python_interpreter_details,
            commands::list_managed_python_environments,
            commands::inspect_managed_python_environment,
            commands::create_managed_python_environment,
            commands::repair_managed_python_environment,
            commands::remove_managed_python_environment,
            commands::get_python_packages_status,
            commands::verify_python_environment_packages,
            commands::install_python_feature_module,
            commands::install_python_feature_group,
            commands::uninstall_python_feature_module,
            commands::cancel_python_package_operation,
            commands::list_model_catalog,
            commands::get_managed_models_dir_info,
            commands::scan_managed_models,
            commands::inspect_managed_model,
            commands::download_managed_model,
            commands::get_model_operation_status,
            commands::list_active_model_operations,
            commands::cancel_model_operation,
            commands::delete_managed_model,
            commands::inspect_model_interrupted_staging,
            commands::cleanup_interrupted_model_staging,
            commands::scan_native_plugins,
            commands::scan_companion_apps,
            commands::scan_helper_binaries,
            commands::scan_stt_engines,
            commands::inspect_stt_provisioning_inventory,
            commands::inspect_stt_engine_status,
            commands::provision_stt_engine,
            commands::prefetch_stt_engine_weights,
            commands::repair_stt_engine_environment,
            commands::remove_stt_engine_environment,
            commands::cancel_stt_operation,
            commands::get_stt_operation_status,
            commands::pick_video_file,
            commands::inspect_video_input_file,
            commands::inspect_extracted_audio_file,
            commands::inspect_media_subtitle_readiness,
            commands::extract_audio_from_video_command,
            commands::transcribe_audio_to_subtitles,
            commands::validate_and_export_subtitles,
            commands::cancel_media_operation,
            commands::pick_local_helper_package,
            commands::install_or_update_helper_binary,
            commands::import_local_helper_package,
            commands::remove_helper_binary_command,
            commands::rollback_helper_binary_command,
            commands::cancel_helper_operation,
            commands::install_or_update_native_plugin,
            commands::remove_native_plugin_command,
            commands::rollback_native_plugin_command,
            commands::cleanup_native_plugin_staging_command,
            commands::cancel_native_plugin_operation,
            commands::install_or_update_companion_app,
            commands::launch_companion_app_command,
            commands::remove_companion_app_command,
            commands::rollback_companion_app_command,
            commands::cleanup_companion_app_staging_command,
            commands::cancel_companion_app_operation,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Flex Product Manager");
}
