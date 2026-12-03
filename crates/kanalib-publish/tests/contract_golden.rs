//! AR-04：同一份 golden fixture 走「本地库 → 静态导出 → 分片」，
//! 断言导出端与 API/前端共享的字段完全一致。

use std::fs;
use std::path::{Path, PathBuf};

use kanalib_core::db::Db;
use kanalib_core::media::ContentHashes;
use kanalib_core::model::TagHit;
use kanalib_publish::{Options, run};
use serde_json::Value;

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        // 放在 target/tmp 下：与 Cargo 集成测试同盘，避免系统临时目录的
        // SQLite rename/CANTOPEN 限制影响契约用例。
        let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!(
            "kanalib-contract-{tag}-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir_all(&path).unwrap();
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn golden() -> Value {
    serde_json::from_str(include_str!("../../../fixtures/contract/item.golden.json"))
        .expect("golden fixture json")
}

fn phash_value(hex: &str) -> u64 {
    u64::from_str_radix(hex, 16).expect("16 hex phash")
}

#[test]
fn static_export_emits_the_shared_golden_item() {
    let golden = golden();
    let shared = golden["shared"].as_object().expect("shared object");
    let id = shared["id"].as_str().expect("id");
    let name = shared["n"].as_str().expect("name");
    let width = shared["w"].as_u64().expect("w") as u32;
    let height = shared["h"].as_u64().expect("h") as u32;

    let dir = TempDir::new("publish");
    let root = dir.path.join("lib");
    let thumbs = dir.path.join("thumbs");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&thumbs).unwrap();
    let original = root.join(name);
    image::RgbImage::from_fn(width, height, |x, y| {
        image::Rgb([(x % 251) as u8, (y % 241) as u8, 64])
    })
    .save(&original)
    .unwrap();
    let thumb = thumbs.join(format!(
        "{}-512.jpg",
        Path::new(name).file_stem().unwrap().to_string_lossy()
    ));
    fs::write(&thumb, b"contract-thumb").unwrap();

    let db_path = dir.path.join("kanalib.db");
    let db = Db::open(&db_path).unwrap();
    let bytes = fs::metadata(&original).unwrap().len();
    db.upsert_meta(
        &root.to_string_lossy(),
        &original,
        Some(&thumb),
        width,
        height,
        bytes,
        shared["mtime"].as_u64().expect("mtime"),
        &ContentHashes {
            sha1: id.to_string(),
            // core 只在 sha1 与 blake3 都合法时落库哈希/phash；契约 fixture 的
            // 稳定 id 走 sha1，blake3 只是满足成对校验。
            blake3: "b".repeat(64),
            phash: phash_value(shared["ph"].as_str().expect("ph")),
            decode_ok: true,
            decode_error: None,
        },
        false,
    )
    .unwrap();

    let mut asset = db.load_asset(&original).unwrap();
    asset.group = shared["g"].as_str().expect("g").to_string();
    asset.rating = shared["rt"].as_str().expect("rt").to_string();
    asset.tags = shared["tags"]
        .as_array()
        .expect("tags")
        .iter()
        .map(|tag| TagHit {
            tag: tag[0].as_str().unwrap().to_string(),
            category: tag[1].as_str().unwrap().to_string(),
            score: tag[2].as_f64().unwrap() as f32,
            vocab_index: None,
        })
        .collect();
    db.update_tags(&asset).unwrap();
    db.set_favorite(std::slice::from_ref(&original), true)
        .unwrap();
    db.set_star(
        std::slice::from_ref(&original),
        shared["st"].as_u64().expect("st") as u8,
    )
    .unwrap();
    drop(db);

    let out = dir.path.join("out");
    let stats = run(&Options {
        db_path,
        out_dir: out.clone(),
        roots: vec![root],
        tiers: false,
        with_originals: false,
        shard_size: 16,
        ..Options::default()
    })
    .unwrap();
    assert_eq!(stats.exported, 1);

    let index: Value = serde_json::from_slice(&fs::read(out.join("index.json")).unwrap()).unwrap();
    let shard_path = index["shards"][0]["path"].as_str().expect("shard path");
    let shard: Value = serde_json::from_slice(&fs::read(out.join(shard_path)).unwrap()).unwrap();
    let item = shard["items"].as_array().expect("shard items")[0].clone();

    assert_eq!(
        item,
        Value::Object(shared.clone()),
        "static export drifted from the shared golden item: {item}"
    );
}
