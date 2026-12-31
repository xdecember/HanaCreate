//! Minimal localization scaffold supporting English (source fallback), Thai (`th`), and
//! Simplified Chinese (`zh-CN`).

use std::collections::HashMap;
use std::sync::{LazyLock, RwLock};

mod simplified_chinese;
mod thai;

type Messages = [(&'static str, &'static str)];
type Catalog = (&'static str, &'static Messages);

const CATALOGS: &[Catalog] = &[
    ("th", thai::MESSAGES),
    ("zh-CN", simplified_chinese::MESSAGES),
];

#[derive(Default)]
struct LanguageState {
    preferred: Vec<String>,
    messages: HashMap<&'static str, &'static str>,
}

static LANGUAGE: LazyLock<RwLock<LanguageState>> = LazyLock::new(Default::default);

pub(crate) fn language_tag(tag: &str) -> String {
    let base = tag.split(['.', '@']).next().unwrap_or_default().replace('_', "-").to_ascii_lowercase();
    let (language, suffix) = base.split_at(base.find('-').unwrap_or(base.len()));
    match language {
        "in" => format!("id{suffix}"),
        "tl" => format!("fil{suffix}"),
        _ => base,
    }
}

pub(crate) fn locale_chain(languages: &[String]) -> impl Iterator<Item = &str> {
    languages.iter().flat_map(|tag| {
        let mut parts = tag.split('-');
        let language = parts.next();
        let region_or_script = parts.next();
        let alias = match (language, region_or_script) {
            (Some("zh"), None | Some("cn" | "sg" | "my" | "hans")) => Some("zh-cn"),
            _ => None,
        };
        let parents = std::iter::successors(Some(tag.as_str()), |current| {
            current.rsplit_once('-').map(|(parent, _)| parent)
        });
        parents.flat_map(move |parent| {
            alias.filter(|_| Some(parent) == language).into_iter().chain([parent])
        })
    })
}

fn matching_catalogs(languages: &[String]) -> impl Iterator<Item = Catalog> + '_ {
    locale_chain(languages)
        .take_while(|tag| *tag != "en")
        .filter_map(|tag| CATALOGS.iter().copied().find(|(locale, _)| locale.eq_ignore_ascii_case(tag)))
}

fn catalog_for(languages: &[String]) -> (&'static str, HashMap<&'static str, &'static str>) {
    let active = matching_catalogs(languages).next().map_or("en", |(locale, _)| locale);
    let mut messages = HashMap::new();
    for (_, catalog) in matching_catalogs(languages) {
        for &(key, text) in catalog {
            messages.entry(key).or_insert(text);
        }
    }
    (active, messages)
}

/// First matched language tag (`"en"`, `"th"`, or `"zh-CN"`).
pub fn app_language() -> &'static str {
    let state = LANGUAGE.read().unwrap_or_else(|e| e.into_inner());
    matching_catalogs(&state.preferred).next().map_or("en", |(locale, _)| locale)
}

/// Set preferred UI languages (BCP 47 tags) and return the active translation map.
pub fn configure_app_language(preferred: Vec<String>) -> HashMap<String, String> {
    let preferred: Vec<String> = preferred
        .iter()
        .map(|tag| language_tag(tag))
        .filter(|tag| !tag.is_empty())
        .collect();
    let (_, messages) = catalog_for(&preferred);
    let owned = messages.iter().map(|(&key, &text)| (key.to_owned(), text.to_owned())).collect();
    *LANGUAGE.write().unwrap_or_else(|e| e.into_inner()) = LanguageState { preferred, messages };
    owned
}

/// Look up a translated string by its English source key, falling back to `source`.
pub fn tr(source: &str) -> &str {
    tr_key(source, source)
}

pub(crate) fn tr_key<'a>(key: &str, source: &'a str) -> &'a str {
    LANGUAGE.read().unwrap_or_else(|e| e.into_inner()).messages.get(key).copied().unwrap_or(source)
}

/// Format a translated message with 1-based numbered placeholders (`{1}`, `{2}`, ...).
pub fn trf(source: &str, args: &[&str]) -> String {
    format_placeholders(tr(source), args)
}

pub(crate) fn format_placeholders(template: &str, args: &[&str]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some((before, after_open)) = rest.split_once('{') {
        out.push_str(before);
        let Some((inside, after_close)) = after_open.split_once('}') else {
            out.push('{');
            out.push_str(after_open);
            return out;
        };
        if let Ok(index) = inside.parse::<usize>()
            && index > 0
            && let Some(value) = args.get(index - 1)
        {
            out.push_str(value);
        } else {
            out.push('{');
            out.push_str(inside);
            out.push('}');
        }
        rest = after_close;
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_posix_and_legacy_language_tags() {
        assert_eq!(language_tag("th_TH.UTF-8"), "th-th");
        assert_eq!(language_tag("zh_CN@variant"), "zh-cn");
        assert_eq!(language_tag("in_ID"), "id-id");
        assert_eq!(language_tag("tl_PH"), "fil-ph");
    }

    #[test]
    fn resolves_en_th_and_zh_cn_catalogs_with_english_fallback() {
        let th = vec![language_tag("th_TH.UTF-8")];
        let (lang, map) = catalog_for(&th);
        assert_eq!(lang, "th");
        assert_eq!(map.get("Layers").copied(), Some("เลเยอร์"));

        let zh = vec![language_tag("zh-Hans-SG")];
        let (lang, map) = catalog_for(&zh);
        assert_eq!(lang, "zh-CN");
        assert_eq!(map.get("Layers").copied(), Some("图层"));

        let zh_cn = vec![language_tag("zh_CN")];
        let (lang, _) = catalog_for(&zh_cn);
        assert_eq!(lang, "zh-CN");

        let zh_tw = vec![language_tag("zh-TW")];
        let (lang, map) = catalog_for(&zh_tw);
        assert_eq!(lang, "en");
        assert!(map.is_empty());

        let en_before_th = vec![language_tag("en-US"), language_tag("th-TH")];
        let (lang, map) = catalog_for(&en_before_th);
        assert_eq!(lang, "en");
        assert!(map.is_empty());
    }

    #[test]
    fn formats_reordered_and_missing_placeholders_without_panicking() {
        assert_eq!(format_placeholders("Layer {1} of {2}", &["3", "10"]), "Layer 3 of 10");
        assert_eq!(format_placeholders("共 {2} 层，当前第 {1} 层", &["3", "10"]), "共 10 层，当前第 3 层");
        assert_eq!(format_placeholders("Missing {3} and {0} and {bad}", &["a"]), "Missing {3} and {0} and {bad}");
        assert_eq!(format_placeholders("Unclosed {1", &["a"]), "Unclosed {1");
    }

    #[test]
    fn thai_and_chinese_catalogs_keep_english_placeholders() {
        for (locale, messages) in CATALOGS {
            for &(key, value) in *messages {
                assert!(!value.trim().is_empty(), "{locale}: empty translation for {key:?}");
                let mut expected: Vec<usize> = placeholders(key);
                let mut actual: Vec<usize> = placeholders(value);
                expected.sort();
                actual.sort();
                assert_eq!(actual, expected, "{locale}: placeholder mismatch for {key:?} -> {value:?}");
            }
        }
    }

    fn placeholders(text: &str) -> Vec<usize> {
        let mut found = Vec::new();
        let mut rest = text;
        while let Some((_, after_open)) = rest.split_once('{') {
            let Some((inside, after_close)) = after_open.split_once('}') else { break };
            if let Ok(index) = inside.parse::<usize>()
                && index > 0
            {
                found.push(index);
            }
            rest = after_close;
        }
        found
    }
}
