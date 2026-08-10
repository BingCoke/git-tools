use git2::{Cred, CredentialType, RemoteCallbacks};
use ssh_key::PrivateKey;
use std::env;
use std::fs;
use std::io::{self, IsTerminal};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

static VERBOSE: AtomicBool = AtomicBool::new(false);

pub fn set_verbose(enabled: bool) {
    VERBOSE.store(enabled, Ordering::Relaxed);
}

#[allow(dead_code)]
pub fn remove_verbose_flags(args: &[String]) -> (bool, Vec<String>) {
    let mut verbose = false;
    let filtered = args
        .iter()
        .filter_map(|arg| {
            if matches!(arg.as_str(), "-v" | "--verbose") {
                verbose = true;
                None
            } else {
                Some(arg.clone())
            }
        })
        .collect();

    (verbose, filtered)
}

pub fn verbose_log(message: impl std::fmt::Display) {
    if VERBOSE.load(Ordering::Relaxed) {
        eprintln!("[git-tools verbose] {}", message);
    }
}

pub fn log_remote_request(service: &str, url: &str) {
    let summary = safe_remote_summary(url);
    if let Some(path) = ssh_request_path(url) {
        verbose_log(format!(
            "transport=libssh2 service={} remote={} request={} '{}'",
            service, summary, service, path
        ));
    } else {
        verbose_log(format!(
            "transport=libgit2 service={} remote={}",
            service, summary
        ));
    }
}

fn split_scp_remote(value: &str) -> Option<(&str, &str)> {
    if value.contains("://") {
        return None;
    }

    let host_start = if let Some(index) = value.rfind('@') {
        if value.get(..index)?.contains(':') {
            return None;
        }
        index + 1
    } else {
        0
    };
    let host_and_path = value.get(host_start..)?;
    let separator_offset = if host_and_path.starts_with('[') {
        let closing_bracket = host_and_path.find(']')?;
        (host_and_path.as_bytes().get(closing_bracket + 1) == Some(&b':'))
            .then_some(closing_bracket + 1)?
    } else {
        host_and_path.find(':')?
    };
    let separator = host_start + separator_offset;

    Some((value.get(..separator)?, value.get(separator + 1..)?))
}

fn safe_remote_summary(url: &str) -> String {
    if let Some((scheme, rest)) = url.split_once("://") {
        let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let authority = &rest[..authority_end];
        let path = rest[authority_end..]
            .split(['?', '#'])
            .next()
            .unwrap_or_default();
        return format!("{}://{}{}", scheme, safe_authority(authority), path);
    }

    if let Some((authority, path)) = split_scp_remote(url) {
        if scp_host(url).is_some() {
            let path = path.split(['?', '#']).next().unwrap_or(path);
            return format!("scp://{}:{}", safe_authority(authority), path);
        }
    }

    "<local-or-unknown-remote>".to_string()
}

fn safe_authority(authority: &str) -> String {
    let Some((userinfo, host)) = authority.rsplit_once('@') else {
        return authority.to_string();
    };

    let username = userinfo.split(':').next().unwrap_or(userinfo);
    format!("{}@{}", username, host)
}

fn redact_request_path(path: &str) -> String {
    let Some(index) = path.find(['?', '#']) else {
        return path.to_string();
    };

    format!("{}{}<redacted>", &path[..index], &path[index..=index])
}

fn ssh_request_path(url: &str) -> Option<String> {
    if let Some((scheme, rest)) = url.split_once("://") {
        if !scheme.eq_ignore_ascii_case("ssh") {
            return None;
        }

        let path_start = rest.find('/').unwrap_or(rest.len());
        let path = rest.get(path_start..)?.split(['?', '#']).next()?;
        if path.is_empty() {
            return None;
        }

        return Some(if path.starts_with("/~") {
            path[1..].to_string()
        } else {
            path.to_string()
        });
    }

    if scp_host(url).is_some() {
        return split_scp_remote(url).map(|(_, path)| redact_request_path(path));
    }

    None
}

fn credential_types_summary(allowed_types: CredentialType) -> String {
    let mut types = Vec::new();
    if allowed_types.contains(CredentialType::USERNAME) {
        types.push("username");
    }
    if allowed_types.contains(CredentialType::SSH_KEY) {
        types.push("ssh-key");
    }
    if allowed_types.contains(CredentialType::SSH_MEMORY) {
        types.push("ssh-memory");
    }
    if allowed_types.contains(CredentialType::SSH_CUSTOM) {
        types.push("ssh-custom");
    }
    if allowed_types.contains(CredentialType::SSH_INTERACTIVE) {
        types.push("ssh-interactive");
    }
    if allowed_types.contains(CredentialType::USER_PASS_PLAINTEXT) {
        types.push("userpass");
    }
    if allowed_types.contains(CredentialType::DEFAULT) {
        types.push("default");
    }

    if types.is_empty() {
        "none".to_string()
    } else {
        types.join("|")
    }
}

fn key_name(path: &Path) -> String {
    path.file_name()
        .and_then(|name| name.to_str())
        .map_or_else(|| "<unknown>".to_string(), str::to_string)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum KeyEncryption {
    Unencrypted,
    Encrypted,
}

pub fn setup_authentication(callbacks: &mut RemoteCallbacks<'_>) {
    let home = crate::user_home::user_home_directory();
    let (plain_key_paths, encrypted_key_paths) = standard_key_paths(home.as_deref());
    let stdin_is_terminal = io::stdin().is_terminal();
    let mut plain_key_index = 0;
    let mut agent_attempted = false;
    let mut encrypted_key_index = 0;
    let mut password_attempted = false;
    let mut token_attempted = false;
    let mut default_attempted = false;
    let mut username_attempted = false;
    let mut attempt = 0;

    callbacks.credentials(move |url, username_from_url, allowed_types| {
        attempt += 1;
        verbose_log(format!(
            "credentials attempt={} remote={} username={} allowed={}",
            attempt,
            safe_remote_summary(url),
            username_from_url.unwrap_or("<none>"),
            credential_types_summary(allowed_types)
        ));

        if allowed_types.contains(CredentialType::USERNAME)
            && username_from_url.is_none()
            && !username_attempted
        {
            username_attempted = true;
            let username = env::var("USER")
                .or_else(|_| env::var("USERNAME"))
                .unwrap_or_else(|_| "git".to_string());
            verbose_log(format!("credentials selected=username user={}", username));
            return Cred::username(&username);
        }

        if allowed_types.contains(CredentialType::SSH_KEY) {
            if let Some(username) = username_from_url {
                if let Some(key_path) = plain_key_paths.get(plain_key_index) {
                    plain_key_index += 1;
                    verbose_log(format!(
                        "credentials selected=ssh-key user={} private={} public=<derived> passphrase=none",
                        username,
                        key_name(key_path)
                    ));
                    return Cred::ssh_key(username, None, key_path, None);
                }

                if !agent_attempted {
                    agent_attempted = true;
                    verbose_log(format!(
                        "credentials selected=ssh-agent user={} socket=<configured>",
                        username
                    ));
                    return Cred::ssh_key_from_agent(username);
                }

                if stdin_is_terminal {
                    if let Some(key_path) = encrypted_key_paths.get(encrypted_key_index) {
                        encrypted_key_index += 1;
                        let prompt = format!("Passphrase for '{}': ", key_path.display());
                        verbose_log(format!(
                            "credentials selected=ssh-key user={} private={} passphrase=prompted",
                            username,
                            key_name(key_path)
                        ));
                        let passphrase = rpassword::prompt_password(prompt)
                            .map_err(|error| git2::Error::from_str(&error.to_string()))?;
                        return Cred::ssh_key(username, None, key_path, Some(&passphrase));
                    }
                }
            }
        }

        if allowed_types.contains(CredentialType::USER_PASS_PLAINTEXT) {
            if is_https_github(url) && !token_attempted {
                token_attempted = true;
                if let Ok(token) = env::var("GITHUB_TOKEN") {
                    verbose_log("credentials selected=github-token value=<configured>");
                    return Cred::userpass_plaintext("git", &token);
                }
            }

            if is_ssh_remote(url) && stdin_is_terminal && !password_attempted {
                password_attempted = true;
                let username = username_from_url.unwrap_or("git");
                let prompt = format!("Password for '{}': ", username);
                verbose_log(format!(
                    "credentials selected=ssh-password user={} value=prompted",
                    username
                ));
                let password = rpassword::prompt_password(prompt)
                    .map_err(|error| git2::Error::from_str(&error.to_string()))?;
                return Cred::userpass_plaintext(username, &password);
            }
        }

        if allowed_types.contains(CredentialType::DEFAULT) && !default_attempted {
            default_attempted = true;
            verbose_log("credentials selected=default");
            return Cred::default();
        }

        verbose_log("credentials exhausted");
        Err(git2::Error::from_str(
            "no supported authentication method remains",
        ))
    });
}

fn standard_key_paths(home: Option<&Path>) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let Some(home) = home else {
        return (Vec::new(), Vec::new());
    };

    let mut unencrypted = Vec::new();
    let mut encrypted = Vec::new();

    for name in ["id_ed25519", "id_rsa"] {
        let path = home.join(".ssh").join(name);
        match classify_private_key(&path) {
            Some(KeyEncryption::Unencrypted) => unencrypted.push(path),
            Some(KeyEncryption::Encrypted) => encrypted.push(path),
            None => {}
        }
    }

    (unencrypted, encrypted)
}

fn classify_private_key(path: &Path) -> Option<KeyEncryption> {
    let contents = fs::read_to_string(path).ok()?;
    classify_private_key_contents(&contents)
}

fn classify_private_key_contents(contents: &str) -> Option<KeyEncryption> {
    if let Ok(key) = PrivateKey::from_openssh(contents) {
        return Some(if key.is_encrypted() {
            KeyEncryption::Encrypted
        } else {
            KeyEncryption::Unencrypted
        });
    }

    let normalized = contents.replace("\r\n", "\n");
    if normalized.contains("-----BEGIN ENCRYPTED PRIVATE KEY-----") {
        return Some(KeyEncryption::Encrypted);
    }

    let is_legacy_private_key = [
        "-----BEGIN RSA PRIVATE KEY-----",
        "-----BEGIN EC PRIVATE KEY-----",
        "-----BEGIN DSA PRIVATE KEY-----",
        "-----BEGIN PRIVATE KEY-----",
    ]
    .iter()
    .any(|marker| normalized.contains(marker));

    if !is_legacy_private_key {
        return None;
    }

    let encrypted = normalized
        .lines()
        .any(|line| line.eq_ignore_ascii_case("Proc-Type: 4,ENCRYPTED"))
        || normalized.lines().any(|line| {
            line.get(..9)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case("DEK-Info:"))
        });

    Some(if encrypted {
        KeyEncryption::Encrypted
    } else {
        KeyEncryption::Unencrypted
    })
}

fn is_https_github(url: &str) -> bool {
    url_host_for_scheme(url, "https://").is_some_and(|host| host.eq_ignore_ascii_case("github.com"))
}

fn is_ssh_remote(url: &str) -> bool {
    url.get(..6)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("ssh://"))
        || scp_host(url).is_some()
}

fn url_host_for_scheme<'a>(url: &'a str, scheme: &str) -> Option<&'a str> {
    let prefix = url.get(..scheme.len())?;
    if !prefix.eq_ignore_ascii_case(scheme) {
        return None;
    }

    let authority = url[scheme.len()..].split(['/', '?', '#']).next()?;
    let host_port = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    if host_port.starts_with('[') {
        return host_port
            .strip_prefix('[')?
            .split_once(']')
            .map(|(host, _)| host);
    }

    host_port.split(':').next().filter(|host| !host.is_empty())
}

fn scp_host(value: &str) -> Option<&str> {
    let (host_part, path) = split_scp_remote(value)?;
    if path.is_empty()
        || host_part.is_empty()
        || host_part.contains('/')
        || host_part.contains('\\')
        || (host_part.len() == 1 && host_part.as_bytes()[0].is_ascii_alphabetic())
    {
        return None;
    }

    let host = host_part
        .rsplit_once('@')
        .map_or(host_part, |(_, host)| host);
    (!host.is_empty()).then_some(host)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_verbose_flags_without_changing_other_arguments() {
        let args = vec![
            "--no-edit".to_string(),
            "-v".to_string(),
            "origin".to_string(),
            "--verbose".to_string(),
        ];

        assert_eq!(
            remove_verbose_flags(&args),
            (true, vec!["--no-edit".to_string(), "origin".to_string()])
        );
    }

    #[test]
    fn describes_libgit2_ssh_request_path() {
        assert_eq!(
            ssh_request_path("root@example.com:~/notes"),
            Some("~/notes".to_string())
        );
        assert_eq!(
            ssh_request_path("ssh://root@example.com/~/notes"),
            Some("~/notes".to_string())
        );
        assert_eq!(
            ssh_request_path("ssh://root@example.com/root/notes"),
            Some("/root/notes".to_string())
        );
        assert_eq!(
            ssh_request_path("root@[2001:db8::1]:~/notes"),
            Some("~/notes".to_string())
        );
        assert_eq!(
            ssh_request_path("root@example.com:notes?token=secret"),
            Some("notes?<redacted>".to_string())
        );
    }

    #[test]
    fn remote_log_does_not_include_url_password_or_query() {
        let summary = safe_remote_summary("https://user:secret@example.com/repo?token=hidden");

        assert_eq!(summary, "https://user@example.com/repo");
        assert!(!summary.contains("secret"));
        assert!(!summary.contains("hidden"));

        let scp_summary = safe_remote_summary("root:secret@example.com:~/notes");
        assert_eq!(scp_summary, "<local-or-unknown-remote>");
        assert!(!scp_summary.contains("secret"));
        assert_eq!(
            ssh_request_path("root:secret@example.com:~/notes"),
            None
        );
    }

    const UNENCRYPTED_OPENSSH_KEY: &str = r#"-----BEGIN OPENSSH PRIVATE KEY-----
b3BlbnNzaC1rZXktdjEAAAAABG5vbmUAAAAEbm9uZQAAAAAAAAABAAAAMwAAAAtzc2gtZW
QyNTUxOQAAACCzPq7zfqLffKoBDe/eo04kH2XxtSmk9D7RQyf1xUqrYgAAAJgAIAxdACAM
XQAAAAtzc2gtZWQyNTUxOQAAACCzPq7zfqLffKoBDe/eo04kH2XxtSmk9D7RQyf1xUqrYg
AAAEC2BsIi0QwW2uFscKTUUXNHLsYX4FxlaSDSblbAj7WR7bM+rvN+ot98qgEN796jTiQf
ZfG1KaT0PtFDJ/XFSqtiAAAAEHVzZXJAZXhhbXBsZS5jb20BAgMEBQ==
-----END OPENSSH PRIVATE KEY-----"#;

    const ENCRYPTED_OPENSSH_KEY: &str = r#"-----BEGIN OPENSSH PRIVATE KEY-----
b3BlbnNzaC1rZXktdjEAAAAACmFlczI1Ni1jdHIAAAAGYmNyeXB0AAAAGAAAABBKH96ujW
umB6/WnTNPjTeaAAAAEAAAAAEAAAAzAAAAC3NzaC1lZDI1NTE5AAAAILM+rvN+ot98qgEN
796jTiQfZfG1KaT0PtFDJ/XFSqtiAAAAoFzvbvyFMhAiwBOXF0mhUUacPUCMZXivG2up2c
hEnAw1b6BLRPyWbY5cC2n9ggD4ivJ1zSts6sBgjyiXQAReyrP35myYvT/OIB/NpwZM/xIJ
N7MHSUzlkX4adBrga3f7GS4uv4ChOoxC4XsE5HsxtGsq1X8jzqLlZTmOcxkcEneYQexrUc
bQP0o+gL5aKK8cQgiIlXeDbRjqhc4+h4EF6lY=
-----END OPENSSH PRIVATE KEY-----"#;

    #[test]
    fn classifies_openssh_private_key_encryption() {
        assert_eq!(
            classify_private_key_contents(UNENCRYPTED_OPENSSH_KEY),
            Some(KeyEncryption::Unencrypted)
        );
        assert_eq!(
            classify_private_key_contents(ENCRYPTED_OPENSSH_KEY),
            Some(KeyEncryption::Encrypted)
        );
    }

    #[test]
    fn classifies_legacy_pem_encryption_headers() {
        assert_eq!(
            classify_private_key_contents(
                "-----BEGIN RSA PRIVATE KEY-----\nProc-Type: 4,ENCRYPTED\nDEK-Info: AES-256-CBC,00\n-----END RSA PRIVATE KEY-----"
            ),
            Some(KeyEncryption::Encrypted)
        );
        assert_eq!(
            classify_private_key_contents(
                "-----BEGIN RSA PRIVATE KEY-----\ndata\n-----END RSA PRIVATE KEY-----"
            ),
            Some(KeyEncryption::Unencrypted)
        );
    }

    #[test]
    fn github_token_is_restricted_to_exact_https_host() {
        assert!(is_https_github("https://github.com/example/repo.git"));
        assert!(is_https_github("HTTPS://GITHUB.COM/example/repo.git"));
        assert!(!is_https_github("http://github.com/example/repo.git"));
        assert!(!is_https_github("https://github.com.evil.test/repo.git"));
        assert!(!is_https_github("https://gitlab.com/example/repo.git"));
    }

    #[test]
    fn password_prompt_is_restricted_to_ssh_remotes() {
        assert!(is_ssh_remote("ssh://root@example.com/notes"));
        assert!(is_ssh_remote("root@example.com:~/notes"));
        assert!(is_ssh_remote("example.com:notes"));
        assert!(!is_ssh_remote("https://github.com/example/repo.git"));
        assert!(!is_ssh_remote("http://example.com/repo.git"));
    }

    #[test]
    fn missing_home_has_no_filesystem_key_candidates() {
        assert_eq!(standard_key_paths(None), (Vec::new(), Vec::new()));
    }

    #[test]
    fn standard_keys_are_partitioned_before_authentication() {
        let directory = env::temp_dir().join(format!(
            "git-tools-credentials-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system time should be after UNIX_EPOCH")
                .as_nanos()
        ));
        let ssh_directory = directory.join(".ssh");
        fs::create_dir_all(&ssh_directory).expect("temporary .ssh should be created");
        fs::write(ssh_directory.join("id_ed25519"), UNENCRYPTED_OPENSSH_KEY)
            .expect("unencrypted key should be written");
        fs::write(ssh_directory.join("id_rsa"), ENCRYPTED_OPENSSH_KEY)
            .expect("encrypted key should be written");

        let (plain, encrypted) = standard_key_paths(Some(&directory));

        assert_eq!(plain, vec![ssh_directory.join("id_ed25519")]);
        assert_eq!(encrypted, vec![ssh_directory.join("id_rsa")]);

        fs::remove_dir_all(directory).expect("temporary keys should be removed");
    }
}
