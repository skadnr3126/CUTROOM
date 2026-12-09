use super::*;
use crate::project::model::Kind;
use std::{fs, path::PathBuf};

fn range(start_ms: u64, end_ms: u64) -> RecordingRange {
    RecordingRange { start_ms, end_ms }
}

#[test]
fn failed_batch_registration_leaves_no_partial_sources() {
    use crate::project::generated::Input;
    let root = tempfile::tempdir().unwrap();
    let store = ProjectStore::new(root.path().into());
    store.sync_media().unwrap();
    let first = tempfile::NamedTempFile::new_in(store.media_dir()).unwrap();
    fs::write(first.path(), b"clip").unwrap();
    let missing = root.path().join("missing.mp4");
    let a = files::inspect_asset(first.path(), "first.mp4", None).unwrap();
    let b = files::inspect_asset(first.path(), "second.mp4", None).unwrap();
    let outputs = vec![(a, Input::Staged(first)), (b, Input::File(&missing))];
    assert!(super::super::register_prepared(&store, outputs, None).is_err());
    assert!(!store.media_dir().join("first.mp4").exists());
    assert!(store.sync_media().unwrap().0.assets.is_empty());
}

#[test]
#[ignore = "Run with CUTROOM_TEST_TOOLS pointing to FFmpeg"]
fn recording_chunks_finalize_as_seekable_mp4_sources() {
    let root = tempfile::tempdir().unwrap();
    let store = ProjectStore::new(root.path().into());
    let tools = PathBuf::from(std::env::var_os("CUTROOM_TEST_TOOLS").unwrap());
    let exe = tools.join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX));
    let probe = tools.join(format!("ffprobe{}", std::env::consts::EXE_SUFFIX));
    let local = root.path().join("tools");
    fs::create_dir_all(&local).unwrap();
    for path in [&exe, &probe] {
        let dst = local.join(path.file_name().unwrap());
        if fs::hard_link(path, &dst).is_err() {
            fs::copy(path, dst).unwrap();
        }
    }
    let inbox = RecordingInbox::default();
    let cases = [
        (Container::Mp4, Audio::None),
        (Container::Mp4, Audio::Aac),
        (Container::Webm, Audio::Opus),
        (Container::Matroska, Audio::Pcm),
        (Container::Webm, Audio::Pcm),
    ];
    for (container, audio) in cases {
        let with_audio = audio != Audio::None;
        let mut cmd = files::media_command(&exe);
        cmd.args(["-v", "error", "-f", "lavfi", "-i", "color=s=96x64:r=10"]);
        if with_audio {
            cmd.args([
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440",
                "-c:a",
                match audio {
                    Audio::Aac => "aac",
                    Audio::Pcm => "pcm_s16le",
                    Audio::Opus => "libopus",
                    Audio::None => unreachable!(),
                },
            ]);
        }
        match container {
            Container::Mp4 => cmd.args([
                "-c:v",
                "libx264",
                "-bf",
                "0",
                "-f",
                "mp4",
                "-movflags",
                "frag_keyframe+empty_moov",
            ]),
            Container::Matroska => cmd.args(["-c:v", "libx264", "-bf", "0", "-f", "matroska"]),
            Container::Webm => cmd.args([
                "-c:v",
                "libvpx",
                "-f",
                if audio == Audio::Pcm {
                    "matroska"
                } else {
                    "webm"
                },
            ]),
        };
        let encoded = cmd.args(["-t", "1", "pipe:1"]).output().unwrap();
        assert!(encoded.status.success());
        let mut recording = Recording::new(&store, container, audio).unwrap();
        assert!(recording.append(1, &[0]).is_err());
        let mut offset = 0;
        for chunk in encoded.stdout.chunks(128) {
            recording.append(offset, chunk).unwrap();
            offset += chunk.len() as u64;
        }
        if !with_audio {
            let mut missing = Recording::new(&store, container, Audio::Aac).unwrap();
            missing.append(0, &encoded.stdout).unwrap();
            assert!(missing.prepare(&store, &exe).is_err());
        }
        let id = Uuid::new_v4();
        let insert = |recording| {
            inbox.lock().unwrap().insert(
                id,
                Entry {
                    session: store.session,
                    stage: Stage::Capturing(recording),
                },
            );
        };
        insert(recording);
        let count = store.sync_media().unwrap().0.assets.len();
        assert!(pending(&store, &inbox).unwrap().is_none());
        let preview = inbox.prepare(&store, id).unwrap();
        assert_eq!(inbox.prepare(&store, id).unwrap().path, preview.path);
        assert!(preview.path.is_file());
        assert_eq!(store.sync_media().unwrap().0.assets.len(), count);
        let other = ProjectStore::new(root.path().into());
        assert!(pending(&other, &inbox).unwrap().is_none());
        let ranges = [range(300, 800), range(100, 400)];
        let progress = std::cell::RefCell::new(Vec::new());
        let save = |target: &ProjectStore, parts: &[RecordingRange]| {
            save_pending(target, &inbox, id, None, parts, |n, total| {
                progress.borrow_mut().push((n, total));
            })
        };
        assert!(save(&other, &ranges).is_err());
        assert!(save(&store, &[]).is_err());
        assert!(save(&store, &[ranges[0], ranges[0]]).is_err());
        assert!(save(&store, &[ranges[0], range(300, 200)]).is_err());
        assert!(save(&store, &[ranges[0], range(0, 99)]).is_err());
        assert!(save(&store, &[ranges[0], range(0, preview.duration_ms + 1)]).is_err());
        assert!(progress.borrow().is_empty());
        assert_eq!(store.sync_media().unwrap().0.assets.len(), count);
        assert_eq!(pending(&store, &inbox).unwrap().unwrap().id, id);
        let trimmed = save(&store, &ranges).unwrap();
        assert_eq!(progress.borrow().as_slice(), &[(1, 2), (2, 2)]);
        assert!(!preview.path.exists());
        assert!(save(&store, &ranges).is_err());
        let project = store.sync_media().unwrap().0;
        assert_eq!(project.assets.len(), count + 2);
        assert_eq!(trimmed.asset_ids.len(), 2);
        assert_ne!(trimmed.asset_ids[0], trimmed.asset_ids[1]);
        for (i, id) in trimmed.asset_ids.iter().enumerate() {
            let asset = project.asset(*id).unwrap();
            assert!(asset.name.starts_with(&format!("화면 녹화 {:02} ", i + 1)));
            let path = asset.path_in(&store.media_dir());
            let (length, audio_present) = files::inspect(&path, Kind::Video, Some(&probe)).unwrap();
            assert!(
                length
                    .unwrap()
                    .abs_diff(ranges[i].end_ms - ranges[i].start_ms)
                    <= 100
            );
            assert_eq!(audio_present, with_audio);
        }
        let mut next = Recording::new(&store, container, audio).unwrap();
        next.append(0, &encoded.stdout).unwrap();
        insert(next);
        let full = inbox.prepare(&store, id).unwrap();
        let saved = save(&store, &[range(0, full.duration_ms)]).unwrap();
        assert_eq!(saved.asset_ids.len(), 1);
        let asset = store
            .load()
            .unwrap()
            .assets
            .into_iter()
            .find(|a| a.id == saved.asset_ids[0])
            .unwrap();
        assert_eq!(asset.extension, "mp4");
        let output = asset.path_in(&store.media_dir());
        let inspected = files::inspect_asset(&output, &asset.name, Some(&probe)).unwrap();
        assert_eq!(inspected.has_audio, with_audio);
        assert_eq!(asset.has_audio, with_audio);
        if with_audio {
            let pcm = files::media_command(&exe)
                .args(["-v", "error", "-i"])
                .arg(&output)
                .args(["-map", "0:a:0", "-f", "s16le", "-"])
                .output()
                .unwrap();
            assert!(
                pcm.status.success()
                    && pcm
                        .stdout
                        .chunks_exact(2)
                        .any(|s| i16::from_le_bytes([s[0], s[1]]).unsigned_abs() > 200)
            );
        }
        assert!((950..1200).contains(&inspected.duration_ms.unwrap()));
    }
    assert_eq!(store.load().unwrap().assets.len(), cases.len() * 3);
}
