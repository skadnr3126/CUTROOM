use super::{Export, encoder::Encoder};
use crate::project::{ass::AssTrack, model::Project};
use serde_json::json;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};
use tempfile::tempdir;
use uuid::Uuid;

const CAPTION: &str = r#"[Script Info]
ScriptType: v4.00+
PlayResX: 1280
PlayResY: 720
[V4+ Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding
Style: Default,Arial,50,&H00FFFFFF,&H00FFFFFF,0,0,0,0,0,0,100,100,0,0,1,0,0,2,10,10,20,1
[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
Dialogue: 0,0:00:00.00,0:00:00.60,Default,,0,0,0,,ORIGINAL
"#;

fn ffmpeg() -> PathBuf {
    PathBuf::from(env::var_os("CUTROOM_TEST_TOOLS").unwrap())
        .join(format!("ffmpeg{}", env::consts::EXE_SUFFIX))
}

fn run(command: &mut Command) -> Vec<u8> {
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

fn video(ff: &Path, file: &Path, color: &str, hz: u32) {
    run(Command::new(ff)
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            &format!("color=c={color}:s=160x90:r=30:d=0.6"),
            "-f",
            "lavfi",
            "-i",
            &format!("sine=frequency={hz}:duration=0.6:sample_rate=48000"),
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
        ])
        .arg(file));
}

fn frame(ff: &Path, file: &Path, at: &str) -> Vec<u8> {
    let bytes = run(Command::new(ff)
        .args(["-v", "error", "-ss", at, "-i"])
        .arg(file)
        .args([
            "-frames:v",
            "1",
            "-an",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
            "pipe:1",
        ]));
    assert_eq!(bytes.len(), 1280 * 720 * 3);
    bytes
}

fn sound(ff: &Path, file: &Path) -> Vec<i16> {
    run(Command::new(ff)
        .args(["-v", "error", "-i"])
        .arg(file)
        .args([
            "-map", "0:a", "-ar", "8000", "-ac", "1", "-f", "s16le", "pipe:1",
        ]))
    .chunks_exact(2)
    .map(|b| i16::from_le_bytes([b[0], b[1]]))
    .collect()
}

#[test]
#[ignore = "Requires CUTROOM_TEST_TOOLS with FFmpeg and FFprobe"]
fn shared_video_exports_picture_and_sound_after_group_change_and_import_file_removal() {
    use crate::project::{Edit, ProjectStore, shared_groups, shared_library};
    let dir = tempdir().unwrap();
    let ff = ffmpeg();
    let probe_name = format!("ffprobe{}", env::consts::EXE_SUFFIX);
    let tools = dir.path().join("tools");
    fs::create_dir(&tools).unwrap();
    let probe = ff.with_file_name(&probe_name);
    if fs::hard_link(&probe, tools.join(&probe_name)).is_err() {
        fs::copy(&probe, tools.join(&probe_name)).unwrap();
    }
    let publisher_dir = dir.path().join("촬영 프로젝트");
    let take_dir = publisher_dir.join("media/촬영/인트로");
    fs::create_dir_all(&take_dir).unwrap();
    crate::project::save(&publisher_dir, &Project::default()).unwrap();
    let publisher = ProjectStore::at(dir.path().into(), publisher_dir, Uuid::new_v4());
    let original = take_dir.join("intro.mp4");
    video(&ff, &original, "red", 440);
    let store = ProjectStore::new(dir.path().into());
    let library =
        shared_library::import_paths(dir.path(), std::slice::from_ref(&original)).unwrap();
    let source_id = library.sources[0].id;
    let (project, _) = publisher.sync_media().unwrap();
    let folder = project.folders.iter().find(|f| f.name == "촬영").unwrap();
    let published = shared_library::publish_folder(&publisher, folder.id, None, None).unwrap();
    let intro = published
        .folders
        .iter()
        .find(|f| f.name == "인트로")
        .unwrap();
    let entry = published
        .entries
        .iter()
        .find(|e| e.folder_id == Some(intro.id))
        .unwrap();
    assert_eq!(entry.shared_source_id, source_id);
    assert_eq!(published.sources.len(), 1);
    fs::remove_file(original).unwrap();
    let view = store.edit(Edit::AddScene { text: None }).unwrap();
    let scene = &view.project.scenes[0];
    store
        .edit(
            serde_json::from_value(json!({
                "type":"placeSharedSource", "sharedSourceId":entry.shared_source_id,
                "sceneId":scene.id, "expected":scene.revision, "atMs":0, "clipId":Uuid::new_v4()
            }))
            .unwrap(),
        )
        .unwrap();

    let next_group = shared_groups::create(dir.path(), "쇼츠".into()).unwrap();
    shared_groups::assign(dir.path(), &[store.id], next_group.id).unwrap();
    assert!(shared_library::list(dir.path(), next_group.id).unwrap().sources.is_empty());
    let reopened = store.sync_media().unwrap().0;
    assert_eq!(fs::read_dir(store.media_dir()).unwrap().count(), 0);
    let output = dir.path().join("finished.mp4");
    Export {
        ffmpeg: &ff,
        media: &store.media_dir(),
        project: &reopened,
        styles: &[],
        cache_root: None,
    }
    .write(&output, 0..1)
    .unwrap();
    let pixels = frame(&ff, &output, "0.2");
    let center = &pixels[(360 * 1280 + 640) * 3..][..3];
    assert!(center[0] > 200 && center[1] < 35 && center[2] < 35);
    assert!(sound(&ff, &output).iter().any(|s| s.unsigned_abs() > 500));
}

#[test]
#[ignore = "Requires CUTROOM_TEST_TOOLS with FFmpeg"]
fn repeat_export_reuses_only_current_parts_and_remixes_bgm() {
    let ff = ffmpeg();
    let dir = tempdir().unwrap();
    let media = dir.path().join("media");
    let cache = dir.path().join("cache");
    fs::create_dir(&media).unwrap();
    let mut project = Project::default();
    for (color, hz) in [("red", 300), ("blue", 600)] {
        let id = Uuid::new_v4();
        let asset = serde_json::from_value(json!({"id":id,"name":color,"kind":"video","extension":"mp4","durationMs":600,"hasAudio":true})).unwrap();
        project.assets.push(asset);
        video(&ff, &project.asset(id).unwrap().path_in(&media), color, hz);
        project.add_scene(color.into());
        let settings = &mut project.scenes.last_mut().unwrap().settings;
        settings.duration_ms = 600;
        settings.visual = Some(serde_json::from_value(json!({"assetId":id,"inMs":0})).unwrap());
    }
    project.scenes[0].settings.caption_ass = Some(AssTrack {
        name: "test.ass".into(),
        source: CAPTION.replace("ORIGINAL", "I"),
    });
    let export = |project: &Project, filename: &str, expected| {
        let out = dir.path().join(filename);
        let report = Export {
            ffmpeg: &ff,
            media: &media,
            project,
            styles: &[],
            cache_root: Some(&cache),
        }
        .write(&out, 0..2)
        .unwrap();
        assert_eq!((report.rendered, report.reused), expected, "{filename}");
        out
    };

    let first = export(&project, "first.mp4", (2, 0));
    let warm = export(&project, "repeat.mp4", (0, 2));
    let top_frame = frame(&ff, &first, "0.2");
    let next_frame = frame(&ff, &first, "0.8");
    assert!(top_frame[0] > 200 && top_frame[2] < 20);
    assert!(next_frame[2] > 200 && next_frame[0] < 20);
    assert!(frame(&ff, &warm, "0.2") == top_frame);
    assert!(frame(&ff, &warm, "0.8") == next_frame);
    let original_audio = sound(&ff, &first);
    assert!(sound(&ff, &warm) == original_audio);
    for (offset, hz) in [(1600, 300), (6400, 600)] {
        let cycles = original_audio[offset..offset + 800]
            .windows(2)
            .filter(|p| p[0] < 0 && p[1] >= 0)
            .count();
        assert!(
            cycles.abs_diff(hz / 10) <= 2,
            "unexpected tone: {cycles} cycles in 100 ms"
        );
    }

    project.scenes[0]
        .settings
        .caption_ass
        .as_mut()
        .unwrap()
        .source = CAPTION.replace("ORIGINAL", "MMMMMMMMMM");
    let caption_edit = export(&project, "new-caption.mp4", (1, 1));
    let changed_frame = frame(&ff, &caption_edit, "0.2");
    let white = |rgb: &[u8]| {
        rgb.chunks_exact(3)
            .filter(|p| p.iter().all(|&v| v > 180))
            .count()
    };
    assert!(white(&changed_frame) > white(&top_frame) + 100);
    assert!(frame(&ff, &caption_edit, "0.8") == next_frame);

    // Replacing a file in the media folder doesn't change any scene revision.
    let second_file = project.assets[1].path_in(&media);
    video(&ff, &second_file, "lime", 600);
    let source_edit = export(&project, "new-source.mp4", (1, 1));
    let changed_source = frame(&ff, &source_edit, "0.8");
    assert!(changed_source[1] > 200 && changed_source[2] < 20);
    assert!(frame(&ff, &source_edit, "0.2") == changed_frame);

    let song = Uuid::new_v4();
    project.assets.push(serde_json::from_value(json!({"id":song,"name":"song","kind":"audio","extension":"wav","durationMs":1200,"hasAudio":true})).unwrap());
    run(Command::new(&ff)
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=1000:duration=1.2:sample_rate=48000",
        ])
        .arg(project.asset(song).unwrap().path_in(&media)));
    project.bgm.push(serde_json::from_value(json!({"id":Uuid::new_v4(),"assetId":song,"volume":100,"fadeInMs":0,"fadeOutMs":0,
        "start":{"sceneId":project.scenes[0].id,"offsetMs":0},"end":{"sceneId":project.scenes[1].id,"offsetMs":null}})).unwrap());
    let bgm = export(&project, "new-music.mp4", (0, 2));
    assert!(frame(&ff, &bgm, "0.2") == changed_frame && frame(&ff, &bgm, "0.8") == changed_source);
    let mixed_audio = sound(&ff, &bgm);
    let rms = |samples: &[i16]| {
        (samples[1600..2400]
            .iter()
            .map(|&v| f64::from(v).powi(2))
            .sum::<f64>()
            / 800.0)
            .sqrt()
    };
    assert!(rms(&mixed_audio) > 1.2 * rms(&original_audio));

    project.bgm.clear();
    project.scenes.swap(0, 1);
    let reordered = export(&project, "reordered.mp4", (0, 2));
    assert!(frame(&ff, &reordered, "0.2") == changed_source);
    assert!(frame(&ff, &reordered, "0.8") == changed_frame);
}

#[test]
#[ignore = "Requires CUTROOM_TEST_TOOLS with FFmpeg"]
fn clip_volume_changes_only_the_selected_sound_in_the_export() {
    let ff = ffmpeg();
    let dir = tempdir().unwrap();
    let cache = dir.path().join("cache");
    let mut project = Project::default();
    let id = Uuid::new_v4();
    project.assets.push(
        serde_json::from_value(json!({
            "id":id,"name":"tone","kind":"video","extension":"mp4","durationMs":600,"hasAudio":true
        }))
        .unwrap(),
    );
    video(
        &ff,
        &project.asset(id).unwrap().path_in(dir.path()),
        "blue",
        400,
    );
    let audio_id = Uuid::new_v4();
    project.assets.push(serde_json::from_value(json!({
        "id":audio_id,"name":"replacement tone","kind":"audio","extension":"m4a","durationMs":600,"hasAudio":true
    })).unwrap());
    run(Command::new(&ff)
        .args(["-v", "error", "-i"])
        .arg(project.asset(id).unwrap().path_in(dir.path()))
        .args(["-vn", "-c:a", "copy"])
        .arg(project.asset(audio_id).unwrap().path_in(dir.path())));
    for section in ["original", "main", "overlay", "replacement", "silent"] {
        project.add_scene(section.into());
        let settings = &mut project.scenes.last_mut().unwrap().settings;
        settings.duration_ms = 600;
        let mut visual = json!({"assetId":id,"inMs":0});
        match section {
            "original" => {}
            "main" => visual["volume"] = json!(50),
            "overlay" | "replacement" => {
                visual["muted"] = json!(true);
                settings.overlays.push(
                    serde_json::from_value(json!({
                        "id":Uuid::new_v4(),"assetId":id,"inMs":0,"startMs":0,"durationMs":600,
                        "size":50,"x":0,"y":0,"sound":true,"volume":25
                    }))
                    .unwrap(),
                );
                if section == "replacement" {
                    settings.audio = Some(
                        serde_json::from_value(json!({
                            "assetId":audio_id,"inMs":0,"volume":75
                        }))
                        .unwrap(),
                    );
                }
            }
            "silent" => visual["volume"] = json!(0),
            _ => unreachable!(),
        }
        settings.visual = Some(serde_json::from_value(visual).unwrap());
    }
    let export = |project: &Project, name: &str| {
        let file = dir.path().join(name);
        let report = Export {
            ffmpeg: &ff,
            media: dir.path(),
            project,
            styles: &[],
            cache_root: Some(&cache),
        }
        .write_with_encoder(&file, 0..project.scenes.len(), Encoder::Cpu)
        .unwrap();
        (sound(&ff, &file), report)
    };
    let rms = |pcm: &[i16], section: usize| {
        // Sample well inside each section, away from AAC priming and join boundaries.
        let start = section * 4800 + 1600;
        (pcm[start..start + 800]
            .iter()
            .map(|&s| f64::from(s).powi(2))
            .sum::<f64>()
            / 800.0)
            .sqrt()
    };
    let (first, _) = export(&project, "volumes.mp4");
    let reference = rms(&first, 0);
    assert!(reference > 100.0);
    for (section, expected) in [1.0, 0.50, 0.25, 0.75, 0.0].into_iter().enumerate() {
        let measured = rms(&first, section) / reference;
        assert!(
            (measured - expected).abs() < 0.02,
            "section {section}: {measured}"
        );
    }
    project.scenes[1]
        .settings
        .visual
        .as_mut()
        .unwrap()
        .source
        .volume = 35u8.try_into().unwrap();
    let (updated, report) = export(&project, "updated.mp4");
    assert_eq!((report.rendered, report.reused), (1, 4));
    assert!((rms(&updated, 1) / reference - 0.35).abs() < 0.02);
}

#[test]
#[ignore = "Requires CUTROOM_TEST_TOOLS with FFmpeg"]
fn auto_and_requested_hardware_export_decodable_mp4() {
    let ff = ffmpeg();
    let dir = tempdir().unwrap();
    let mut project = Project::default();
    project.add_scene("short scene".into());
    project.scenes[0].settings.duration_ms = 300;
    let export = Export {
        ffmpeg: &ff,
        media: dir.path(),
        project: &project,
        styles: &[],
        cache_root: None,
    };
    let auto = dir.path().join("auto.mp4");
    let report = export.write(&auto, 0..1).unwrap();
    eprintln!("Selected encoder: {:?}", report.encoder);
    assert_eq!((report.rendered, report.reused), (1, 0));
    frame(&ff, &auto, "0.1");

    // On hosts without a working Intel encoder this exercises the real FFmpeg failure and CPU retry.
    let other = dir.path().join("requested-qsv.mp4");
    let report = export
        .write_with_encoder(&other, 0..1, Encoder::Qsv)
        .unwrap();
    eprintln!("Requested QSV, finished with {:?}", report.encoder);
    assert!(matches!(report.encoder, Encoder::Qsv | Encoder::Cpu));
    frame(&ff, &other, "0.1");
}
