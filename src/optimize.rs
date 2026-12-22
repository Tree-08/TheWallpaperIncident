//! Optional, one-time transcode in a separate process. No encoder stays in
//! the player, and the input file is only ever opened for reading.
use std::{
    env, fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    process::{self, Child, Command},
};
use windows::{
    Media::{
        MediaProperties::{MediaEncodingProfile, VideoEncodingQuality},
        Transcoding::MediaTranscoder,
    },
    Storage::StorageFile,
    Win32::{
        Foundation::{E_FAIL, E_INVALIDARG},
        System::WinRT::*,
    },
    core::{Error, HSTRING, Result},
};

pub fn cache_path(source: &Path) -> Result<PathBuf> {
    let info = source.metadata()?;
    let mut key = DefaultHasher::new();
    source.hash(&mut key);
    info.len().hash(&mut key);
    info.modified()?.hash(&mut key);
    let base = env::var_os("LOCALAPPDATA")
        .ok_or_else(|| Error::new(E_FAIL, "The local cache folder is unavailable."))?;
    Ok(PathBuf::from(base)
        .join("TheWallpaperIncident")
        .join("Cache")
        .join(format!("{:016x}-1080.mp4", key.finish())))
}

pub fn cached(source: &Path) -> Option<PathBuf> {
    cache_path(source).ok().filter(|p| p.is_file())
}

pub fn start(source: &Path) -> Result<Child> {
    Ok(Command::new(env::current_exe()?)
        .arg("--optimize")
        .arg(source)
        .spawn()?)
}

fn dimensions(width: u32, height: u32) -> Option<(u32, u32)> {
    let longest = width.max(height);
    let shortest = width.min(height);
    if shortest == 0 || (longest <= 1920 && shortest <= 1080) {
        return None;
    }
    let scale = (1920.0 / longest as f64).min(1080.0 / shortest as f64);
    let even = |n: u32| ((n as f64 * scale * 0.5).round() as u32).max(1) * 2;
    Some((even(width), even(height)))
}

fn storage_file(path: &Path) -> Result<StorageFile> {
    StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.join()
}

fn encode(source: &Path, temp: &Path) -> Result<()> {
    let file = storage_file(source)?;
    let input = MediaEncodingProfile::CreateFromFileAsync(&file)?
        .join()?
        .Video()?;
    let (w, h) = dimensions(input.Width()?, input.Height()?)
        .ok_or_else(|| Error::new(E_INVALIDARG, "This video is already 1080p or smaller."))?;
    let profile = MediaEncodingProfile::CreateMp4(VideoEncodingQuality::HD1080p)?;
    profile.SetAudio(None)?;
    let output = profile.Video()?;
    output.SetWidth(w)?;
    output.SetHeight(h)?;
    output.SetBitrate(6_000_000)?;
    let fps = input.FrameRate()?;
    let (n, d) = (fps.Numerator()?, fps.Denominator()?);
    if n > 0 && d > 0 && n <= d.saturating_mul(30) {
        output.FrameRate()?.SetNumerator(n)?;
        output.FrameRate()?.SetDenominator(d)?;
    }
    let encoder = MediaTranscoder::new()?;
    encoder.SetHardwareAccelerationEnabled(true)?;
    encoder.SetAlwaysReencode(true)?;
    let job = encoder
        .PrepareFileTranscodeAsync(&file, &storage_file(temp)?, &profile)?
        .join()?;
    if !job.CanTranscode()? {
        return Err(Error::new(E_FAIL, "Windows cannot optimize this video."));
    }
    job.TranscodeAsync()?.join()?;
    let encoded = MediaEncodingProfile::CreateFromFileAsync(&storage_file(temp)?)?
        .join()?
        .Video()?;
    if (encoded.Width()?, encoded.Height()?) != (w, h) {
        return Err(Error::new(
            E_FAIL,
            "Windows did not create the requested video size.",
        ));
    }
    Ok(())
}

pub fn create(source: &Path) -> Result<()> {
    let dest = cache_path(source)?;
    if dest.is_file() {
        return Ok(());
    }
    fs::create_dir_all(dest.parent().unwrap())?;
    let temp = dest.with_extension(format!("{}.partial.mp4", process::id()));
    fs::File::create_new(&temp)?;
    let result = (|| {
        unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
        let outcome = encode(source, &temp);
        unsafe { RoUninitialize() };
        outcome?;
        if cache_path(source)? != dest {
            return Err(Error::new(
                E_FAIL,
                "The source changed during optimization.",
            ));
        }
        fs::rename(&temp, &dest)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scaled_dimensions_preserve_aspect_and_never_upscale() {
        assert_eq!(dimensions(3840, 2160), Some((1920, 1080)));
        assert_eq!(dimensions(2160, 3840), Some((1080, 1920)));
        assert_eq!(dimensions(2560, 1600), Some((1728, 1080)));
        assert_eq!(dimensions(1280, 720), None);
        assert_eq!(dimensions(1920, 1080), None);
        assert_eq!(dimensions(0, 3840), None);
    }
}
