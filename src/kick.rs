//! Public channel artwork for KICK browser sessions that publish a browser icon.
use crate::http::Session;

pub fn channel(title: &str) -> Option<String> {
    let text = title.trim().to_ascii_lowercase();
    let name = text.strip_suffix(" live stream - watch live on kick")?;
    (!name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b'_' | b'-')))
    .then(|| name.to_owned())
}

fn image_url(url: &str) -> Option<(&str, &str)> {
    let rest = url.strip_prefix("https://")?;
    let (host, _) = rest.split_once('/')?;
    matches!(
        host,
        "stream.kick.com" | "images.kick.com" | "files.kick.com"
    )
    .then(|| (host, &rest[host.len()..]))
}

pub fn cover(channel: &str) -> Option<Vec<u8>> {
    let session = Session::new()?;
    let response = session.get(
        "kick.com",
        &format!("/api/v2/channels/{channel}"),
        256 * 1024,
    )?;
    let data: serde_json::Value = serde_json::from_slice(&response).ok()?;
    if data["slug"].as_str() != Some(channel) {
        return None;
    }
    for value in [
        &data["livestream"]["thumbnail"]["url"],
        &data["user"]["profile_pic"],
        &data["banner_image"]["url"],
    ] {
        let Some((host, path)) = value.as_str().and_then(image_url) else {
            continue;
        };
        let Some(bytes) = session.get(host, path, 4 * 1024 * 1024) else {
            continue;
        };
        if bytes.starts_with(b"\xff\xd8\xff")
            || bytes.starts_with(b"\x89PNG\r\n\x1a\n")
            || (bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP"))
        {
            return Some(bytes);
        }
    }
    None
}
