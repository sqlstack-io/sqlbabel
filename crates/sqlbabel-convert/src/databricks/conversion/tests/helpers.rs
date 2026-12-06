/// The Databricks form links, where each key a whole-statement refusal names needs a link of its own or a `[[no_form]]` entry saying why it names no form.
pub(crate) const FORM_LINKS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../coverage/translation-databricks/form-links.toml"
);

/// Whether `links`, a form-links file's text, accounts for the statement key `key` a refusal names exactly once: by a `[[link]]` of that key alone or by a `[[no_form]]` entry listing it, and not both.
pub(crate) fn accounts_once(links: &str, key: &str) -> bool {
    let quoted = format!("\"{key}\"");
    let alone = format!("[{quoted}]");
    let text = format!("\n{links}");
    let sections: Vec<(&str, &str)> = text
        .split("\n[[")
        .filter_map(|section| {
            let (header, body) = section.split_once("]]")?;
            let constructs = body
                .lines()
                .find_map(|line| line.trim().strip_prefix("constructs = "))?;
            Some((header, constructs))
        })
        .collect();
    let linked = sections
        .iter()
        .any(|(header, constructs)| *header == "link" && *constructs == alone);
    let declared = sections
        .iter()
        .any(|(header, constructs)| *header == "no_form" && constructs.contains(&quoted));
    linked != declared
}
