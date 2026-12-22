mod commands;

use tauri::Manager;

use commands::{
    autopilot, care, ecc, evals, files, flow, forge, git, git_sync, history, ideas, learn, link,
    mcp, models, parallel, project, projects, review, roadmap, security_watch, sessions, setup,
    skills,
};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let processes = link::SessionMap::default();
    tauri::Builder::default()
        // Muss als Erstes kommen: Ein zweiter Start holt das laufende Fenster
        // nach vorn, auch wenn der Infobereich kein Symbol zeigen kann.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            autopilot::show_main(app);
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--hidden"]),
        ))
        .manage(autopilot::Autopilot::default())
        .manage(security_watch::SecurityWatch::default())
        .manage(sessions::Sessions::new(std::sync::Arc::clone(&processes)))
        .manage(flow::Flows::default())
        .manage(evals::Evals::default())
        .manage(std::sync::Arc::new(link::SessionFeed::new(processes)))
        .manage(link::Link::default())
        .manage(std::sync::Arc::new(projects::Agents::default()))
        .manage(std::sync::Arc::new(commands::ciwatch::CiWatch::default()))
        .manage(std::sync::Arc::new(review::Reviews::default()))
        .manage(ideas::Ideas::default())
        .setup(|app| {
            link::start_if_paired(app.handle());
            commands::ciwatch::start(app.handle());
            review::start_watcher(app.handle());
            ideas::start_watcher(app.handle());
            security_watch::start_watcher(app.handle());
            // Ohne Infobereich (z. B. fehlende Bibliothek) läuft alles andere weiter.
            if let Err(err) = autopilot::create_tray(app.handle()) {
                eprintln!("Kein Symbol im Infobereich: {err}");
            }
            if autopilot::started_hidden()
                && let Some(window) = app.get_webview_window("main")
            {
                let _ = window.hide();
            }
            autopilot::start_scheduler(app.handle());
            Ok(())
        })
        .on_window_event(autopilot::on_window_event)
        .invoke_handler(tauri::generate_handler![
            ecc::ecc_status,
            setup::harnesses,
            setup::setup_check,
            setup::setup_prepare,
            sessions::session_start,
            sessions::session_stop,
            parallel::parallel_list,
            parallel::parallel_create,
            parallel::parallel_merge,
            parallel::parallel_remove,
            sessions::session_answer,
            sessions::session_attach,
            history::history_list,
            history::history_get,
            history::history_delete,
            history::usage_summary,
            flow::flow_start,
            flow::flow_stop,
            flow::flow_attach,
            flow::flow_history_list,
            flow::flow_history_get,
            flow::flow_history_delete,
            skills::skills_overview,
            skills::skills_install,
            skills::skills_removal_plan,
            skills::skills_remove,
            files::files_list,
            files::files_all,
            files::files_read,
            files::files_version,
            files::files_write,
            files::files_create,
            files::files_rename,
            files::files_delete,
            files::files_search,
            git::git_open,
            git::git_status,
            git::git_diff,
            git::git_stage,
            git::git_unstage,
            git::git_commit,
            git::git_log,
            git::git_branches,
            git::git_create_branch,
            git::git_switch_branch,
            git_sync::git_sync_state,
            git_sync::git_fetch,
            git_sync::git_pull,
            git_sync::git_push,
            git_sync::git_merge,
            git_sync::git_rebase,
            git_sync::git_continue,
            git_sync::git_abort,
            git_sync::git_conflict_file,
            git_sync::git_resolve_conflict,
            git_sync::git_resolve_side,
            git_sync::git_remotes,
            git_sync::git_add_remote,
            git_sync::git_set_remote_url,
            git_sync::git_rename_remote,
            git_sync::git_remove_remote,
            forge::forge_accounts,
            forge::forge_add_account,
            forge::forge_remove_account,
            forge::forge_repos,
            forge::forge_pull_requests,
            forge::forge_create_pull_request,
            roadmap::roadmap_load,
            roadmap::roadmap_refresh,
            roadmap::roadmap_import,
            roadmap::roadmap_export,
            roadmap::roadmap_planning_brief,
            roadmap::roadmap_maintenance_brief,
            roadmap::roadmap_has_draft,
            roadmap::roadmap_load_draft,
            roadmap::roadmap_accept_draft,
            roadmap::roadmap_discard_draft,
            roadmap::roadmap_answer_decision,
            roadmap::roadmap_edit,
            roadmap::roadmap_apply_agent_changes,
            roadmap::roadmap_undo,
            roadmap::roadmap_undo_steps,
            roadmap::roadmap_next_task_id,
            roadmap::roadmap_next_tasks,
            roadmap::roadmap_task_started,
            roadmap::roadmap_task_finished,
            roadmap::roadmap_task_blocked,
            learn::learning_overview,
            learn::learning_set_enabled,
            learn::learning_adopt,
            learn::learning_remove_rule,
            learn::learning_dismiss,
            learn::learning_share,
            mcp::mcp_overview,
            mcp::mcp_add_catalog,
            mcp::mcp_add_custom,
            mcp::mcp_remove,
            link::link_status,
            link::link_pair,
            link::link_cancel_pairing,
            link::link_remove_device,
            models::models_settings,
            models::models_save,
            models::models_remove,
            models::models_use_for,
            models::models_probe,
            models::models_usage,
            evals::evals_tasks,
            evals::evals_history,
            evals::evals_load,
            evals::evals_remove,
            evals::evals_running,
            evals::evals_stop,
            evals::evals_start,
            autopilot::autopilot_status,
            autopilot::autopilot_save,
            autopilot::autopilot_global,
            autopilot::autopilot_set_global,
            autopilot::autopilot_run_now,
            care::care_branches,
            care::care_delete_branches,
            care::care_restore_branches,
            care::care_deps_check,
            care::care_deps_update,
            care::care_ci_preview,
            care::care_ci_write,
            care::care_security_scan,
            care::care_security_ci_preview,
            care::care_security_ci_write,
            security_watch::security_watch_status,
            security_watch::security_watch_save,
            security_watch::security_watch_run_now,
            security_watch::security_watch_sync_feed,
            care::care_release_plan,
            care::care_release_create,
            care::care_release_publish,
            review::review_overview,
            review::review_settings_save,
            review::review_start,
            review::review_post,
            review::review_harnesses,
            care::care_triage,
            care::care_triage_label,
            care::care_triage_close,
            project::project_prerequisites,
            project::project_install_prerequisites,
            project::project_create,
            project::project_default_parent,
            projects::projects_list,
            projects::projects_add,
            projects::projects_activate,
            projects::projects_rename,
            projects::projects_remove,
            projects::project_overview,
            projects::project_remote,
            projects::agents_running,
            commands::ciwatch::ci_watch_overview,
            commands::ciwatch::ci_watch_settings_save,
            commands::ciwatch::ci_watch_check,
            commands::ciwatch::ci_fix_start,
            commands::ciwatch::ci_fix_stop,
            commands::ciwatch::ci_fix_dismiss,
            ideas::ideas_list,
            ideas::ideas_search,
            ideas::ideas_set_status,
            ideas::ideas_adopt,
            ideas::ideas_settings,
            ideas::ideas_save_settings,
        ])
        .run(tauri::generate_context!())
        .expect("Devwerft konnte nicht gestartet werden");
}
