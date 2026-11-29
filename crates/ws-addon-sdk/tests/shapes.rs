use serde_json::json;
use ws_addon_sdk::{Event, HostReply, HostRequest, Reply, ToolCommand, UiNode};

fn rt<T: serde::Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug>(v: T, j: serde_json::Value) {
    assert_eq!(serde_json::to_value(&v).unwrap(), j);
    assert_eq!(serde_json::from_value::<T>(j).unwrap(), v);
}

#[test]
fn events() {
    rt(
        Event::Init { api: 0, addon: "a".into(), settings: json!({"fields": []}), permissions: vec!["read:pages".into()] },
        json!({"type": "init", "api": 0, "addon": "a", "settings": {"fields": []}, "permissions": ["read:pages"]}),
    );
    rt(Event::PageOpened { manuscript: "m".into(), page: "p".into() }, json!({"type": "page_opened", "manuscript": "m", "page": "p"}));
    rt(Event::UiEvent { id: "x".into(), value: json!(3) }, json!({"type": "ui_event", "id": "x", "value": 3}));
    rt(Event::RecordChanged { collection: "c".into(), key: "k".into() }, json!({"type": "record_changed", "collection": "c", "key": "k"}));
    rt(Event::Shutdown, json!({"type": "shutdown"}));
}

#[test]
fn reply_defaults_and_nodes() {
    assert_eq!(serde_json::from_str::<Reply>("{}").unwrap(), Reply::default());
    let r = Reply {
        panel: Some(UiNode::Column { children: vec![UiNode::Heading { text: "h".into() }, UiNode::Stepper { id: "i".into(), label: "l".into(), value: 1, min: 0, max: 9 }] }),
        log: vec!["hi".into()],
        ..Reply::default()
    };
    rt(
        r,
        json!({"panel": {"kind": "column", "children": [
            {"kind": "heading", "text": "h"},
            {"kind": "stepper", "id": "i", "label": "l", "value": 1, "min": 0, "max": 9}]}, "log": ["hi"]}),
    );
    let with_cmd = Reply { commands: Some(vec![ToolCommand { id: "mark".into(), label: "Mark".into(), shortcut: Some("Ctrl+Alt+M".into()), context: None }]), ..Reply::default() };
    rt(with_cmd, json!({"commands": [{"id": "mark", "label": "Mark", "shortcut": "Ctrl+Alt+M"}]}));
    assert_eq!(serde_json::from_str::<Reply>(r#"{"panel": null, "log": []}"#).unwrap().commands, None, "replies without commands keep working");
    rt(UiNode::Row { children: vec![] }, json!({"kind": "row", "children": []}));
    rt(UiNode::Label { text: "t".into() }, json!({"kind": "label", "text": "t"}));
    rt(UiNode::Button { id: "b".into(), label: "L".into() }, json!({"kind": "button", "id": "b", "label": "L"}));
    rt(UiNode::Toggle { id: "t".into(), label: "L".into(), value: true }, json!({"kind": "toggle", "id": "t", "label": "L", "value": true}));
    rt(UiNode::TextInput { id: "t".into(), label: "L".into(), value: "v".into() }, json!({"kind": "text_input", "id": "t", "label": "L", "value": "v"}));
    rt(UiNode::Badge { text: "t".into(), tone: "ok".into() }, json!({"kind": "badge", "text": "t", "tone": "ok"}));
}

#[test]
fn host_messages() {
    rt(HostRequest { func: "log".into(), args: json!({"msg": "x"}) }, json!({"fn": "log", "args": {"msg": "x"}}));
    rt(HostReply::Ok(json!(1)), json!({"ok": 1}));
    rt(HostReply::Err("no".into()), json!({"err": "no"}));
}
