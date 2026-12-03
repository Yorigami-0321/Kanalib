//! AR-04：生产端（ingest 推送）必须与共享 golden fixture 的字段语义一致。

use kanalib_wall_model::{IngestBatch, WallItemDto};
use serde_json::Value;

fn fixture() -> Value {
    serde_json::from_str(include_str!("../../../fixtures/contract/item.golden.json"))
        .expect("golden fixture json")
}

#[test]
fn ingest_batch_converts_to_shared_golden_item() {
    let raw = fixture();
    let batch: IngestBatch =
        serde_json::from_value(raw["ingest"].clone()).expect("fixture is a valid IngestBatch");
    assert_eq!(batch.items.len(), 1);

    let actual =
        serde_json::to_value(WallItemDto::from(batch.items[0].item.clone())).expect("dto json");
    let shared = raw["shared"].as_object().expect("shared object");
    let extra = raw["api_extra"].as_object().expect("api_extra object");

    for (key, value) in shared.iter().chain(extra.iter()) {
        assert_eq!(
            actual.get(key),
            Some(value),
            "fixture field `{key}` drifted from wall-model conversion"
        );
    }
    assert_eq!(
        actual.as_object().unwrap().len(),
        shared.len() + extra.len(),
        "conversion emitted unexpected fields: {actual}"
    );
}
