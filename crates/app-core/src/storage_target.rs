//! Upload destinations that are not a plain HTTP host: S3-compatible storage, FTP servers, the
//! Shotlet Cloud and cloud drives. Secrets stay in the system credential store.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{path::Path, sync::OnceLock, time::Duration};

const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_ANSWER_BYTES: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum FtpProtocol {
    Ftps,
    Sftp,
    Ftp,
}

impl FtpProtocol {
    pub fn default_port(self) -> u16 {
        if self == Self::Sftp { 22 } else { 21 }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum StorageTarget {
    S3 {
        endpoint: String,
        region: String,
        bucket: String,
        #[serde(default)]
        key_prefix: String,
        /// Address under which uploaded objects can be opened; ends with a slash.
        public_base: String,
    },
    Ftp {
        protocol: FtpProtocol,
        host: String,
        port: u16,
        directory: String,
        public_base: String,
        /// SHA256 fingerprint of the server key; SFTP only.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        host_key: Option<String>,
    },
    /// The address and login are those of the destination itself.
    Cloud {},
    /// Google Drive, OneDrive or Dropbox.
    Drive(crate::DriveAccount),
}

impl StorageTarget {
    pub fn label(&self) -> &'static str {
        match self {
            Self::S3 { .. } => "S3",
            Self::Ftp { protocol, .. } => match protocol {
                FtpProtocol::Ftps => "FTPS",
                FtpProtocol::Sftp => "SFTP",
                FtpProtocol::Ftp => "FTP",
            },
            Self::Cloud {} => "Shotlet Cloud",
            Self::Drive(account) => account.service.label(),
        }
    }

    pub(crate) fn public_base(&self) -> Option<&str> {
        match self {
            Self::S3 { public_base, .. } | Self::Ftp { public_base, .. } => Some(public_base),
            Self::Cloud {} => None,
            Self::Drive(account) => Some(account.service.website()),
        }
    }

    pub(crate) fn validate(&self) -> Result<()> {
        let base = match self {
            Self::S3 { .. } => {
                self.s3_profile().expect("S3 target").validate()?;
                self.public_base()
            }
            Self::Ftp {
                host, directory, ..
            } => {
                ensure!(
                    (1..=253).contains(&host.len())
                        && !host.contains(['/', '@', ' '])
                        && !host.chars().any(char::is_control),
                    "Enter only the server name, for example files.example.com"
                );
                ensure!(
                    directory.starts_with('/') && directory.len() <= 1024,
                    "The folder must start with /"
                );
                self.public_base()
            }
            Self::Cloud {} => None,
            Self::Drive(account) => {
                account.validate()?;
                self.public_base()
            }
        };
        if let Some(base) = base {
            let url = reqwest::Url::parse(base).context("Enter the public address of the files")?;
            ensure!(
                url.scheme() == "https" && base.ends_with('/') && url.as_str() == base,
                "The public address must start with https:// and end with /"
            );
        }
        Ok(())
    }

    pub fn s3_profile(&self) -> Option<crate::S3Profile> {
        let Self::S3 {
            endpoint,
            region,
            bucket,
            key_prefix,
            public_base,
        } = self
        else {
            return None;
        };
        Some(crate::S3Profile {
            endpoint: endpoint.clone(),
            region: region.clone(),
            bucket: bucket.clone(),
            key_prefix: key_prefix.clone(),
            credential: "app".into(),
            public_base: Some(public_base.clone()),
        })
    }
}

/// Transfers owned by the desktop crate; called on background threads only.
#[derive(Clone, Copy)]
pub struct StorageBackend {
    /// Uploads one file under a random name with the given ending and returns its public link.
    pub upload: fn(&StorageTarget, &Path, &str, crate::UploadCancellation) -> Result<String>,
    /// Keeps user name and secret in the system credential store.
    pub store_login: fn(&StorageTarget, &str, &str) -> Result<()>,
}

static BACKEND: OnceLock<StorageBackend> = OnceLock::new();

pub fn install_storage_backend(backend: StorageBackend) -> Result<()> {
    BACKEND
        .set(backend)
        .map_err(|_| anyhow::anyhow!("The storage backend is already installed"))
}

pub fn storage_backend() -> Option<&'static StorageBackend> {
    BACKEND.get()
}

/// A short harmless file ending, or `bin`.
pub fn upload_extension(path: &Path) -> String {
    path.extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase)
        .filter(|value| valid_extension(value))
        .unwrap_or_else(|| "bin".into())
}

pub fn valid_extension(value: &str) -> bool {
    (1..=8).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
}

/// Only types a browser may show without running anything.
pub(crate) fn content_type(extension: &str) -> &'static str {
    match extension {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "txt" => "text/plain; charset=utf-8",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
}

/// Sends one file to the cloud, then asks for a link. `uploads` is the full upload address.
pub(crate) async fn upload_to_cloud(
    uploads: reqwest::Url,
    login: Option<reqwest::header::HeaderValue>,
    file: std::fs::File,
    filename: String,
) -> Result<String> {
    use tokio::io::AsyncReadExt as _;
    let length = file.metadata()?.len();
    ensure!(
        (1..=MAX_FILE_BYTES).contains(&length),
        "The cloud takes files of up to 64 MiB"
    );
    let client = crate::network::through_proxy(reqwest::Client::builder())?
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(60))
        .pool_max_idle_per_host(1)
        .build()?;
    let signed = |request: reqwest::RequestBuilder| match &login {
        Some(login) => request.header(reqwest::header::AUTHORIZATION, login.clone()),
        None => request,
    };
    let body = reqwest::Body::wrap_stream(tokio_util::io::ReaderStream::with_capacity(
        tokio::fs::File::from_std(file).take(length),
        64 * 1024,
    ));
    let published: serde_json::Value = answer(
        signed(client.post(uploads.clone()))
            .header("idempotency-key", uuid::Uuid::new_v4().to_string())
            .header("x-file-name", filename)
            .header(reqwest::header::CONTENT_LENGTH, length)
            .body(body),
        "upload",
    )
    .await?;
    let id: uuid::Uuid = published["file_id"]
        .as_str()
        .and_then(|id| id.parse().ok())
        .context("The cloud stored the file but did not name it")?;
    let base = uploads
        .join("/v1/files/")
        .and_then(|url| url.join(&format!("{id}/shares")))?;
    // A share stays until it is revoked on the website; a plain link ends after minutes.
    let link = answer(
        signed(client.post(base))
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(r#"{"lifetime":"never"}"#),
        "link",
    )
    .await?;
    let link = link["url"]
        .as_str()
        .context("The cloud stored the file but returned no link")?;
    let link = uploads.join(link)?;
    ensure!(
        link.origin() == uploads.origin(),
        "The cloud returned a link to another server"
    );
    Ok(link.into())
}

async fn answer(request: reqwest::RequestBuilder, step: &str) -> Result<serde_json::Value> {
    let mut response = request
        .send()
        .await
        .map_err(|error| error.without_url())
        .context("The cloud did not answer; the file may already be there")?;
    let status = response.status().as_u16();
    if let Some(reason) = crate::cloud_account::refusal(status) {
        anyhow::bail!(reason);
    }
    ensure!(
        response.status().is_success(),
        "The cloud refused the {step} (HTTP {status})"
    );
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| error.without_url())?
    {
        ensure!(
            bytes.len() + chunk.len() <= MAX_ANSWER_BYTES,
            "The cloud answer is too long"
        );
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).context("The cloud answer is not valid")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, Read, Write};

    #[test]
    fn a_cloud_upload_sends_the_file_and_returns_its_absolute_link() -> Result<()> {
        let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
        let base = reqwest::Url::parse(&format!("http://{}/v1/uploads", listener.local_addr()?))?;
        let id = "0190b8a0-0000-7000-8000-000000000001";
        let server = std::thread::spawn(move || -> Vec<(String, Vec<u8>)> {
            let mut requests = Vec::new();
            let mut reader = None;
            for reply in [
                format!(r#"{{"file_id":"{id}"}}"#),
                format!(r#"{{"id":"{id}","url":"/v1/shares/{id}?sig=a"}}"#),
            ] {
                let mut stream = reader.take().unwrap_or_else(|| {
                    std::io::BufReader::new(listener.accept().unwrap().0)
                });
                let (mut head, mut length) = (String::new(), 0usize);
                loop {
                    let mut line = String::new();
                    if stream.read_line(&mut line).unwrap() == 0 {
                        // The pooled connection was closed; take the next one.
                        stream = std::io::BufReader::new(listener.accept().unwrap().0);
                        continue;
                    }
                    if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap();
                    }
                    if line == "\r\n" {
                        break;
                    }
                    head.push_str(&line);
                }
                let mut body = vec![0; length];
                stream.read_exact(&mut body).unwrap();
                write!(
                    stream.get_mut(),
                    "HTTP/1.1 200 OK\r\ncontent-length: {}\r\n\r\n{reply}",
                    reply.len()
                )
                .unwrap();
                requests.push((head.to_ascii_lowercase(), body));
                reader = Some(stream);
            }
            requests
        });
        let path = std::env::temp_dir().join(format!("cloud-{}.txt", uuid::Uuid::new_v4()));
        std::fs::write(&path, b"synthetic")?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let link = runtime.block_on(upload_to_cloud(
            base.clone(),
            Some(reqwest::header::HeaderValue::from_static("Bearer synthetic")),
            std::fs::File::open(&path)?,
            "file.txt".into(),
        ))?;
        std::fs::remove_file(path)?;
        assert_eq!(link, base.join(&format!("/v1/shares/{id}?sig=a"))?.as_str());
        let requests = server.join().unwrap();
        assert!(requests[0].0.starts_with("post /v1/uploads "));
        assert!(requests[0].0.contains("idempotency-key: "));
        assert!(requests[0].0.contains("x-file-name: file.txt"));
        assert_eq!(requests[0].1, b"synthetic");
        assert!(requests[1].0.starts_with(&format!("post /v1/files/{id}/shares ")));
        assert_eq!(requests[1].1, br#"{"lifetime":"never"}"#);
        assert!(requests.iter().all(|(head, _)| head.contains("authorization: bearer synthetic")));
        Ok(())
    }

    #[test]
    fn storage_destinations_are_checked_and_survive_a_round_trip() {
        let target = |public_base: &str| StorageTarget::S3 {
            endpoint: "https://s3.example.invalid".into(),
            region: "auto".into(),
            bucket: "shots".into(),
            key_prefix: String::new(),
            public_base: public_base.into(),
        };
        let destination =
            crate::UploadDestination::storage(target("https://cdn.example.invalid/")).unwrap();
        assert_eq!(destination.origin(), "https://cdn.example.invalid");
        assert_eq!(destination.request_method(), "S3");
        let json = serde_json::to_vec(&destination).unwrap();
        assert!(crate::UploadDestination::from_json_snapshot(&json).unwrap() == destination);
        for wrong in ["", "http://cdn.example.invalid/", "https://cdn.example.invalid/a"] {
            assert!(crate::UploadDestination::storage(target(wrong)).is_err(), "{wrong}");
        }
        let cloud = crate::UploadDestination::cloud("https://cloud.example.invalid").unwrap();
        assert_eq!(cloud.origin(), "https://cloud.example.invalid");
        assert!(crate::UploadDestination::cloud("http://cloud.example.invalid").is_err());
        assert_eq!(upload_extension(Path::new("a.PNG")), "png");
        assert_eq!(upload_extension(Path::new("a.p/g")), "bin");
    }
}
