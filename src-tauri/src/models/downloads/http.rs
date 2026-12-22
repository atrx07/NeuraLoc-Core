use std::{net::Ipv4Addr, time::Duration};

use reqwest::{
    header::{self, HeaderMap},
    redirect::Policy,
    Client, Response, StatusCode, Url,
};

use crate::{
    catalog::Entry,
    errors::{AppError, AppResult},
};

fn blocked() -> AppError {
    AppError::Operation("Model download blocked: unapproved address or redirect.".into())
}

fn unavailable() -> AppError {
    // reqwest errors can include a signed redirect URL. Never forward them.
    AppError::Operation("Model download interrupted. Check your connection and retry.".into())
}

fn approved(url: &Url) -> AppResult<&str> {
    if url.scheme() != "https"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(blocked());
    }
    match url.host_str() {
        Some(host @ ("huggingface.co" | "us.aws.cdn.hf.co" | "cas-bridge.xethub.hf.co")) => {
            Ok(host)
        }
        _ => Err(blocked()),
    }
}

fn public(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_documentation()
        || a == 0
        || a >= 224
        || (a == 100 && (64..=127).contains(&b))
        || (a == 192 && ((b == 0 && c == 0) || (b == 88 && c == 99)))
        || (a == 198 && matches!(b, 18 | 19)))
}

pub(super) async fn request(entry: &Entry, offset: u64, etag: Option<&str>) -> AppResult<Response> {
    let mut url = Url::parse(&entry.url).map_err(|_| blocked())?;
    #[cfg(test)]
    if url.scheme() == "http" && url.host_str() == Some("127.0.0.1") {
        let client = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .build()
            .unwrap();
        return build_request(&client, url, offset, etag)
            .send()
            .await
            .map_err(|_| unavailable());
    }
    for _ in 0..=4 {
        let host = approved(&url)?;
        // Only use checked IPv4 results; no proxy, fallback DNS resolution or automatic redirects.
        let addresses = tokio::time::timeout(
            Duration::from_secs(10),
            tokio::net::lookup_host((host, 443)),
        )
        .await
        .map_err(|_| unavailable())?
        .map_err(|_| unavailable())?
        .filter(|address| matches!(address.ip(), std::net::IpAddr::V4(ip) if public(ip)))
        .collect::<Vec<_>>();
        if addresses.is_empty() {
            return Err(blocked());
        }
        let client = Client::builder()
            .no_proxy()
            .https_only(true)
            .redirect(Policy::none())
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(45))
            .resolve_to_addrs(host, &addresses)
            .build()
            .map_err(|_| unavailable())?;
        let request = build_request(&client, url.clone(), offset, etag);
        let response = request.send().await.map_err(|_| unavailable())?;
        if !response.status().is_redirection() {
            return Ok(response);
        }
        let location = response
            .headers()
            .get(header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(blocked)?;
        url = url.join(location).map_err(|_| blocked())?;
    }
    Err(blocked())
}

fn build_request(
    client: &Client,
    url: Url,
    offset: u64,
    etag: Option<&str>,
) -> reqwest::RequestBuilder {
    let mut request = client.get(url).header(header::ACCEPT_ENCODING, "identity");
    if let Some(tag) = etag.filter(|_| offset > 0) {
        request = request
            .header(header::RANGE, format!("bytes={offset}-"))
            .header(header::IF_RANGE, tag);
    }
    request
}

pub(super) fn strong(tag: &str) -> bool {
    (3..=256).contains(&tag.len())
        && tag.starts_with('"')
        && tag.ends_with('"')
        && tag.as_bytes()[1..tag.len() - 1]
            .iter()
            .all(|b| b.is_ascii_graphic() && *b != b'"')
}

pub(super) fn validate(
    status: StatusCode,
    headers: &HeaderMap,
    total: u64,
    offset: u64,
    expected: Option<&str>,
) -> AppResult<Option<String>> {
    let tag = headers
        .get(header::ETAG)
        .and_then(|v| v.to_str().ok())
        .filter(|s| strong(s));
    if offset > 0 {
        let range = format!("bytes {offset}-{}/{total}", total - 1);
        if status != StatusCode::PARTIAL_CONTENT
            || tag.is_none()
            || expected != tag
            || headers
                .get(header::CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                != Some(range.as_str())
        {
            return Err(AppError::Operation(
                "Source changed or resume unavailable. Restart the download.".into(),
            ));
        }
    } else if status != StatusCode::OK || headers.contains_key(header::CONTENT_RANGE) {
        return Err(AppError::Operation(format!(
            "Model server returned HTTP {}. Retry later.",
            status.as_u16()
        )));
    }
    if headers.get(header::CONTENT_LENGTH).is_some_and(|v| {
        v.to_str().ok().and_then(|s| s.parse::<u64>().ok()) != total.checked_sub(offset)
    }) || headers
        .get(header::CONTENT_ENCODING)
        .is_some_and(|v| v != "identity")
    {
        return Err(AppError::Operation(
            "Unexpected model size or encoding.".into(),
        ));
    }
    Ok(tag.map(str::to_owned))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_each_redirect_and_restricts_dns_targets() {
        for url in [
            "http://huggingface.co",
            "https://huggingface.co.bad.test",
            "https://127.0.0.1",
            "https://user@huggingface.co",
            "https://us.aws.cdn.hf.co:8443",
            "https://[::1]",
        ] {
            assert!(approved(&Url::parse(url).unwrap()).is_err());
        }
        assert!(approved(&Url::parse("https://us.aws.cdn.hf.co/file?sig=test").unwrap()).is_ok());
        for ip in [
            "0.0.0.0",
            "127.1.2.3",
            "10.1.2.3",
            "192.168.1.1",
            "100.64.1.1",
            "169.254.169.254",
            "224.0.0.1",
            "198.18.0.1",
        ] {
            assert!(!public(ip.parse().unwrap()));
        }
        assert!(public(Ipv4Addr::new(1, 1, 1, 1)));
    }

    #[test]
    fn requires_exact_ranges_and_unchanged_strong_etags() {
        let mut h = HeaderMap::new();
        h.insert(header::CONTENT_RANGE, "bytes 2-4/5".parse().unwrap());
        h.insert(header::CONTENT_LENGTH, "3".parse().unwrap());
        let tag = "\"v1\"";
        h.insert(header::ETAG, tag.parse().unwrap());
        let check = |h: &HeaderMap, status| validate(status, h, 5, 2, Some(tag));
        assert!(check(&h, StatusCode::PARTIAL_CONTENT).is_ok());
        assert!(check(&h, StatusCode::OK).is_err());
        for (key, value) in [
            (header::CONTENT_RANGE, "bytes 1-4/5"),
            (header::ETAG, "\"v2\""),
            (header::ETAG, "W/\"v1\""),
            (header::CONTENT_LENGTH, "4"),
        ] {
            let mut bad = h.clone();
            bad.insert(key, value.parse().unwrap());
            assert!(check(&bad, StatusCode::PARTIAL_CONTENT).is_err());
        }
    }
}
