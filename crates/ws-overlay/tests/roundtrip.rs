use serde_json::json;
use ws_core::{Author, OverlayLayer, COLLECTION_OVERLAY};
use ws_overlay::{decode, encode, merge, OverlayCache};
use ws_store::{RecordWrite, Store};

fn layer(items: serde_json::Value, styles: serde_json::Value) -> OverlayLayer {
    let l: OverlayLayer = serde_json::from_value(json!({"label": "Trace", "width": 1000, "height": 800, "legend": "l", "styles": styles, "items": items})).unwrap();
    l.validate().unwrap();
    l
}

#[test]
fn encode_decode_round_trip_and_merge_rules() {
    let a = layer(json!([{"id": "a1", "class": "text", "pts": [-10, 2, 3, 50, 60, 4], "info": {"conf": 0.5}}, {"id": "a2", "class": "other", "pts": [1, 1, 1, 2, 2, 2, 3, 3, 3]}]), json!({"text": "#ff0000"}));
    let b = layer(json!([{"id": "b1", "class": "text", "pts": [900, 790, 7, 1010, 800, 2000]}]), json!({"text": "#00ff00", "x": "blue"}));
    let g = merge(&[("ink".into(), a, 3), ("ink.part2".into(), b, 1)]).unwrap();
    assert_eq!(g.n_items(), 3);
    assert_eq!(g.n_points(), 7);
    assert_eq!(g.meta.classes, ["text", "other"]);
    assert_eq!(g.meta.styles["text"], "#ff0000", "first part wins");
    assert_eq!(g.meta.styles["x"], "blue");
    assert_eq!(g.meta.parts, vec![("ink".to_string(), 3), ("ink.part2".to_string(), 1)]);
    assert_eq!(g.item_points(2).collect::<Vec<_>>(), vec![(900, 790, 7), (1010, 800, 2000)]);
    let bytes = encode(&g);
    assert_eq!(&bytes[..4], b"WSOV");
    assert_eq!(bytes[6] & 1, 1, "u16 coordinates");
    let back = decode(&bytes).unwrap();
    assert_eq!(back, g);
    let extra = back.extra().unwrap();
    assert_eq!(extra.ids, ["a1", "a2", "b1"]);
    assert!(extra.info[0].is_some() && extra.info[1].is_none());
    let lean = ws_overlay::without_extra(&bytes).unwrap();
    assert!(lean.len() < bytes.len());
    let lean_g = decode(&lean).unwrap();
    assert_eq!((lean_g.xy.clone(), lean_g.extra_json.len()), (g.xy.clone(), 0));
    assert_eq!(ws_overlay::extra_bytes(&bytes).unwrap(), &g.extra_json[..]);
    for cut in [0, 5, 20, bytes.len() - 1] {
        assert!(decode(&bytes[..cut]).is_err(), "cut at {cut}");
    }
}

#[test]
fn large_frames_fall_back_to_i32() {
    let l: OverlayLayer = serde_json::from_value(json!({"label": "L", "width": 90000, "height": 10, "items": [{"id": "a", "class": "c", "pts": [0, 0, 1, 89000, 5, 1]}]})).unwrap();
    let g = merge(&[("big".into(), l, 1)]).unwrap();
    let bytes = encode(&g);
    assert_eq!(bytes[6] & 1, 0);
    assert_eq!(decode(&bytes).unwrap().xy, vec![0, 0, 89000, 5]);
}

#[test]
fn cache_tracks_record_versions() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("t.db")).unwrap();
    let who = Author::Agent("t".into());
    let put = |name: &str, l: &OverlayLayer| {
        let key = OverlayLayer::key(name, "p1");
        store.put_record(&RecordWrite { collection: COLLECTION_OVERLAY, manuscript: "m", key: &key, page: Some("p1"), body: serde_json::to_value(l).unwrap() }, &who).unwrap();
    };
    let one = layer(json!([{"id": "a", "class": "t", "pts": [1, 2, 3, 4, 5, 6]}]), json!({}));
    put("ink", &one);
    put("ink.part2", &layer(json!([{"id": "b", "class": "t", "pts": [7, 8, 9, 10, 11, 12]}]), json!({})));
    let cache = OverlayCache::new(dir.path().join("cache"));
    let layers = OverlayCache::page_layers(&store, "m", "p1").unwrap();
    assert_eq!(layers.len(), 1);
    assert_eq!(layers[0].parts.len(), 2);
    let first = cache.load(&store, "m", "p1", "ink").unwrap().unwrap();
    assert_eq!(decode(&first.bytes).unwrap().n_items(), 2);
    let again = cache.load(&store, "m", "p1", "ink").unwrap().unwrap();
    assert_eq!(first.tag, again.tag);
    // a new version of a part: a new tag, the old file swept
    put("ink.part2", &layer(json!([{"id": "b", "class": "t", "pts": [7, 8, 9, 10, 11, 12]}, {"id": "c", "class": "t", "pts": [1, 1, 1, 2, 2, 2]}]), json!({})));
    let third = cache.load(&store, "m", "p1", "ink").unwrap().unwrap();
    assert_ne!(third.tag, first.tag);
    assert_eq!(decode(&third.bytes).unwrap().n_items(), 3);
    let files: Vec<_> = std::fs::read_dir(dir.path().join("cache/m/p1")).unwrap().flatten().collect();
    assert_eq!(files.len(), 1);
    assert!(cache.load(&store, "m", "p1", "nope").unwrap().is_none());
    assert!(cache.load(&store, "m", "p1", "../x").is_err());
}
