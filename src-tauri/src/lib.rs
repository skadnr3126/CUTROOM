mod editor_bridge;
mod project;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    #[cfg(windows)]
    let builder = builder.plugin(tauri_plugin_global_shortcut::Builder::new().build());
    builder
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let data = app.path().app_local_data_dir()?;
            let library = project::library::Library::open(data.clone())?;
            let active = library.current()?;
            if active.media_dir() == data.join("project").join("media") {
                std::fs::create_dir_all(active.media_dir())?;
            }
            project::library::grant_media(app.handle(), &active.media_dir())?;
            let shared_media = project::shared_library::media_dir(&data);
            std::fs::create_dir_all(&shared_media)?;
            app.asset_protocol_scope().allow_directory(&shared_media, false)?;
            app.manage(project::media_drop::DropInbox::default());
            app.manage(project::capture::recording::RecordingInbox::default());
            app.manage(library);
            if let Err(error) = editor_bridge::start(app.handle().clone(), &data) {
                eprintln!("컷룸 제어 연결을 열 수 없습니다. {error}");
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            project::library::project_session,
            project::library::transfer::project_export_package,
            project::library::transfer::project_pick_package,
            project::library::transfer::project_import_package,
            project::library::project_recent,
            project::library::groups::shared_groups_list,
            project::library::groups::shared_group_current,
            project::library::groups::shared_group_create,
            project::library::groups::shared_group_rename,
            project::library::groups::shared_group_assign,
            project::library::project_forget,
            project::library::project_switch,
            project::library::project_save_draft,
            project::project_load,
            project::project_sync_media,
            project::project_relink_media,
            project::project_edit,
            project::shared_guidelines::shared_guidelines_get,
            project::shared_guidelines::shared_guidelines_save,
            project::shared_skills::shared_skills,
            project::read_script_file,
            project::project_import_media,
            project::shared_library::shared_library_list,
            project::shared_library::shared_library_organize,
            project::shared_library::shared_library_import,
            project::shared_library::shared_library_publish,
            project::shared_library::shared_library_publish_folder,
            #[cfg(windows)]
            project::file_drag::drag_bin_files,
            project::capture::preview::capture_preview_frame,
            project::capture::region::capture_region,
            project::capture::recording::begin_recording,
            project::capture::recording::append_recording,
            project::capture::recording::prepare_recording,
            project::capture::recording::pending_recording,
            project::capture::recording::finish_recording,
            project::capture::recording::discard_recording,
            project::media_drop::begin_media_drop,
            project::media_drop::append_media_drop,
            project::media_drop::end_media_drop,
            project::media_drop::end_shared_media_drop,
            project::project_caption_font,
            project::ass_preview::ass_preview_sheet,
            project::ass::ass_ranges,
            project::ass_files::ass_save_file,
            project::ass::ass_rows,
            project::ass::ass_update,
            project::ass::centering::ass_center_on_panel,
            project::project_render_source,
            project::project_clip_thumbnail,
            project::project_save_clip,
            project::project_export
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
