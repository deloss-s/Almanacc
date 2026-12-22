//! Servers for the tests in `server.rs` and `radicale.rs`: a real Dovecot, a real Radicale, a network that can be switched off, and an
//! SMTP server that only remembers what it got.

use std::{
    fs,
    path::Path,
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader, copy_bidirectional},
    net::{TcpListener, TcpStream},
    sync::Notify,
    time::sleep,
};
use tokio_rustls::TlsAcceptor;

pub const PASSWORD: &str = "test";

pub struct Dovecot {
    process: Child,
    pub port: u16,
    _directory: tempfile::TempDir,
}

impl Dovecot {
    /// Returns `None` when `ALMANACC_DOVECOT` does not name the program.
    pub async fn start() -> Option<Self> {
        let program = std::env::var_os("ALMANACC_DOVECOT")?;
        let version = Command::new(&program).arg("--version").output().unwrap();
        let version = String::from_utf8(version.stdout).unwrap();
        let directory = tempfile::Builder::new()
            // The paths of its sockets must be short.
            .prefix("dc")
            .tempdir_in("/tmp")
            .unwrap();
        let root = directory.path().to_str().unwrap().to_owned();
        let port = free_port().await;
        let config = directory.path().join("dovecot.conf");
        fs::write(&config, configuration(&version, &root, port)).unwrap();
        let process = Command::new(program)
            .arg("-F")
            .arg("-c")
            .arg(&config)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let server = Self {
            process,
            port,
            _directory: directory,
        };
        for _ in 0..100 {
            if TcpStream::connect(("127.0.0.1", port)).await.is_ok() {
                return Some(server);
            }
            sleep(Duration::from_millis(100)).await;
        }
        let log = fs::read_to_string(Path::new(&root).join("log")).unwrap_or_default();
        panic!("Dovecot does not answer:\n{log}");
    }
}

impl Drop for Dovecot {
    fn drop(&mut self) {
        // Asks it to end, so that it takes its own processes along.
        let _ = Command::new("kill")
            .arg(self.process.id().to_string())
            .status();
        let _ = self.process.wait();
    }
}

fn configuration(version: &str, root: &str, port: u16) -> String {
    let id = |flag: &str| {
        let output = Command::new("id").args(flag.split(' ')).output().unwrap();
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    };
    let (user, group) = (id("-un"), id("-gn"));
    let (uid, gid) = (id("-u"), id("-g"));
    let new = !version.starts_with("2.3");
    let specific = if new {
        // The largest limit is the only one that macOS accepts.
        format!(
            "dovecot_config_version = 2.4.0\ndovecot_storage_version = 2.4.0\n\
             auth_allow_cleartext = yes\nmail_driver = maildir\nmail_path = {root}/mail/%{{user}}\n\
             mail_home = {root}/home/%{{user}}\ndefault_vsz_limit = 9223372036854775807B\n\
             passdb static {{\n  password = {PASSWORD}\n}}\nuserdb static {{\n}}\n"
        )
    } else {
        format!(
            "disable_plaintext_auth = no\nmail_location = maildir:{root}/mail/%u\n\
             passdb {{\n  driver = static\n  args = password={PASSWORD}\n}}\n\
             userdb {{\n  driver = static\n  args = uid={uid} gid={gid} home={root}/home/%u\n}}\n"
        )
    };
    let prefix = if new { "" } else { "#" };
    format!(
        "{specific}
base_dir = {root}/run
{prefix}state_dir = {root}/state
log_path = {root}/log
protocols = imap
default_internal_user = {user}
default_internal_group = {group}
default_login_user = {user}
listen = 127.0.0.1
ssl = no
mail_uid = {uid}
mail_gid = {gid}
first_valid_uid = 1
mailbox_idle_check_interval = 1s
first_valid_gid = 1
namespace inbox {{
  inbox = yes
  separator = /
  mailbox Drafts {{
    special_use = \\Drafts
    auto = create
  }}
  mailbox Trash {{
    special_use = \\Trash
    auto = create
  }}
  mailbox \"Sent Messages\" {{
    auto = create
  }}
}}
service imap-login {{
  chroot =
  inet_listener imap {{
    port = {port}
  }}
  inet_listener imaps {{
    port = 0
  }}
}}
service anvil {{
  chroot =
}}
service stats {{
  chroot =
}}
"
    )
}

pub struct Radicale {
    process: Child,
    pub port: u16,
    _directory: tempfile::TempDir,
}

impl Radicale {
    /// Returns `None` when `ALMANACC_RADICALE` does not name the program.
    pub async fn start() -> Option<Self> {
        let program = std::env::var_os("ALMANACC_RADICALE")?;
        let directory = tempfile::tempdir().unwrap();
        let users = directory.path().join("users");
        fs::write(&users, format!("me:{PASSWORD}\n")).unwrap();
        let port = free_port().await;
        let process = Command::new(program)
            .args(["--config", "", "--auth-type", "htpasswd"])
            .args(["--auth-htpasswd-encryption", "plain", "--auth-delay", "0"])
            .arg("--auth-htpasswd-filename")
            .arg(&users)
            .arg("--storage-filesystem-folder")
            .arg(directory.path().join("data"))
            .args(["--server-hosts", &format!("127.0.0.1:{port}")])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let server = Self {
            process,
            port,
            _directory: directory,
        };
        for _ in 0..100 {
            if TcpStream::connect(("127.0.0.1", port)).await.is_ok() {
                return Some(server);
            }
            sleep(Duration::from_millis(100)).await;
        }
        panic!("Radicale does not answer");
    }
}

impl Drop for Radicale {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

async fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    listener.local_addr().unwrap().port()
}

fn acceptor() -> TlsAcceptor {
    let own = rcgen::generate_simple_self_signed(["localhost".to_owned()]).unwrap();
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(own.signing_key.serialize_der()));
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_no_client_auth()
    .with_single_cert(vec![own.cert.der().clone()], key)
    .unwrap();
    TlsAcceptor::from(Arc::new(config))
}

/// Stands between the app and the servers. Its certificate is self-signed.
#[derive(Clone)]
pub struct Network {
    pub imap: u16,
    pub smtp: u16,
    online: Arc<AtomicBool>,
    cut: Arc<Notify>,
    pub sink: Sink,
}

impl Network {
    pub async fn start(imap: u16) -> Self {
        let tls = acceptor();
        let imap_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let smtp_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let network = Self {
            imap: imap_listener.local_addr().unwrap().port(),
            smtp: smtp_listener.local_addr().unwrap().port(),
            online: Arc::new(AtomicBool::new(true)),
            cut: Arc::default(),
            sink: Sink::default(),
        };
        let this = network.clone();
        let acceptor = tls.clone();
        tokio::spawn(async move {
            while let Ok((client, _)) = imap_listener.accept().await {
                let (this, acceptor) = (this.clone(), acceptor.clone());
                tokio::spawn(async move {
                    if !this.online.load(Ordering::SeqCst) {
                        return;
                    }
                    let forward = async {
                        let mut client = acceptor.accept(client).await.ok()?;
                        let mut server = TcpStream::connect(("127.0.0.1", imap)).await.ok()?;
                        copy_bidirectional(&mut client, &mut server).await.ok()
                    };
                    tokio::select! {
                        _ = forward => {}
                        () = this.cut.notified() => {}
                    }
                });
            }
        });
        let this = network.clone();
        tokio::spawn(async move {
            while let Ok((client, _)) = smtp_listener.accept().await {
                let (this, tls) = (this.clone(), tls.clone());
                tokio::spawn(async move {
                    if this.online.load(Ordering::SeqCst) {
                        let _ = this.sink.serve(client, tls).await;
                    }
                });
            }
        });
        network
    }

    pub fn set_online(&self, online: bool) {
        self.online.store(online, Ordering::SeqCst);
        if !online {
            self.cut.notify_waiters();
        }
    }
}

/// The recipients and the raw text of one message.
type Received = (Vec<String>, String);

#[derive(Clone, Default)]
pub struct Sink {
    pub received: Arc<Mutex<Vec<Received>>>,
    /// Takes the next message but hangs up instead of confirming it.
    pub hang_up: Arc<AtomicBool>,
}

impl Sink {
    async fn serve(&self, client: TcpStream, tls: TlsAcceptor) -> std::io::Result<()> {
        let mut client = BufReader::new(client);
        client.write_all(b"220 test\r\n").await?;
        let mut line = String::new();
        loop {
            line.clear();
            if client.read_line(&mut line).await? == 0 {
                return Ok(());
            }
            match line.trim_end() {
                "STARTTLS" => {
                    client.write_all(b"220 go\r\n").await?;
                    let client = tls.accept(client.into_inner()).await?;
                    return self.talk(BufReader::new(client)).await;
                }
                // The password must never come before the encryption.
                other if other.starts_with("EHLO") => {
                    client.write_all(b"250-test\r\n250 STARTTLS\r\n").await?;
                }
                _ => client.write_all(b"530 encrypt first\r\n").await?,
            }
        }
    }

    async fn talk<S: AsyncRead + AsyncWrite + Unpin>(
        &self,
        mut client: BufReader<S>,
    ) -> std::io::Result<()> {
        let mut recipients = Vec::new();
        let mut line = String::new();
        loop {
            line.clear();
            if client.read_line(&mut line).await? == 0 {
                return Ok(());
            }
            let command = line.trim_end();
            let answer = if command.starts_with("EHLO") {
                "250-test\r\n250-8BITMIME\r\n250 AUTH PLAIN"
            } else if command.starts_with("AUTH PLAIN") {
                use base64::{Engine, prelude::BASE64_STANDARD};
                let login = BASE64_STANDARD.decode(&command[11..]).unwrap();
                if login.ends_with(format!("\0{PASSWORD}").as_bytes()) {
                    "235 ok"
                } else {
                    "535 wrong password"
                }
            } else if command.starts_with("RCPT") && command.contains("nobody") {
                "550 no such user"
            } else if let Some(recipient) = command.strip_prefix("RCPT TO:") {
                recipients.push(recipient.trim_matches(['<', '>']).to_owned());
                "250 ok"
            } else if command == "DATA" {
                client.write_all(b"354 go\r\n").await?;
                let mut message = String::new();
                loop {
                    line.clear();
                    client.read_line(&mut line).await?;
                    if line == ".\r\n" {
                        break;
                    }
                    message.push_str(line.strip_prefix('.').unwrap_or(&line));
                }
                let mut received = self.received.lock().unwrap();
                received.push((std::mem::take(&mut recipients), message));
                if self.hang_up.swap(false, Ordering::SeqCst) {
                    return Ok(());
                }
                "250 queued"
            } else if command == "QUIT" {
                "221 bye"
            } else {
                "250 ok"
            };
            client.write_all(format!("{answer}\r\n").as_bytes()).await?;
        }
    }
}
