/// The body of the first fenced block of `language` after the heading `heading` in `text`.
pub fn block<'a>(text: &'a str, heading: &str, language: &str) -> &'a str {
    let section = &text[text.find(heading).expect("the heading")..];
    let fence = format!("```{language}\n");
    let body = &section[section.find(&fence).expect("the block") + fence.len()..];
    &body[..body.find("```").expect("the block's end")]
}
