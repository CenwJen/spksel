use regex::Regex;
use std::sync::OnceLock;

use crate::config::{CODE_BLOCK_TEXT, FIRST_CHUNK, LINK_TEXT, MAX_CHUNK};

pub fn clean(text: &str) -> String {
    static RE_CODE: OnceLock<Regex> = OnceLock::new();
    static RE_MD_LINK: OnceLock<Regex> = OnceLock::new();
    static RE_URL: OnceLock<Regex> = OnceLock::new();
    static RE_EMOJI: OnceLock<Regex> = OnceLock::new();
    static RE_HEADING_QUOTE: OnceLock<Regex> = OnceLock::new();
    static RE_BULLET: OnceLock<Regex> = OnceLock::new();
    static RE_SYMBOLS: OnceLock<Regex> = OnceLock::new();
    static RE_SPACES: OnceLock<Regex> = OnceLock::new();
    static RE_LINE_END: OnceLock<Regex> = OnceLock::new();

    let re_code = RE_CODE.get_or_init(|| Regex::new(r"(?s)```.*?```").unwrap());
    let re_md_link = RE_MD_LINK.get_or_init(|| Regex::new(r"\[([^\]]+)\]\([^)]+\)").unwrap());
    let re_url = RE_URL.get_or_init(|| Regex::new(r"https?://\S+").unwrap());
    let re_emoji = RE_EMOJI.get_or_init(|| {
        Regex::new(r"[\x{1F000}-\x{1FAFF}\x{2600}-\x{27BF}\x{2B00}-\x{2BFF}\x{FE0F}\x{200D}\x{20E3}]")
            .unwrap()
    });
    let re_heading_quote =
        RE_HEADING_QUOTE.get_or_init(|| Regex::new(r"(?m)^[ \t]*(?:#{1,6}[ \t]+|(?:>[ \t]*)+)").unwrap());
    let re_bullet =
        RE_BULLET.get_or_init(|| Regex::new(r"(?m)^\s*(?:[-*•]|\d+\.)\s+").unwrap());
    let re_symbols = RE_SYMBOLS.get_or_init(|| Regex::new(r"[`*|]").unwrap());
    let re_spaces = RE_SPACES.get_or_init(|| Regex::new(r"[ \t]+").unwrap());
    let re_line_end = RE_LINE_END.get_or_init(|| Regex::new(r"([^\s.!?:;,])[ \t]*\n").unwrap());

    let code_replacement = format!("\n{CODE_BLOCK_TEXT}\n");
    let s = re_code.replace_all(text, code_replacement.as_str());
    let s = re_md_link.replace_all(&s, "$1");
    let s = re_url.replace_all(&s, LINK_TEXT);
    let s = re_emoji.replace_all(&s, "");
    let s = re_heading_quote.replace_all(&s, "");
    let s = re_bullet.replace_all(&s, "");
    let s = re_symbols.replace_all(&s, "");
    let s = re_spaces.replace_all(&s, " ");
    let s = re_line_end.replace_all(&s, "$1.\n");
    s.trim().to_string()
}

pub fn split_chunks(text: &str) -> Vec<String> {
    static RE_SPLIT: OnceLock<Regex> = OnceLock::new();
    let re_split = RE_SPLIT.get_or_init(|| Regex::new(r"[.!?:;。！？；]\s+|\n+").unwrap());

    let mut parts = Vec::new();
    let mut current = String::new();
    let mut last = 0;

    for m in re_split.find_iter(text) {
        let end = m.start() + m.as_str().trim_end().len();
        let sentence = text[last..end].trim();
        last = m.end();
        if !sentence.is_empty() {
            push_sentence(&mut parts, &mut current, sentence);
        }
    }
    let tail = text[last..].trim();
    if !tail.is_empty() {
        push_sentence(&mut parts, &mut current, tail);
    }
    if !current.is_empty() {
        parts.push(current);
    }
    parts
}

fn push_sentence(parts: &mut Vec<String>, current: &mut String, sentence: &str) {
    let limit = if parts.is_empty() { FIRST_CHUNK } else { MAX_CHUNK };
    if !current.is_empty() && current.chars().count() + sentence.chars().count() > limit {
        parts.push(std::mem::take(current));
        *current = sentence.to_string();
    } else if current.is_empty() {
        *current = sentence.to_string();
    } else {
        current.push(' ');
        current.push_str(sentence);
    }
}
