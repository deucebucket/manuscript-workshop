//! IIIF Presentation v2 and v3: descriptive metadata, and the lists a
//! collection holds.
use crate::plan::{CollectionEntry, Metadata};
use regex::Regex;
use serde_json::{Map, Value};
use std::sync::OnceLock;

fn strip_tags(s: &str) -> String {
    static TAG: OnceLock<Regex> = OnceLock::new();
    let t = TAG.get_or_init(|| Regex::new(r"<[^>]*>").unwrap()).replace_all(s, " ");
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Pick one language of a map `{"en": [..], "fr": [..]}`: English, then
/// "none", then the first.
fn lang_map(m: &Map<String, Value>) -> Option<String> {
    if let Some(s) = m.get("@value").and_then(Value::as_str) {
        return Some(s.to_string());
    }
    let key = m
        .keys()
        .find(|k| k.starts_with("en"))
        .or_else(|| m.keys().find(|k| k.as_str() == "none" || k.as_str() == "@none"))
        .or_else(|| m.keys().next())?;
    flatten_raw(&m[key])
}

/// An IIIF label or value of any shape (string, language map, list of
/// language-tagged values) as one string, markup removed.
pub(crate) fn flatten(v: &Value) -> Option<String> {
    let s = strip_tags(&flatten_raw(v)?);
    (!s.is_empty()).then_some(s)
}

/// [`flatten`], markup kept (a licence is often an `<a href>`).
fn flatten_raw(v: &Value) -> Option<String> {
    let s = match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Object(m) => lang_map(m)?,
        Value::Array(a) => {
            let tagged = a.iter().any(|x| x.get("@language").is_some());
            if tagged {
                let pick = a.iter().find(|x| x.get("@language").and_then(Value::as_str).is_some_and(|l| l.starts_with("en")));
                flatten_raw(pick.or(a.first())?)?
            } else {
                a.iter().filter_map(flatten_raw).collect::<Vec<_>>().join("; ")
            }
        }
        _ => return None,
    };
    (!s.trim().is_empty()).then_some(s)
}

fn field(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(flatten)
}

/// `(lower-case label, value without markup, value as given)` of the `metadata` list.
type Pair = (String, String, String);

fn pairs_of(v: &Value) -> Vec<Pair> {
    let Some(list) = v.get("metadata").and_then(Value::as_array) else { return Vec::new() };
    list.iter()
        .filter_map(|e| {
            let raw = flatten_raw(e.get("value")?)?;
            Some((flatten(e.get("label")?)?.to_lowercase(), flatten(e.get("value")?)?, raw))
        })
        .collect()
}

fn pair<'a>(pairs: &'a [Pair], names: &[&str]) -> Option<&'a str> {
    names.iter().find_map(|n| pairs.iter().find(|(l, _, _)| l.trim_end_matches(':') == *n).map(|(_, v, _)| v.as_str()))
}

/// The licence a `metadata` pair states: a pair whose label mentions a licence, rights or terms of
/// use ("License", "Rights/Licence", "Terms of use"), as the link it holds, else its text.
fn pair_licence(pairs: &[Pair]) -> Option<String> {
    const WORDS: [&str; 6] = ["licen", "rights", "copyright", "terms of use", "terms of reuse", "reuse"];
    let (_, text, raw) = pairs.iter().find(|(l, _, _)| WORDS.iter().any(|w| l.contains(w)) || l.trim_end_matches(':') == "use")?;
    Some(href_of(raw).unwrap_or_else(|| text.clone()))
}

fn href_of(raw: &str) -> Option<String> {
    static HREF: OnceLock<Regex> = OnceLock::new();
    let re = HREF.get_or_init(|| Regex::new(r#"(?i)href\s*=\s*["']([^"']+)["']"#).unwrap());
    re.captures(raw).map(|c| c[1].trim().to_string()).filter(|u| !u.is_empty())
}

/// The name of an institution from a value that may carry its address: the first line, and of
/// that the part before the first comma-separated piece with a digit (street number, postcode),
/// at most two pieces ("Bodleian Libraries, University of Oxford, Broad Street, Oxford OX1 3BG"
/// gives "Bodleian Libraries, University of Oxford").
fn institution_name(raw: &str) -> Option<String> {
    static BREAK: OnceLock<Regex> = OnceLock::new();
    let re = BREAK.get_or_init(|| Regex::new(r"(?i)<\s*(br|/p|/div|/li)[^>]*>").unwrap());
    let lines = re.replace_all(raw, "\n");
    let first = lines.lines().map(strip_tags).find(|l| !l.is_empty())?;
    let parts: Vec<&str> = first.split(',').map(str::trim).filter(|p| !p.is_empty()).collect();
    let end = parts.iter().position(|p| p.chars().any(|c| c.is_ascii_digit())).unwrap_or(parts.len());
    let keep = if end == 0 { 1 } else { end.min(2) };
    let name = parts.get(..keep)?.join(", ");
    (!name.is_empty()).then_some(name)
}

fn first_url(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::String(s) => Some(s.clone()),
        Value::Array(a) => a.iter().find_map(|x| first_url(Some(x))),
        Value::Object(_) => first_url(v?.get("id").or_else(|| v?.get("@id"))),
        _ => None,
    }
}

/// Title, shelfmark, institution, date, licence, attribution and manifest
/// id of a manifest (or any IIIF resource). `source_url` is left to the caller.
pub fn metadata(v: &Value) -> Metadata {
    let pairs = pairs_of(v);
    let attribution = field(v, "attribution").or_else(|| {
        let rs = v.get("requiredStatement")?;
        let value = flatten(rs.get("value")?)?;
        Some(match rs.get("label").and_then(flatten) {
            Some(l) if !l.is_empty() => format!("{l}: {value}"),
            _ => value,
        })
    });
    let provider = v.get("provider").and_then(Value::as_array).and_then(|a| a.iter().find_map(|p| field(p, "label")));
    let held_by = pairs
        .iter()
        .find(|(l, _, _)| ["repository", "holding institution", "institution", "library", "owner"].contains(&l.trim_end_matches(':')))
        .and_then(|(_, _, raw)| institution_name(raw));
    Metadata {
        title: field(v, "label").or_else(|| pair(&pairs, &["title"]).map(str::to_string)),
        shelfmark: pair(&pairs, &["shelfmark", "shelf mark", "call number", "callnumber", "signature", "cote", "identifier"])
            .map(str::to_string),
        institution: provider.as_deref().and_then(institution_name).or(held_by),
        date: pair(&pairs, &["date", "dates", "date of creation", "date created", "creation date", "origin date", "dating"])
            .map(str::to_string)
            .or_else(|| field(v, "navDate")),
        licence: first_url(v.get("rights"))
            .or_else(|| first_url(v.get("license")))
            .or_else(|| pair_licence(&pairs)),
        attribution,
        source_url: None,
        manifest_id: v.get("id").or_else(|| v.get("@id")).and_then(Value::as_str).map(str::to_string),
    }
}

/// What a collection lists: its manifests, and sub-collections that have to be fetched.
#[derive(Debug, Default)]
pub struct CollectionItems {
    pub entries: Vec<CollectionEntry>,
    pub sub_collections: Vec<String>,
    /// Listed members dropped because their id is not an absolute http(s) URL.
    pub rejected: usize,
}

/// The id of a listed member, accepted only as an absolute http(s) URL: a collection comes from
/// outside, and its ids must never be able to name a local file.
fn member_url(e: &Value, base: Option<&reqwest::Url>, out: &mut CollectionItems) -> Option<String> {
    let raw = e.get("id").or_else(|| e.get("@id")).and_then(Value::as_str)?;
    // A relative id is read against the collection's own address; what comes out still has to be
    // an absolute http(s) URL, so no id can name a local file (a `file:` id replaces the base and
    // is refused below).
    let resolved = base.and_then(|b| b.join(raw.trim()).ok()).map(String::from);
    let url = ws_library::net_policy::remote_http_url(resolved.as_deref().unwrap_or(raw));
    if url.is_none() {
        out.rejected += 1;
    }
    url
}

fn entry(e: &Value, base: Option<&reqwest::Url>, out: &mut CollectionItems) -> Option<CollectionEntry> {
    let url = member_url(e, base, out)?;
    let label = field(e, "label").unwrap_or_else(|| url.clone());
    Some(CollectionEntry { label, manifest_url: url })
}

fn type_of(e: &Value) -> &str {
    e.get("type").or_else(|| e.get("@type")).and_then(Value::as_str).unwrap_or("")
}

fn visit(out: &mut CollectionItems, e: &Value, base: Option<&reqwest::Url>, default_manifest: bool) {
    let ty = type_of(e);
    let is_collection = ty.contains("Collection");
    let is_manifest = ty.contains("Manifest") || (ty.is_empty() && default_manifest);
    if is_collection {
        if let Some(nested) = e.get("items").and_then(Value::as_array).filter(|a| !a.is_empty()) {
            for n in nested.iter().filter(|n| type_of(n).contains("Manifest")) {
                let en = entry(n, base, out);
                out.entries.extend(en);
            }
        } else if let Some(u) = member_url(e, base, out) {
            out.sub_collections.push(u);
        }
    } else if is_manifest {
        let en = entry(e, base, out);
        out.entries.extend(en);
    } else if ty.is_empty() {
        // v2 `collections` entries often omit the type.
        if let Some(u) = member_url(e, base, out) {
            out.sub_collections.push(u);
        }
    }
}

/// Members of a v2 (`manifests`, `collections`, `members`) or v3 (`items`) collection. `base` is
/// the address the collection was fetched from, which relative member ids are resolved against.
pub fn collection_items(v: &Value, base: Option<&str>) -> CollectionItems {
    let base = base.and_then(|b| reqwest::Url::parse(b).ok()).filter(|u| matches!(u.scheme(), "http" | "https"));
    let mut out = CollectionItems::default();
    for key in ["manifests", "members", "items", "collections"] {
        for e in v.get(key).and_then(Value::as_array).into_iter().flatten() {
            visit(&mut out, e, base.as_ref(), key == "manifests");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn language_maps_flatten() {
        assert_eq!(flatten(&json!({"fr": ["Un"], "en": ["One", "Uno"]})).as_deref(), Some("One; Uno"));
        assert_eq!(flatten(&json!([{"@value": "a", "@language": "fr"}, {"@value": "b", "@language": "en"}])).as_deref(), Some("b"));
        assert_eq!(flatten(&json!("<b>Bold</b>  text")).as_deref(), Some("Bold text"));
        assert_eq!(flatten(&json!({"none": [""]})), None);
    }

    #[test]
    fn relative_ids_resolve_against_the_collection_url_and_stay_remote() {
        let v = json!({"type": "Collection", "items": [
            {"type": "Manifest", "id": "m1/manifest.json", "label": "rel"},
            {"type": "Manifest", "id": "/abs/m2.json"},
            {"type": "Manifest", "id": "../up/m3.json"},
            {"type": "Manifest", "id": "file:///etc/passwd"},
            {"type": "Collection", "id": "sub/c.json"},
        ]});
        let got = collection_items(&v, Some("https://example.org/iiif/top/collection.json"));
        let urls: Vec<&str> = got.entries.iter().map(|e| e.manifest_url.as_str()).collect();
        assert_eq!(urls, ["https://example.org/iiif/top/m1/manifest.json", "https://example.org/abs/m2.json", "https://example.org/iiif/up/m3.json"]);
        assert_eq!(got.sub_collections, vec!["https://example.org/iiif/top/sub/c.json".to_string()]);
        assert_eq!(got.rejected, 1);
        // A collection read from a file has no address to resolve against.
        assert!(collection_items(&v, None).entries.is_empty());
    }

    #[test]
    fn licence_in_metadata_pairs_and_institution_names() {
        let v = json!({"label": "x", "metadata": [
            {"label": "Repository", "value": "British Library<br/>96 Euston Road, London NW1 2DB"},
            {"label": "Rights/Licence", "value": "<a href=\"https://creativecommons.org/licenses/by/4.0/\">CC BY</a>"},
        ]});
        let m = metadata(&v);
        assert_eq!(m.licence.as_deref(), Some("https://creativecommons.org/licenses/by/4.0/"));
        assert_eq!(m.institution.as_deref(), Some("British Library"));
        let v = json!({"label": "x", "provider": [{"id": "u", "type": "Agent", "label": {"en": ["Wellcome Collection"]}}],
            "metadata": [{"label": "Terms of use", "value": "Free for non-commercial use"}]});
        let m = metadata(&v);
        assert_eq!(m.institution.as_deref(), Some("Wellcome Collection"));
        assert_eq!(m.licence.as_deref(), Some("Free for non-commercial use"));
        let v = json!({"label": "x", "metadata": [{"label": "Library", "value": "Bodleian Libraries, University of Oxford, Broad Street, Oxford OX1 3BG"}]});
        assert_eq!(metadata(&v).institution.as_deref(), Some("Bodleian Libraries, University of Oxford"));
        let v = json!({"label": "x", "metadata": [{"label": "Owner", "value": "Stiftsbibliothek St. Gallen"}]});
        assert_eq!(metadata(&v).institution.as_deref(), Some("Stiftsbibliothek St. Gallen"));
    }

    #[test]
    fn hostile_members_are_dropped_and_good_ones_kept() {
        let v = json!({"type": "Collection", "items": [
            {"type": "Manifest", "id": "https://example.org/a/manifest", "label": "good"},
            {"type": "Manifest", "id": "file:///etc/passwd"},
            {"type": "Manifest", "id": "/home/user/x"},
            {"type": "Manifest", "id": "../x"},
            {"type": "Manifest", "id": "data:application/json,{}"},
            {"type": "Collection", "id": "/etc"},
            {"type": "Collection", "id": "https://example.org/sub.json"},
            {"@id": "file:///x"},
            {"type": "Manifest"},
        ]});
        let got = collection_items(&v, None);
        assert_eq!(got.entries.len(), 1);
        assert_eq!(got.entries[0].manifest_url, "https://example.org/a/manifest");
        assert_eq!(got.sub_collections, vec!["https://example.org/sub.json".to_string()]);
        assert_eq!(got.rejected, 6, "four manifests, one collection, one untyped; a member without id is not counted");
    }
}
