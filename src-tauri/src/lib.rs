mod commands;

use commands::{
    care, ecc, flow, forge, git, link, models, parallel, project, projects, roadmap, sessions,
    setup, skills,
};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let processes = link::SessionMap::default();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(sessions::Sessions::new(std::sync::Arc::clone(&processes)))
        .manage(flow::Flows::default())
        .manage(std::sync::Arc::new(link::SessionFeed::new(processes)))
        .manage(link::Link::default())
        .manage(std::sync::Arc::new(projects::Agents::default()))
        .setup(|app| {
            link::start_if_paired(app.handle());
            Ok(())
        })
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
            flow::flow_start,
            flow::flow_stop,
            skills::skills_overview,
            skills::skills_install,
            skills::skills_removal_plan,
            skills::skills_remove,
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
            care::care_release_plan,
            care::care_release_create,
            care::care_release_publish,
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
        ])
        .run(tauri::generate_context!())
        .expect("Devwerft konnte nicht gestartet werden");
}
