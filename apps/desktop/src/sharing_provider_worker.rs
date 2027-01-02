//! Private SFTP worker: the SSH client and its runtime exist only in this isolated child.
//!
//! It offers the server exactly one login method: the password or the explicitly
//! named private key. It never uses an agent, keyboard prompts or a proxy.

use super::sharing_provider::{Credentials, NativeSftpConfig};
use anyhow::{Context, Result, ensure};
use russh::{
    AlgorithmKind,
    client::{self, Handle},
    keys::{Algorithm, EcdsaCurve, HashAlg, PrivateKeyWithHashAlg, PublicKeyOrCertificate},
};
use russh_sftp::{
    client::SftpSession,
    protocol::{FileAttributes, OpenFlags},
};
use std::{
    borrow::Cow,
    ffi::OsString,
    io::{Read, Write},
    sync::Arc,
    time::Duration,
};
use tokio::{io::AsyncWriteExt, time::timeout};
use zeroize::{Zeroize, Zeroizing};

const CONNECT_LIMIT: Duration = Duration::from_secs(5);
/// For everything before the first byte, and for each answer of the server.
const STEP_LIMIT: Duration = Duration::from_secs(60);
const KEY_FILE_LIMIT: u64 = 64 * 1024;
const FAILED: &str = "Native SFTP transfer failed or did not confirm every input byte";

/// A server presents one host key per connection, while the profile may pin any of
/// its keys, so each kind is asked for in turn.
const HOST_KEYS: [&[Algorithm]; 5] = [
    &[Algorithm::Ed25519],
    &[Algorithm::Ecdsa {
        curve: EcdsaCurve::NistP256,
    }],
    &[
        Algorithm::Rsa {
            hash: Some(HashAlg::Sha512),
        },
        Algorithm::Rsa {
            hash: Some(HashAlg::Sha256),
        },
        Algorithm::Rsa { hash: None },
    ],
    &[Algorithm::Ecdsa {
        curve: EcdsaCurve::NistP384,
    }],
    &[Algorithm::Ecdsa {
        curve: EcdsaCurve::NistP521,
    }],
];

struct PinnedHost(String);

impl client::Handler for PinnedHost {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        presented: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        Ok(match presented {
            PublicKeyOrCertificate::PublicKey { key, .. } => {
                key.fingerprint(HashAlg::Sha256).to_string() == self.0
            }
            PublicKeyOrCertificate::Certificate(_) => false,
        })
    }
}

/// Splits a URL already checked by `NativeSftpConfig::decode`; its path needs no decoding.
fn target(url: &str) -> Result<(&str, u16, &str)> {
    let rest = url
        .strip_prefix("sftp://")
        .context("Invalid private provider URL")?;
    let (authority, path) = rest.split_at(rest.find('/').context("Invalid private provider URL")?);
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) if !port.ends_with(']') => {
            (host, port.parse().context("Invalid private provider URL")?)
        }
        _ => (authority, 22),
    };
    let host = host
        .strip_prefix('[')
        .and_then(|host| host.strip_suffix(']'))
        .unwrap_or(host);
    Ok((host, port, path))
}

/// Connects without sending credentials; only a server owning the pinned key is returned.
async fn connect(host: &str, port: u16, pin: &str) -> Result<Handle<PinnedHost>> {
    let pin = pin.strip_prefix("SHA256:").unwrap_or(pin);
    let pin = format!("SHA256:{}", pin.trim_end_matches('='));
    for algorithms in HOST_KEYS {
        let mut config = client::Config::default();
        config.nodelay = true;
        config.preferred.key = Cow::Borrowed(algorithms);
        let attempt = client::connect(Arc::new(config), (host, port), PinnedHost(pin.clone()));
        match timeout(CONNECT_LIMIT, attempt).await {
            Ok(Ok(session)) => return Ok(session),
            Ok(Err(
                russh::Error::UnknownKey
                | russh::Error::NoCommonAlgo {
                    kind: AlgorithmKind::Key,
                    ..
                },
            )) => {}
            _ => anyhow::bail!("Could not open an SSH connection to the server"),
        }
    }
    anyhow::bail!("The SSH server does not have the pinned host key")
}

async fn authenticate(session: &mut Handle<PinnedHost>, credentials: &Credentials) -> Result<()> {
    let result = match credentials {
        Credentials::Password { username, password } => {
            session.authenticate_password(username, password).await
        }
        Credentials::SshKey {
            username,
            private_key,
            passphrase,
        } => {
            let mut text = Zeroizing::new(String::new());
            std::fs::File::open(private_key)
                .and_then(|file| file.take(KEY_FILE_LIMIT).read_to_string(&mut text))
                .map_err(|_| anyhow::anyhow!("Could not read the SSH private key"))?;
            let passphrase = Some(passphrase.as_str()).filter(|value| !value.is_empty());
            let key = russh::keys::decode_secret_key(&text, passphrase)
                .map_err(|_| anyhow::anyhow!("Could not open the SSH private key"))?;
            let hash = if key.algorithm().is_rsa() {
                session
                    .best_supported_rsa_hash()
                    .await
                    .map_err(|_| anyhow::anyhow!(FAILED))?
                    .flatten()
            } else {
                None
            };
            let key = PrivateKeyWithHashAlg::new(Arc::new(key), hash);
            session.authenticate_publickey(username, key).await
        }
    };
    ensure!(
        result.is_ok_and(|result| result.success()),
        "The SSH server refused the login"
    );
    Ok(())
}

async fn upload(config: &NativeSftpConfig, input: &mut dyn Read) -> Result<()> {
    let (host, port, path) = target(&config.url)?;
    let mut session = connect(host, port, &config.host_sha256).await?;
    timeout(STEP_LIMIT, authenticate(&mut session, &config.credentials))
        .await
        .map_err(|_| anyhow::anyhow!(FAILED))??;
    // Server messages are untrusted and never reach the user.
    let failed = |_| anyhow::anyhow!(FAILED);
    let channel = session.channel_open_session().await.map_err(failed)?;
    channel
        .request_subsystem(true, "sftp")
        .await
        .map_err(failed)?;
    let failed = |_| anyhow::anyhow!(FAILED);
    let sftp = SftpSession::new(channel.into_stream())
        .await
        .map_err(failed)?;
    sftp.set_timeout(STEP_LIMIT.as_secs());
    let mut file = sftp
        .open_with_flags_and_attributes(
            path,
            OpenFlags::CREATE | OpenFlags::WRITE | OpenFlags::TRUNCATE,
            FileAttributes {
                permissions: Some(0o644),
                ..FileAttributes::empty()
            },
        )
        .await
        .map_err(failed)?;
    let failed = |_| anyhow::anyhow!(FAILED);
    let mut buffer = vec![0; 64 * 1024];
    let mut remaining = config.bytes;
    while remaining > 0 {
        let length = remaining.min(buffer.len() as u64) as usize;
        input.read_exact(&mut buffer[..length]).map_err(failed)?;
        file.write_all(&buffer[..length]).await.map_err(failed)?;
        remaining -= length as u64;
    }
    // Waits until the server has acknowledged every write and the close itself.
    file.close().await.map_err(failed)
}

pub(super) fn transfer(config: &NativeSftpConfig, input: &mut dyn Read) -> Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("Native provider engine initialization failed")?;
    // The parent process ends a transfer that no longer moves.
    let result = runtime.block_on(upload(config, input));
    // A name lookup that is still running must not hold back the result.
    runtime.shutdown_background();
    result
}

pub(crate) fn run(args: &[OsString]) -> Result<()> {
    ensure!(
        args.len() == 2 && args[0] == "--config",
        "Invalid private provider-engine invocation"
    );
    let path = args[1].to_str().context("Invalid private provider pipe")?;
    #[cfg(unix)]
    ensure!(
        path == "/dev/fd/3",
        "Private provider engine requires its inherited configuration pipe"
    );
    #[cfg(target_os = "windows")]
    {
        let identifier = path
            .strip_prefix(r"\\.\pipe\shotlet-provider-")
            .context("Private provider engine requires its configuration pipe")?;
        ensure!(
            uuid::Uuid::parse_str(identifier).is_ok(),
            "Invalid private provider pipe identifier"
        );
    }
    let mut configuration = Zeroizing::new(Vec::with_capacity(8193));
    std::fs::File::open(path)
        .context("Could not open private provider pipe")?
        .take(8193)
        .read_to_end(&mut configuration)
        .context("Could not read private provider configuration")?;
    let config = NativeSftpConfig::decode(&configuration)?;
    configuration.zeroize();
    transfer(&config, &mut std::io::stdin().lock())?;
    let mut output = std::io::stdout().lock();
    writeln!(output, "000\n{}", config.bytes)
        .and_then(|_| output.flush())
        .context("SFTP completed but its result could not be written")
}

#[cfg(test)]
mod tests {
    use super::*;
    use russh::{
        Channel, ChannelId,
        keys::{PrivateKey, key::safe_rng, ssh_key::LineEnding},
        server::{self, Auth, ChannelOpenHandle, Msg, Session, VerifiedPublicKey},
    };
    use russh_sftp::protocol::{self, SftpHandle, SftpString, Status, StatusCode};
    use std::sync::Mutex;

    const PATH: &str = "/uploads/0123456789abcdef0123456789abcdef.bin";

    #[derive(Default)]
    struct Seen {
        logins: Vec<String>,
        path: String,
        mode: Option<u32>,
        data: Vec<u8>,
        closed: bool,
    }

    #[derive(Clone)]
    struct Peer {
        seen: Arc<Mutex<Seen>>,
        password: &'static str,
        key: Option<russh::keys::PublicKey>,
        refuse_writes: bool,
        channel: Arc<Mutex<Option<Channel<Msg>>>>,
    }

    impl Peer {
        fn login(&self, name: String, accepted: bool) -> Auth {
            self.seen.lock().unwrap().logins.push(name);
            if accepted {
                Auth::Accept
            } else {
                Auth::reject()
            }
        }
    }

    impl server::Handler for Peer {
        type Error = russh::Error;

        async fn auth_none(&mut self, _: &str) -> Result<Auth, Self::Error> {
            Ok(self.login("none".into(), false))
        }
        async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, Self::Error> {
            let accepted = user == "synthetic" && password == self.password;
            Ok(self.login("password".into(), accepted))
        }
        async fn auth_publickey(
            &mut self,
            user: &str,
            key: VerifiedPublicKey<'_>,
        ) -> Result<Auth, Self::Error> {
            let known = self.key.as_ref().map(|key| key.key_data());
            let accepted = user == "synthetic" && known == Some(key.public_key.key_data());
            Ok(self.login("publickey".into(), accepted))
        }
        async fn channel_open_session(
            &mut self,
            channel: Channel<Msg>,
            reply: ChannelOpenHandle,
            _: &mut Session,
        ) -> Result<(), Self::Error> {
            *self.channel.lock().unwrap() = Some(channel);
            reply.accept().await;
            Ok(())
        }
        async fn subsystem_request(
            &mut self,
            id: ChannelId,
            name: &str,
            session: &mut Session,
        ) -> Result<(), Self::Error> {
            assert_eq!(name, "sftp");
            let channel = self.channel.lock().unwrap().take().unwrap();
            session.channel_success(id)?;
            russh_sftp::server::run(channel.into_stream(), self.clone()).await;
            Ok(())
        }
    }

    fn status(id: u32) -> Status {
        Status {
            id,
            status_code: StatusCode::Ok,
            error_message: String::new(),
            language_tag: String::new(),
        }
    }

    impl russh_sftp::server::Handler for Peer {
        type Error = StatusCode;

        fn unimplemented(&self) -> Self::Error {
            StatusCode::OpUnsupported
        }
        async fn open(
            &mut self,
            id: u32,
            path: SftpString,
            _: OpenFlags,
            attributes: FileAttributes,
        ) -> Result<protocol::Handle, Self::Error> {
            let mut seen = self.seen.lock().unwrap();
            seen.path = path;
            seen.mode = attributes.permissions;
            Ok(protocol::Handle {
                id,
                handle: "file".into(),
            })
        }
        async fn write(
            &mut self,
            id: u32,
            _: SftpHandle,
            offset: u64,
            data: Vec<u8>,
        ) -> Result<Status, Self::Error> {
            if self.refuse_writes {
                return Err(StatusCode::Failure);
            }
            let mut seen = self.seen.lock().unwrap();
            assert_eq!(offset, seen.data.len() as u64);
            seen.data.extend(data);
            Ok(status(id))
        }
        async fn close(&mut self, id: u32, _: SftpHandle) -> Result<Status, Self::Error> {
            self.seen.lock().unwrap().closed = true;
            Ok(status(id))
        }
    }

    struct Fixture {
        seen: Arc<Mutex<Seen>>,
        port: u16,
        _runtime: tokio::runtime::Runtime,
    }

    fn serve(keys: Vec<PrivateKey>, user_key: Option<&PrivateKey>, refuse_writes: bool) -> Fixture {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let listener = runtime
            .block_on(tokio::net::TcpListener::bind(("127.0.0.1", 0)))
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = Arc::new(Mutex::new(Seen::default()));
        let peer = Peer {
            seen: seen.clone(),
            password: "not-a-real-secret",
            key: user_key.map(|key| key.public_key().clone()),
            refuse_writes,
            channel: Arc::default(),
        };
        let mut config = server::Config::default();
        config.keys = keys;
        config.auth_rejection_time = Duration::ZERO;
        let config = Arc::new(config);
        runtime.spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let (config, peer) = (config.clone(), peer.clone());
                tokio::spawn(async move {
                    if let Ok(session) = server::run_stream(config, stream, peer).await {
                        let _ = session.await;
                    }
                });
            }
        });
        Fixture {
            seen,
            port,
            _runtime: runtime,
        }
    }

    fn key(algorithm: Algorithm) -> PrivateKey {
        PrivateKey::random(&mut safe_rng(), algorithm).unwrap()
    }

    fn password(value: &str) -> Credentials {
        Credentials::Password {
            username: "synthetic".into(),
            password: value.into(),
        }
    }

    fn config(
        fixture: &Fixture,
        host: &PrivateKey,
        credentials: Credentials,
        bytes: u64,
    ) -> NativeSftpConfig {
        NativeSftpConfig {
            version: 1,
            url: format!("sftp://127.0.0.1:{}{PATH}", fixture.port),
            host_sha256: host.public_key().fingerprint(HashAlg::Sha256).to_string(),
            credentials,
            bytes,
        }
    }

    #[test]
    fn uploads_exactly_the_announced_bytes_with_one_password_login() {
        let host = key(Algorithm::Ed25519);
        for length in [0, 5, 3 * 1024 * 1024 + 7] {
            let fixture = serve(vec![host.clone()], None, false);
            let source: Vec<u8> = (0..length + 9).map(|index| (index % 251) as u8).collect();
            let mut input = &source[..];
            let config = config(
                &fixture,
                &host,
                password("not-a-real-secret"),
                length as u64,
            );
            transfer(&config, &mut input).unwrap();
            assert_eq!(input.len(), 9, "nothing past the announced end is read");
            let seen = fixture.seen.lock().unwrap();
            assert!(
                seen.data == source[..length],
                "{length} bytes arrive unchanged"
            );
            assert!(seen.closed);
            assert_eq!(seen.path, PATH);
            assert_eq!(seen.mode.map(|mode| mode & 0o777), Some(0o644));
            assert_eq!(seen.logins, ["password"]);
        }
    }

    #[test]
    fn signs_in_with_plain_encrypted_and_rsa_key_files() {
        use aws_lc_rs::{encoding::AsDer, rsa};
        use base64::{Engine, engine::general_purpose::STANDARD};
        let host = key(Algorithm::Ed25519);
        let user = key(Algorithm::Ed25519);
        let plain = user.to_openssh(LineEnding::LF).unwrap();
        let locked = user.encrypt(&mut safe_rng(), "synthetic phrase").unwrap();
        let locked = locked.to_openssh(LineEnding::LF).unwrap();
        let pair = rsa::KeyPair::generate(rsa::KeySize::Rsa2048).unwrap();
        let der = STANDARD.encode(AsDer::as_der(&pair).unwrap().as_ref());
        let label = "PRIVATE KEY";
        let rsa = format!("-----BEGIN {label}-----\n{der}\n-----END {label}-----\n");
        let rsa_user = russh::keys::decode_secret_key(&rsa, None).unwrap();
        let file = std::env::temp_dir().join(format!("sftp-key-{}", uuid::Uuid::new_v4()));
        for (text, phrase, owner, works) in [
            (plain.as_str(), "", &user, true),
            (locked.as_str(), "synthetic phrase", &user, true),
            (locked.as_str(), "wrong phrase", &user, false),
            (rsa.as_str(), "", &rsa_user, true),
        ] {
            let fixture = serve(vec![host.clone()], Some(owner), false);
            std::fs::write(&file, text).unwrap();
            let credentials = Credentials::SshKey {
                username: "synthetic".into(),
                private_key: file.to_str().unwrap().into(),
                passphrase: phrase.into(),
            };
            let result = transfer(&config(&fixture, &host, credentials, 3), &mut &b"abc"[..]);
            std::fs::remove_file(&file).unwrap();
            assert_eq!(result.is_ok(), works, "{result:?}");
            let seen = fixture.seen.lock().unwrap();
            assert_eq!(seen.data, if works { &b"abc"[..] } else { b"" });
            assert!(seen.logins.iter().all(|login| login == "publickey"));
            assert_eq!(seen.logins.is_empty(), !works);
        }
    }

    #[test]
    fn finds_the_pinned_host_key_and_never_signs_in_without_it() {
        let ed25519 = key(Algorithm::Ed25519);
        let curve = EcdsaCurve::NistP256;
        let ecdsa = key(Algorithm::Ecdsa { curve });
        let stranger = key(Algorithm::Ed25519);
        let fixture = serve(vec![ed25519, ecdsa.clone()], None, false);
        let secret = || password("not-a-real-secret");
        let refused = transfer(&config(&fixture, &stranger, secret(), 3), &mut &b"abc"[..]);
        assert!(refused.unwrap_err().to_string().contains("pinned host key"));
        assert!(fixture.seen.lock().unwrap().logins.is_empty());

        let mut pinned = config(&fixture, &ecdsa, secret(), 3);
        // Profiles may also store the bare, padded form.
        pinned.host_sha256 = format!("{}=", &pinned.host_sha256["SHA256:".len()..]);
        transfer(&pinned, &mut &b"abc"[..]).unwrap();
        assert_eq!(fixture.seen.lock().unwrap().data, b"abc");
    }

    #[test]
    fn refused_logins_writes_and_short_input_are_failures() {
        let host = key(Algorithm::Ed25519);
        let fixture = serve(vec![host.clone()], None, false);
        let wrong = config(&fixture, &host, password("wrong"), 3);
        assert!(transfer(&wrong, &mut &b"abc"[..]).is_err());
        assert_eq!(fixture.seen.lock().unwrap().logins, ["password"]);

        let short = config(&fixture, &host, password("not-a-real-secret"), 10);
        assert!(transfer(&short, &mut &b"abc"[..]).is_err());

        let fixture = serve(vec![host.clone()], None, true);
        let refused = config(&fixture, &host, password("not-a-real-secret"), 3);
        assert!(transfer(&refused, &mut &b"abc"[..]).is_err());
    }

    #[test]
    #[ignore = "needs OpenSSH; SSHD names its server program if it is not /usr/sbin/sshd"]
    fn uploads_to_a_real_openssh_server() {
        struct Server(std::process::Child, std::path::PathBuf);
        impl Drop for Server {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
                let _ = std::fs::remove_dir_all(&self.1);
            }
        }
        let root = std::env::temp_dir().join(format!("sftp-server-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        let file = |name: &str| root.join(name).to_str().unwrap().replace('\\', "/");
        let write = |name: &str, text: &str| {
            let mut options = std::fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            let mut target = options.open(file(name)).unwrap();
            target.write_all(text.as_bytes()).unwrap();
        };
        let curve = EcdsaCurve::NistP256;
        let hosts = [key(Algorithm::Ed25519), key(Algorithm::Ecdsa { curve })];
        let user = key(Algorithm::Ed25519);
        write("host1", &hosts[0].to_openssh(LineEnding::LF).unwrap());
        write("host2", &hosts[1].to_openssh(LineEnding::LF).unwrap());
        write("user", &user.to_openssh(LineEnding::LF).unwrap());
        write("known", &user.public_key().to_openssh().unwrap());
        let port = std::net::TcpListener::bind(("127.0.0.1", 0))
            .and_then(|listener| listener.local_addr())
            .unwrap()
            .port();
        let program = std::env::var_os("SSHD").unwrap_or_else(|| "/usr/sbin/sshd".into());
        // The Windows port has no working built-in subsystem outside its installation.
        let subsystem = if cfg!(windows) {
            let program = std::path::Path::new(&program).with_file_name("sftp-server.exe");
            program.to_str().unwrap().replace('\\', "/")
        } else {
            "internal-sftp".into()
        };
        let settings = format!(
            "ListenAddress 127.0.0.1:{port}\nHostKey \"{}\"\nHostKey \"{}\"\n\
             AuthorizedKeysFile \"{}\"\nPidFile none\nStrictModes no\n\
             PasswordAuthentication no\nKbdInteractiveAuthentication no\n\
             Subsystem sftp {subsystem}\n",
            file("host1"),
            file("host2"),
            file("known")
        );
        write("config", &settings);
        let child = std::process::Command::new(program)
            .args(["-D", "-e", "-f", &file("config")])
            .spawn()
            .unwrap();
        let mut server = Server(child, root.clone());
        for _ in 0..100 {
            assert!(server.0.try_wait().unwrap().is_none(), "sshd stopped");
            if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let source: Vec<u8> = (0..3 * 1024 * 1024 + 7)
            .map(|index| (index % 251) as u8)
            .collect();
        for (host, name) in hosts.iter().zip(["one.bin", "two.bin"]) {
            let config = NativeSftpConfig {
                version: 1,
                url: format!(
                    "sftp://127.0.0.1:{port}/{}",
                    file(name).trim_start_matches('/')
                ),
                host_sha256: host.public_key().fingerprint(HashAlg::Sha256).to_string(),
                credentials: Credentials::SshKey {
                    username: std::env::var("USER")
                        .or_else(|_| std::env::var("USERNAME"))
                        .unwrap(),
                    private_key: file("user"),
                    passphrase: String::new(),
                },
                bytes: source.len() as u64,
            };
            transfer(&config, &mut &source[..]).unwrap();
            assert!(std::fs::read(file(name)).unwrap() == source);
        }
    }

    #[test]
    fn splits_server_addresses() {
        for (url, expected) in [
            (
                "sftp://example.invalid/a/b",
                ("example.invalid", 22, "/a/b"),
            ),
            (
                "sftp://example.invalid:2222/b",
                ("example.invalid", 2222, "/b"),
            ),
            ("sftp://[::1]/b", ("::1", 22, "/b")),
            ("sftp://[::1]:2222/b", ("::1", 2222, "/b")),
        ] {
            assert_eq!(target(url).unwrap(), expected);
        }
    }
}
