pub mod ai;
pub mod ai_memory;
pub mod appmenu;
pub mod api;
pub mod auth;
pub mod backup;
pub mod commands;
pub mod diaglog;
pub mod drivers;
pub mod error;
pub mod files;
pub mod gcal;
pub mod git;
pub mod google;
pub mod helpdesk;
pub mod mailclean;
pub mod http;
pub mod jobs;
pub mod localenv;
pub mod lockwatch;
pub mod manager;
pub mod mcp;
pub mod claude_sessions;
pub mod projects;
pub mod claudeusage;
pub mod menubar;
pub mod menubar_panel;
pub mod netprobe;
pub mod netquality;
pub mod netblock;
pub mod netwatch;
pub mod news;
pub mod nodered;
pub mod nodered_help;
pub mod nodered_copy;
pub mod nodered_test;
pub mod notes;
pub mod migrate;
pub mod model;
pub mod monitor;
pub mod notify;
pub mod oauth;
pub mod passwords;
pub mod procedures;
pub mod recipe_js;
pub mod redact;
pub mod relaunch;
pub mod secrets;
pub mod npm;
pub mod sinlog;
pub mod ssh;
pub mod store;
pub mod sysmon;
pub mod team;
pub mod serial;
pub mod term;
pub mod tunnels;
pub mod vault;
pub mod versions;
pub mod texts_owner;
pub mod webpages;
pub mod windows;
pub mod worklog;

use tauri::Manager;

use crate::manager::AppState;
use crate::ssh::{HostKeyPolicy, SshPool};
use crate::store::Store;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    diaglog::init();
    tauri::Builder::default()
        // No link script in every webview: it swallowed the web pages' clicks (src/lib/links.ts).
        .plugin(tauri_plugin_opener::Builder::new().open_js_links_on_click(false).build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_drag::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .setup(|app| {
            #[cfg(target_os = "macos")]
            {
                app.set_menu(appmenu::build(app.handle())?)?;
                appmenu::register_special(app.handle());
            }
            let data_dir = app.path().app_data_dir()?;
            // The other windows open at the last exit (reopened when the main one asks).
            windows::init(&data_dir);
            // Secrets: one encrypted file, its key the only keychain item (vault.rs).
            vault::init(&data_dir);
            // A restored backup: its database takes the place of this one before it is opened (backup.rs).
            tauri::async_runtime::block_on(backup::apply_pending(&data_dir));
            let db_path = data_dir.join("connector.db");
            let store = tauri::async_runtime::block_on(Store::open(&db_path))?;
            tauri::async_runtime::block_on(diaglog::start(app.handle(), &store));
            // Right after «Installa e riavvia»: this instance goes into the restart's trace (relaunch.rs).
            relaunch::note_started(app.handle());
            if let Err(e) = tauri::async_runtime::block_on(migrate::run(&store, &db_path)) {
                // Nothing was committed: the old connections stay as they are and it runs again at the next start.
                log::error!("migrazione ai server non riuscita: {e:#}");
            }
            if let Err(e) = localenv::install_bin(&data_dir) {
                log::warn!("comando cedit locale non installato: {e:#}");
            }
            procedures::repo::init(&data_dir);
            if let Err(e) = tauri::async_runtime::block_on(procedures::repo::keep_old_default(&store)) {
                log::warn!("repository delle procedure: indirizzo non recuperato: {e:#}");
            }
            if let Err(e) = sinlog::runner::install_shims(&data_dir) {
                log::warn!("timeout per i comandi locali non installato: {e:#}");
            }
            // The login shell's PATH (Homebrew…) for the local terminal, read in the background.
            tauri::async_runtime::spawn(async {
                localenv::login_path().await;
            });
            tauri::async_runtime::block_on(lockwatch::init(&store));
            lockwatch::watch(app.handle().clone());
            webpages::watch_clicks(app.handle().clone());
            passwords::init(app.handle().clone());
            let ssh = SshPool::new(None, HostKeyPolicy::Ask);
            app.manage(AppState::new(store, ssh.clone()));
            // SSH sessions unused for 10 minutes are closed (reopened at the next use).
            let pool = ssh.clone();
            tauri::async_runtime::spawn(async move {
                let mut tick = tokio::time::interval(std::time::Duration::from_secs(60));
                loop {
                    tick.tick().await;
                    let n = pool.evict_idle(std::time::Duration::from_secs(600));
                    if n > 0 {
                        log::info!("chiuse {n} sessioni SSH inattive");
                    }
                }
            });
            app.state::<AppState>().tunnels.set_app(app.handle().clone());
            // SSH network errors say what NetBird knows (this Mac's client, the server's peer).
            let handle = app.handle().clone();
            ssh.set_diagnose(std::sync::Arc::new(move |host: String| {
                let handle = handle.clone();
                Box::pin(async move {
                    let state = handle.state::<AppState>();
                    state.monitor.netbird_diagnose(&state.store, &host).await
                })
            }));
            // «Accesso da Claude Code», when switched on.
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let st = handle.state::<AppState>().agents.external_apply(handle.clone()).await;
                if let Some(e) = st.error {
                    log::warn!("accesso da Claude Code non avviato: {e}");
                }
                // A new Skipper updates its plugin in Claude Code.
                if let Ok(dir) = handle.path().app_data_dir()
                    && let Err(e) = mcp::external::plugin_refresh(&handle.state::<AppState>().store, &dir).await
                {
                    log::warn!("plugin di Claude Code non aggiornato: {e:#}");
                }
            });
            if let Err(e) = monitor::start(app.handle()) {
                log::warn!("monitoraggio non avviato: {e:#}");
            }
            menubar::start(app.handle());
            mcp::board_alerts::start(app.handle());
            netquality::start(app.handle());
            claudeusage::start(app.handle());
            notes::start(app.handle());
            versions::start(app.handle());
            worklog::reminder::start(app.handle());
            news::watch::start(app.handle());
            netwatch::start(app.handle());
            gcal::start(app.handle().clone());
            helpdesk::start(app.handle().clone());
            Ok(())
        })
        .on_menu_event(|app, ev| appmenu::on_event(app, ev.id().as_ref()))
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::Destroyed = event {
                log::debug!("finestra {}: distrutta", window.label());
                windows::destroyed(window.app_handle(), window.label());
            }
            if let tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_) = event {
                windows::placed(window);
            }
            // Closed by hand: it does not come back at the next start (quitting keeps the list).
            if let tauri::WindowEvent::CloseRequested { .. } = event {
                log::debug!("finestra {}: chiusura chiesta", window.label());
                windows::user_closed(window.label());
            }
            // A widget's panel closes like a menu, at a click elsewhere.
            if let tauri::WindowEvent::Focused(false) = event
                && window.label() == menubar_panel::LABEL
            {
                menubar_panel::focus_lost(window.app_handle());
            }
            // Closing the main window hides it: background checks go on from the menu bar (⌘Q quits).
            // With other windows open it is hidden too (its web pages and the session stay alive).
            // Another window with web pages: they go back to the main one before it closes.
            if let tauri::WindowEvent::CloseRequested { api, .. } = event
                && windows::close_secondary(window.app_handle(), window)
            {
                api.prevent_close();
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event
                && window.label() == "main"
            {
                if windows::close_requested(window.app_handle(), window) {
                    api.prevent_close();
                } else if window.state::<AppState>().monitor.keep_in_tray() {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_connections,
            windows::window_new,
            appmenu::paste_plain_native,
            appmenu::select_all_native,
            texts_owner::texts_owner,
            texts_owner::texts_claim,
            texts_owner::texts_released,
            windows::window_ids,
            windows::window_restore,
            commands::list_servers,
            commands::server_id_map,
            commands::save_server,
            commands::delete_server,
            commands::test_server,
            commands::save_connection,
            commands::delete_connection,
            commands::test_connection,
            commands::open_connection,
            commands::close_connection,
            commands::list_open,
            commands::server_tunnels_save,
            projects::projects_list,
            projects::projects_save,
            projects::projects_delete,
            projects::projects_status,
            projects::projects_repos,
            projects::projects_claude_stop,
            projects::projects_files,
            projects::projects_brief,
            projects::projects_active_pane,
            projects::local_foreground,
            projects::projects_symbols,
            projects::projects_append_claude_md,
            tunnels::tunnel_list,
            nodered::nodered_info,
            nodered::nodered_copies,
            nodered::nodered_restore,
            nodered::nodered_copy_diff,
            nodered::nodered_detect_service,
            nodered::nodered_modules,
            nodered::nodered_install,
            nodered_test::nodered_tests,
            nodered_test::nodered_test_run,
            nodered_test::nodered_test_delete,
            nodered_test::nodered_test_import,
            nodered_copy::nodered_copy_options,
            nodered_copy::nodered_copy_flow,
            tunnels::tunnel_start,
            tunnels::tunnel_stop,
            tunnels::tunnel_stop_all,
            tunnels::tunnel_free_port,
            files::macos::local_open_with_apps,
            files::macos::local_open,
            files::macos::local_reveal,
            files::macos::local_quicklook,
            files::macos::local_duplicate,
            files::macos::local_compress,
            commands::fs_open,
            commands::fs_close,
            commands::fs_list,
            commands::fs_mkdir,
            commands::fs_rename,
            commands::fs_delete,
            commands::fs_copy,
            commands::fs_dir_size,
            commands::fs_compress,
            commands::fs_extract,
            commands::fs_chmod,
            commands::fs_read_text,
            commands::fs_write_text,
            commands::fs_upload_start,
            commands::fs_download_start,
            diaglog::diag_log_get,
            diaglog::diag_log_set,
            diaglog::diag_log_export,
            diaglog::diag_log_clear,
            diaglog::diag_log_write,
            commands::fs_drag_dir,
            commands::fs_read_bytes,
            commands::fs_php_lint,
            commands::fs_stat,
            commands::fs_history_list,
            commands::fs_history_read,
            commands::fs_history_clear,
            commands::term_open,
            commands::term_write,
            commands::term_resize,
            commands::term_close,
            commands::term_record,
            commands::term_cwd,
            serial::serial_ports,
            serial::serial_open,
            serial::serial_write,
            serial::serial_signal,
            serial::serial_reconfigure,
            serial::serial_log,
            serial::serial_history,
            serial::serial_close,
            serial::serial_profiles,
            serial::serial_profiles_save,
            commands::git_status,
            commands::git_text,
            commands::git_log,
            commands::git_commit_files,
            commands::git_commit_body,
            commands::git_refs,
            commands::git_stashes,
            commands::git_blame,
            commands::git_preview,
            commands::git_run,
            commands::tmux_sessions,
            commands::tmux_kill,
            commands::tmux_new,
            commands::tmux_windows,
            commands::tmux_action,
            notes::notes_list,
            news::news_overview,
            news::news_settings_get,
            news::news_settings_set,
            news::news_ai_prefs,
            news::news_seen,
            news::news_digest_context,
            news::news_rank,
            news::news_article_clean,
            news::news_catalog,
            news::news_category_add_catalog,
            news::news_category_save,
            news::news_category_delete,
            news::news_categories_reorder,
            news::news_feed_test,
            news::news_refresh,
            news::news_items,
            news::news_sources,
            news::news_mark,
            news::news_digests,
            news::news_digest_save,
            news::news_digest_delete,
            news::news_article,
            news::news_export,
            news::news_import,
            notes::notes_save,
            notes::notes_delete,
            notes::notes_restore_version,
            versions::versions_list,
            versions::versions_read,
            versions::versions_trash,
            versions::versions_keep,
            versions::versions_delete,
            commands::texts_list,
            commands::texts_save,
            commands::texts_delete,
            commands::texts_opened,
            commands::quick_list,
            commands::quick_upsert,
            commands::quick_delete,
            commands::trust_host_key,
            commands::has_secrets,
            commands::list_schemas,
            commands::list_databases,
            commands::switch_database,
            commands::list_objects,
            commands::describe_table,
            commands::object_ddl,
            commands::browse_table,
            commands::count_rows,
            commands::run_query,
            commands::cancel_query,
            commands::close_session,
            commands::set_autocommit,
            commands::end_transaction,
            commands::preview_edits,
            commands::apply_edits,
            commands::list_users,
            commands::user_grants,
            commands::user_caps,
            commands::user_privileges,
            commands::preview_user_ops,
            commands::apply_user_ops,
            commands::list_processes,
            commands::redis_databases,
            commands::redis_info,
            commands::redis_scan,
            commands::redis_get,
            commands::redis_exec,
            commands::redis_console,
            commands::redis_monitor_start,
            commands::redis_monitor_stop,
            commands::dump_start,
            commands::restore_start,
            commands::export_start,
            commands::copy_start,
            commands::quick_copy_start,
            commands::data_diff,
            commands::table_info,
            commands::table_daily_counts,
            commands::job_cancel,
            commands::server_overview,
            commands::logs_start,
            commands::queue_summary,
            commands::failed_jobs,
            commands::failed_retry,
            commands::failed_forget,
            commands::multi_query,
            commands::replica_status,
            commands::schema_diff,
            commands::dashboard_check,
            commands::multi_exec,
            commands::desktop_address,
            commands::desktop_ws_url,
            commands::desktop_open_rdp,
            commands::desktop_vnc_password,
            commands::desktop_rdp_session,
            commands::desktop_rdp_stats,
            commands::desktop_cursor,
            commands::desktop_drop_list,
            commands::desktop_read_file,
            commands::desktop_save_file,
            commands::desktop_clipboard_stamp,
            commands::desktop_clipboard_files,
            commands::desktop_copy_password,
            commands::ping_connection,
            commands::prod_log_list,
            commands::prod_log_clear,
            commands::monitor_status,
            commands::monitor_set_settings,
            commands::monitor_run_now,
            commands::claude_sessions_list,
            commands::menubar_settings,
            commands::menubar_set_settings,
            commands::menubar_panel_state,
            commands::menubar_panel_resize,
            commands::menubar_panel_close,
            commands::menubar_panel_goto,
            commands::menubar_panel_preview,
            commands::menubar_netquality,
            commands::menubar_claude_refresh,
            commands::netwatch_snapshot,
            commands::netblock_state,
            commands::netblock_save,
            commands::netblock_preview,
            commands::netblock_apply,
            commands::netblock_disable,
            commands::netblock_remove,
            commands::netblock_verify,
            commands::netwatch_history,
            commands::netwatch_settings,
            commands::netwatch_set_settings,
            commands::health_levels,
            commands::host_live_start,
            commands::procs_start,
            commands::local_service_action,
            commands::host_system,
            commands::services_diagnosis,
            commands::server_timeline,
            commands::agent_fleet_launch,
            commands::agent_fleet_list,
            webpages::web_show,
            webpages::web_hide,
            webpages::web_owners,
            webpages::web_set_theme,
            webpages::web_close,
            webpages::web_action,
            webpages::web_url,
            webpages::web_page_list,
            webpages::web_page_save,
            webpages::web_page_delete,
            webpages::web_page_icon,
            webpages::web_preload,
            google::google_status,
            google::google_set_client,
            google::google_connect,
            google::google_disconnect,
            google::gmail_threads,
            google::gmail_thread,
            helpdesk::helpdesk_settings,
            helpdesk::helpdesk_save_settings,
            helpdesk::helpdesk_list,
            helpdesk::helpdesk_history,
            helpdesk::helpdesk_check,
            helpdesk::helpdesk_update,
            mailclean::mail_clean,
            mailclean::mail_clean_settings,
            mailclean::mail_clean_save_settings,
            google::google_calendars,
            gcal::calendar_settings,
            gcal::calendar_set_settings,
            gcal::calendar_today,
            passwords::pw_list,
            passwords::pw_save,
            passwords::pw_delete,
            passwords::pw_reveal,
            passwords::pw_copy,
            passwords::pw_import_csv,
            backup::backup_export,
            backup::backup_inspect,
            backup::backup_restore,
            backup::backup_relaunch,
            relaunch::app_relaunch,
            backup::backup_take_ui,
            passwords::pw_state,
            passwords::pw_lock,
            passwords::pw_unlock,
            passwords::pw_settings_get,
            passwords::pw_settings_set,
            passwords::pw_save_pending,
            passwords::pw_dismiss_pending,
            passwords::web_logins,
            passwords::web_fill,
            procedures::procedure_settings_get,
            procedures::procedure_settings_save,
            procedures::procedure_repo_status,
            procedures::procedure_repo_sync,
            procedures::procedure_list,
            procedures::procedure_get,
            procedures::procedure_validate,
            procedures::procedure_write,
            procedures::procedure_delete,
            procedures::procedure_publish_draft,
            procedures::procedure_prepare,
            procedures::procedure_preview,
            procedures::procedure_run_start,
            procedures::procedure_run_resume,
            procedures::procedure_answer,
            procedures::procedure_runs,
            procedures::procedure_migrate_runbooks,
            procedures::procedure_draft_from_command,
            procedures::procedure_dry_run,
            procedures::procedure_move,
            procedures::procedure_agent_launch,
            procedures::procedure_batches,
            procedures::procedure_batch_decide,
            procedures::procedure_batch_messages,
            procedures::procedure_batch_message_done,
            commands::prod_snapshots,
            commands::snapshot_restore_preview,
            commands::snapshot_restore,
            commands::logs_errors,
            commands::logs_find,
            commands::logs_web_stats,
            commands::monitor_set_token,
            commands::ntfy_test,
            commands::gchat_webhooks,
            commands::gchat_set_webhook,
            commands::gchat_test,
            commands::netbird_peers,
            commands::netbird_peer,
            commands::netbird_local,
            commands::health_history,
            commands::notify_if_background,
            commands::schema_columns,
            commands::history_list,
            commands::history_clear,
            commands::saved_list,
            commands::saved_upsert,
            commands::saved_delete,
            commands::profile_list,
            commands::profile_upsert,
            commands::profile_delete,
            commands::preview_alter,
            commands::apply_alter,
            commands::import_preview,
            commands::import_start,
            commands::search_start,
            commands::search_structure,
            commands::redis_bulk_preview,
            commands::redis_bulk_start,
            commands::redis_analyze_start,
            commands::redis_export_start,
            commands::redis_import_start,
            commands::redis_copy_start,
            commands::redis_search_in_key,
            commands::redis_laravel_queues,
            commands::redis_queue_jobs,
            commands::redis_queue_job_delete,
            commands::redis_pubsub_start,
            commands::influx_buckets,
            commands::influx_schema,
            commands::influx_query,
            commands::agent_detect,
            commands::agent_launch,
            commands::agent_launch_local,
            commands::brave_status,
            commands::brave_list,
            commands::brave_enable,
            commands::brave_disable,
            commands::brave_extend,
            commands::brave_report,
            commands::brave_settings_get,
            commands::brave_settings_set,
            commands::agent_stop,
            commands::agent_list,
            commands::agent_pending,
            commands::agent_decide,
            commands::agent_changes,
            commands::agent_revert,
            commands::investigation_mask,
            commands::investigation_default_guide,
            commands::investigation_save,
            commands::investigation_list,
            commands::investigation_get,
            commands::investigation_reply,
            commands::investigation_images,
            commands::investigation_delete,
            commands::investigation_launch,
            commands::investigation_launch_local,
            commands::agent_detect_local,
            commands::ai_ask,
            commands::git_ai_context,
            commands::ai_secret_file,
            commands::chat_start,
            commands::chat_send,
            commands::chat_stop,
            commands::chat_end,
            commands::chat_revoke,
            commands::mcp_external_status,
            commands::mcp_external_set,
            commands::mcp_external_regenerate,
            commands::mcp_external_register,
            commands::ui_answer,
            commands::mcp_servers_list,
            commands::mcp_server_save,
            commands::mcp_server_enable,
            commands::mcp_server_delete,
            commands::mcp_server_config,
            commands::mcp_import_scan,
            commands::mcp_import_apply,
            commands::mcp_tools,
            commands::mcp_call,
            commands::mcp_saved_list,
            commands::mcp_saved_save,
            commands::mcp_saved_delete,
            commands::mcp_saved_reorder,
            commands::recipe_skipper_call,
            mcp::boards::boards_list,
            mcp::boards::board_create,
            mcp::boards::board_rename,
            mcp::boards::board_delete,
            mcp::boards::board_reorder,
            mcp::boards::board_duplicate,
            mcp::boards::board_export,
            mcp::boards::board_set_vars,
            mcp::boards::board_import,
            mcp::boards::board_api_call,
            mcp::box_versions::box_versions,
            mcp::box_versions::box_restore,
            mcp::box_versions::board_removed,
            mcp::box_versions::box_restore_removed,
            mcp::board_alerts::board_alerts_state,
            mcp::board_alerts::board_alert_check,
            commands::mcp_calls_list,
            commands::mcp_calls_clear,
            commands::mcp_server_perms,
            commands::mcp_server_perm,
            commands::ai_memory_get,
            commands::ai_memory_set,
            commands::worklog_settings_get,
            commands::worklog_settings_set,
            commands::worklog_reminder_snooze,
            commands::investigation_read_local,
            commands::mqtt_stream,
            commands::mqtt_status,
            commands::mqtt_subscribe,
            commands::mqtt_unsubscribe,
            commands::mqtt_publish,
            commands::mqtt_items,
            commands::mqtt_item_save,
            commands::mqtt_item_delete,
            commands::save_local_text,
            api::api_items,
            api::api_items_save,
            api::api_items_delete,
            api::api_env_secrets,
            api::strict::api_env_secret_bind,
            oauth::api_oauth_connect,
            oauth::api_oauth_status,
            oauth::api_oauth_disconnect,
            api::api_send,
            api::api_cancel,
            api::api_resolve,
            api::api_history,
            api::api_save_body,
            api::api_history_clear,
            api::api_laravel_routes,
            commands::laravel_env_resources,
            commands::laravel_migrations,
            commands::laravel_artisan_list,
            commands::laravel_artisan_action,
            commands::laravel_app_state,
            commands::service_action,
            commands::disk_scan,
            commands::disk_candidates,
            commands::local_disks,
            commands::sudo_saved,
            commands::app_lock_state,
            commands::app_unlock,
            commands::app_lock_set,
            commands::sudo_forget,
            commands::docker_probe,
            commands::docker_detected,
            commands::docker_overview,
            commands::docker_inspect,
            commands::docker_action,
            commands::docker_stats_start,
            commands::docker_resources,
            commands::docker_volume_sizes,
            commands::docker_remove,
            commands::docker_prune,
            commands::service_unit_file,
            commands::service_unit_save,
            commands::systemd_reload,
            commands::redis_pubsub_channels,
            team::team_status,
            team::team_save_settings,
            team::team_init,
            team::team_join,
            team::team_sync,
            team::team_leave,
            team::update::old_app_present,
            recipe_js::recipe_transform,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|_app, _event| {
            if let tauri::RunEvent::ExitRequested { .. } | tauri::RunEvent::Exit = _event {
                windows::quitting();
            }
            // Quitting: passwordless sudo switched on from here is revoked (the server's timer stays as a fallback).
            if let tauri::RunEvent::Exit = _event {
                let app = _app.clone();
                tauri::async_runtime::block_on(async move {
                    let state = tauri::Manager::state::<manager::AppState>(&app);
                    let _ = tokio::time::timeout(std::time::Duration::from_secs(8), state.agents.brave_revoke_all(&app, "Skipper chiuso")).await;
                });
            }
            // Click on the Dock icon with the window hidden: show it again.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = _event {
                monitor::show_main(_app);
            }
            // «Apri con Skipper» from the Finder: the files go to Testi (queued until the page takes them).
            #[cfg(any(target_os = "macos", target_os = "ios"))]
            if let tauri::RunEvent::Opened { urls } = &_event {
                let paths: Vec<String> = urls.iter().filter_map(|u| u.to_file_path().ok()).map(|p| p.to_string_lossy().into_owned()).collect();
                if !paths.is_empty() {
                    commands::OPENED_FILES.lock().unwrap().extend(paths);
                    // To the window that has Testi (the main one if none has them yet).
                    match texts_owner::texts_owner().and_then(|l| _app.get_window(&l)).filter(|w| w.label() != windows::MAIN) {
                        Some(w) => {
                            let _ = w.unminimize();
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                        None => monitor::show_main(_app),
                    }
                    use tauri::Emitter;
                    let _ = _app.emit("texts:opened", ());
                }
            }
        });
}
