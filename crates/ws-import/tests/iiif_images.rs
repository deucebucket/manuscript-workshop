//! The importer behind `ws import`, the web Add dialog and the native Add window asks the image
//! service for the full image, not the manifest's preview rendition.
mod common;
use common::*;
use serde_json::json;
use ws_import::{preview, MetadataEdits, PageSource};

fn manifest(base: &str) -> String {
    json!({"@context": "http://iiif.io/api/presentation/2/context.json", "@id": format!("{base}/m"), "@type": "sc:Manifest", "label": "Sized",
        "license": "https://creativecommons.org/publicdomain/mark/1.0/", "attribution": "Test",
        "sequences": [{"canvases": [{"@id": format!("{base}/c/1"), "label": "1r", "width": 320, "height": 400,
            "images": [{"resource": {"@id": format!("{base}/svc/p1/full/40,50/0/default.jpg"), "width": 40, "height": 50,
                "service": {"@context": "http://iiif.io/api/image/2/context.json", "@id": format!("{base}/svc/p1"),
                    "profile": "http://iiif.io/api/image/2/level2.json"}}}]}]}]})
    .to_string()
}

fn server() -> Server {
    serve(|base| {
        let mut r = Routes::new();
        r.insert("/m".into(), ("application/json".into(), manifest(base).into_bytes()));
        r.insert("/svc/p1/full/40,50/0/default.jpg".into(), ("image/jpeg".into(), image_bytes(40, 50, 1, image::ImageFormat::Jpeg)));
        r.insert("/svc/p1/full/full/0/default.jpg".into(), ("image/jpeg".into(), image_bytes(320, 400, 1, image::ImageFormat::Jpeg)));
        r.insert("/svc/p1/full/!160,200/0/default.jpg".into(), ("image/jpeg".into(), image_bytes(160, 200, 1, image::ImageFormat::Jpeg)));
        r
    })
}

#[test]
fn the_plan_names_the_size_that_will_be_fetched_and_the_import_stores_it() {
    let s = server();
    let env = env();
    let plan = preview(&format!("{}/m", s.base), &env.ctx.preview_ctx()).unwrap();
    // The page's size is the canvas's, not the preview rendition's 40x50.
    assert_eq!((plan.pages[0].width, plan.pages[0].height), (Some(320), Some(400)));
    assert!(plan.pages[0].service.is_some());
    assert_eq!(plan.pages[0].source, PageSource::Url(format!("{}/svc/p1/full/40,50/0/default.jpg", s.base)));
    assert!(plan.warnings.iter().all(|w| !w.contains("iiif_max_px")), "{:?}", plan.warnings);

    let id = ws_import::start(plan, MetadataEdits::default(), &env.ctx).unwrap();
    let st = done(id);
    let pages = env.store.list_pages(&st.slug).unwrap();
    assert_eq!((pages[0].image.width, pages[0].image.height), (320, 400));
    let prov: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(env.library.join(format!("manuscripts/{}/provenance.json", st.slug))).unwrap()).unwrap();
    assert_eq!(prov["pages"][0]["source_url"], format!("{}/svc/p1/full/full/0/default.jpg", s.base));
    assert_eq!(s.hit_count("/svc/p1/full/40,50/0/default.jpg"), 0, "the preview rendition is never fetched");
}

#[test]
fn the_cap_is_shown_in_the_plan_and_applied() {
    let s = server();
    let mut env = env();
    env.ctx.iiif_max_px = 200;
    let plan = preview(&format!("{}/m", s.base), &env.ctx.preview_ctx()).unwrap();
    assert_eq!((plan.pages[0].width, plan.pages[0].height), (Some(160), Some(200)));
    assert!(plan.warnings.iter().any(|w| w.contains("1 of 1 page image(s) are larger than the 200px limit")), "{:?}", plan.warnings);
    let id = ws_import::start(plan, MetadataEdits::default(), &env.ctx).unwrap();
    let st = done(id);
    let pages = env.store.list_pages(&st.slug).unwrap();
    assert_eq!((pages[0].image.width, pages[0].image.height), (160, 200));
}
