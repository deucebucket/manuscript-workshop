//! Parts of `ws import` that deal with several imports: choosing manuscripts from a collection,
//! and the imports an earlier run left unfinished.
use crate::cmd_add::{print_plan, wait_for, Res};
use ws_import::{CollectionEntry, ImportCtx, ImportPlan, MetadataEdits};

/// The 1-based position the entry has in the numbered listing.
fn numbered(plan: &ImportPlan) -> String {
    let width = plan.collection_entries.len().to_string().len();
    plan.collection_entries.iter().enumerate().map(|(i, e)| format!("  {:>width$}  {}  {}", i + 1, e.label, e.manifest_url)).collect::<Vec<_>>().join("\n")
}

/// The entries `pick` names: `all`, a number (1-based, as listed), a manifest URL, or a label that
/// only one entry has.
pub(crate) fn pick_entries<'a>(entries: &'a [CollectionEntry], pick: &str) -> Result<Vec<&'a CollectionEntry>, String> {
    let pick = pick.trim();
    if pick.eq_ignore_ascii_case("all") {
        return Ok(entries.iter().collect());
    }
    if let Ok(n) = pick.parse::<usize>() {
        return entries.get(n.wrapping_sub(1)).map(|e| vec![e]).ok_or_else(|| format!("--pick {n}: the collection lists {} manuscript(s), numbered from 1", entries.len()));
    }
    if let Some(e) = entries.iter().find(|e| e.manifest_url == pick) {
        return Ok(vec![e]);
    }
    let by_label: Vec<&CollectionEntry> = entries.iter().filter(|e| e.label.eq_ignore_ascii_case(pick)).collect();
    match by_label.len() {
        1 => Ok(by_label),
        0 => Err(format!("--pick {pick:?}: no listed manuscript has that manifest URL or label")),
        n => Err(format!("--pick {pick:?}: {n} listed manuscripts have that label; pick by number or manifest URL")),
    }
}

/// `ws import <collection>`: list it, or import what `--pick` names.
pub(crate) fn from_collection(ic: &ImportCtx, plan: &ImportPlan, pick: Option<String>, edits: MetadataEdits, progress: bool) -> Res {
    let total = plan.collection_entries.len();
    let Some(pick) = pick else {
        println!("{}", numbered(plan));
        return Err(format!("it lists {total} manuscript(s): choose with --pick <number|manifest URL|label|all>").into());
    };
    let chosen = pick_entries(&plan.collection_entries, &pick)?;
    if chosen.len() > 1 && (edits.slug.is_some() || edits.title.is_some()) {
        return Err("--title and --slug name one manuscript: pick one, or leave them out for --pick all".into());
    }
    let mut ids = Vec::new();
    if let [one] = chosen.as_slice() {
        let single = ws_import::preview(&one.manifest_url, &ic.preview_ctx())?;
        print_plan(&single);
        ids.push(ws_import::start(single, edits, ic)?);
    } else {
        let entries: Vec<CollectionEntry> = chosen.into_iter().cloned().collect();
        println!("importing {} manuscript(s)", entries.len());
        let mut refused = 0;
        for (i, result) in ws_import::import_entries(&entries, ic) {
            match result {
                Ok(id) => ids.push(id),
                Err(e) => {
                    refused += 1;
                    println!("{}: not imported: {e}", entries[i].label);
                }
            }
        }
        if ids.is_empty() {
            return Err(format!("nothing imported ({refused} refused)").into());
        }
    }
    match wait_for(&ids, progress) {
        0 => Ok(()),
        _ => Err("the import had problems (see above); a failed page can be retried by importing again".into()),
    }
}

/// `ws import --resume [slug]`: list the imports an earlier run left unfinished, or continue one.
pub(crate) fn resume(ic: &ImportCtx, slug: &str, progress: bool) -> Res {
    if slug.trim().is_empty() {
        let list = ws_import::interrupted(&ic.library_dir);
        if list.is_empty() {
            println!("no interrupted imports");
            return Ok(());
        }
        for i in &list {
            println!("{}: {} of {} page(s) stored; from {}", i.slug, i.pages_done, i.total, i.input);
        }
        println!("continue one with: ws import --resume <slug>");
        return Ok(());
    }
    let id = ws_import::resume(slug.trim(), ic)?;
    match wait_for(&[id], progress) {
        0 => Ok(()),
        _ => Err("the import had problems (see above)".into()),
    }
}

/// A line on stderr when an earlier run left imports unfinished.
pub(crate) fn hint_interrupted(ic: &ImportCtx) {
    let n = ws_import::interrupted(&ic.library_dir).len();
    if n > 0 {
        eprintln!("note: {n} earlier import(s) did not finish; list them with `ws import --resume`");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries() -> Vec<CollectionEntry> {
        ["Alpha", "Beta", "beta"].iter().map(|l| CollectionEntry { label: l.to_string(), manifest_url: format!("https://x.org/{l}/manifest") }).collect()
    }

    #[test]
    fn pick_by_number_url_label_or_all() {
        let e = entries();
        assert_eq!(pick_entries(&e, "2").unwrap()[0].label, "Beta");
        assert_eq!(pick_entries(&e, "https://x.org/Alpha/manifest").unwrap()[0].label, "Alpha");
        assert_eq!(pick_entries(&e, "alpha").unwrap().len(), 1);
        assert_eq!(pick_entries(&e, "ALL").unwrap().len(), 3);
        assert!(pick_entries(&e, "0").is_err() && pick_entries(&e, "4").is_err());
        assert!(pick_entries(&e, "beta").unwrap_err().contains("2 listed"), "an ambiguous label is refused");
        assert!(pick_entries(&e, "nothing").is_err());
    }
}
