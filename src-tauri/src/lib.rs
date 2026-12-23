// Fehler gehören ins Protokoll, sonst sieht sie niemand (ADR-0055).
#![cfg_attr(not(test), warn(clippy::print_stderr))]

mod commands;
mod start_check;

use tauri::Manager;

use commands::{
    autopilot, backup, care, checks, design, diagnostics, ecc, evals, files, flow, forge, git,
    git_sync, history, hunks, ideas, journey, learn, link, mcp, models, packages, parallel,
    project, projects, publish, research, review, roadmap, sandbox, security_watch, sessions,
    setup, skills, terminal, trust, updates,
};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let processes = link::SessionMap::default();
    let context = tauri::generate_context!();
    // Vor allem anderen, damit auch ein Absturz beim Start einen Bericht ergibt.
    diagnostics::install(&context);
    let mut builder = tauri::Builder::default()
        // Muss als Erstes kommen: Ein zweiter Start holt das laufende Fenster
        // nach vorn, auch wenn der Infobereich kein Symbol zeigen kann.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            autopilot::show_main(app);
        }));
    // Der Updater braucht einen Schlüssel, den nur die Release-Pipeline einträgt.
    if updates::configured(context.config()) {
        builder = builder.plugin(tauri_plugin_updater::Builder::new().build());
    }
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--hidden"]),
        ))
        .manage(updates::Updates::default())
        .manage(terminal::Terminals::default())
        .manage(autopilot::Autopilot::default())
        .manage(backup::Backups::default())
        .manage(security_watch::SecurityWatch::default())
        .manage(sessions::Sessions::new(std::sync::Arc::clone(&processes)))
        .manage(flow::Flows::default())
        .manage(research::Researches::default())
        .manage(evals::Evals::default())
        .manage(commands::models::ModelChecks::default())
        .manage(std::sync::Arc::new(link::SessionFeed::new(processes)))
        .manage(link::Link::default())
        .manage(std::sync::Arc::new(projects::Agents::default()))
        .manage(std::sync::Arc::new(commands::ciwatch::CiWatch::default()))
        .manage(std::sync::Arc::new(review::Reviews::default()))
        .manage(ideas::Ideas::default())
        .manage(publish::Publishing::default())
        .manage(std::sync::Arc::new(journey::Journeys::default()))
        .setup(|app| {
            devwerft_core::diagnostics::note(concat!(
                "Gestartet, Version ",
                env!("CARGO_PKG_VERSION")
            ));
            // Vor allen Hintergrunddiensten: Ohne Budget startet kein Agent (ADR-0049).
            app.manage(history::books(app.handle())?);
            // Vor allen Hintergrunddiensten, die Agenten starten können.
            sandbox::activate(app.handle())?;
            trust::activate(app.handle())?;
            app.state::<std::sync::Arc<link::SessionFeed>>()
                .attach_app(app.handle().clone());
            link::start_if_paired(app.handle());
            commands::ciwatch::start(app.handle());
            review::start_watcher(app.handle());
            ideas::start_watcher(app.handle());
            security_watch::start_watcher(app.handle());
            // Ohne Infobereich (z. B. fehlende Bibliothek) läuft alles andere weiter.
            if let Err(err) = autopilot::create_tray(app.handle()) {
                devwerft_core::diagnostics::fault("Kein Symbol im Infobereich", err);
            }
            if autopilot::started_hidden()
                && let Some(window) = app.get_webview_window("main")
            {
                let _ = window.hide();
            }
            autopilot::start_scheduler(app.handle());
            journey::start_scheduler(app.handle());
            backup::start_scheduler(app.handle());
            Ok(())
        })
        .on_window_event(autopilot::on_window_event)
        .invoke_handler(start_check::watch(tauri::generate_handler![
            design::design_styles,
            design::design_preview,
            design::design_overview,
            design::design_save,
            design::design_migrate_brief,
            design::design_wish_brief,
            diagnostics::diagnostics_report,
            diagnostics::diagnostics_seen,
            diagnostics::diagnostics_open_issue,
            diagnostics::diagnostics_ui_error,
            ecc::ecc_status,
            packages::cooldown_get,
            packages::cooldown_save,
            checks::check_limit_get,
            checks::check_limit_save,
            sandbox::sandbox_status,
            sandbox::sandbox_save,
            trust::trust_report,
            trust::trust_detail,
            trust::trust_approve,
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
            history::usage_budget_get,
            history::usage_budget_save,
            history::usage_budget_check,
            history::usage_export_csv,
            flow::flow_start,
            flow::flow_stop,
            flow::flow_attach,
            flow::flow_history_list,
            flow::flow_history_get,
            flow::flow_history_delete,
            research::research_start,
            research::research_stop,
            research::research_plan,
            research::ludmanager_status,
            research::ludmanager_connect,
            research::ludmanager_disconnect,
            flow::flow_open_issues,
            skills::skills_overview,
            skills::skills_detail,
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
            files::files_replace,
            files::files_read_image,
            git::git_open,
            git::git_status,
            git::git_diff,
            git::git_stage,
            git::git_unstage,
            git::git_commit,
            git::git_commit_rules,
            git::git_amend,
            git::git_discard,
            git::git_commit_detail,
            git::git_stash_list,
            git::git_stash_save,
            git::git_stash_apply,
            git::git_stash_pop,
            git::git_stash_drop,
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
            git_sync::git_cherry_pick,
            git_sync::git_continue,
            git_sync::git_abort,
            git_sync::git_conflict_file,
            git_sync::git_resolve_conflict,
            git_sync::git_resolve_side,
            git_sync::git_conflict_brief,
            git_sync::git_remotes,
            git_sync::git_add_remote,
            git_sync::git_set_remote_url,
            git_sync::git_rename_remote,
            git_sync::git_remove_remote,
            hunks::hunks_list,
            hunks::hunks_accept,
            hunks::hunks_reject,
            hunks::hunks_unaccept,
            hunks::hunks_undo_reject,
            hunks::hunks_notes,
            hunks::hunks_add_note,
            hunks::hunks_remove_note,
            hunks::hunks_take_feedback,
            forge::forge_accounts,
            forge::forge_add_account,
            forge::forge_remove_account,
            forge::forge_repos,
            forge::forge_pull_requests,
            forge::forge_create_pull_request,
            forge::forge_pr_detail,
            forge::forge_pr_comment,
            forge::forge_pr_merge,
            forge::forge_issues,
            forge::forge_create_issue,
            forge::forge_clone_repo,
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
            learn::learning_update_rule,
            learn::learning_raw_file,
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
            link::link_settings_save,
            models::models_settings,
            models::models_save,
            models::models_remove,
            models::models_use_for,
            models::models_probe,
            models::models_usage,
            models::models_check,
            models::models_check_running,
            models::models_check_stop,
            evals::evals_tasks,
            evals::evals_history,
            evals::evals_load,
            evals::evals_remove,
            evals::evals_export_markdown,
            evals::evals_save_markdown,
            evals::evals_running,
            evals::evals_stop,
            evals::evals_start,
            autopilot::autopilot_status,
            autopilot::autopilot_save,
            autopilot::autopilot_global,
            autopilot::autopilot_set_global,
            autopilot::autopilot_run_now,
            backup::backup_overview,
            backup::backup_settings_save,
            backup::backup_set_folder,
            backup::backup_exclude,
            backup::backup_run,
            backup::backup_restore,
            backup::mirror_add,
            backup::mirror_set_enabled,
            backup::mirror_remove,
            backup::mirror_run,
            backup::app_data_export,
            backup::app_data_import,
            backup::app_restart,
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
            project::project_starters,
            projects::projects_list,
            projects::projects_summary,
            projects::projects_add,
            projects::projects_activate,
            projects::projects_rename,
            projects::projects_remove,
            projects::project_overview,
            projects::project_remote,
            projects::agents_running,
            terminal::terminal_scripts,
            terminal::terminal_list,
            terminal::terminal_open,
            terminal::terminal_attach,
            terminal::terminal_write,
            terminal::terminal_resize,
            terminal::terminal_stop,
            terminal::terminal_close,
            terminal::preview_open_browser,
            terminal::terminal_restorable,
            terminal::terminal_forget_restorable,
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
            journey::journey_get,
            journey::journey_start,
            journey::journey_confirm,
            journey::journey_revise,
            journey::journey_wish,
            journey::journey_pause,
            journey::journey_resume,
            journey::journey_retry,
            journey::journey_skip,
            journey::journey_restore,
            journey::journey_remove,
            journey::journey_agents,
            journey::journey_open_page,
            publish::publish_get,
            publish::publish_netlify_login,
            publish::publish_netlify_logout,
            publish::publish_choose_netlify,
            publish::publish_connect_webspace,
            publish::publish_prepare,
            publish::publish_look,
            publish::publish_cancel,
            publish::publish_discard,
            publish::publish_go,
            publish::publish_export,
            publish::publish_offline,
            publish::publish_forget,
            publish::publish_open,
            publish::publish_netlify_help,
            updates::updates_check,
            updates::updates_progress,
            updates::updates_install,
        ]))
        .build(context)
        .expect("Devwerft konnte nicht gestartet werden")
        .run(|_, event| {
            if let tauri::RunEvent::Exit = event {
                devwerft_core::sandbox::stop_all();
                devwerft_core::diagnostics::note("Beendet");
            }
        });
}
