use super::{ProjectStore, RecordingRange, files};
use crate::project::{generated, model::Asset};
use serde::Deserialize;
use std::{io::Write, path::Path};
use tempfile::NamedTempFile;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Container {
    Mp4,
    Matroska,
    Webm,
}

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Audio {
    None,
    Aac,
    Opus,
    Pcm,
}

pub(super) struct Recording {
    input: NamedTempFile,
    container: Container,
    audio: Audio,
    offset: u64,
}

impl Recording {
    pub(super) fn new(
        store: &ProjectStore,
        container: Container,
        audio: Audio,
    ) -> Result<Self, String> {
        let suffix = match container {
            Container::Mp4 => ".mp4",
            Container::Matroska => ".mkv",
            Container::Webm => ".webm",
        };
        Ok(Self {
            input: temporary(store, suffix)?,
            container,
            audio,
            offset: 0,
        })
    }

    pub(super) fn append(&mut self, offset: u64, data: &[u8]) -> Result<(), String> {
        if offset != self.offset {
            return Err("녹화 데이터의 순서가 맞지 않습니다.".into());
        }
        self.input
            .write_all(data)
            .map_err(|_| "녹화 데이터를 쓸 수 없습니다. 디스크 공간을 확인해 주세요.")?;
        self.offset += data.len() as u64;
        Ok(())
    }

    pub(super) fn prepare(&self, store: &ProjectStore, ffmpeg: &Path) -> Result<Prepared, String> {
        let mp4 = temporary(store, ".mp4")?;
        let probe = files::find_tool(&store.app_data, "ffprobe");
        let mut cmd = files::media_command(ffmpeg);
        cmd.args(["-nostdin", "-v", "error", "-y", "-i"])
            .arg(self.input.path())
            .args(["-map", "0:v:0"]);
        match self.audio {
            Audio::None => {
                cmd.arg("-an");
            }
            Audio::Aac => {
                cmd.args(["-map", "0:a:0", "-c:a", "copy"]);
            }
            Audio::Pcm | Audio::Opus => {
                cmd.args(["-map", "0:a:0", "-c:a", "aac", "-b:a", "192k"]);
            }
        }
        if matches!(self.container, Container::Mp4 | Container::Matroska) {
            cmd.args(["-c:v", "copy"]);
        } else {
            cmd.args([
                "-vf",
                "pad=ceil(iw/2)*2:ceil(ih/2)*2",
                "-c:v",
                "libx264",
                "-preset",
                "veryfast",
                "-pix_fmt",
                "yuv420p",
            ]);
        }
        if probe.is_none() {
            cmd.args(["-progress", "pipe:1", "-nostats"]);
        }
        let output = cmd
            .args(["-movflags", "+faststart"])
            .arg(mp4.path())
            .output()
            .map_err(|_| "녹화본을 저장할 FFmpeg를 실행할 수 없습니다.")?;
        if !output.status.success() {
            if self.audio != Audio::None
                && String::from_utf8_lossy(&output.stderr).contains("0:a:0")
                && String::from_utf8_lossy(&output.stderr).contains("matches no streams")
            {
                return Err("녹화 데이터에 요청한 오디오 트랙이 없습니다. 공유 창의 오디오 설정을 확인하고 다시 녹화해 주세요.".into());
            }
            return Err(
                "녹화본을 MP4로 저장할 수 없습니다. 디스크 공간을 확인하고 다시 시도해 주세요."
                    .into(),
            );
        }
        let mut asset = files::inspect_asset(mp4.path(), "화면 녹화.mp4", probe.as_deref())?;
        if probe.is_none() {
            asset.has_audio = self.audio != Audio::None;
            asset.duration_ms = String::from_utf8_lossy(&output.stdout)
                .lines()
                .rev()
                .find_map(|line| line.strip_prefix("out_time_us=")?.parse::<u64>().ok())
                .map(|us| us.div_ceil(1000));
        }
        if self.audio != Audio::None && !asset.has_audio {
            return Err("녹화본의 오디오를 확인할 수 없습니다.".into());
        }
        let duration_ms = asset
            .duration_ms
            .filter(|ms| *ms > 0)
            .ok_or("녹화 영상의 길이를 확인할 수 없습니다.")?;
        Ok(Prepared {
            mp4,
            asset,
            duration_ms,
        })
    }
}

// A preview must never be discovered as a source by the project's media scanner.
fn temporary(store: &ProjectStore, suffix: &str) -> Result<NamedTempFile, String> {
    let directory = store.directory().join(".cutroom-recordings");
    std::fs::create_dir_all(&directory).map_err(|_| "녹화 저장 공간을 열 수 없습니다.")?;
    tempfile::Builder::new()
        .prefix("recording-")
        .suffix(suffix)
        .tempfile_in(directory)
        .map_err(|_| "녹화 파일을 준비할 수 없습니다.".into())
}

pub(super) struct Prepared {
    pub(super) mp4: NamedTempFile,
    pub(super) duration_ms: u64,
    asset: Asset,
}

impl Prepared {
    pub(super) fn render_range(
        &self,
        store: &ProjectStore,
        range: RecordingRange,
    ) -> Result<(Asset, generated::Input<'_>), String> {
        if range.start_ms == 0 && range.end_ms == self.duration_ms {
            // Keep the preview available if the project commit fails.
            return Ok((self.asset.clone(), generated::Input::File(self.mp4.path())));
        }
        let clip = store.render_video_range(
            self.mp4.path(),
            &self.asset.name,
            range.start_ms,
            range.end_ms,
            self.asset.has_audio,
        )?;
        if self.asset.has_audio && !clip.asset.has_audio {
            return Err("선택 구간의 소리를 저장할 수 없습니다. 구간을 확인해 주세요.".into());
        }
        Ok((clip.asset, generated::Input::Staged(clip.file)))
    }
}
