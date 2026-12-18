mod commands;

use commands::{care, ecc, flow, forge, git, models, project, roadmap, sessions, setup, skills};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(sessions::Sessions::default())
        .manage(flow::Flows::default())
        .invoke_handler(tauri::generate_handler![
            ecc::ecc_status,
            setup::harnesses,
            setup::setup_check,
            setup::setup_prepare,
            sessions::session_start,
            sessions::session_stop,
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
            roadmap::roadmap_next_tasks,
            roadmap::roadmap_task_started,
            roadmap::roadmap_task_finished,
            roadmap::roadmap_task_blocked,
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
        ])
        .run(tauri::generate_context!())
        .expect("Devwerft konnte nicht gestartet werden");
}
