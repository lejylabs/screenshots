//! Explicit bounded single-object S3-compatible PUT uploads.

use anyhow::{Context, Result, ensure};
use crate::{hex, upload::upload_source::while_moving};
use hmac::{Hmac, KeyInit, Mac};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{File, Metadata, OpenOptions},
    io::Read,
    path::Path,
    sync::{Arc, atomic::AtomicU64},
    time::Duration,
};
use zeroize::Zeroizing;

const MAX_PROFILE_BYTES: u64 = 16 * 1024;

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct S3Profile {
    pub endpoint: String,
    pub region: String,
    pub bucket: String,
    #[serde(default)]
    pub key_prefix: String,
    pub credential: String,
    #[serde(default)]
    pub public_base: Option<String>,
}

impl S3Profile {
    pub fn load(path: &Path) -> Result<Self> {
        let mut file = open_regular(path)?;
        ensure!(
            file.metadata()?.len() <= MAX_PROFILE_BYTES,
            "S3 profile exceeds 16 KiB"
        );
        let mut bytes = Vec::new();
        (&mut file)
            .take(MAX_PROFILE_BYTES + 1)
            .read_to_end(&mut bytes)?;
        ensure!(
            bytes.len() as u64 <= MAX_PROFILE_BYTES,
            "S3 profile exceeds 16 KiB"
        );
        let profile: Self = serde_json::from_slice(&bytes).context("Invalid S3 profile")?;
        profile.validate()?;
        Ok(profile)
    }

    pub fn validate(&self) -> Result<reqwest::Url> {
        if let Some(base) = &self.public_base {
            let public = reqwest::Url::parse(base).context("Invalid S3 public URL base")?;
            ensure!(
                base.len() <= 1400
                    && base.ends_with('/')
                    && !base.chars().any(char::is_control)
                    && public.scheme() == "https"
                    && public.host_str().is_some()
                    && public.username().is_empty()
                    && public.password().is_none()
                    && public.query().is_none()
                    && public.fragment().is_none()
                    && public.as_str() == base,
                "S3 public base must be canonical HTTPS without credentials, query or fragment"
            );
        }
        ensure!(
            self.endpoint.len() <= 2048 && !self.endpoint.chars().any(char::is_control),
            "Invalid S3 endpoint"
        );
        let url = reqwest::Url::parse(&self.endpoint).context("Invalid S3 endpoint")?;
        ensure!(
            url.scheme() == "https"
                && url.host_str().is_some()
                && url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none()
                && self.endpoint == url.origin().ascii_serialization(),
            "S3 endpoint must be a canonical HTTPS origin without path, query or credentials"
        );
        ensure!(
            !self.region.is_empty()
                && self.region.len() <= 64
                && self
                    .region
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
            "Invalid S3 region"
        );
        let bucket = self.bucket.as_bytes();
        ensure!(
            (3..=63).contains(&bucket.len())
                && bucket.first().is_some_and(u8::is_ascii_alphanumeric)
                && bucket.last().is_some_and(u8::is_ascii_alphanumeric)
                && bucket.iter().all(|b| b.is_ascii_lowercase()
                    || b.is_ascii_digit()
                    || matches!(*b, b'-' | b'.'))
                && !self.bucket.contains("..")
                && !self.bucket.contains(".-")
                && !self.bucket.contains("-.")
                && self.bucket.parse::<std::net::Ipv4Addr>().is_err(),
            "Invalid DNS-style S3 bucket name"
        );
        ensure!(
            self.key_prefix.len() <= 512
                && (self.key_prefix.is_empty()
                    || self.key_prefix.split('/').all(|part| !part.is_empty()
                        && part != "."
                        && part != ".."
                        && part
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b)))),
            "S3 key prefix must contain safe nonempty ASCII path segments"
        );
        ensure!(
            (1..=64).contains(&self.credential.len())
                && self
                    .credential
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b)),
            "Invalid S3 credential reference"
        );
        Ok(url)
    }

    pub fn public_url(&self, key: &str) -> Result<Option<String>> {
        self.validate()?;
        ensure!(
            key.len() <= 600
                && key.split('/').all(|p| !p.is_empty()
                    && p != "."
                    && p != ".."
                    && p.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b))),
            "Invalid S3 public object key"
        );
        self.public_base
            .as_ref()
            .map(|base| crate::upload::validate_link(&format!("{base}{key}")))
            .transpose()
    }

    pub fn credential_target(&self) -> Result<String> {
        let url = self.validate()?;
        Ok(format!(
            "Screenshots/s3/{}/{}/{}",
            url.origin().ascii_serialization(),
            self.bucket,
            self.credential
        ))
    }
}

pub struct S3Credentials {
    pub access_key_id: Zeroizing<String>,
    pub secret_access_key: Zeroizing<String>,
}

impl S3Credentials {
    pub fn from_json(bytes: &[u8]) -> Result<Self> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Borrowed<'a> {
            access_key_id: &'a str,
            secret_access_key: &'a str,
        }
        ensure!(
            bytes.len() <= 4096,
            "S3 credential input exceeds 4096 bytes"
        );
        let parsed: Borrowed<'_> = serde_json::from_slice(bytes)
            .map_err(|_| anyhow::anyhow!("Invalid S3 credential JSON"))?;
        let result = Self {
            access_key_id: Zeroizing::new(parsed.access_key_id.to_owned()),
            secret_access_key: Zeroizing::new(parsed.secret_access_key.to_owned()),
        };
        result.validate()?;
        Ok(result)
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(
            (1..=128).contains(&self.access_key_id.len())
                && self
                    .access_key_id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric()),
            "S3 access key ID must be 1–128 ASCII letters or digits"
        );
        ensure!(
            (1..=256).contains(&self.secret_access_key.len())
                && self
                    .secret_access_key
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b)),
            "S3 secret access key must be 1–256 ASCII letters, digits, plus, slash or equals"
        );
        Ok(())
    }
}

#[derive(Debug, serde::Serialize)]
pub struct S3Outcome {
    pub bucket: String,
    pub key: String,
    pub etag: Option<String>,
}

fn open_regular(path: &Path) -> Result<File> {
    ensure!(
        path.metadata()?.is_file(),
        "S3 input must be a regular file"
    );
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    let file = options.open(path)?;
    ensure!(
        file.metadata()?.is_file(),
        "S3 input must be a regular file"
    );
    Ok(file)
}

fn same_metadata(a: &Metadata, b: &Metadata) -> bool {
    a.len() == b.len() && a.modified().ok() == b.modified().ok()
}

fn response_etag(headers: &reqwest::header::HeaderMap) -> Result<Option<String>> {
    ensure!(
        headers.get_all(reqwest::header::ETAG).iter().count() <= 1,
        "S3 returned multiple ETag headers"
    );
    headers
        .get(reqwest::header::ETAG)
        .map(|value| {
            let bytes = value.as_bytes();
            ensure!(
                bytes.len() <= 256 && bytes.iter().all(|byte| (0x20..=0x7e).contains(byte)),
                "S3 ETag exceeds its bound or is not printable ASCII"
            );
            Ok(std::str::from_utf8(bytes)?.to_owned())
        })
        .transpose()
}

fn hmac(key: &[u8], value: &str) -> Zeroizing<Vec<u8>> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("HMAC accepts any key length");
    mac.update(value.as_bytes());
    Zeroizing::new(mac.finalize().into_bytes().to_vec())
}

fn authorization(
    credentials: &S3Credentials,
    region: &str,
    date: &str,
    method: &str,
    path: &str,
    headers: &BTreeMap<String, String>,
    payload: &str,
) -> String {
    let canonical_headers = headers
        .iter()
        .map(|(name, value)| {
            format!(
                "{name}:{}\n",
                value.split_whitespace().collect::<Vec<_>>().join(" ")
            )
        })
        .collect::<String>();
    let signed = headers.keys().cloned().collect::<Vec<_>>().join(";");
    let canonical = format!("{method}\n{path}\n\n{canonical_headers}\n{signed}\n{payload}");
    let scope = format!("{}/{region}/s3/aws4_request", &date[..8]);
    let text = format!(
        "AWS4-HMAC-SHA256\n{date}\n{scope}\n{}",
        hex(Sha256::digest(canonical.as_bytes()))
    );
    let initial = Zeroizing::new(format!("AWS4{}", credentials.secret_access_key.as_str()));
    let day = hmac(initial.as_bytes(), &date[..8]);
    let region = hmac(&day, region);
    let service = hmac(&region, "s3");
    let key = hmac(&service, "aws4_request");
    format!(
        "AWS4-HMAC-SHA256 Credential={}/{scope},SignedHeaders={signed},Signature={}",
        credentials.access_key_id.as_str(),
        hex(hmac(&key, &text))
    )
}

pub fn upload_s3_file(
    profile: &S3Profile,
    path: &Path,
    credentials: S3Credentials,
) -> Result<S3Outcome> {
    upload_s3_file_with_cancellation(
        profile,
        path,
        credentials,
        crate::UploadCancellation::default(),
    )
}

pub fn upload_s3_file_with_cancellation(
    profile: &S3Profile,
    path: &Path,
    credentials: S3Credentials,
    cancel: crate::UploadCancellation,
) -> Result<S3Outcome> {
    upload_s3_object(profile, path, credentials, "bin", cancel, None)
}

/// Same transfer with a file ending, so a browser can show the object.
pub fn upload_s3_object(
    profile: &S3Profile,
    path: &Path,
    credentials: S3Credentials,
    extension: &str,
    cancel: crate::UploadCancellation,
    progress: Option<crate::UploadProgressReporter>,
) -> Result<S3Outcome> {
    cancel.check()?;
    ensure!(
        crate::valid_extension(extension),
        "Invalid S3 object file ending"
    );
    let endpoint = profile.validate()?;
    credentials.validate()?;
    upload_at_with_cancellation(
        profile,
        path,
        credentials,
        extension,
        endpoint,
        jiff::Timestamp::now()
            .strftime("%Y%m%dT%H%M%SZ")
            .to_string(),
        cancel,
        progress,
    )
}

#[cfg(test)]
fn upload_at(
    profile: &S3Profile,
    path: &Path,
    credentials: S3Credentials,
    endpoint: reqwest::Url,
    date: String,
) -> Result<S3Outcome> {
    upload_at_with_cancellation(
        profile,
        path,
        credentials,
        "bin",
        endpoint,
        date,
        crate::UploadCancellation::default(),
        None,
    )
}

fn upload_at_with_cancellation(
    profile: &S3Profile,
    path: &Path,
    credentials: S3Credentials,
    extension: &str,
    mut endpoint: reqwest::Url,
    date: String,
    cancel: crate::UploadCancellation,
    progress: Option<crate::UploadProgressReporter>,
) -> Result<S3Outcome> {
    cancel.check()?;
    let mut file = open_regular(path)?;
    cancel.verify_source_file(&file)?;
    let metadata = file.metadata()?;
    ensure!(
        metadata.len() <= crate::MAX_UPLOAD_BYTES,
        "S3 input exceeds 5 GiB"
    );
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    let mut remaining = metadata.len();
    while remaining > 0 {
        cancel.check()?;
        let wanted = remaining.min(buffer.len() as u64) as usize;
        let count = file.read(&mut buffer[..wanted])?;
        ensure!(count > 0, "S3 input ended while hashing");
        hash.update(&buffer[..count]);
        remaining -= count as u64;
    }
    ensure!(
        same_metadata(&metadata, &file.metadata()?),
        "S3 input changed while hashing"
    );
    let payload_hash = hex(hash.finalize());
    let key = if profile.key_prefix.is_empty() {
        format!("{}.{extension}", uuid::Uuid::new_v4())
    } else {
        format!("{}/{}.{extension}", profile.key_prefix, uuid::Uuid::new_v4())
    };
    let path = format!("/{}/{key}", profile.bucket);
    endpoint.set_path(&path);
    ensure!(
        endpoint.path() == path,
        "S3 object path changed during URL construction"
    );
    let host = endpoint
        .origin()
        .ascii_serialization()
        .split_once("://")
        .expect("validated endpoint has scheme")
        .1
        .to_owned();
    let headers = BTreeMap::from([
        (
            "content-type".into(),
            crate::storage_target::content_type(extension).into(),
        ),
        ("host".into(), host),
        ("if-none-match".into(), "*".into()),
        ("x-amz-content-sha256".into(), payload_hash.clone()),
        ("x-amz-date".into(), date.clone()),
    ]);
    let authorization = Zeroizing::new(authorization(
        &credentials,
        &profile.region,
        &date,
        "PUT",
        &path,
        &headers,
        &payload_hash,
    ));
    let mut auth = reqwest::header::HeaderValue::from_str(&authorization)?;
    auth.set_sensitive(true);
    drop(credentials);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()?;
    let result = runtime.block_on(async {
        tokio::select! {
            biased;
            _ = cancel.wait() => anyhow::bail!("S3 upload canceled; the remote object may exist and no retry was attempted"),
            result = async {
        let length = metadata.len();
        let moved = Arc::new(AtomicU64::new(0));
        while_moving(&moved, async {
            let client = crate::network::through_proxy(reqwest::Client::builder())?
                .redirect(reqwest::redirect::Policy::none())
                .retry(reqwest::retry::never())
                .connect_timeout(Duration::from_secs(5))
                .http1_only()
                .pool_max_idle_per_host(0)
                .no_gzip()
                .no_brotli()
                .no_deflate()
                .no_zstd()
                .build()?;
            let body =
                crate::upload::file_body(&file, 0, length, length, &moved, &cancel, progress).await?;
            let mut request = client
                .put(endpoint)
                .header(reqwest::header::AUTHORIZATION, auth)
                .header(reqwest::header::CONTENT_LENGTH, length)
                .header(reqwest::header::ACCEPT_ENCODING, "identity")
                .body(body);
            for (name, value) in headers {
                request = request.header(name, value);
            }
            let mut response = request
                .send()
                .await
                .map_err(|error| error.without_url())
                .context("S3 request failed; the remote object may exist and no retry was attempted")?;
            ensure!(
                response.status().as_u16() == 200,
                "S3 returned HTTP {}; the remote object may exist and no retry was attempted",
                response.status().as_u16()
            );
            ensure!(
                response.content_length().is_none_or(|length| length <= 1024 * 1024),
                "S3 response exceeds 1 MiB; the object may exist"
            );
            let etag = response_etag(response.headers())?;
            let mut received = 0usize;
            while let Some(chunk) = response.chunk().await.map_err(|error| error.without_url())? {
                received += chunk.len();
                ensure!(received <= 1024 * 1024, "S3 response exceeds 1 MiB; the object may exist");
            }
            Ok::<_, anyhow::Error>(S3Outcome { bucket: profile.bucket.clone(), key, etag })
        })
        .await
            } => result,
        }
    });
    result.context("S3 upload did not return a confirmed result; the remote object may exist and no retry was attempted")
}

/// Deletes one object. S3 also says yes if there was none.
pub fn delete_s3_object(profile: &S3Profile, key: &str, credentials: S3Credentials) -> Result<()> {
    let endpoint = profile.validate()?;
    credentials.validate()?;
    // Checks the key as well.
    profile.public_url(key)?;
    delete_at(
        profile,
        key,
        credentials,
        endpoint,
        &jiff::Timestamp::now().strftime("%Y%m%dT%H%M%SZ").to_string(),
    )
}

fn delete_at(
    profile: &S3Profile,
    key: &str,
    credentials: S3Credentials,
    mut endpoint: reqwest::Url,
    date: &str,
) -> Result<()> {
    let path = format!("/{}/{key}", profile.bucket);
    endpoint.set_path(&path);
    ensure!(
        endpoint.path() == path,
        "S3 object path changed during URL construction"
    );
    let host = endpoint.origin().ascii_serialization();
    let host = host.split_once("://").map_or("", |(_, host)| host).to_owned();
    let payload = hex(Sha256::digest(b""));
    let headers = BTreeMap::from([
        ("host".into(), host),
        ("x-amz-content-sha256".into(), payload.clone()),
        ("x-amz-date".into(), date.to_owned()),
    ]);
    let signature = Zeroizing::new(authorization(
        &credentials,
        &profile.region,
        date,
        "DELETE",
        &path,
        &headers,
        &payload,
    ));
    let mut signature = reqwest::header::HeaderValue::from_str(&signature)?;
    signature.set_sensitive(true);
    let client = crate::network::through_proxy(reqwest::Client::builder())?
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(20))
        .http1_only()
        .pool_max_idle_per_host(0)
        .build()?;
    let mut request = client
        .delete(endpoint)
        .header(reqwest::header::AUTHORIZATION, signature);
    for (name, value) in headers {
        request = request.header(name, value);
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()?;
    let response = runtime
        .block_on(request.send())
        .map_err(|error| error.without_url())
        .context("The storage did not answer; the file may still be there")?;
    let status = response.status().as_u16();
    ensure!(
        status != 403,
        "The access key of this storage may not delete files"
    );
    ensure!(
        matches!(status, 200 | 202 | 204 | 404),
        "The storage refused to delete the file (HTTP {status})"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::time::Instant;
    use super::*;
    use std::io::{BufRead, Write};

    fn profile() -> S3Profile {
        S3Profile {
            endpoint: "https://example.invalid".into(),
            region: "auto".into(),
            bucket: "fixture-bucket".into(),
            key_prefix: "safe/path".into(),
            credential: "main".into(),
            public_base: None,
        }
    }
    fn credentials() -> S3Credentials {
        S3Credentials::from_json(br#"{"access_key_id":"AKIAIOSFODNN7EXAMPLE","secret_access_key":"wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY"}"#).unwrap()
    }

    #[test]
    fn public_links_are_explicit_bounded_and_leave_credential_scope_unchanged() {
        let mut p = profile();
        let scope = p.credential_target().unwrap();
        assert_eq!(p.public_url("safe/path/image.png").unwrap(), None);
        p.public_base = Some("https://images.example.invalid/public/".into());
        assert_eq!(p.credential_target().unwrap(), scope);
        assert_eq!(
            p.public_url("safe/path/image.png").unwrap().as_deref(),
            Some("https://images.example.invalid/public/safe/path/image.png")
        );
        for key in [
            "",
            "/image.png",
            "../image.png",
            "a//b",
            "a?x=y",
            "a%2fb",
            "a#b",
        ] {
            assert!(p.public_url(key).is_err(), "{key}");
        }
        for base in [
            "http://images.example.invalid/",
            "https://images.example.invalid",
            "https://user:secret@images.example.invalid/",
            "https://images.example.invalid/?token=secret/",
            "https://images.example.invalid/#fragment/",
            "https://IMAGES.example.invalid/",
        ] {
            p.public_base = Some(base.into());
            assert!(p.validate().is_err(), "{base}");
        }
        p.public_base = Some(format!(
            "https://images.example.invalid/{}/",
            "a".repeat(1400)
        ));
        assert!(p.validate().is_err());
    }
    struct Fixture(std::path::PathBuf);
    impl Fixture {
        fn new() -> Self {
            let path =
                std::env::temp_dir().join(format!("shotlet-s3-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn aws_published_put_vector_matches_exact_authorization_signature() {
        let payload = "44ce7dd67c959e0d3524ffac1771dfbba87d2b6b4b4e99e42034a8b803f8b072";
        let headers = BTreeMap::from([
            ("date".into(), "Fri, 24 May 2013 00:00:00 GMT".into()),
            ("host".into(), "examplebucket.s3.amazonaws.com".into()),
            ("x-amz-content-sha256".into(), payload.into()),
            ("x-amz-date".into(), "20130524T000000Z".into()),
            ("x-amz-storage-class".into(), "REDUCED_REDUNDANCY".into()),
        ]);
        let result = authorization(
            &credentials(),
            "us-east-1",
            "20130524T000000Z",
            "PUT",
            "/test%24file.text",
            &headers,
            payload,
        );
        assert!(
            result.ends_with(
                "Signature=98ad721746da40c64f1a55b78f14c238d841ea1380cd77a1b5971af0ece108bd"
            ),
            "{result}"
        );
    }

    #[test]
    fn profiles_and_secrets_are_strict_and_scoped_without_networking() {
        let p = profile();
        assert_eq!(
            p.credential_target().unwrap(),
            "Screenshots/s3/https://example.invalid/fixture-bucket/main"
        );
        for endpoint in [
            "http://example.invalid",
            "https://example.invalid/",
            "https://user:secret@example.invalid",
            "https://example.invalid/path",
            "https://example.invalid?x=y",
            "https://EXAMPLE.invalid",
        ] {
            let mut p = profile();
            p.endpoint = endpoint.into();
            assert!(p.validate().is_err(), "{endpoint}");
        }
        for bucket in [
            "a",
            "ABC",
            "-abc",
            "abc-",
            "abc..def",
            "abc.-def",
            "abc-.def",
            "127.0.0.1",
        ] {
            let mut p = profile();
            p.bucket = bucket.into();
            assert!(p.validate().is_err(), "{bucket}");
        }
        for prefix in [
            "/a", "a/", "a//b", ".", "a/../b", "a b", "a%20b", "ü", "{key}",
        ] {
            let mut p = profile();
            p.key_prefix = prefix.into();
            assert!(p.validate().is_err(), "{prefix}");
        }
        for text in [
            b"{}".as_slice(),
            br#"{"access_key_id":"A","secret_access_key":"B","token":"C"}"#,
            br#"{"access_key_id":"A","access_key_id":"B","secret_access_key":"C"}"#,
            br#"{"access_key_id":"A","secret_access_key":"has space"}"#,
        ] {
            assert!(S3Credentials::from_json(text).is_err());
        }
        assert!(S3Credentials::from_json(&vec![b' '; 4097]).is_err());
        let fixture = Fixture::new();
        let path = fixture.0.join("profile.json");
        std::fs::write(&path,br#"{"endpoint":"https://example.invalid","region":"auto","bucket":"abc","credential":"main","unknown":1}"#).unwrap();
        assert!(S3Profile::load(&path).is_err());
        std::fs::write(&path, vec![b' '; 16385]).unwrap();
        assert!(S3Profile::load(&path).is_err());
        assert!(S3Profile::load(&fixture.0).is_err());
    }

    #[test]
    fn a_folder_is_no_file_to_upload() {
        let fixture = Fixture::new();
        assert!(upload_s3_file(&profile(), &fixture.0, credentials()).is_err());
    }

    #[test]
    fn response_etag_rejects_duplicates_and_non_ascii() {
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert(
            reqwest::header::ETAG,
            reqwest::header::HeaderValue::from_static("\"etag\""),
        );
        assert_eq!(
            response_etag(&headers).unwrap().as_deref(),
            Some("\"etag\"")
        );
        headers.append(
            reqwest::header::ETAG,
            reqwest::header::HeaderValue::from_static("other"),
        );
        assert!(response_etag(&headers).is_err());
        headers.clear();
        headers.insert(
            reqwest::header::ETAG,
            reqwest::header::HeaderValue::from_bytes(&[0xff]).unwrap(),
        );
        assert!(response_etag(&headers).is_err());
        headers.clear();
        headers.insert(
            reqwest::header::ETAG,
            reqwest::header::HeaderValue::from_str(&"x".repeat(257)).unwrap(),
        );
        assert!(response_etag(&headers).is_err());
    }

    fn server(
        status: u16,
        body: &'static [u8],
    ) -> (reqwest::Url, std::thread::JoinHandle<Vec<u8>>) {
        server_with_signal(status, body, None)
    }

    fn server_with_signal(
        status: u16,
        body: &'static [u8],
        signal: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    ) -> (reqwest::Url, std::thread::JoinHandle<Vec<u8>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url =
            reqwest::Url::parse(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
        let worker = std::thread::spawn(move || {
            let started = Instant::now();
            let (mut socket, _) = loop {
                match listener.accept() {
                    Ok(value) => break value,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && started.elapsed() < Duration::from_secs(5) =>
                    {
                        std::thread::sleep(Duration::from_millis(5))
                    }
                    Err(e) => panic!("{e}"),
                }
            };
            // Accepted sockets inherit nonblocking mode on some supported platforms.
            socket.set_nonblocking(false).unwrap();
            socket
                .set_write_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut reader = std::io::BufReader::new(&mut socket);
            let mut request = Vec::new();
            let mut length = 0;
            loop {
                let mut line = String::new();
                assert!(reader.read_line(&mut line).unwrap() > 0);
                request.extend_from_slice(line.as_bytes());
                assert!(request.len() < 16384);
                if line == "\r\n" {
                    break;
                }
                if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
            }
            assert!(length < 16384);
            let mut bytes = vec![0; length];
            reader.read_exact(&mut bytes).unwrap();
            request.extend(bytes);
            drop(reader);
            if let Some(signal) = signal {
                signal.store(true, std::sync::atomic::Ordering::SeqCst);
                let mut byte = [0];
                assert_eq!(
                    socket.read(&mut byte).unwrap(),
                    0,
                    "Canceled S3 request did not close its connection"
                );
                return request;
            }
            write!(socket,"HTTP/1.1 {status} Result\r\nContent-Length: {}\r\nETag: \"fixture-etag\"\r\nLocation: http://127.0.0.1:1/never\r\nConnection: close\r\n\r\n",body.len()).unwrap();
            socket.write_all(body).unwrap();
            request
        });
        (url, worker)
    }

    #[test]
    fn signal_cancellation_prevents_admission_and_closes_a_waiting_s3_request() {
        use std::sync::{Arc, atomic::AtomicBool};
        let flag = Arc::new(AtomicBool::new(true));
        let result = upload_s3_file_with_cancellation(
            &profile(),
            Path::new("absent-canceled-s3-input"),
            credentials(),
            crate::UploadCancellation::with_atomic_flag(flag),
        );
        assert!(result.unwrap_err().to_string().contains("canceled"));

        let fixture = Fixture::new();
        let path = fixture.0.join("input");
        std::fs::write(&path, b"bounded explicit upload").unwrap();
        let flag = Arc::new(AtomicBool::new(false));
        let (url, server) = server_with_signal(200, b"", Some(flag.clone()));
        let result = upload_at_with_cancellation(
            &profile(),
            &path,
            credentials(),
            "bin",
            url,
            "20261115T120000Z".into(),
            crate::UploadCancellation::with_atomic_flag(flag),
            None,
        );
        let error = format!("{:#}", result.unwrap_err());
        assert!(
            error.contains("canceled") && error.contains("remote object may exist"),
            "{error}"
        );
        assert!(server.join().unwrap().ends_with(b"bounded explicit upload"));
    }

    #[test]
    fn loopback_put_has_exact_signature_body_precondition_and_no_redirect_retry() {
        let fixture = Fixture::new();
        let path = fixture.0.join("source-private-name");
        let payload = b"synthetic signed source\0with bytes";
        std::fs::write(&path, payload).unwrap();
        for status in [200, 302, 409, 412, 202] {
            let (url, worker) = server(status, b"");
            let expected_host =
                url.host_str().unwrap().to_owned() + ":" + &url.port().unwrap().to_string();
            let result = upload_at(
                &profile(),
                &path,
                credentials(),
                url,
                "20261115T120000Z".into(),
            );
            let request = worker.join().unwrap();
            let split = request.windows(4).position(|p| p == b"\r\n\r\n").unwrap() + 4;
            assert_eq!(&request[split..], payload);
            let text = std::str::from_utf8(&request[..split]).unwrap();
            let line = text.lines().next().unwrap();
            let uri = line.split(' ').nth(1).unwrap();
            assert!(uri.starts_with("/fixture-bucket/safe/path/"));
            assert!(uri.ends_with(".bin"));
            assert!(!uri.contains("source-private-name"));
            let headers: BTreeMap<String, String> = BTreeMap::from([
                ("content-type".into(), "application/octet-stream".into()),
                ("host".into(), expected_host),
                ("if-none-match".into(), "*".into()),
                ("x-amz-content-sha256".into(), hex(Sha256::digest(payload))),
                ("x-amz-date".into(), "20261115T120000Z".into()),
            ]);
            for (name, value) in &headers {
                assert!(
                    text.lines().any(|line| {
                        line.split_once(':')
                            .is_some_and(|(actual_name, actual_value)| {
                                actual_name.eq_ignore_ascii_case(name)
                                    && actual_value.trim() == value
                            })
                    }),
                    "missing signed header {name}"
                );
            }
            assert!(text.lines().any(|l| l.eq_ignore_ascii_case(&format!(
                "authorization: {}",
                authorization(
                    &credentials(),
                    "auto",
                    "20261115T120000Z",
                    "PUT",
                    uri,
                    &headers,
                    &hex(Sha256::digest(payload))
                )
            ))));
            if status == 200 {
                let outcome = result.unwrap();
                assert_eq!(outcome.etag.as_deref(), Some("\"fixture-etag\""));
                assert_eq!(outcome.bucket, "fixture-bucket");
            } else {
                assert!(result.is_err(), "{status}");
            }
            assert_eq!(std::fs::read(&path).unwrap(), payload);
        }
    }

    #[test]
    fn empty_file_upload_and_wire_response_limits_are_enforced() {
        let fixture = Fixture::new();
        let path = fixture.0.join("empty");
        std::fs::write(&path, []).unwrap();
        let (url, worker) = server(200, b"");
        let result = upload_at(
            &profile(),
            &path,
            credentials(),
            url,
            "20261115T120000Z".into(),
        );
        let request = worker.join().unwrap();
        assert!(result.is_ok());
        assert!(
            std::str::from_utf8(&request)
                .unwrap()
                .to_lowercase()
                .contains("content-length: 0")
        );
        for headers in [
            "Content-Length: 1048577\r\n",
            "Content-Length: 0\r\nETag: one\r\nETag: two\r\n",
            &format!("Content-Length: 0\r\nETag: {}\r\n", "x".repeat(257)),
            "Transfer-Encoding: chunked\r\n",
        ] {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let url =
                reqwest::Url::parse(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
            let headers = headers.to_owned();
            let server = std::thread::spawn(move || {
                let start = Instant::now();
                let (mut socket, _) = loop {
                    match listener.accept() {
                        Ok(pair) => break pair,
                        Err(error)
                            if error.kind() == std::io::ErrorKind::WouldBlock
                                && start.elapsed() < Duration::from_secs(5) =>
                        {
                            std::thread::sleep(Duration::from_millis(5))
                        }
                        Err(error) => panic!("{error}"),
                    }
                };
                socket.set_nonblocking(false).unwrap();
                socket
                    .set_write_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut reader = std::io::BufReader::new(&mut socket);
                loop {
                    let mut line = String::new();
                    assert!(reader.read_line(&mut line).unwrap() > 0);
                    if line == "\r\n" {
                        break;
                    }
                }
                drop(reader);
                let _ = write!(
                    socket,
                    "HTTP/1.1 200 OK\r\n{headers}Connection: close\r\n\r\n"
                );
                if headers.starts_with("Transfer-Encoding") {
                    let _ = write!(socket, "100001\r\n");
                    let chunk = [b'x'; 65536];
                    for _ in 0..16 {
                        if socket.write_all(&chunk).is_err() {
                            break;
                        }
                    }
                    let _ = socket.write_all(b"x\r\n0\r\n\r\n");
                }
            });
            assert!(
                upload_at(
                    &profile(),
                    &path,
                    credentials(),
                    url,
                    "20261115T120000Z".into()
                )
                .is_err()
            );
            server.join().unwrap();
        }
        assert_eq!(std::fs::metadata(path).unwrap().len(), 0);
    }
}
