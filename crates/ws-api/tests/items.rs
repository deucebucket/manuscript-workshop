//! Reading connections layer API: saved crop items, tags, per-item transforms,
//! and bidirectional item-to-item / item-to-page links.
mod common;

use axum::http::{Method, StatusCode};
use common::*;
use serde_json::json;

const PNG_1X1: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

#[tokio::test]
async fn item_crud_transforms_tags_and_bidirectional_links() {
    let fx = Fixture::new();
    // Add a second page f13v so we can test cross-page item & page links.
    fx.state
        .store
        .upsert_page(&ws_core::Page {
            manuscript: MS.into(),
            page: "f13v".into(),
            label: "f13v".into(),
            order: 2,
            image: ws_core::ImageVersion {
                sha256: SHA.into(),
                width: 1000,
                height: 1400,
                rel_path: format!("manuscripts/{MS}/source/0001-f1r.jpg"),
            },
        })
        .unwrap();

    let h = [(LOGIN_HEADER, LOGIN)];

    // 1. Save item A on PAGE tagged 'pod'
    let r = send(
        fx.browser(),
        Method::PUT,
        &format!("/api/manuscripts/{MS}/items/nymph-pod"),
        &h,
        Some(json!({
            "title": "Nymph held pod",
            "page": PAGE,
            "box": {"x": 0.2, "y": 0.3, "w": 0.12, "h": 0.14},
            "tags": ["pod", " held ", "POD"],
            "notes": "Crowned figure holding object",
            "transform": {"rotation": 0, "invert": false},
            "thumbnail": PNG_1X1
        })),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK, "{}", String::from_utf8_lossy(&r.body));
    let body = r.json();
    assert_eq!(body["key"], "nymph-pod");
    assert_eq!(body["page"], PAGE);
    assert_eq!(body["data"]["tags"], json!(["pod", "held"]));

    // 2. Save item B on f13v (pod plant)
    let r2 = send(
        fx.browser(),
        Method::PUT,
        &format!("/api/manuscripts/{MS}/items/f13v-pod-plant"),
        &h,
        Some(json!({
            "title": "Pod plant on f13v",
            "page": "f13v",
            "box": {"x": 0.4, "y": 0.15, "w": 0.25, "h": 0.3},
            "tags": ["pod", "botanical"],
            "thumbnail": PNG_1X1
        })),
    )
    .await;
    assert_eq!(r2.status, StatusCode::OK, "{}", String::from_utf8_lossy(&r2.body));

    // 3. Filter items by tag and by page
    let by_tag = browser_get(&fx, &format!("/api/manuscripts/{MS}/items?tag=pod")).await;
    assert_eq!(by_tag.status, StatusCode::OK);
    assert_eq!(by_tag.json().as_array().unwrap().len(), 2);

    let by_page = browser_get(&fx, &format!("/api/manuscripts/{MS}/items?page=f13v")).await;
    assert_eq!(by_page.status, StatusCode::OK);
    assert_eq!(by_page.json().as_array().unwrap().len(), 1);
    assert_eq!(by_page.json()[0]["key"], "f13v-pod-plant");

    // 4. Rotate & invert f13v item and verify persistence
    let r_rot = send(
        fx.browser(),
        Method::PUT,
        &format!("/api/manuscripts/{MS}/items/f13v-pod-plant"),
        &h,
        Some(json!({
            "title": "Pod plant on f13v",
            "page": "f13v",
            "box": {"x": 0.4, "y": 0.15, "w": 0.25, "h": 0.3},
            "tags": ["pod", "botanical"],
            "transform": {"rotation": 90, "invert": true, "mirror": false, "flip_v": false, "contrast": 1.2, "filter": "normal"},
            "thumbnail": PNG_1X1
        })),
    )
    .await;
    assert_eq!(r_rot.status, StatusCode::OK, "{}", String::from_utf8_lossy(&r_rot.body));
    let fetched = browser_get(&fx, &format!("/api/manuscripts/{MS}/items/f13v-pod-plant")).await;
    assert_eq!(fetched.status, StatusCode::OK);
    assert_eq!(fetched.json()["data"]["transform"]["rotation"], 90.0);
    assert_eq!(fetched.json()["data"]["transform"]["invert"], true);
    assert_eq!(fetched.json()["version"], 2);

    // 5. Create item-to-item link AND item-to-page link
    let lk1 = send(
        fx.browser(),
        Method::PUT,
        &format!("/api/manuscripts/{MS}/links/link-pod-pair"),
        &h,
        Some(json!({
            "from_kind": "item",
            "from_key": "nymph-pod",
            "to_kind": "item",
            "to_key": "f13v-pod-plant",
            "label": "pod vs held object"
        })),
    )
    .await;
    assert_eq!(lk1.status, StatusCode::OK, "{}", String::from_utf8_lossy(&lk1.body));

    let lk2 = send(
        fx.browser(),
        Method::PUT,
        &format!("/api/manuscripts/{MS}/links/link-item-page"),
        &h,
        Some(json!({
            "from_kind": "item",
            "from_key": "nymph-pod",
            "to_kind": "page",
            "to_key": "f13v",
            "label": "see botanical source"
        })),
    )
    .await;
    assert_eq!(lk2.status, StatusCode::OK, "{}", String::from_utf8_lossy(&lk2.body));

    // 6. Query links from BOTH directions
    let links_a = browser_get(&fx, &format!("/api/manuscripts/{MS}/links?item=nymph-pod")).await;
    assert_eq!(links_a.json().as_array().unwrap().len(), 2);

    let links_b = browser_get(&fx, &format!("/api/manuscripts/{MS}/links?item=f13v-pod-plant")).await;
    assert_eq!(links_b.json().as_array().unwrap().len(), 1);
    assert_eq!(links_b.json()[0]["data"]["label"], "pod vs held object");

    let links_p = browser_get(&fx, &format!("/api/manuscripts/{MS}/links?page=f13v")).await;
    assert_eq!(links_p.json().as_array().unwrap().len(), 1);

    // 7. Reject self-link
    let self_lk = send(
        fx.browser(),
        Method::PUT,
        &format!("/api/manuscripts/{MS}/links/bad-self"),
        &h,
        Some(json!({"from_kind": "item", "from_key": "nymph-pod", "to_kind": "item", "to_key": "nymph-pod", "label": "self"})),
    )
    .await;
    assert_eq!(self_lk.status, StatusCode::BAD_REQUEST);

    // 8. Deleting item removes its attached links too
    let del = send(fx.browser(), Method::DELETE, &format!("/api/manuscripts/{MS}/items/f13v-pod-plant"), &h, None).await;
    assert_eq!(del.status, StatusCode::NO_CONTENT);
    let links_after = browser_get(&fx, &format!("/api/manuscripts/{MS}/links?item=nymph-pod")).await;
    assert_eq!(links_after.json().as_array().unwrap().len(), 1);
    assert_eq!(links_after.json()[0]["key"], "link-item-page");
}
