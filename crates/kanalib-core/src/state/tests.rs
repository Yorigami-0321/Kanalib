use super::*;
use crate::db::StoredMeta;
use crate::ffmpeg::{self, ThumbJob};
use crate::media;
use crate::model::PendingCleanup;
use crate::undo::TagOrigin;
use image::{Rgb, RgbImage};
use std::time::Instant;

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "kanalib-state-{tag}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Windows 上 notify 句柄释放略有延迟；清理临时目录时短暂重试。
fn cleanup_dir(dir: &Path) {
    for _ in 0..40 {
        if !dir.exists() {
            return;
        }
        if std::fs::remove_dir_all(dir).is_ok() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn validate_under_roots_rejects_parent_dir_and_prefix_escape() {
    let dir = temp_dir("roots");
    let root = dir.join("library");
    std::fs::create_dir_all(root.join("sub")).unwrap();
    let file = root.join("sub").join("a.jpg");
    std::fs::write(&file, b"x").unwrap();

    assert!(validate_under_roots(&[root.clone()], &[file]).is_ok());
    assert!(
        validate_under_roots(&[root.clone()], &[root.join("..").join("outside.jpg")]).is_err(),
        ".. 必须拒绝"
    );
    assert!(
        validate_under_roots(&[root.clone()], &[dir.join("library2").join("a.jpg")]).is_err(),
        "同前缀的兄弟目录不能被当作图库内文件"
    );
    cleanup_dir(&dir);
}

#[test]
fn evicted_thumbs_rebuild_from_source_mapping() {
    let dir = temp_dir("thumb-rebuild");
    let cache = dir.join("thumbs");
    let source = dir.join("a.png");
    image::RgbImage::from_pixel(64, 32, image::Rgb([20, 40, 80]))
        .save(&source)
        .unwrap();
    let db_path = dir.join("kanalib.db");
    let db = Db::open(&db_path).unwrap();
    let (thumb, width, height) = ensure_thumb(&source, &cache, 1, 123, 1).unwrap();
    assert_eq!((width, height), (64, 32));
    let thumb = thumb.unwrap();
    db.record_thumb_source(&thumb, &source, 1, 123, 1).unwrap();
    let tile = ensure_tile_thumb(&thumb).unwrap();

    std::fs::remove_file(&tile).unwrap();
    assert!(rebuild_missing_thumb(&db_path, &cache, &tile));
    assert!(tile.exists());

    std::fs::remove_file(&thumb).unwrap();
    assert!(rebuild_missing_thumb(&db_path, &cache, &thumb));
    assert!(thumb.exists());

    drop(db);
    std::fs::remove_dir_all(&dir).unwrap();
}

fn exif_orientation_jpeg(path: &Path, orientation: u8) {
    image::RgbImage::from_pixel(20, 10, image::Rgb([200, 100, 50]))
        .save(path)
        .unwrap();
    let jpeg = std::fs::read(path).unwrap();
    let mut tiff = Vec::new();
    tiff.extend(b"II*\0");
    tiff.extend(8u32.to_le_bytes());
    tiff.extend(1u16.to_le_bytes());
    tiff.extend(0x0112u16.to_le_bytes());
    tiff.extend(3u16.to_le_bytes());
    tiff.extend(1u32.to_le_bytes());
    tiff.extend((orientation as u16).to_le_bytes());
    tiff.extend([0u8, 0u8]);
    tiff.extend(0u32.to_le_bytes());
    let payload = [b"Exif\0\0".as_slice(), tiff.as_slice()].concat();
    let mut app1 = vec![0xFF, 0xE1];
    app1.extend(((payload.len() + 2) as u16).to_be_bytes());
    app1.extend(payload);
    let mut output = Vec::with_capacity(jpeg.len() + app1.len());
    output.extend(&jpeg[..2]);
    output.extend(app1);
    output.extend(&jpeg[2..]);
    std::fs::write(path, output).unwrap();
}

#[test]
fn exif_orientation_rotates_thumbnail_and_swaps_dimensions() {
    let dir = temp_dir("exif-orientation");
    let cache = dir.join("thumbs");
    let source = dir.join("rotated.jpg");
    exif_orientation_jpeg(&source, 6);
    let bytes = std::fs::metadata(&source).unwrap().len();
    let (exif, captured_at) = media::read_exif(&source);
    assert_eq!(exif.orientation, 6);
    assert!(captured_at.is_none());
    let (_thumb, width, height) =
        ensure_thumb(&source, &cache, 1, bytes, exif.orientation).unwrap();
    assert_eq!((width, height), (10, 20));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn new_formats_generate_thumbnails_and_keep_dimensions() {
    let dir = temp_dir("new-formats");
    let cache = dir.join("thumbs");
    let tiff = dir.join("sample.tiff");
    let ico = dir.join("sample.ico");
    let qoi = dir.join("sample.qoi");
    let exr = dir.join("sample.exr");
    image::RgbImage::from_fn(48, 32, |x, y| {
        image::Rgb([(x * 5) as u8, (y * 7) as u8, 90])
    })
    .save(&tiff)
    .unwrap();
    image::RgbaImage::from_fn(48, 32, |x, y| {
        image::Rgba([(x * 5) as u8, (y * 7) as u8, 90, 255])
    })
    .save(&ico)
    .unwrap();
    image::RgbaImage::from_fn(48, 32, |x, y| {
        image::Rgba([(x * 5) as u8, (y * 7) as u8, 90, 200])
    })
    .save(&qoi)
    .unwrap();
    image::Rgb32FImage::from_fn(48, 32, |x, y| {
        image::Rgb([x as f32 / 48.0, y as f32 / 32.0, 0.5])
    })
    .save(&exr)
    .unwrap();

    for path in [&tiff, &ico, &qoi, &exr] {
        let bytes = std::fs::metadata(path).unwrap().len();
        let (exif, _) = media::read_exif(path);
        let (thumb, width, height) =
            ensure_thumb(path, &cache, 1, bytes, exif.orientation).unwrap();
        assert_eq!((width, height), (48, 32), "{}", path.display());
        let thumb = thumb.unwrap();
        assert!(thumb.exists(), "{}", path.display());
        let (thumb_width, thumb_height) = image::ImageReader::open(&thumb)
            .unwrap()
            .with_guessed_format()
            .unwrap()
            .into_dimensions()
            .unwrap();
        // `thumbnail` fills the 512 box even for small sources, keeping 3:2.
        assert_eq!((thumb_width, thumb_height), (512, 341));
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 最小合法 PSD：文件头 + 三个空区块 + 未压缩平面数据；`planes` 为空即截断样本。
fn write_test_psd(
    path: &Path,
    width: u32,
    height: u32,
    channels: u16,
    mode: u16,
    planes: &[Vec<u8>],
) {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"8BPS");
    bytes.extend_from_slice(&1u16.to_be_bytes());
    bytes.extend_from_slice(&[0u8; 6]);
    bytes.extend_from_slice(&channels.to_be_bytes());
    bytes.extend_from_slice(&height.to_be_bytes());
    bytes.extend_from_slice(&width.to_be_bytes());
    bytes.extend_from_slice(&8u16.to_be_bytes());
    bytes.extend_from_slice(&mode.to_be_bytes());
    for _ in 0..3 {
        bytes.extend_from_slice(&0u32.to_be_bytes());
    }
    bytes.extend_from_slice(&0u16.to_be_bytes());
    for plane in planes {
        bytes.extend_from_slice(plane);
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, bytes).unwrap();
}

fn solid_plane(width: u32, height: u32, value: u8) -> Vec<u8> {
    vec![value; (width * height) as usize]
}

fn psd_rgb_planes(width: u32, height: u32) -> Vec<Vec<u8>> {
    let mut red = Vec::with_capacity((width * height) as usize);
    let mut green = Vec::with_capacity((width * height) as usize);
    for y in 0..height {
        for x in 0..width {
            red.push((x * 2 % 256) as u8);
            green.push((y * 3 % 256) as u8);
        }
    }
    vec![red, green, solid_plane(width, height, 60)]
}

fn no_temp_png(cache: &Path) -> bool {
    std::fs::read_dir(cache)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .all(|entry| !entry.file_name().to_string_lossy().ends_with(".ffmpeg.png"))
        })
        .unwrap_or(true)
}

#[test]
fn psd_scan_generates_thumbnail_and_dimensions() {
    if !ffmpeg::available() {
        return;
    }
    let (base, lib, state) = test_state("psd-scan");
    let source = lib.join("sample.psd");
    write_test_psd(&source, 96, 64, 3, 3, &psd_rgb_planes(96, 64));

    state.scan_blocking(true).unwrap();
    let summary = state.scan_summary().unwrap();
    assert_eq!(summary.files, 1);
    assert_eq!(summary.imported, 1);
    assert_eq!(summary.failed, 0);

    let assets = state.shared.lock().unwrap().assets.clone();
    let snapshot = assets.read().unwrap();
    assert_eq!(snapshot.len(), 1);
    let asset = &snapshot[0];
    assert_eq!((asset.width, asset.height), (96, 64));
    assert_eq!(asset.sha1.as_deref().map(str::len), Some(40));
    assert!(asset.phash.is_none());
    let thumb = asset.thumb.clone().expect("PSD thumbnail");
    let (thumb_width, thumb_height) = image::ImageReader::open(&thumb)
        .unwrap()
        .with_guessed_format()
        .unwrap()
        .into_dimensions()
        .unwrap();
    assert_eq!((thumb_width, thumb_height), (512, 341));
    assert!(no_temp_png(&base.join("data").join("thumbs")));
    drop(snapshot);
    drop(assets);
    drop(state);
    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn psd_cmyk_thumbnail_is_not_black() {
    if !ffmpeg::available() {
        return;
    }
    let dir = temp_dir("psd-cmyk");
    let cache = dir.join("thumbs");
    let source = dir.join("magenta.psd");
    // Photoshop 的 CMYK 平面是反相存储：0 = 100% 墨；这里得到纯品红。
    let planes = [
        solid_plane(32, 32, 255),
        solid_plane(32, 32, 0),
        solid_plane(32, 32, 255),
        solid_plane(32, 32, 255),
    ];
    write_test_psd(&source, 32, 32, 4, 4, &planes);
    let bytes = std::fs::metadata(&source).unwrap().len();
    let (thumb, width, height) = ensure_thumb(&source, &cache, 1, bytes, 1).unwrap();
    assert_eq!((width, height), (32, 32));
    let image = image::ImageReader::open(thumb.unwrap())
        .unwrap()
        .with_guessed_format()
        .unwrap()
        .decode()
        .unwrap()
        .to_rgb8();
    let pixel = image.get_pixel(256, 170);
    assert!(
        pixel[0] > 180 && pixel[1] < 100 && pixel[2] > 180,
        "CMYK conversion should stay magenta, got {pixel:?}"
    );
    assert!(no_temp_png(&cache));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn psd_alpha_uses_temp_png_without_leaving_files() {
    if !ffmpeg::available() {
        return;
    }
    let dir = temp_dir("psd-alpha");
    let cache = dir.join("thumbs");
    let source = dir.join("alpha.psd");
    let planes = [
        solid_plane(32, 32, 255),
        solid_plane(32, 32, 0),
        solid_plane(32, 32, 0),
        solid_plane(32, 32, 128),
    ];
    write_test_psd(&source, 32, 32, 4, 3, &planes);
    let bytes = std::fs::metadata(&source).unwrap().len();
    let (thumb, width, height) = ensure_thumb(&source, &cache, 1, bytes, 1).unwrap();
    assert_eq!((width, height), (32, 32));
    let image = image::ImageReader::open(thumb.unwrap())
        .unwrap()
        .with_guessed_format()
        .unwrap()
        .decode()
        .unwrap()
        .to_rgb8();
    let pixel = image.get_pixel(256, 256);
    // ffmpeg's psd decoder currently returns the opaque composite; alpha
    // must never fail the thumbnail or leave the intermediate PNG behind.
    assert!(pixel[0] > 180, "unexpected alpha composite: {pixel:?}");
    assert!(no_temp_png(&cache));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn psd_thumbnail_handles_unicode_and_long_paths() {
    if !ffmpeg::available() {
        return;
    }
    let dir = temp_dir("psd-unicode");
    let source = dir
        .join("图库 测试")
        .join("ニホンゴ")
        .join("a".repeat(60))
        .join("写真 サンプル 长路径.psd");
    assert!(source.as_os_str().len() > 150);
    write_test_psd(&source, 48, 32, 3, 3, &psd_rgb_planes(48, 32));
    let bytes = std::fs::metadata(&source).unwrap().len();
    let (thumb, width, height) = ensure_thumb(&source, &dir.join("thumbs"), 1, bytes, 1).unwrap();
    assert_eq!((width, height), (48, 32));
    assert!(thumb.unwrap().exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn corrupt_psd_is_indexed_without_blocking_scan() {
    let (base, lib, state) = test_state("psd-corrupt");
    let source = lib.join("broken.psd");
    write_test_psd(&source, 64, 64, 3, 3, &[]);

    state.scan_blocking(true).unwrap();
    let summary = state.scan_summary().unwrap();
    assert_eq!(summary.files, 1);
    assert_eq!(summary.imported, 1);

    let assets = state.shared.lock().unwrap().assets.clone();
    let snapshot = assets.read().unwrap();
    assert_eq!(snapshot.len(), 1);
    assert_eq!(snapshot[0].sha1.as_deref().map(str::len), Some(40));
    match snapshot[0].damage.as_deref() {
        Some(message) => assert!(
            message.contains("FFmpeg"),
            "PSD must stay a decoder dependency, not a corruption: {message}"
        ),
        None => assert!(ffmpeg::available()),
    }
    drop(snapshot);
    drop(assets);
    drop(state);
    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn qoi_alpha_flattens_onto_white() {
    let dir = temp_dir("qoi-alpha");
    let cache = dir.join("thumbs");
    let source = dir.join("alpha.qoi");
    image::RgbaImage::from_pixel(32, 32, image::Rgba([255, 0, 0, 128]))
        .save(&source)
        .unwrap();
    let bytes = std::fs::metadata(&source).unwrap().len();
    let (thumb, _, _) = ensure_thumb(&source, &cache, 1, bytes, 1).unwrap();
    let thumb = thumb.unwrap();
    let image = image::ImageReader::open(&thumb)
        .unwrap()
        .with_guessed_format()
        .unwrap()
        .decode()
        .unwrap()
        .to_rgb8();
    let pixel = image.get_pixel(16, 16);
    assert!(
        pixel[0] > 200 && pixel[1] > 80 && pixel[2] > 80,
        "alpha should flatten to white, got {pixel:?}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn animated_webp_first_frame_is_used_by_image_and_ffmpeg() {
    let Some(ffmpeg) = ffmpeg::status() else {
        return;
    };
    let dir = temp_dir("animated-webp");
    let cache = dir.join("thumbs");
    let source = dir.join("animated.webp");
    let status = std::process::Command::new(&ffmpeg.path)
        .args([
            "-hide_banner",
            "-nostdin",
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "color=red:s=32x24:d=0.2",
            "-f",
            "lavfi",
            "-i",
            "color=blue:s=32x24:d=0.2",
            "-filter_complex",
            "[0:v][1:v]concat=n=2:v=1:a=0[v]",
            "-map",
            "[v]",
            "-loop",
            "0",
            "-c:v",
            "libwebp_anim",
        ])
        .arg(&source)
        .status()
        .unwrap();
    if !status.success() {
        eprintln!("ffmpeg build has no libwebp_anim encoder; skipping");
        std::fs::remove_dir_all(&dir).unwrap();
        return;
    }

    // `image` 的 WebP 解码器（fallback）与 ffmpeg 批处理都只取首帧。
    let bytes = std::fs::metadata(&source).unwrap().len();
    let (thumb, width, height) = ensure_thumb(&source, &cache, 1, bytes, 1).unwrap();
    assert_eq!((width, height), (32, 24));
    let pixel = image::ImageReader::open(thumb.unwrap())
        .unwrap()
        .with_guessed_format()
        .unwrap()
        .decode()
        .unwrap()
        .to_rgb8()
        .get_pixel(16, 12)
        .0;
    assert!(pixel[0] > 200 && pixel[2] < 80, "expected red: {pixel:?}");

    let target = dir.join("ffmpeg.jpg");
    let outcome = ffmpeg::generate_thumbnails(
        &[ThumbJob {
            source: source.clone(),
            target: target.clone(),
            alpha: true,
        }],
        &AtomicBool::new(false),
        &|_, _| {},
    );
    // n8.1.3 LGPL rejects animated WebP in the `webp` decoder
    // ("image data not found"), so the scan prefetch reports a failure and
    // `ensure_thumb` above is the fallback that actually produces the
    // first-frame thumbnail. A future ffmpeg that decodes it must keep
    // returning the first frame.
    if outcome.generated == 1 {
        let pixel = image::ImageReader::open(&target)
            .unwrap()
            .with_guessed_format()
            .unwrap()
            .decode()
            .unwrap()
            .to_rgb8()
            .get_pixel(16, 12)
            .0;
        assert!(pixel[0] > 200 && pixel[2] < 80, "expected red: {pixel:?}");
    } else {
        assert!(!target.exists());
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn animated_gif_thumbnail_uses_first_frame() {
    use image::Frame;
    use image::codecs::gif::GifEncoder;
    let dir = temp_dir("animated-gif");
    let cache = dir.join("thumbs");
    let source = dir.join("animated.gif");
    let first = image::RgbaImage::from_pixel(32, 24, image::Rgba([255, 0, 0, 255]));
    let second = image::RgbaImage::from_pixel(32, 24, image::Rgba([0, 0, 255, 255]));
    let file = std::fs::File::create(&source).unwrap();
    GifEncoder::new(file)
        .encode_frames(vec![Frame::new(first), Frame::new(second)])
        .unwrap();
    let bytes = std::fs::metadata(&source).unwrap().len();
    let (thumb, width, height) = ensure_thumb(&source, &cache, 1, bytes, 1).unwrap();
    assert_eq!((width, height), (32, 24));
    let image = image::ImageReader::open(thumb.unwrap())
        .unwrap()
        .with_guessed_format()
        .unwrap()
        .decode()
        .unwrap()
        .to_rgb8();
    let pixel = image.get_pixel(16, 12);
    assert!(
        pixel[0] > 200 && pixel[2] < 80,
        "expected the first (red) frame, got {pixel:?}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
#[ignore = "requires ffmpeg with AVIF support (for example KANALIB_FFMPEG=runtime/ffmpeg/bin/ffmpeg.exe)"]
fn avif_thumbnail_and_dimensions_come_from_ffmpeg() {
    let Some(ffmpeg) = ffmpeg::status() else {
        return;
    };
    let dir = temp_dir("avif");
    let cache = dir.join("thumbs");
    std::fs::create_dir_all(&cache).unwrap();
    let png = dir.join("sample.png");
    let source = dir.join("sample.avif");
    image::RgbImage::from_fn(96, 64, |x, y| {
        image::Rgb([(x * 2) as u8, (y * 3) as u8, 60])
    })
    .save(&png)
    .unwrap();
    let status = std::process::Command::new(&ffmpeg.path)
        .args(["-hide_banner", "-nostdin", "-v", "error", "-y", "-i"])
        .arg(&png)
        .args(["-frames:v", "1"])
        .arg(&source)
        .status()
        .unwrap();
    assert!(status.success(), "ffmpeg failed to create the AVIF sample");

    let bytes = std::fs::metadata(&source).unwrap().len();
    let target = thumb_target(&source, &cache, 1, bytes, 1);
    let outcome = ffmpeg::generate_thumbnails(
        &[ThumbJob {
            source: source.clone(),
            target: target.clone(),
            alpha: ffmpeg::alpha_source(&source),
        }],
        &AtomicBool::new(false),
        &|_, _| {},
    );
    assert_eq!(outcome.generated, 1);
    assert!(target.exists(), "ffmpeg should generate the AVIF thumbnail");

    let (thumb, width, height) = ensure_thumb(&source, &cache, 1, bytes, 1).unwrap();
    assert_eq!(thumb, Some(target));
    assert_eq!((width, height), (96, 64));
    let hashes = media::hash_file(&source).unwrap();
    assert_eq!(hashes.sha1.len(), 40);
    assert!(hashes.decode_error.is_none());
    std::fs::remove_dir_all(&dir).unwrap();
}

fn write_test_image(path: &Path, color: [u8; 3]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    image::RgbImage::from_pixel(4, 4, image::Rgb(color))
        .save(path)
        .unwrap();
}

/// F-040 测试样本落在 `<repo>/target/kanalib-video-tests`，不触碰真实图库。
fn video_test_state(tag: &str) -> (PathBuf, PathBuf, Arc<AppState>) {
    // 扫描会用 `absolute()` 归一化根目录（去掉 `..`），测试断言必须用同一形态的路径，
    // 否则入库路径与断言路径字符串不同。
    let base = std::path::absolute(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("target")
            .join("kanalib-video-tests")
            .join(format!(
                "{tag}-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            )),
    )
    .unwrap();
    let _ = std::fs::remove_dir_all(&base);
    let lib = base.join("lib");
    std::fs::create_dir_all(&lib).unwrap();
    let state = AppState::open_for_test(base.join("data"), Some(lib.clone()));
    (base, lib, state)
}

/// 用被测 ffmpeg 生成 2s 320×240 MPEG-4 样本；没有 ffmpeg 时返回 false。
fn write_video_sample(path: &Path) -> bool {
    let Some(ffmpeg) = ffmpeg::status() else {
        return false;
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    let status = std::process::Command::new(&ffmpeg.path)
        .args([
            "-hide_banner",
            "-nostdin",
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=320x240:rate=10:duration=2",
            "-c:v",
            "mpeg4",
        ])
        .arg(path)
        .status()
        .unwrap();
    assert!(
        status.success(),
        "ffmpeg failed to create the video sample {}",
        path.display()
    );
    true
}

#[test]
fn video_scan_persists_media_kind_duration_and_first_frame() {
    if !ffmpeg::available() || !ffmpeg::probe_available() {
        return;
    }
    let (base, lib, state) = video_test_state("video-scan");
    let clip = lib
        .join("图库 视频")
        .join("a".repeat(50))
        .join("サンプル clip.mp4");
    assert!(write_video_sample(&clip));
    let image = lib.join("photo.png");
    write_test_image(&image, [11, 22, 33]);
    state.rescan_root_blocking(lib.clone(), true).unwrap();

    let db = Db::open(&state.db_path()).unwrap();
    let video = db.load_asset(&clip).unwrap();
    assert_eq!(video.media_kind(), crate::model::MediaKind::Video);
    assert!(video.is_video());
    assert_eq!((video.width, video.height), (320, 240));
    assert!(video.phash.is_none(), "videos stay out of the pHash path");
    assert!(video.damage.is_none(), "a video is not a damaged image");

    let thumb = video.thumb.as_ref().expect("video first frame");
    assert!(thumb.exists());
    let (thumb_width, thumb_height) = image::ImageReader::open(thumb)
        .unwrap()
        .with_guessed_format()
        .unwrap()
        .into_dimensions()
        .unwrap();
    assert_eq!((thumb_width, thumb_height), (512, 384));

    let exif: media::ExifData = serde_json::from_str(&video.metadata_json).unwrap();
    assert_eq!(exif.codec, "mpeg4");
    let duration = exif
        .duration_secs
        .expect("duration written to metadata_json");
    assert!(
        (1.8..=2.2).contains(&duration),
        "unexpected duration {duration}"
    );

    let stored = db.stored_meta(&clip).unwrap().unwrap();
    assert_eq!(stored.media_kind, crate::model::MediaKind::Video);
    assert!(
        stored.is_unchanged(stored.mtime, stored.bytes),
        "video cache must not require a pHash"
    );
    assert_eq!(
        stored
            .content_if_current(stored.mtime, stored.bytes)
            .map(|hashes| hashes.phash),
        Some(0)
    );

    // 二次扫描：时长/编码从已落库的 metadata_json 复用，首帧缓存不重建。
    state.rescan_root_blocking(lib.clone(), true).unwrap();
    let db = Db::open(&state.db_path()).unwrap();
    let rescanned = db.load_asset(&clip).unwrap();
    let exif: media::ExifData = serde_json::from_str(&rescanned.metadata_json).unwrap();
    assert_eq!(exif.codec, "mpeg4");
    assert!(
        exif.duration_secs
            .is_some_and(|value| (1.8..=2.2).contains(&value))
    );
    assert_eq!(rescanned.thumb.as_deref(), Some(thumb.as_path()));

    // 图片路径回归：仍然有 pHash、media_kind 为 image。
    let image_asset = db.load_asset(&image).unwrap();
    assert_eq!(image_asset.media_kind(), crate::model::MediaKind::Image);
    assert!(image_asset.phash.is_some());
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn corrupt_video_keeps_hashes_and_media_kind_without_damage() {
    let (base, lib, state) = test_state("video-corrupt");
    let path = lib.join("broken.mp4");
    std::fs::write(&path, b"definitely not a video").unwrap();
    state.rescan_root_blocking(lib.clone(), true).unwrap();

    let db = Db::open(&state.db_path()).unwrap();
    let asset = db.load_asset(&path).unwrap();
    assert_eq!(asset.media_kind(), crate::model::MediaKind::Video);
    assert_eq!(asset.sha1.as_deref().map(str::len), Some(40));
    assert_eq!(asset.blake3.as_deref().map(str::len), Some(64));
    assert!(
        asset.damage.is_none(),
        "video must not be marked as a damaged image: {:?}",
        asset.damage
    );
    assert!(asset.thumb.is_none() || asset.thumb.as_ref().is_some_and(|thumb| thumb.exists()));
    assert_eq!(
        db.stored_meta(&path).unwrap().map(|meta| meta.media_kind),
        Some(crate::model::MediaKind::Video)
    );
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn watch_batch_indexes_a_new_video() {
    let (base, lib, state) = test_state("video-watch");
    state.rescan_root_blocking(lib.clone(), true).unwrap();
    let clip = lib.join("added.mp4");
    std::fs::write(&clip, b"video bytes for the watcher").unwrap();
    crate::watch::handle_watch_batch(&state, &lib, vec![clip.clone()]);

    let db = Db::open(&state.db_path()).unwrap();
    let asset = db.load_asset(&clip).unwrap();
    assert_eq!(asset.media_kind(), crate::model::MediaKind::Video);
    let shared = state.shared.lock().unwrap();
    let assets = shared.assets.read().unwrap();
    assert!(
        assets
            .iter()
            .any(|item| item.path == clip && item.is_video()),
        "watch event should add the video to the in-memory library"
    );
    drop(assets);
    drop(shared);
    let _ = std::fs::remove_dir_all(&base);
}

fn test_state(tag: &str) -> (PathBuf, PathBuf, Arc<AppState>) {
    let base = temp_dir(tag);
    let lib = base.join("lib");
    std::fs::create_dir_all(&lib).unwrap();
    let state = AppState::open_for_test(base.join("data"), Some(lib.clone()));
    (base, lib, state)
}

/// 精确重复组的成员路径（按成员路径排序，便于断言无过期路径）。
fn exact_group_paths(state: &Arc<AppState>) -> Vec<(String, Vec<PathBuf>)> {
    let shared = state.shared.lock().unwrap();
    shared
        .dedup
        .groups
        .iter()
        .map(|group| {
            (
                group.key.clone(),
                group
                    .assets
                    .iter()
                    .map(|asset| asset.path.clone())
                    .collect(),
            )
        })
        .collect()
}

#[test]
fn saved_searches_and_collections_stay_in_sync_with_shared_state() {
    use crate::model::DuplicateNameError;

    let (base, lib, state) = test_state("organization");
    for index in 0..2u8 {
        write_test_image(&lib.join(format!("{index}.png")), [index, 0, 0]);
    }
    state.rescan_root_blocking(lib.clone(), true).unwrap();
    let paths = state
        .shared
        .lock()
        .unwrap()
        .assets
        .read()
        .unwrap()
        .iter()
        .map(|asset| asset.path.clone())
        .collect::<Vec<_>>();
    assert_eq!(paths.len(), 2);

    let saved = state
        .save_saved_search_with_view(
            "收藏",
            &Filter::Favorites,
            "is:fav",
            &SavedSearchView {
                sort_key: "name".into(),
                ..SavedSearchView::default()
            },
        )
        .unwrap();
    let renamed = state.rename_saved_search(saved.id, "我的收藏").unwrap();
    assert_eq!(renamed.id, saved.id);
    assert_eq!(
        state.shared.lock().unwrap().saved_searches[0].name,
        "我的收藏"
    );
    let duplicate = state
        .save_saved_search("我的收藏", &Filter::All, "")
        .unwrap_err();
    assert!(duplicate.downcast_ref::<DuplicateNameError>().is_some());

    let updated = state
        .update_saved_search(
            saved.id,
            &Filter::Tag("风景".into()),
            "山",
            &SavedSearchView::default(),
        )
        .unwrap();
    assert_eq!(updated.id, saved.id);
    assert_eq!(updated.filter, Filter::Tag("风景".into()));
    state.set_saved_search_pinned(saved.id, true).unwrap();
    assert!(state.shared.lock().unwrap().saved_searches[0].pinned);

    let album = state.create_collection("旅行").unwrap();
    assert_eq!(state.add_assets_to_collection(album.id, &paths).unwrap(), 2);
    assert_eq!(state.collections().unwrap()[0].asset_count, 2);
    assert_eq!(state.collection_assets(album.id).unwrap().len(), 2);
    assert_eq!(state.asset_collections(&paths[0]).unwrap().len(), 1);
    assert_eq!(
        state
            .remove_assets_from_collection(album.id, &paths[..1])
            .unwrap(),
        1
    );
    assert_eq!(state.collections().unwrap()[0].asset_count, 1);

    // 移除来源：只清相册关系行，资产行与磁盘文件都不动。
    assert_eq!(state.remove_root(&lib).unwrap(), 2);
    assert_eq!(state.collections().unwrap()[0].asset_count, 0);
    assert!(lib.join("0.png").exists());
    assert!(lib.join("1.png").exists());
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn cross_source_move_preserves_tags_and_clears_pending_cleanup() {
    let (base, lib, state) = test_state("cross-source-move");
    let second = base.join("lib2");
    std::fs::create_dir_all(&second).unwrap();
    let old = lib.join("a.png");
    write_test_image(&old, [11, 22, 33]);
    state.scan_blocking(true).unwrap();
    state
        .add_tags(std::slice::from_ref(&old), "cross-keep")
        .unwrap();

    let moved = second.join("moved.png");
    std::fs::rename(&old, &moved).unwrap();
    state.add_roots(vec![second.clone()]).unwrap();
    state.scan_blocking(true).unwrap();

    let shared = state.shared.lock().unwrap();
    let assets = shared.assets.read().unwrap();
    assert_eq!(assets.len(), 1, "cross-source move must not duplicate rows");
    assert_eq!(assets[0].path, moved);
    assert_eq!(assets[0].library_root, second);
    assert!(
        assets[0]
            .all_tags()
            .any(|tag| tag.tag == "cross-keep" && tag.category == "manual")
    );
    assert!(
        shared
            .pending_cleanup
            .as_ref()
            .is_none_or(|pending| !pending.paths.contains(&old))
    );
    drop(assets);
    drop(shared);
    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn offline_source_watcher_recovers_when_directory_returns() {
    let base = temp_dir("watch-recover");
    let lib = base.join("lib");
    let state = AppState::open_for_test_with_watch(base.join("data"), Some(lib.clone()));

    let status = state.source_statuses().remove(0);
    assert!(!status.online);
    assert_eq!(
        status.error.as_ref().and_then(|error| error.key()),
        Some("notice.source.offline_watch_retry")
    );
    assert!(status.watch_retry);

    std::fs::create_dir_all(&lib).unwrap();
    state.retry_watchers_once();
    let status = state.source_statuses().remove(0);
    assert!(status.online);
    assert!(status.error.is_none());

    // 恢复的不只是状态：新事件必须真的被监听线程接收。
    let recovered = lib.join("recovered.png");
    write_test_image(&recovered, [7, 7, 7]);
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if state
            .shared
            .lock()
            .unwrap()
            .assets
            .read()
            .unwrap()
            .iter()
            .any(|asset| asset.path == recovered)
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "目录恢复后监听未自动恢复：{}",
            lib.display()
        );
        std::thread::sleep(Duration::from_millis(80));
    }

    state.stop_watching();
    drop(state);
    cleanup_dir(&base);
}

#[test]
fn runtime_watch_error_rebuilds_watcher_when_source_is_accessible() {
    let base = temp_dir("watch-runtime-recover");
    let lib = base.join("lib");
    std::fs::create_dir_all(&lib).unwrap();
    let state = AppState::open_for_test_with_watch(base.join("data"), Some(lib.clone()));

    // 运行中监听报错（网络盘断线等）：重试线程应丢弃旧句柄并重建 watcher。
    crate::watch::mark_source_error(
        &state,
        &lib,
        "文件监听错误：模拟断线；请手动重新扫描该来源".into(),
        true,
    );
    assert!(state.source_statuses().remove(0).error.is_some());
    state.retry_watchers_once();
    let status = state.source_statuses().remove(0);
    assert!(status.online);
    assert!(status.error.is_none(), "恢复后应清除监听错误");

    // 重建后的监听仍能接收真实事件。
    let recovered = lib.join("after-recover.png");
    write_test_image(&recovered, [9, 8, 7]);
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if state
            .shared
            .lock()
            .unwrap()
            .assets
            .read()
            .unwrap()
            .iter()
            .any(|asset| asset.path == recovered)
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "重建后的监听未接收事件：{}",
            lib.display()
        );
        std::thread::sleep(Duration::from_millis(80));
    }

    state.stop_watching();
    drop(state);
    cleanup_dir(&base);
}

#[test]
fn real_notify_indexes_renames_and_deletes_without_duplicates() {
    let base = temp_dir("notify-integration");
    let lib = base.join("lib");
    std::fs::create_dir_all(&lib).unwrap();
    let state = AppState::open_for_test_with_watch(base.join("data"), Some(lib.clone()));
    let deadline = Instant::now() + Duration::from_secs(30);
    let wait = |check: &dyn Fn() -> bool, label: &str| {
        while !check() {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for {label} under {}",
                lib.display()
            );
            std::thread::sleep(Duration::from_millis(80));
        }
    };

    // 连续写入形成事件批次，验证监听不会重复入库。
    for index in 0..60u8 {
        write_test_image(&lib.join(format!("burst-{index:02}.png")), [index, 40, 70]);
    }
    wait(
        &|| {
            let shared = state.shared.lock().unwrap();
            let assets = shared.assets.read().unwrap();
            assets.len() == 60
                && assets
                    .iter()
                    .map(|asset| &asset.path)
                    .collect::<HashSet<_>>()
                    .len()
                    == 60
        },
        "60 notify events",
    );

    let old = lib.join("burst-00.png");
    let renamed = lib.join("renamed.png");
    std::fs::rename(&old, &renamed).unwrap();
    wait(
        &|| {
            let shared = state.shared.lock().unwrap();
            let assets = shared.assets.read().unwrap();
            assets.len() == 60
                && assets.iter().any(|asset| asset.path == renamed)
                && !assets.iter().any(|asset| asset.path == old)
        },
        "rename event",
    );

    // Windows 上 watcher/缩略图读取可能短暂持有文件句柄，删除会返回 os error 32；
    // 在测试侧短暂重试，避免把真实的竞态误报成功能失败。
    let delete_deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match std::fs::remove_file(&renamed) {
            Ok(()) => break,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
            Err(_) if Instant::now() < delete_deadline => {
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(error) => panic!("remove renamed file: {error}"),
        }
    }
    wait(
        &|| {
            let shared = state.shared.lock().unwrap();
            let assets = shared.assets.read().unwrap();
            assets.len() == 59 && !assets.iter().any(|asset| asset.path == renamed)
        },
        "delete event",
    );

    state.stop_watching();
    drop(state);
    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn scan_filter_impact_batches_keep_and_remove_existing_assets() {
    let (base, lib, state) = test_state("scan-filter-impact");
    write_test_image(&lib.join("keep.png"), [1, 2, 3]);
    let excluded = lib.join("cache").join("skip.png");
    write_test_image(&excluded, [4, 5, 6]);
    state.scan_blocking(true).unwrap();
    assert_eq!(state.shared.lock().unwrap().counts.total(), 2);

    let config = ScanFilterConfig {
        exclude_globs: vec!["cache/**".into()],
        ..ScanFilterConfig::default()
    };
    let impact = state.scan_filter_indexed_impact(&lib, &config).unwrap();
    assert_eq!(impact.indexed, 2);
    assert_eq!(impact.excluded, vec![excluded.clone()]);
    assert_eq!(impact.kept, 1);

    // 保留：规则只影响后续扫描，已入库记录仍在。
    let applied = state
        .apply_scan_filter(&lib, config.clone(), ExcludedAssetAction::Keep)
        .unwrap();
    assert_eq!(applied.removed, 0);
    assert_eq!(state.shared.lock().unwrap().counts.total(), 2);
    assert_eq!(state.scan_filter(&lib), config);
    state.scan_blocking(true).unwrap();
    assert_eq!(state.shared.lock().unwrap().counts.total(), 2);

    // 移出：只删 DB/内存记录，磁盘文件保留；重扫不再导入。
    let applied = state
        .apply_scan_filter(&lib, config.clone(), ExcludedAssetAction::RemoveFromLibrary)
        .unwrap();
    assert_eq!(applied.removed, 1);
    assert_eq!(state.shared.lock().unwrap().counts.total(), 1);
    assert!(excluded.exists());
    state.scan_blocking(true).unwrap();
    assert_eq!(state.shared.lock().unwrap().counts.total(), 1);

    let invalid = ScanFilterConfig {
        exclude_globs: vec!["[".into()],
        ..ScanFilterConfig::default()
    };
    assert!(
        state
            .apply_scan_filter(&lib, invalid, ExcludedAssetAction::Keep)
            .is_err()
    );
    assert_eq!(state.scan_filter(&lib), config);
    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn remove_from_library_keeps_disk_file_and_rescan_skips_then_restores() {
    let (base, lib, state) = test_state("remove-ignore-path");
    let keep = lib.join("keep.png");
    let removed = lib.join("removed.png");
    write_test_image(&keep, [1, 2, 3]);
    write_test_image(&removed, [9, 8, 7]);
    state.scan_blocking(true).unwrap();
    state
        .add_tags(std::slice::from_ref(&removed), "gone-tag")
        .unwrap();

    let count = state
        .remove_from_library(std::slice::from_ref(&removed))
        .unwrap();
    assert_eq!(count, 1);
    // 只动 DB：磁盘文件必须原样保留。
    assert!(removed.exists());
    assert_eq!(state.shared.lock().unwrap().counts.total(), 1);
    assert!(state.ignore_rules().contains_path(&removed));
    assert!(
        state
            .setting(scan_filter::IGNORE_RULES_SETTING_KEY)
            .is_some()
    );

    // 重扫不会重新导入已忽略路径。
    state.scan_blocking(true).unwrap();
    assert_eq!(state.shared.lock().unwrap().counts.total(), 1);
    let summary = state.scan_summary().unwrap();
    assert_eq!(summary.skipped, 1);
    assert!(removed.exists());

    // 恢复后下一次重扫重新导入。
    assert_eq!(
        state
            .restore_ignored_paths(std::slice::from_ref(&removed))
            .unwrap(),
        1
    );
    assert!(!state.ignore_rules().contains_path(&removed));
    state.scan_blocking(true).unwrap();
    assert_eq!(state.shared.lock().unwrap().counts.total(), 2);
    assert!(
        state
            .shared
            .lock()
            .unwrap()
            .assets
            .read()
            .unwrap()
            .iter()
            .any(|asset| asset.path == removed)
    );
    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn hash_ignore_skips_same_content_copies_until_restored() {
    let (base, lib, state) = test_state("remove-ignore-hash");
    let original = lib.join("original.png");
    write_test_image(&original, [5, 6, 7]);
    state.scan_blocking(true).unwrap();

    state
        .remove_from_library_with_hash(std::slice::from_ref(&original))
        .unwrap();
    assert!(original.exists());
    let rules = state.ignore_rules();
    assert_eq!(rules.sha1.len(), 1);
    assert!(rules.contains_path(&original));

    // 同内容的新副本在哈希粒度上同样被跳过。
    let copy = lib.join("copy.png");
    std::fs::copy(&original, &copy).unwrap();
    state.scan_blocking(true).unwrap();
    assert_eq!(state.shared.lock().unwrap().counts.total(), 0);
    assert_eq!(state.scan_summary().unwrap().skipped, 1);

    state.restore_ignored_hashes(&rules.sha1).unwrap();
    assert!(state.ignore_rules().sha1.is_empty());
    state.scan_blocking(true).unwrap();
    // 原路径仍在路径忽略列表里，只有新副本会被导入。
    assert_eq!(state.shared.lock().unwrap().counts.total(), 1);
    assert!(
        state
            .shared
            .lock()
            .unwrap()
            .assets
            .read()
            .unwrap()
            .iter()
            .any(|asset| asset.path == copy)
    );
    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn ignored_glob_persists_and_blocks_scan_until_restored() {
    let (base, lib, state) = test_state("ignore-glob");
    write_test_image(&lib.join("keep.png"), [1, 1, 1]);
    write_test_image(&lib.join("cache").join("skip.png"), [2, 2, 2]);

    assert!(state.add_ignored_glob(&lib, "cache/**").unwrap());
    assert!(!state.add_ignored_glob(&lib, "cache/**").unwrap());
    assert!(
        state
            .setting(scan_filter::IGNORE_RULES_SETTING_KEY)
            .unwrap()
            .contains("cache/**")
    );
    state.scan_blocking(true).unwrap();
    assert_eq!(state.shared.lock().unwrap().counts.total(), 1);
    assert!(lib.join("cache").join("skip.png").exists());

    assert!(state.restore_ignored_glob(&lib, "cache/**").unwrap());
    state.scan_blocking(true).unwrap();
    assert_eq!(state.shared.lock().unwrap().counts.total(), 2);
    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn scan_summary_reports_imported_updated_and_skipped() {
    let (base, lib, state) = test_state("scan-summary");
    for index in 0..3u8 {
        write_test_image(&lib.join(format!("{index}.png")), [index, 20, 30]);
    }
    state.scan_blocking(true).unwrap();

    let summary = state.scan_summary().unwrap();
    assert_eq!(summary.files, 3);
    assert_eq!(summary.imported, 3);
    assert_eq!(summary.updated, 0);
    assert_eq!(summary.skipped, 0);
    assert_eq!(summary.removed, 0);
    assert_eq!(summary.failed, 0);
    assert_eq!(summary.sources.len(), 1);
    assert_eq!(summary.sources[0].root, lib);
    assert!(summary.elapsed_secs >= 0.0);

    let progress = state.scan_progress();
    assert_eq!(progress.phase, ScanPhase::Done);
    assert_eq!((progress.done, progress.total), (3, 3));
    assert_eq!(progress.source.as_deref(), Some(lib.as_path()));
    assert!(progress.eta_secs.is_none());

    // 暖库重扫：全部计入“跳过”，且耗时与吞吐字段仍然可用。
    state.scan_blocking(true).unwrap();
    let summary = state.scan_summary().unwrap();
    assert_eq!(summary.imported, 0);
    assert_eq!(summary.updated, 0);
    assert_eq!(summary.skipped, 3);
    assert!(summary.elapsed_secs >= 0.0);
    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn replacing_file_content_clears_derived_tags_but_keeps_manual_tags() {
    let (base, lib, state) = undo_state("content-replace", &["a.png"]);
    let a = lib.join("a.png");
    state
        .add_tags(std::slice::from_ref(&a), "keep_manual")
        .unwrap();
    set_auto_tags(
        &state,
        &a,
        &[TagHit {
            tag: "old_auto".into(),
            category: "general".into(),
            score: 0.9,
            vocab_index: None,
        }],
    );
    assert!(db_asset(&state, &a).tagged);

    // mtime 以秒落库，睡过整秒确保重写被识别为内容变化。
    std::thread::sleep(Duration::from_millis(1100));
    write_test_image(&a, [200, 10, 10]);
    state.scan_blocking(true).unwrap();

    let asset = db_asset(&state, &a);
    assert!(!asset.tagged, "replaced content must be tagged again");
    assert!(asset.tags.is_empty(), "stale auto tags must be cleared");
    assert_eq!(asset.rating, "");
    assert_eq!(asset.group, "");
    assert!(
        asset.manual_tags.iter().any(|tag| tag.tag == "keep_manual"),
        "manual tags belong to the path and stay"
    );
    cleanup_dir(&base);
}

#[test]
fn scan_summary_keeps_each_source_separate() {
    let (base, lib, state) = test_state("scan-summary-multi");
    let second = base.join("lib2");
    std::fs::create_dir_all(&second).unwrap();
    write_test_image(&lib.join("a.png"), [1, 0, 0]);
    write_test_image(&second.join("b.png"), [2, 0, 0]);
    state.add_roots(vec![second.clone()]).unwrap();
    state.scan_blocking(true).unwrap();

    let summary = state.scan_summary().unwrap();
    assert_eq!(summary.files, 2);
    assert_eq!(summary.imported, 2);
    assert_eq!(summary.sources.len(), 2);
    assert!(
        summary
            .sources
            .iter()
            .any(|source| source.root == lib && source.counts.discovered == 1)
    );
    assert!(
        summary
            .sources
            .iter()
            .any(|source| source.root == second && source.counts.discovered == 1)
    );
    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn scan_progress_reporter_throttles_updates_and_cancels_cleanly() {
    let (base, lib, state) = test_state("scan-progress");
    let mut reporter = ScanProgressReporter::new(&state, &lib, 2, 3);
    let discovering = state.scan_progress();
    assert_eq!(discovering.phase, ScanPhase::Discovering);
    assert_eq!((discovering.source_index, discovering.source_total), (2, 3));

    reporter.set_phase(ScanPhase::Hashing, 100);
    let file = lib.join("a.png");
    reporter.tick(1, Some(&file));
    // 阶段切换刚发布过，同一节流窗口内的逐文件推进不应再次写共享状态。
    assert_eq!(state.scan_progress().done, 0);
    reporter.tick(2, None);
    assert_eq!(state.scan_progress().done, 0);

    std::thread::sleep(SCAN_PROGRESS_INTERVAL + Duration::from_millis(30));
    reporter.tick(3, None);
    let progress = state.scan_progress();
    assert_eq!(progress.done, 3);
    assert_eq!(progress.total, 100);
    assert!(progress.eta_secs.is_some());

    reporter.cancelled();
    let progress = state.scan_progress();
    assert_eq!(progress.phase, ScanPhase::Done);
    assert!(progress.eta_secs.is_none());
    assert_eq!(progress.current, None);
    assert_eq!(state.shared.lock().unwrap().status, "已停止");
    drop(reporter);
    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn rescan_root_tracks_status_and_removes_confirmed_missing() {
    let (base, lib, state) = test_state("rescan-status");
    for index in 0..3u8 {
        write_test_image(&lib.join(format!("{index}.png")), [index, 0, 0]);
    }
    state.rescan_root_blocking(lib.clone(), true).unwrap();

    let statuses = state.source_statuses();
    assert_eq!(statuses.len(), 1);
    assert_eq!(statuses[0].root, lib);
    assert_eq!(statuses[0].asset_count, 3);
    assert_eq!(statuses[0].counts.discovered, 3);
    assert_eq!(statuses[0].counts.imported, 3);
    assert_eq!(statuses[0].counts.updated, 0);
    assert!(statuses[0].online);
    assert!(statuses[0].last_scan.is_some());
    assert!(statuses[0].error.is_none());
    assert_eq!(state.shared.lock().unwrap().counts.total(), 3);

    std::fs::remove_file(lib.join("1.png")).unwrap();
    state.rescan_root_blocking(lib.clone(), true).unwrap();

    let statuses = state.source_statuses();
    assert_eq!(statuses[0].asset_count, 2);
    assert_eq!(statuses[0].counts.discovered, 2);
    assert_eq!(statuses[0].counts.removed, 1);
    assert_eq!(state.shared.lock().unwrap().counts.total(), 2);
    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn confirm_pending_cleanup_rechecks_files_restored_after_scan() {
    let (base, lib, state) = test_state("cleanup-recheck");
    let keep = lib.join("keep.png");
    let gone = lib.join("gone.png");
    write_test_image(&keep, [1, 2, 3]);
    write_test_image(&gone, [4, 5, 6]);
    state.rescan_root_blocking(lib.clone(), true).unwrap();
    std::fs::remove_file(&gone).unwrap();
    {
        let mut shared = state.shared.lock().unwrap();
        shared.pending_cleanup = Some(PendingCleanup {
            roots: vec![lib.clone()],
            paths: [gone.clone(), keep.clone()].into_iter().collect(),
        });
    }

    assert_eq!(state.confirm_pending_cleanup().unwrap(), 1);
    let shared = state.shared.lock().unwrap();
    assert_eq!(shared.counts.total(), 1);
    assert!(
        shared
            .assets
            .read()
            .unwrap()
            .iter()
            .any(|asset| asset.path == keep),
        "file restored before confirmation must keep its record"
    );
    assert!(shared.status.contains("保留 1 张已恢复文件"));
    drop(shared);
    cleanup_dir(&base);
}

#[test]
fn rescan_root_preserves_tags_across_rename() {
    let (base, lib, state) = test_state("rescan-rename");
    let old = lib.join("old.png");
    write_test_image(&old, [10, 20, 30]);
    state.rescan_root_blocking(lib.clone(), true).unwrap();
    state
        .add_tags(std::slice::from_ref(&old), "keepme")
        .unwrap();

    let new = lib.join("new.png");
    std::fs::rename(&old, &new).unwrap();
    state.rescan_root_blocking(lib.clone(), true).unwrap();

    let shared = state.shared.lock().unwrap();
    let assets = shared.assets.read().unwrap();
    assert_eq!(assets.len(), 1);
    assert_eq!(assets[0].path, new);
    assert!(
        assets[0]
            .all_tags()
            .any(|tag| tag.tag == "keepme" && tag.category == "manual")
    );
    drop(assets);
    drop(shared);
    assert_eq!(state.source_statuses()[0].asset_count, 1);
    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn offline_source_rescan_keeps_records_and_marks_error() {
    let (base, lib, state) = test_state("offline");
    write_test_image(&lib.join("a.png"), [1, 2, 3]);
    state.rescan_root_blocking(lib.clone(), true).unwrap();

    std::fs::rename(&lib, base.join("offline")).unwrap();
    let error = state.rescan_root(lib.clone()).unwrap_err();
    assert!(format!("{error:#}").contains("不可访问"));

    let statuses = state.source_statuses();
    assert_eq!(statuses.len(), 1);
    assert!(!statuses[0].online);
    assert!(statuses[0].error.is_some());
    assert_eq!(statuses[0].asset_count, 1);
    assert_eq!(state.shared.lock().unwrap().counts.total(), 1);
    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn scan_filter_excludes_previews_persists_and_rescans() {
    let (base, lib, state) = test_state("scan-filter");
    write_test_image(&lib.join("keep.png"), [1, 2, 3]);
    write_test_image(&lib.join("cache").join("skip.png"), [4, 5, 6]);

    let config = ScanFilterConfig {
        exclude_globs: vec!["cache/**".into()],
        ..ScanFilterConfig::default()
    };
    let preview = state.preview_scan_filter(&lib, &config).unwrap();
    assert_eq!((preview.matched, preview.excluded), (1, 1));
    assert_eq!(preview.sample_excluded.len(), 1);

    state.set_scan_filter(&lib, config.clone()).unwrap();
    assert_eq!(state.scan_filter(&lib), config);
    let saved = state.setting("scan.filters").unwrap();
    assert!(saved.contains("cache/**"));

    state.scan_blocking(true).unwrap();
    assert_eq!(state.source_statuses()[0].asset_count, 1);
    assert_eq!(state.shared.lock().unwrap().counts.total(), 1);

    state
        .set_scan_filter(&lib, ScanFilterConfig::default())
        .unwrap();
    assert_eq!(state.scan_filter(&lib), ScanFilterConfig::default());
    state.scan_blocking(true).unwrap();
    assert_eq!(state.source_statuses()[0].asset_count, 2);
    assert_eq!(state.shared.lock().unwrap().counts.total(), 2);

    let invalid = ScanFilterConfig {
        exclude_globs: vec!["[".into()],
        ..ScanFilterConfig::default()
    };
    assert!(state.set_scan_filter(&lib, invalid).is_err());
    assert_eq!(state.scan_filter(&lib), ScanFilterConfig::default());
    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn watch_batch_adds_removes_and_restores_rename_tags() {
    let (base, lib, state) = test_state("watch-batch");
    let old = lib.join("a.png");
    write_test_image(&old, [1, 1, 1]);
    state.rescan_root_blocking(lib.clone(), true).unwrap();
    state
        .add_tags(std::slice::from_ref(&old), "keepme")
        .unwrap();

    // 重命名：只把新路径交给监听批处理，靠 SHA1 + 磁盘缺失恢复标签。
    let renamed = lib.join("b.png");
    std::fs::rename(&old, &renamed).unwrap();
    crate::watch::handle_watch_batch(&state, &lib, vec![renamed.clone()]);
    {
        let shared = state.shared.lock().unwrap();
        let assets = shared.assets.read().unwrap();
        assert_eq!(assets.len(), 1);
        assert_eq!(assets[0].path, renamed);
        assert!(
            assets[0]
                .all_tags()
                .any(|tag| tag.tag == "keepme" && tag.category == "manual")
        );
    }

    // 新增
    let added = lib.join("c.png");
    write_test_image(&added, [9, 9, 9]);
    crate::watch::handle_watch_batch(&state, &lib, vec![added.clone()]);
    assert!(
        state
            .shared
            .lock()
            .unwrap()
            .assets
            .read()
            .unwrap()
            .iter()
            .any(|asset| asset.path == added)
    );

    // 删除：确认缺失后只移除 DB/内存记录。
    std::fs::remove_file(&added).unwrap();
    crate::watch::handle_watch_batch(&state, &lib, vec![added.clone()]);
    assert!(
        !state
            .shared
            .lock()
            .unwrap()
            .assets
            .read()
            .unwrap()
            .iter()
            .any(|asset| asset.path == added)
    );
    assert_eq!(state.source_statuses()[0].asset_count, 1);
    assert!(base.join("lib").join("b.png").exists());
    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn watch_batch_refreshes_exact_groups_once_per_batch() {
    let (base, lib, state) = test_state("watch-dedup");
    let a = lib.join("a.png");
    write_test_image(&a, [12, 34, 56]);
    state.rescan_root_blocking(lib.clone(), true).unwrap();
    assert!(exact_group_paths(&state).is_empty());

    // 新增一个与已有文件完全相同的内容：批次结束立即成组。
    let b = lib.join("b.png");
    std::fs::copy(&a, &b).unwrap();
    let before = state.shared.lock().unwrap().dedup.exact_refresh_count;
    crate::watch::handle_watch_batch(&state, &lib, vec![b.clone()]);
    let groups = exact_group_paths(&state);
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].1, vec![a.clone(), b.clone()]);
    let sha1 = groups[0].0.clone();
    assert!(!sha1.is_empty());
    assert_eq!(
        state.shared.lock().unwrap().dedup.exact_refresh_count,
        before + 1,
        "单个新增批次只刷新一次"
    );

    // 同一批新增两张：仍然只刷新一次，不按文件重建。
    let c = lib.join("c.png");
    let d = lib.join("d.png");
    std::fs::copy(&a, &c).unwrap();
    std::fs::copy(&a, &d).unwrap();
    let before = state.shared.lock().unwrap().dedup.exact_refresh_count;
    crate::watch::handle_watch_batch(&state, &lib, vec![c.clone(), d.clone()]);
    assert_eq!(
        exact_group_paths(&state),
        vec![(
            sha1.clone(),
            vec![a.clone(), b.clone(), c.clone(), d.clone()]
        )]
    );
    assert_eq!(
        state.shared.lock().unwrap().dedup.exact_refresh_count,
        before + 1,
        "多文件批次也只刷新一次"
    );

    // 删除一张：组立即收缩，无过期成员。
    std::fs::remove_file(&c).unwrap();
    let before = state.shared.lock().unwrap().dedup.exact_refresh_count;
    crate::watch::handle_watch_batch(&state, &lib, vec![c.clone()]);
    assert_eq!(
        exact_group_paths(&state),
        vec![(sha1.clone(), vec![a.clone(), b.clone(), d.clone()])]
    );
    assert_eq!(
        state.shared.lock().unwrap().dedup.exact_refresh_count,
        before + 1
    );

    // 再删两张：只剩一个成员，过期组立即消失。
    std::fs::remove_file(&b).unwrap();
    std::fs::remove_file(&d).unwrap();
    crate::watch::handle_watch_batch(&state, &lib, vec![b.clone(), d.clone()]);
    assert!(exact_group_paths(&state).is_empty(), "不能残留过期去重组");
    assert_eq!(state.shared.lock().unwrap().counts.total(), 1);
    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn watch_batch_rename_updates_exact_group_paths_without_stale_member() {
    let (base, lib, state) = test_state("watch-dedup-rename");
    let a = lib.join("a.png");
    let b = lib.join("b.png");
    write_test_image(&a, [3, 4, 5]);
    std::fs::copy(&a, &b).unwrap();
    state.rescan_root_blocking(lib.clone(), true).unwrap();
    let groups = exact_group_paths(&state);
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].1, vec![a.clone(), b.clone()]);

    // 只把新路径交给监听批次：靠 SHA1 + 旧路径缺失恢复同一记录。
    let renamed = lib.join("renamed.png");
    std::fs::rename(&b, &renamed).unwrap();
    crate::watch::handle_watch_batch(&state, &lib, vec![renamed.clone()]);
    assert_eq!(
        exact_group_paths(&state),
        vec![(groups[0].0.clone(), vec![a.clone(), renamed.clone()])],
        "重命名后旧路径不得残留在去重组"
    );
    assert_eq!(state.shared.lock().unwrap().counts.total(), 2);
    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn watch_batch_cross_source_move_updates_exact_group_paths() {
    let (base, lib, state) = test_state("watch-dedup-cross-source");
    let second = base.join("lib2");
    std::fs::create_dir_all(&second).unwrap();
    state.add_roots(vec![second.clone()]).unwrap();
    let a = lib.join("a.png");
    let b = lib.join("b.png");
    write_test_image(&a, [21, 22, 23]);
    std::fs::copy(&a, &b).unwrap();
    state.rescan_root_blocking(lib.clone(), true).unwrap();
    let groups = exact_group_paths(&state);
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].1, vec![a.clone(), b.clone()]);

    let moved = second.join("moved.png");
    std::fs::rename(&a, &moved).unwrap();
    crate::watch::handle_watch_batch(&state, &second, vec![moved.clone()]);
    assert_eq!(
        exact_group_paths(&state),
        vec![(groups[0].0.clone(), vec![b.clone(), moved.clone()])],
        "跨来源移动后组内只保留新路径"
    );
    {
        let shared = state.shared.lock().unwrap();
        let assets = shared.assets.read().unwrap();
        assert_eq!(assets.len(), 2, "跨来源移动不能复制记录");
        assert!(assets.iter().any(|asset| asset.path == moved));
        assert!(!assets.iter().any(|asset| asset.path == a));
    }
    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn watch_batch_keeps_records_and_groups_when_source_offline() {
    let (base, lib, state) = test_state("watch-dedup-offline");
    let a = lib.join("a.png");
    let b = lib.join("b.png");
    write_test_image(&a, [31, 32, 33]);
    std::fs::copy(&a, &b).unwrap();
    state.rescan_root_blocking(lib.clone(), true).unwrap();
    let groups = exact_group_paths(&state);
    assert_eq!(groups.len(), 1);

    // 模拟网络盘/OneDrive 离线：整个来源目录不可见，事件只剩“缺失”。
    let offline = base.join("lib-offline");
    std::fs::rename(&lib, &offline).unwrap();
    let before = state.shared.lock().unwrap().dedup.exact_refresh_count;
    crate::watch::handle_watch_batch(&state, &lib, vec![a.clone(), b.clone()]);
    {
        let shared = state.shared.lock().unwrap();
        assert_eq!(
            shared.dedup.exact_refresh_count, before,
            "离线批次不得重建去重组"
        );
        assert_eq!(
            shared.assets.read().unwrap().len(),
            2,
            "来源离线/不可访问时绝不删除记录"
        );
        assert!(!shared.source_statuses[&lib].online);
        assert_eq!(
            shared.source_statuses[&lib]
                .error
                .as_ref()
                .and_then(|error| error.key()),
            Some("notice.source.offline_kept")
        );
        assert!(shared.source_statuses[&lib].watch_retry);
        assert!(
            shared
                .error
                .as_deref()
                .is_some_and(|error| error.starts_with("来源离线"))
        );
    }
    assert_eq!(exact_group_paths(&state), groups);

    // 目录恢复后下一批次把来源标回在线，记录与组保持不变。
    std::fs::rename(&offline, &lib).unwrap();
    crate::watch::handle_watch_batch(&state, &lib, vec![a.clone()]);
    {
        let shared = state.shared.lock().unwrap();
        assert!(shared.source_statuses[&lib].online);
        assert!(shared.source_statuses[&lib].error.is_none());
        assert!(shared.error.is_none());
    }
    assert_eq!(exact_group_paths(&state), groups);
    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn directory_rename_updates_exact_group_paths() {
    let (base, lib, state) = test_state("watch-dedup-dir-rename");
    let sub = lib.join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    let a = sub.join("a.png");
    let b = sub.join("b.png");
    write_test_image(&a, [41, 42, 43]);
    std::fs::copy(&a, &b).unwrap();
    state.rescan_root_blocking(lib.clone(), true).unwrap();
    assert_eq!(exact_group_paths(&state).len(), 1);

    // 平台补发文件级事件时，同一批次内两张新路径各自接管旧记录。
    let sub2 = lib.join("sub2");
    std::fs::rename(&sub, &sub2).unwrap();
    let moved_a = sub2.join("a.png");
    let moved_b = sub2.join("b.png");
    crate::watch::handle_watch_batch(&state, &lib, vec![moved_a.clone(), moved_b.clone()]);
    let groups = exact_group_paths(&state);
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].1, vec![moved_a.clone(), moved_b.clone()]);

    // 平台只发目录事件时监听层忽略，下一次扫描对账恢复路径且组不留旧路径。
    let sub3 = lib.join("sub3");
    std::fs::rename(&sub2, &sub3).unwrap();
    state.rescan_root_blocking(lib.clone(), true).unwrap();
    assert_eq!(
        exact_group_paths(&state)[0].1,
        vec![sub3.join("a.png"), sub3.join("b.png")]
    );
    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn excluded_existing_file_is_not_treated_as_rename_source() {
    let (base, lib, state) = test_state("filter-rename");
    let old = lib.join("old.png");
    write_test_image(&old, [7, 8, 9]);
    state.rescan_root_blocking(lib.clone(), true).unwrap();
    state
        .add_tags(std::slice::from_ref(&old), "keepme")
        .unwrap();

    let filter = ScanFilterConfig {
        exclude_globs: vec!["old.png".into()],
        ..ScanFilterConfig::default()
    };
    state.set_scan_filter(&lib, filter).unwrap();

    // 与 old.png 内容相同的 new.png：old.png 只是被排除，仍在磁盘上，
    // 不能被当成“已迁移”的旧路径而搬走标签。
    let new = lib.join("new.png");
    std::fs::copy(&old, &new).unwrap();
    state.rescan_root_blocking(lib.clone(), true).unwrap();

    let shared = state.shared.lock().unwrap();
    let assets = shared.assets.read().unwrap();
    assert_eq!(assets.len(), 2);
    let old_asset = assets.iter().find(|asset| asset.path == old).unwrap();
    assert!(
        old_asset
            .all_tags()
            .any(|tag| tag.tag == "keepme" && tag.category == "manual")
    );
    let new_asset = assets.iter().find(|asset| asset.path == new).unwrap();
    assert!(!new_asset.all_tags().any(|tag| tag.tag == "keepme"));
    drop(assets);
    drop(shared);
    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn backup_plan_persists_and_scheduler_runs_once_per_interval() {
    let (base, _lib, state) = test_state("backup-plan");
    assert!(
        state.run_scheduled_backup().unwrap().is_none(),
        "disabled default plan must not back up"
    );
    let plan = BackupPlan {
        enabled: true,
        frequency: crate::backup::BackupFrequency::Daily,
        keep_files: 3,
        keep_days: None,
    };
    state.set_backup_plan(&plan).unwrap();
    let stored = Db::open(&state.db_path)
        .unwrap()
        .setting(backup::BACKUP_PLAN_KEY)
        .unwrap();
    assert!(stored.is_some(), "plan should be stored in settings JSON");
    assert_eq!(state.backup_plan(), plan);

    let first = state.run_scheduled_backup().unwrap();
    assert!(
        first.is_some(),
        "enabled plan with no backup should run now"
    );
    let status = state.backup_status();
    assert!(status.last_path.is_some());
    assert!(status.last_at.is_some());
    assert!(status.next_due.is_some());
    assert!(
        state.run_scheduled_backup().unwrap().is_none(),
        "second tick must wait for the daily interval"
    );
    drop(state);
    cleanup_dir(&base);
}

#[test]
fn scheduled_backup_skips_while_scanning_or_tagging() {
    let (base, _lib, state) = test_state("backup-skip");
    let dir = backup::ensure_backups_dir(&state.data_dir()).unwrap();
    std::fs::write(dir.join("kanalib-20200101-000000.db"), b"old").unwrap();
    let plan = BackupPlan {
        enabled: true,
        keep_files: 5,
        ..Default::default()
    };
    state.set_backup_plan(&plan).unwrap();

    state.shared.lock().unwrap().scanning = true;
    assert!(state.run_scheduled_backup().unwrap().is_none());
    assert!(
        state
            .backup_status()
            .skipped_reason
            .as_deref()
            .is_some_and(|reason| reason.contains("扫描"))
    );
    state.shared.lock().unwrap().scanning = false;

    *state.tag_worker.lock().unwrap() = true;
    assert!(state.run_scheduled_backup().unwrap().is_none());
    assert!(
        state
            .backup_status()
            .skipped_reason
            .as_deref()
            .is_some_and(|reason| reason.contains("打标"))
    );
    *state.tag_worker.lock().unwrap() = false;

    assert!(state.run_scheduled_backup().unwrap().is_some());
    assert!(state.backup_status().skipped_reason.is_none());
    drop(state);
    cleanup_dir(&base);
}

#[test]
fn backup_now_rejects_scanning_and_writes_when_idle() {
    let (base, _lib, state) = test_state("backup-now");
    state.shared.lock().unwrap().scanning = true;
    let error = state.backup_now().unwrap_err().to_string();
    assert!(error.contains("扫描"), "{error}");
    state.shared.lock().unwrap().scanning = false;

    let report = state.backup_now().unwrap();
    assert!(report.integrity_ok);
    assert!(report.destination.is_file());
    drop(state);
    cleanup_dir(&base);
}

#[test]
fn restore_backup_rejects_scanning_or_tagging() {
    let base = temp_dir("restore-busy");
    let data_root = base.join("data");
    let db_path = data_root.join(".kanalib").join("kanalib.db");
    {
        let db = Db::open(&db_path).unwrap();
        db.set_setting("k", "v").unwrap();
    }
    let candidate = base.join("candidate.db");
    {
        let db = Db::open(&candidate).unwrap();
        db.set_setting("k", "restored").unwrap();
    }
    let state = AppState::open_for_test(data_root.clone(), None);
    state.shared.lock().unwrap().scanning = true;
    let error = state.restore_backup(&candidate).unwrap_err().to_string();
    assert!(error.contains("扫描"), "{error}");
    state.shared.lock().unwrap().scanning = false;

    *state.tag_worker.lock().unwrap() = true;
    let error = state.restore_backup(&candidate).unwrap_err().to_string();
    assert!(error.contains("打标"), "{error}");
    *state.tag_worker.lock().unwrap() = false;
    assert!(backup::pending_restore(&state.data_dir()).is_none());
    drop(state);
    cleanup_dir(&base);
}

#[test]
fn restore_stages_then_applies_on_next_open_with_safety_backup() {
    let base = temp_dir("restore-open");
    let data_root = base.join("data");
    let db_path = data_root.join(".kanalib").join("kanalib.db");
    {
        let db = Db::open(&db_path).unwrap();
        db.set_setting("k", "v").unwrap();
        db.set_setting("library.local_roots", "[]").unwrap();
    }
    let candidate = base.join("candidate.db");
    {
        let db = Db::open(&candidate).unwrap();
        db.set_setting("k", "restored").unwrap();
        db.set_setting("library.local_roots", "[]").unwrap();
    }
    let state = AppState::open_for_test(data_root.clone(), None);
    let report = state.restore_backup(&candidate).unwrap();
    assert!(report.requires_restart);
    let safety = report.safety_backup.clone().unwrap();
    assert!(safety.is_file(), "safety backup should exist");
    // 运行中不替换，当前库保持旧数据。
    assert_eq!(
        Db::open(&db_path).unwrap().setting("k").unwrap().as_deref(),
        Some("v")
    );
    assert!(backup::pending_restore(&state.data_dir()).is_some());
    drop(state);

    let state = AppState::open_for_test(data_root.clone(), None);
    assert!(
        state.shared.lock().unwrap().status.contains("已应用备份"),
        "startup should report the applied backup"
    );
    assert_eq!(
        Db::open(&state.db_path())
            .unwrap()
            .setting("k")
            .unwrap()
            .as_deref(),
        Some("restored")
    );
    assert!(backup::pending_restore(&state.data_dir()).is_none());
    assert_eq!(
        Db::open(&safety).unwrap().setting("k").unwrap().as_deref(),
        Some("v")
    );
    drop(state);
    cleanup_dir(&base);
}

#[test]
fn protected_glob_skips_batch_and_blocks_single_group() {
    let (base, lib, state) = test_state("protected-glob");
    let a = lib.join("a.png");
    let b = lib.join("b.png");
    write_test_image(&a, [1, 2, 3]);
    write_test_image(&b, [1, 2, 3]);
    state.rescan_root_blocking(lib.clone(), true).unwrap();

    let (key, keeper, duplicate) = {
        let shared = state.shared.lock().unwrap();
        let group = shared
            .dedup
            .groups
            .iter()
            .find(|group| group.member_count == 2)
            .expect("exact duplicate group");
        let keeper = group.keeper.clone().unwrap();
        let duplicate = group
            .duplicate_paths()
            .into_iter()
            .next()
            .expect("duplicate path");
        (group.key.clone(), keeper, duplicate)
    };

    let preview = state.add_protected_entry("**/*.png").unwrap();
    assert_eq!((preview.matched, preview.total), (2, 2));
    let summary = state.trash_preselected().unwrap();
    assert_eq!(
        (summary.groups, summary.assets, summary.protected_skipped),
        (0, 0, 1)
    );
    assert!(
        state
            .shared
            .lock()
            .unwrap()
            .status
            .contains("跳过 1 个受保护组")
    );
    let error = state.trash_dedup_group(&key).unwrap_err();
    assert!(
        format!("{error:#}").contains("受保护路径"),
        "unexpected error: {error:#}"
    );
    assert!(keeper.is_file() && duplicate.is_file());

    // 移除 glob 后普通路径恢复原判定；不触发实际回收站写入。
    state.remove_protected_path(Path::new("**/*.png")).unwrap();
    let matcher = state
        .shared
        .lock()
        .unwrap()
        .dedup
        .protected_matcher()
        .clone();
    assert!(!matcher.is_protected(&keeper));
    assert_eq!(
        state.preview_protected_entry("**/*.jpg").unwrap().matched,
        0
    );
    assert!(keeper.is_file() && duplicate.is_file());
    drop(state);
    cleanup_dir(&base);
}

#[test]
fn read_only_local_source_is_protected_and_rejects_trash() {
    let base = temp_dir("read-only-local");
    let lib = base.join("lib");
    let archive = lib.join("archive");
    std::fs::create_dir_all(&archive).unwrap();
    let writable = lib.join("a.png");
    let read_only = archive.join("b.png");
    write_test_image(&writable, [4, 5, 6]);
    write_test_image(&read_only, [4, 5, 6]);

    let data = base.join("data");
    {
        let db = Db::open(&data.join(".kanalib").join("kanalib.db")).unwrap();
        db.upsert_source("local", "Archive", &archive.to_string_lossy(), "{}", true)
            .unwrap();
    }
    let state = AppState::open_for_test(data, Some(lib.clone()));
    state.rescan_root_blocking(lib.clone(), true).unwrap();

    let (key, keeper) = {
        let shared = state.shared.lock().unwrap();
        assert!(shared.dedup.is_protected(&read_only));
        assert!(!shared.dedup.is_protected(&writable));
        let group = shared
            .dedup
            .groups
            .iter()
            .find(|group| group.member_count == 2)
            .expect("cross-subdir duplicate group");
        (group.key.clone(), group.keeper.clone().unwrap())
    };
    assert_eq!(keeper, read_only, "只读来源应优先保留");

    assert!(state.set_dedup_keeper(&key, writable.clone(), GroupKind::Exact));
    let error = state.trash_dedup_group(&key).unwrap_err();
    assert!(
        format!("{error:#}").contains("本地只读来源"),
        "unexpected error: {error:#}"
    );
    assert!(writable.is_file() && read_only.is_file());
    drop(state);
    cleanup_dir(&base);
}

fn read_rgb(path: &Path) -> RgbImage {
    image::ImageReader::open(path)
        .unwrap()
        .with_guessed_format()
        .unwrap()
        .decode()
        .unwrap()
        .to_rgb8()
}

#[test]
fn v4_thumb_cache_invalidates_v3_files_without_reusing_them() {
    let dir = temp_dir("thumb-v4");
    let cache = dir.join("thumbs");
    std::fs::create_dir_all(&cache).unwrap();
    let source = dir.join("a.png");
    std::fs::write(&source, b"x").unwrap();
    let v4 = thumb_target(&source, &cache, 1, 2, 1);
    let v3_key = format!("v3-{}-{}-{}-{}", source.to_string_lossy(), 1, 2, "png");
    let v3_hash = blake3::hash(v3_key.as_bytes()).to_hex();
    let v3 = cache.join(format!("{}.jpg", &v3_hash.as_str()[..24]));
    std::fs::write(&v3, b"old").unwrap();
    let meta = StoredMeta {
        mtime: 1,
        mtime_ns: None,
        bytes: 2,
        sha1: Some("a".repeat(40)),
        blake3: Some("b".repeat(64)),
        phash: Some(1),
        width: 10,
        height: 10,
        thumb: v3.to_string_lossy().to_string(),
        captured_at: None,
        metadata_json: "{}".into(),
        exif_state: "done".into(),
        media_kind: crate::model::MediaKind::Image,
    };
    assert_ne!(v3, v4, "v4 key must differ from v3");
    assert!(
        !thumb_cache_current(&meta, &source, &cache, 1, 0, 2),
        "an existing v3 file must never satisfy the v4 cache check"
    );
    std::fs::write(&v4, b"new").unwrap();
    let meta = StoredMeta {
        thumb: v4.to_string_lossy().to_string(),
        ..meta
    };
    assert!(thumb_cache_current(&meta, &source, &cache, 1, 0, 2));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn thumbnails_and_viewer_previews_share_the_srgb_conversion() {
    let dir = temp_dir("color-consistency");
    let cache = dir.join("thumbs");
    let source = dir.join("p3.png");
    let p3 = color::test_support::display_p3_icc();
    let raw = RgbImage::from_pixel(256, 192, Rgb([200, 60, 20]));
    color::test_support::write_png_with_icc(&source, &raw, Some(&p3));
    let bytes = std::fs::metadata(&source).unwrap().len();
    let (thumb, width, height) = ensure_thumb(&source, &cache, 1, bytes, 1).unwrap();
    assert_eq!((width, height), (256, 192));
    let thumb = thumb.unwrap();
    let thumb_pixel = *read_rgb(&thumb).get_pixel(0, 0);
    assert!(
        thumb_pixel[0] > 210 && thumb_pixel[1] < 50,
        "P3 orange must be converted in the thumbnail, got {thumb_pixel:?}"
    );

    let preview_target = color::preview_target(&source, &cache, 1, bytes);
    assert_eq!(
        color::prepare_preview(&source, &preview_target).unwrap(),
        color::PreviewOutcome::Converted
    );
    let preview_pixel = *read_rgb(&preview_target).get_pixel(0, 0);
    for channel in 0..3 {
        assert!(
            thumb_pixel[channel].abs_diff(preview_pixel[channel]) <= 8,
            "thumbnail {thumb_pixel:?} and viewer preview {preview_pixel:?} must match"
        );
    }

    // Untagged images keep the historical bytes for both paths.
    let plain = dir.join("plain.png");
    color::test_support::write_png_with_icc(&plain, &raw, None);
    let plain_bytes = std::fs::metadata(&plain).unwrap().len();
    let (plain_thumb, _, _) = ensure_thumb(&plain, &cache, 1, plain_bytes, 1).unwrap();
    let plain_pixel = *read_rgb(&plain_thumb.unwrap()).get_pixel(0, 0);
    for channel in 0..3 {
        assert!(
            plain_pixel[channel].abs_diff(raw.get_pixel(0, 0)[channel]) <= 3,
            "untagged thumbnail must not change: {plain_pixel:?}"
        );
    }
    assert_eq!(
        color::prepare_preview(&plain, &cache.join("plain-preview.png")).unwrap(),
        color::PreviewOutcome::Unchanged
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn exif_only_adobe_rgb_hint_converts_thumbnails() {
    let dir = temp_dir("color-exif-adobe");
    let cache = dir.join("thumbs");
    let source = dir.join("adobe.png");
    let raw = RgbImage::from_pixel(64, 48, Rgb([200, 60, 20]));
    color::test_support::write_png_with_icc(&source, &raw, None);
    let bytes = std::fs::metadata(&source).unwrap().len();
    let (thumb, _, _) = ensure_thumb_with_hint(
        &source,
        &cache,
        1,
        bytes,
        1,
        color::ExifColorSpace::AdobeRgb,
    )
    .unwrap();
    let pixel = *read_rgb(&thumb.unwrap()).get_pixel(0, 0);
    assert!(
        pixel[0].abs_diff(200) > 5 || pixel[1].abs_diff(60) > 5,
        "EXIF-only Adobe RGB must be converted, got {pixel:?}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

fn undo_state(tag: &str, names: &[&str]) -> (PathBuf, PathBuf, Arc<AppState>) {
    let (base, lib, state) = test_state(tag);
    for (index, name) in names.iter().enumerate() {
        write_test_image(&lib.join(name), [index as u8 + 1, 2, 3]);
    }
    state.scan_blocking(true).unwrap();
    (base, lib, state)
}

fn db_asset(state: &Arc<AppState>, path: &Path) -> Asset {
    Db::open(&state.db_path())
        .unwrap()
        .load_asset(path)
        .unwrap()
}

fn memory_asset(state: &Arc<AppState>, path: &Path) -> Asset {
    let shared = state.shared.lock().unwrap();
    let assets = shared.assets.read().unwrap();
    assets
        .iter()
        .find(|asset| asset.path == path)
        .cloned()
        .unwrap()
}

fn set_auto_tags(state: &Arc<AppState>, path: &Path, tags: &[TagHit]) {
    let db = Db::open(&state.db_path()).unwrap();
    let mut asset = db.load_asset(path).unwrap();
    asset.tagged = true;
    asset.tags = tags.to_vec();
    if asset.group.is_empty() {
        asset.group = "测试".into();
    }
    if asset.rating.is_empty() {
        asset.rating = "S".into();
    }
    db.update_tags(&asset).unwrap();
    state
        .reload_after_tag_change(StatusMessage::plain("测试初始化"))
        .unwrap();
}

fn favorite_count(state: &Arc<AppState>) -> usize {
    state.shared.lock().unwrap().counts.view().favorites
}

#[test]
fn undo_favorite_batch_restores_mixed_before_values_and_counts() {
    let (base, lib, state) = undo_state("undo-favorite", &["a.png", "b.png"]);
    let a = lib.join("a.png");
    let b = lib.join("b.png");
    Db::open(&state.db_path())
        .unwrap()
        .set_favorite(std::slice::from_ref(&a), true)
        .unwrap();
    state
        .reload_after_tag_change(StatusMessage::plain("测试初始化"))
        .unwrap();
    assert_eq!(favorite_count(&state), 1);
    let revision = state.shared.lock().unwrap().revision;

    assert_eq!(
        state.set_favorite(&[a.clone(), b.clone()], false).unwrap(),
        2
    );
    assert_eq!(state.undo_depth(), 1);
    assert_eq!(state.peek_undo_label().as_deref(), Some("取消收藏"));
    assert!(!db_asset(&state, &a).favorite);
    assert!(!db_asset(&state, &b).favorite);
    assert_eq!(favorite_count(&state), 0);

    let outcome = state.undo_last().unwrap();
    assert_eq!(outcome.label, "取消收藏");
    assert_eq!(outcome.affected, 1, "只有 a 实际变化");
    assert!(db_asset(&state, &a).favorite);
    assert!(!db_asset(&state, &b).favorite);
    assert!(memory_asset(&state, &a).favorite);
    assert!(!memory_asset(&state, &b).favorite);
    assert_eq!(favorite_count(&state), 1);
    assert!(state.shared.lock().unwrap().revision > revision);
    assert!(!state.can_undo());
    assert_eq!(state.undo_depth(), 0);
    cleanup_dir(&base);
}

#[test]
fn undo_star_batch_restores_mixed_before_values() {
    let (base, lib, state) = undo_state("undo-star", &["a.png", "b.png"]);
    let a = lib.join("a.png");
    let b = lib.join("b.png");
    {
        let db = Db::open(&state.db_path()).unwrap();
        db.set_star(std::slice::from_ref(&a), 2).unwrap();
        db.set_star(std::slice::from_ref(&b), 5).unwrap();
    }
    state
        .reload_after_tag_change(StatusMessage::plain("测试初始化"))
        .unwrap();

    assert_eq!(state.set_star(&[a.clone(), b.clone()], 4).unwrap(), 2);
    assert_eq!(state.undo_depth(), 1);
    assert_eq!(state.peek_undo_label().as_deref(), Some("设置 4 星"));
    assert_eq!(db_asset(&state, &a).star, 4);
    assert_eq!(db_asset(&state, &b).star, 4);

    let outcome = state.undo_last().unwrap();
    assert_eq!(outcome.label, "设置 4 星");
    assert_eq!(outcome.affected, 2);
    assert_eq!(db_asset(&state, &a).star, 2);
    assert_eq!(db_asset(&state, &b).star, 5);
    assert_eq!(memory_asset(&state, &a).star, 2);
    assert_eq!(memory_asset(&state, &b).star, 5);
    assert_eq!(state.undo_depth(), 0);
    cleanup_dir(&base);
}

#[test]
fn undo_manual_tag_add_never_removes_same_name_auto_tag() {
    let (base, lib, state) = undo_state("undo-add-tag", &["a.png", "b.png"]);
    let a = lib.join("a.png");
    let b = lib.join("b.png");

    assert_eq!(state.add_tags(std::slice::from_ref(&b), "moon").unwrap(), 1);
    assert_eq!(
        state.add_tags(std::slice::from_ref(&a), "sunset").unwrap(),
        1
    );
    assert_eq!(state.undo_depth(), 2);
    assert_eq!(state.peek_undo_label().as_deref(), Some("添加标签 #sunset"));

    // 手工添加后，同一张图又有同名自动标签；撤销只能删 manual 行。
    set_auto_tags(
        &state,
        &a,
        &[TagHit {
            tag: "sunset".into(),
            category: "general".into(),
            score: 0.91,
            vocab_index: Some(3),
        }],
    );
    let outcome = state.undo_last().unwrap();
    assert_eq!(outcome.affected, 1);
    let asset = db_asset(&state, &a);
    assert!(asset.manual_tags.is_empty());
    let auto = asset
        .tags
        .iter()
        .find(|tag| tag.tag == "sunset")
        .expect("同名自动标签必须保留");
    assert_eq!(auto.category, "general");
    assert!((auto.score - 0.91).abs() < 1e-6);
    assert_eq!(auto.vocab_index, Some(3));
    assert!(state.search_paths("sunset").unwrap().contains(&a));
    let summary = state
        .list_tags()
        .unwrap()
        .into_iter()
        .find(|tag| tag.name == "sunset")
        .unwrap();
    assert_eq!((summary.count, summary.manual_count), (1, 0));

    assert_eq!(state.undo_last().unwrap().affected, 1);
    assert!(db_asset(&state, &b).manual_tags.is_empty());
    assert!(!state.search_paths("moon").unwrap().contains(&b));
    assert_eq!(state.undo_depth(), 0);
    cleanup_dir(&base);
}

#[test]
fn undo_tag_removal_restores_auto_and_manual_rows_exactly() {
    let (base, lib, state) = undo_state("undo-remove-tag", &["a.png"]);
    let a = lib.join("a.png");
    set_auto_tags(
        &state,
        &a,
        &[
            TagHit {
                tag: "long_hair".into(),
                category: "general".into(),
                score: 0.87,
                vocab_index: Some(9),
            },
            TagHit {
                tag: "dual".into(),
                category: "general".into(),
                score: 0.66,
                vocab_index: None,
            },
        ],
    );
    {
        let db = Db::open(&state.db_path()).unwrap();
        db.add_manual_tags(std::slice::from_ref(&a), "dual", "manual")
            .unwrap();
        db.add_manual_tags(std::slice::from_ref(&a), "solo_manual", "manual")
            .unwrap();
    }
    state
        .reload_after_tag_change(StatusMessage::plain("测试初始化"))
        .unwrap();

    // 自动标签单独移除：category/score/vocab_index 精确恢复。
    assert_eq!(
        state
            .remove_tags(std::slice::from_ref(&a), "long_hair")
            .unwrap(),
        1
    );
    assert_eq!(
        state.peek_undo_label().as_deref(),
        Some("移除标签 #long_hair")
    );
    assert!(!state.search_paths("long_hair").unwrap().contains(&a));
    assert_eq!(state.undo_last().unwrap().affected, 1);
    let restored = db_asset(&state, &a)
        .tags
        .into_iter()
        .find(|tag| tag.tag == "long_hair")
        .expect("long_hair 必须恢复");
    assert_eq!(restored.category, "general");
    assert!((restored.score - 0.87).abs() < 1e-6);
    assert_eq!(restored.vocab_index, Some(9));
    assert!(state.search_paths("long_hair").unwrap().contains(&a));
    let summary = state
        .list_tags()
        .unwrap()
        .into_iter()
        .find(|tag| tag.name == "long_hair")
        .unwrap();
    assert_eq!(summary.count, 1);

    // auto + manual 同名：两条 asset_tags 行都要按原 origin 恢复。
    assert_eq!(
        state.remove_tags(std::slice::from_ref(&a), "dual").unwrap(),
        1
    );
    assert!(
        !db_asset(&state, &a)
            .manual_tags
            .iter()
            .any(|tag| tag.tag == "dual")
    );
    assert!(
        !db_asset(&state, &a)
            .tags
            .iter()
            .any(|tag| tag.tag == "dual")
    );
    assert_eq!(state.undo_last().unwrap().affected, 1);
    let asset = db_asset(&state, &a);
    let auto = asset
        .tags
        .iter()
        .find(|tag| tag.tag == "dual")
        .expect("auto dual 必须恢复");
    assert!((auto.score - 0.66).abs() < 1e-6);
    let manual = asset
        .manual_tags
        .iter()
        .find(|tag| tag.tag == "dual")
        .expect("manual dual 必须恢复");
    assert!((manual.score - 1.0).abs() < 1e-6);
    let conn = rusqlite::Connection::open(state.db_path()).unwrap();
    let origins = conn
        .prepare(
            "SELECT at.origin, at.confidence FROM asset_tags at
             JOIN assets a ON a.id = at.asset_id
             JOIN tags t ON t.id = at.tag_id
             WHERE a.path = ?1 AND t.name = 'dual'
             ORDER BY at.origin",
        )
        .unwrap()
        .query_map([a.to_string_lossy().to_string()], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, f64>(1)?))
        })
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap();
    assert_eq!(origins.len(), 2);
    assert_eq!(origins[0].0, "auto");
    assert!((origins[0].1 - 0.66).abs() < 1e-6);
    assert_eq!(origins[1].0, "manual");
    assert!((origins[1].1 - 1.0).abs() < 1e-6);
    assert!(state.search_paths("dual").unwrap().contains(&a));

    // 仅 manual 的标签移除后也能恢复，且类别保持 manual。
    assert_eq!(
        state
            .remove_tags(std::slice::from_ref(&a), "solo_manual")
            .unwrap(),
        1
    );
    assert!(!state.search_paths("solo_manual").unwrap().contains(&a));
    assert_eq!(state.undo_last().unwrap().affected, 1);
    let manual = db_asset(&state, &a)
        .manual_tags
        .into_iter()
        .find(|tag| tag.tag == "solo_manual")
        .expect("solo_manual 必须恢复");
    assert_eq!(manual.category, "manual");
    assert!((manual.score - 1.0).abs() < 1e-6);
    assert!(state.search_paths("solo_manual").unwrap().contains(&a));
    assert_eq!(state.undo_depth(), 0);
    cleanup_dir(&base);
}

#[test]
fn batch_mutations_each_record_one_undo_entry_and_unwind_lifo() {
    let (base, lib, state) = undo_state("undo-batch", &["a.png", "b.png"]);
    let a = lib.join("a.png");
    let b = lib.join("b.png");
    let paths = [a.clone(), b.clone()];

    assert_eq!(state.set_favorite(&paths, true).unwrap(), 2);
    assert_eq!(state.undo_depth(), 1);
    assert_eq!(state.set_star(&paths, 3).unwrap(), 2);
    assert_eq!(state.undo_depth(), 2);
    assert_eq!(state.add_tags(&paths, "batch").unwrap(), 2);
    assert_eq!(state.undo_depth(), 3);
    assert_eq!(state.remove_tags(&paths, "batch").unwrap(), 2);
    assert_eq!(state.undo_depth(), 4);

    assert_eq!(state.undo_last().unwrap().affected, 2);
    assert!(
        db_asset(&state, &a)
            .manual_tags
            .iter()
            .any(|tag| tag.tag == "batch")
    );
    assert_eq!(state.undo_depth(), 3);
    assert_eq!(state.undo_last().unwrap().affected, 2);
    assert!(db_asset(&state, &a).manual_tags.is_empty());
    assert_eq!(state.undo_depth(), 2);
    assert_eq!(state.undo_last().unwrap().affected, 2);
    assert_eq!(db_asset(&state, &a).star, 0);
    assert_eq!(db_asset(&state, &b).star, 0);
    assert_eq!(state.undo_depth(), 1);
    assert_eq!(state.undo_last().unwrap().affected, 2);
    assert!(!db_asset(&state, &a).favorite);
    assert!(!db_asset(&state, &b).favorite);
    assert_eq!(state.undo_depth(), 0);
    cleanup_dir(&base);
}

#[test]
fn failed_or_noop_mutations_do_not_record_and_empty_undo_errors() {
    let (base, lib, state) = undo_state("undo-errors", &["a.png"]);
    let a = lib.join("a.png");
    let missing = lib.join("missing.png");

    let error = state.undo_last().unwrap_err();
    assert!(error.to_string().contains("没有可撤销的操作"));

    assert_eq!(
        state
            .set_favorite(std::slice::from_ref(&missing), true)
            .unwrap(),
        0
    );
    assert_eq!(
        state.set_star(std::slice::from_ref(&missing), 2).unwrap(),
        0
    );
    assert_eq!(
        state
            .add_tags(std::slice::from_ref(&a), "  ")
            .unwrap_err()
            .to_string(),
        "标签名不能为空"
    );
    assert_eq!(
        state.remove_tags(std::slice::from_ref(&a), "nope").unwrap(),
        0
    );
    assert_eq!(state.undo_depth(), 0);

    // 已是目标值 / 重复添加：返回行数但不算一次可撤销变化。
    assert_eq!(
        state.set_favorite(std::slice::from_ref(&a), false).unwrap(),
        1
    );
    assert_eq!(state.set_star(std::slice::from_ref(&a), 0).unwrap(), 1);
    assert_eq!(state.undo_depth(), 0);

    assert_eq!(state.add_tags(std::slice::from_ref(&a), "once").unwrap(), 1);
    assert_eq!(state.add_tags(std::slice::from_ref(&a), "once").unwrap(), 0);
    assert_eq!(state.undo_depth(), 1);
    assert_eq!(state.undo_last().unwrap().affected, 1);
    assert_eq!(state.undo_depth(), 0);
    cleanup_dir(&base);
}

#[test]
fn tag_mutations_resolve_aliases_before_memory_updates() {
    let (base, lib, state) = undo_state("tag-alias", &["a.png"]);
    let a = lib.join("a.png");
    let hit = TagHit {
        tag: "cat".into(),
        category: "animal".into(),
        score: 0.9,
        vocab_index: Some(3),
    };
    set_auto_tags(&state, &a, &[hit]);
    Db::open(&state.db_path())
        .unwrap()
        .rename_tag("cat", "feline")
        .unwrap();
    state
        .reload_after_tag_change(StatusMessage::plain("测试初始化"))
        .unwrap();
    assert!(
        memory_asset(&state, &a)
            .all_tags()
            .any(|tag| tag.tag == "feline")
    );

    // 规范标签已存在时，用旧别名添加不应产生重复的 manual 行。
    assert_eq!(state.add_tags(std::slice::from_ref(&a), "cat").unwrap(), 0);
    assert_eq!(state.undo_depth(), 0);
    let snapshots = Db::open(&state.db_path())
        .unwrap()
        .tag_snapshots(std::slice::from_ref(&a), "feline")
        .unwrap();
    assert_eq!(snapshots.len(), 1);
    assert_eq!(snapshots[0].origin, TagOrigin::Auto);

    // 用旧别名移除时，内存也必须同步移除规范名。
    assert_eq!(
        state.remove_tags(std::slice::from_ref(&a), "cat").unwrap(),
        1
    );
    assert!(
        memory_asset(&state, &a)
            .all_tags()
            .all(|tag| tag.tag != "feline")
    );
    assert_eq!(state.undo_last().unwrap().affected, 1);
    assert!(
        db_asset(&state, &a)
            .all_tags()
            .any(|tag| tag.tag == "feline")
    );
    cleanup_dir(&base);
}

#[test]
fn ingest_admin_token_reads_portable_file_across_credential_backends() {
    let dir = temp_dir("ingest-token");
    let state =
        AppState::open_for_test_with_credentials(dir.clone(), None, Credentials::in_memory());
    state
        .set_ingest_admin_token("  portable-admin-token  ")
        .unwrap();
    assert_eq!(
        state.ingest_admin_token().unwrap().as_deref(),
        Some("portable-admin-token")
    );
    assert!(dir.join(".kanalib").join("ingest-admin.token").is_file());

    // 另一个 Windows 账户看不到前一个账户的 Credential Manager，
    // 但共享便携数据目录，仍应读到同一份 token。
    let other =
        AppState::open_for_test_with_credentials(dir.clone(), None, Credentials::in_memory());
    assert_eq!(
        other.ingest_admin_token().unwrap().as_deref(),
        Some("portable-admin-token")
    );

    other.clear_ingest_admin_token().unwrap();
    assert!(other.ingest_admin_token().unwrap().is_none());
    cleanup_dir(&dir);
}
