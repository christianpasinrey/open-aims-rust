//! PHP's `TelegramBatchMessage`: the HTML message or messages of a flushed batch.

use super::php_text::e;

/// Telegram's limit for one message, in code points (PHP's `mb_strlen`).
pub const LIMIT: usize = 4096;

/// One pending event: its HTML and whom it pings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub html: String,
    pub mention: Option<String>,
}

/// One event reads as it did before batching (plus its ping line); two or more go under an
/// `N novedades` header, packed greedily into messages of at most [`LIMIT`] code points with a
/// blank line between events. As in PHP, the header travels alone when the first event does not fit
/// beside it.
///
/// D98: a message that is still over the limit (one event longer than it) is cut at the limit; PHP
/// sends it whole and Telegram answers 400 on every attempt.
pub fn build(events: &[Block], workspace_name: Option<&str>) -> Vec<String> {
    let blocks: Vec<String> = events.iter().map(render).collect();
    let messages = match blocks.len() {
        0 => Vec::new(),
        1 => blocks,
        count => pack(
            format!("📦 <b>{count} novedades</b> · {}", e(workspace_name.unwrap_or(""))),
            blocks,
        ),
    };
    messages.into_iter().map(cut).collect()
}

fn render(event: &Block) -> String {
    match event.mention.as_deref() {
        Some(mention) if !mention.is_empty() => format!("{}\n🔔 {mention}", event.html),
        _ => event.html.clone(),
    }
}

fn pack(header: String, blocks: Vec<String>) -> Vec<String> {
    let mut messages = Vec::new();
    let mut current = header;
    let mut length = current.chars().count();
    for block in blocks {
        let block_length = block.chars().count();
        if length + 2 + block_length > LIMIT {
            messages.push(std::mem::replace(&mut current, block));
            length = block_length;
        } else {
            current.push_str("\n\n");
            current.push_str(&block);
            length += 2 + block_length;
        }
    }
    messages.push(current);
    messages
}

fn cut(message: String) -> String {
    match message.char_indices().nth(LIMIT) {
        Some((end, _)) => message[..end].to_owned(),
        None => message,
    }
}
