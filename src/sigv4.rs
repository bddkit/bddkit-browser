//! AWS Signature Version 4 for S3 and S3-compatible stores (MinIO): signed
//! request headers for `GET` and `DELETE`, and presigned `GET` URLs. Path-style
//! addressing, payload never hashed (`UNSIGNED-PAYLOAD`). SHA-256 and HMAC come
//! from `ring`, which `ureq` already pulls in through `rustls`.

use std::fmt::Write;
use std::time::{SystemTime, UNIX_EPOCH};

use ring::{digest, hmac};
use url::Url;

const ALGORITHM: &str = "AWS4-HMAC-SHA256";
const UNSIGNED_PAYLOAD: &str = "UNSIGNED-PAYLOAD";

#[derive(Debug, Clone)]
pub struct Credentials {
    pub access_key: String,
    pub secret_key: String,
    pub region: String,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> Vec<u8> {
    hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, key), data)
        .as_ref()
        .to_vec()
}

fn percent_decode(s: &str) -> Vec<u8> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        let escaped = (b == b'%')
            .then(|| bytes.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        if let Some(v) = escaped {
            out.push(v);
            i += 3;
        } else {
            out.push(b);
            i += 1;
        }
    }
    out
}

/// The AWS flavour: only `A-Za-z0-9-_.~` stay as they are, and `/` too when
/// the text is a path.
fn uri_encode(raw: &[u8], keep_slash: bool) -> String {
    let mut out = String::with_capacity(raw.len());
    for &b in raw {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else if b == b'/' && keep_slash {
            out.push('/');
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The `Host` header ureq will send: the port only when it is not the scheme's.
fn host_header(url: &Url) -> String {
    let host = url.host_str().unwrap_or_default();
    match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_string(),
    }
}

/// Query pairs of `url` plus `extra`, decoded, then encoded the AWS way and
/// sorted by name.
fn canonical_query(url: &Url, extra: &[(&str, String)]) -> String {
    let mut pairs: Vec<(String, String)> = url
        .query_pairs()
        .map(|(k, v)| {
            (
                uri_encode(k.as_bytes(), false),
                uri_encode(v.as_bytes(), false),
            )
        })
        .chain(extra.iter().map(|(k, v)| {
            (
                uri_encode(k.as_bytes(), false),
                uri_encode(v.as_bytes(), false),
            )
        }))
        .collect();
    pairs.sort();
    pairs
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("&")
}

/// Returns the canonical request and the `SignedHeaders` list. `headers` are
/// lower-case names with their values.
fn canonical_request(
    method: &str,
    url: &Url,
    query: &str,
    headers: &[(&str, String)],
    payload: &str,
) -> (String, String) {
    let mut sorted: Vec<&(&str, String)> = headers.iter().collect();
    sorted.sort();
    let block = sorted.iter().fold(String::new(), |mut out, (k, v)| {
        let _ = writeln!(out, "{k}:{}", v.trim());
        out
    });
    let signed = sorted.iter().map(|(k, _)| *k).collect::<Vec<_>>().join(";");
    let path = match uri_encode(&percent_decode(url.path()), true) {
        p if p.is_empty() => "/".to_string(),
        p => p,
    };
    (
        format!("{method}\n{path}\n{query}\n{block}\n{signed}\n{payload}"),
        signed,
    )
}

fn scope(c: &Credentials, amz_date: &str) -> String {
    let day = amz_date.get(..8).unwrap_or(amz_date);
    format!("{day}/{}/s3/aws4_request", c.region)
}

fn signature(c: &Credentials, amz_date: &str, canonical: &str) -> String {
    let day = amz_date.get(..8).unwrap_or(amz_date);
    let to_sign = format!(
        "{ALGORITHM}\n{amz_date}\n{}\n{}",
        scope(c, amz_date),
        hex(digest::digest(&digest::SHA256, canonical.as_bytes()).as_ref())
    );
    let k = hmac_sha256(format!("AWS4{}", c.secret_key).as_bytes(), day.as_bytes());
    let k = hmac_sha256(&k, c.region.as_bytes());
    let k = hmac_sha256(&k, b"s3");
    let k = hmac_sha256(&k, b"aws4_request");
    hex(&hmac_sha256(&k, to_sign.as_bytes()))
}

/// The headers to add to a `method` request on `url`: `x-amz-date`,
/// `x-amz-content-sha256` and `Authorization`. `extra` are other headers that
/// are sent and signed with it.
fn sign_with(
    c: &Credentials,
    method: &str,
    url: &Url,
    amz_date: &str,
    extra: &[(&str, String)],
) -> Vec<(String, String)> {
    let mut headers: Vec<(&str, String)> = vec![
        ("host", host_header(url)),
        ("x-amz-content-sha256", UNSIGNED_PAYLOAD.to_string()),
        ("x-amz-date", amz_date.to_string()),
    ];
    headers.extend(extra.iter().cloned());
    let (canonical, signed) = canonical_request(
        method,
        url,
        &canonical_query(url, &[]),
        &headers,
        UNSIGNED_PAYLOAD,
    );
    let authorization = format!(
        "{ALGORITHM} Credential={}/{}, SignedHeaders={signed}, Signature={}",
        c.access_key,
        scope(c, amz_date),
        signature(c, amz_date, &canonical)
    );
    vec![
        ("x-amz-date".to_string(), amz_date.to_string()),
        (
            "x-amz-content-sha256".to_string(),
            UNSIGNED_PAYLOAD.to_string(),
        ),
        ("authorization".to_string(), authorization),
    ]
}

pub fn sign(c: &Credentials, method: &str, url: &Url) -> Vec<(String, String)> {
    sign_with(c, method, url, &amz_now(), &[])
}

fn presign_at(c: &Credentials, url: &Url, amz_date: &str, expires_secs: u64) -> Url {
    let extra = [
        ("X-Amz-Algorithm", ALGORITHM.to_string()),
        (
            "X-Amz-Credential",
            format!("{}/{}", c.access_key, scope(c, amz_date)),
        ),
        ("X-Amz-Date", amz_date.to_string()),
        ("X-Amz-Expires", expires_secs.to_string()),
        ("X-Amz-SignedHeaders", "host".to_string()),
    ];
    let query = canonical_query(url, &extra);
    let (canonical, _) = canonical_request(
        "GET",
        url,
        &query,
        &[("host", host_header(url))],
        UNSIGNED_PAYLOAD,
    );
    let mut out = url.clone();
    out.set_query(Some(&format!(
        "{query}&X-Amz-Signature={}",
        signature(c, amz_date, &canonical)
    )));
    out
}

/// A `GET` URL that works without credentials for `expires_secs`.
pub fn presign(c: &Credentials, url: &Url, expires_secs: u64) -> Url {
    presign_at(c, url, &amz_now(), expires_secs)
}

/// `20130524T000000Z` for a count of seconds since the epoch.
fn amz_date(epoch_secs: u64) -> String {
    let days = epoch_secs / 86_400;
    let rest = epoch_secs % 86_400;
    // Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
    let z = i64::try_from(days).unwrap_or(0) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}{month:02}{day:02}T{:02}{:02}{:02}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

fn amz_now() -> String {
    amz_date(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The credentials of the AWS S3 documentation examples.
    fn aws() -> Credentials {
        Credentials {
            access_key: "AKIAIOSFODNN7EXAMPLE".to_string(),
            secret_key: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY".to_string(),
            region: "us-east-1".to_string(),
        }
    }

    fn example_url() -> Url {
        Url::parse("https://examplebucket.s3.amazonaws.com/test.txt").expect("URL")
    }

    #[test]
    fn the_aws_header_auth_example_signs_to_its_documented_signature() {
        // GET Object with `Range: bytes=0-9`, from the S3 SigV4 header-auth
        // documentation. The payload there is the hash of an empty body, not
        // UNSIGNED-PAYLOAD, so the canonical request is built by hand.
        let url = example_url();
        let amz = "20130524T000000Z";
        let headers = [
            ("host", "examplebucket.s3.amazonaws.com".to_string()),
            ("range", "bytes=0-9".to_string()),
            (
                "x-amz-content-sha256",
                "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855".to_string(),
            ),
            ("x-amz-date", amz.to_string()),
        ];
        let (canonical, signed) = canonical_request(
            "GET",
            &url,
            "",
            &headers,
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        );
        assert_eq!(signed, "host;range;x-amz-content-sha256;x-amz-date");
        assert_eq!(
            signature(&aws(), amz, &canonical),
            "f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41"
        );
    }

    #[test]
    fn the_aws_presigned_url_example_signs_to_its_documented_signature() {
        // GET /test.txt, 24 hours, from the S3 SigV4 query-string documentation.
        let url = presign_at(&aws(), &example_url(), "20130524T000000Z", 86_400);
        let query = url.query().expect("a query");
        assert!(
            query.ends_with(
                "X-Amz-Signature=aeeed9bbccd4d02ee5c0109b86d86835f995330da4c265957d157751f604d404"
            ),
            "{query}"
        );
        assert!(query.contains("X-Amz-Expires=86400"), "{query}");
        assert!(
            query.contains(
                "X-Amz-Credential=AKIAIOSFODNN7EXAMPLE%2F20130524%2Fus-east-1%2Fs3%2Faws4_request"
            ),
            "{query}"
        );
    }

    #[test]
    fn a_header_signature_names_the_signed_headers_and_the_scope() {
        let url = Url::parse("http://minio.local:9000/videos/a%20b.mp4").expect("URL");
        let headers = sign_with(&aws(), "DELETE", &url, "20130524T000000Z", &[]);
        let auth = &headers
            .iter()
            .find(|(k, _)| k == "authorization")
            .expect("authorization")
            .1;
        assert!(
            auth.starts_with("AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20130524/us-east-1/s3/aws4_request, SignedHeaders=host;x-amz-content-sha256;x-amz-date, Signature="),
            "{auth}"
        );
        assert!(headers.contains(&(
            "x-amz-content-sha256".to_string(),
            "UNSIGNED-PAYLOAD".to_string()
        )));
    }

    #[test]
    fn the_host_is_signed_with_a_non_default_port_and_without_a_default_one() {
        let with = Url::parse("http://minio.local:9000/b/k").expect("URL");
        let without = Url::parse("https://minio.local:443/b/k").expect("URL");
        assert_eq!(host_header(&with), "minio.local:9000");
        assert_eq!(host_header(&without), "minio.local");
    }

    #[test]
    fn a_query_already_in_the_url_is_part_of_the_presigned_query() {
        let url = Url::parse("https://s3.local/b/k.mp4?versionId=3&a=b%20c").expect("URL");
        let signed = presign_at(&aws(), &url, "20130524T000000Z", 60);
        let query = signed.query().expect("a query");
        assert!(query.starts_with("X-Amz-Algorithm="), "{query}");
        assert!(query.contains("a=b%20c&"), "{query}");
        assert!(query.contains("versionId=3"), "{query}");
    }

    #[test]
    fn uri_encoding_keeps_only_the_unreserved_set() {
        assert_eq!(
            uri_encode(b"a b/c+d~e-f_g.h", false),
            "a%20b%2Fc%2Bd~e-f_g.h"
        );
        assert_eq!(uri_encode(b"a b/c", true), "a%20b/c");
        assert_eq!(uri_encode(&percent_decode("a%20b%2fc"), true), "a%20b/c");
        assert_eq!(percent_decode("100%"), b"100%");
    }

    #[test]
    fn the_date_is_formatted_in_utc() {
        assert_eq!(amz_date(1_369_353_600), "20130524T000000Z");
        assert_eq!(amz_date(0), "19700101T000000Z");
        // A leap day, with a time of day.
        assert_eq!(amz_date(1_709_210_096), "20240229T123456Z");
    }
}
