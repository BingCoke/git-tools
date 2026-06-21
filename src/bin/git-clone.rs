use git2::{build::RepoBuilder, Cred, FetchOptions, ProxyOptions, RemoteCallbacks};
use std::env;
use std::path::Path;
use std::process::exit;

const USAGE: &str = "Usage: git-clone clone <url> <dir>";

#[derive(Debug, PartialEq, Eq)]
struct CloneOnlyArgs {
    url: String,
    directory: String,
}

fn parse_clone_only_args(args: &[String]) -> Result<CloneOnlyArgs, String> {
    if args.len() != 3 || args[0] != "clone" {
        return Err(USAGE.to_string());
    }

    Ok(CloneOnlyArgs {
        url: args[1].clone(),
        directory: args[2].clone(),
    })
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let parsed = parse_clone_only_args(&args).unwrap_or_else(|error| {
        eprintln!("{}", error);
        exit(1);
    });

    if let Err(error) = clone_repository(&parsed) {
        eprintln!("Error: {}", error);
        exit(1);
    }
}

fn clone_repository(args: &CloneOnlyArgs) -> Result<(), git2::Error> {
    println!("Cloning into '{}'...", args.directory);

    let mut callbacks = RemoteCallbacks::new();
    setup_callbacks(&mut callbacks);

    let mut fetch_opts = FetchOptions::new();
    fetch_opts.remote_callbacks(callbacks);

    let mut proxy_opts = ProxyOptions::new();
    setup_proxy_options(&mut proxy_opts);
    fetch_opts.proxy_options(proxy_opts);

    let mut builder = RepoBuilder::new();
    builder.fetch_options(fetch_opts);
    builder.clone(&args.url, Path::new(&args.directory))?;

    println!("done.");
    Ok(())
}

fn setup_callbacks(callbacks: &mut RemoteCallbacks) {
    callbacks.credentials(|_url, username_from_url, _allowed_types| {
        if let Some(username) = username_from_url {
            let home = env::var("HOME")
                .or_else(|_| env::var("USERPROFILE"))
                .unwrap_or_else(|_| ".".to_string());
            let ssh_key = Path::new(&home).join(".ssh").join("id_rsa");

            if ssh_key.exists() {
                return Cred::ssh_key(username, None, &ssh_key, None);
            }
        }

        if let Ok(token) = env::var("GITHUB_TOKEN") {
            return Cred::userpass_plaintext("git", &token);
        }

        Cred::default()
    });
}

fn setup_proxy_options(proxy_opts: &mut ProxyOptions) {
    if let Ok(proxy) = env::var("HTTPS_PROXY").or_else(|_| env::var("https_proxy")) {
        proxy_opts.url(&proxy);
        return;
    }

    if let Ok(proxy) = env::var("HTTP_PROXY").or_else(|_| env::var("http_proxy")) {
        proxy_opts.url(&proxy);
        return;
    }

    if let Ok(config) = git2::Config::open_default() {
        if let Ok(proxy) = config.get_string("https.proxy") {
            if !proxy.is_empty() {
                proxy_opts.url(&proxy);
                return;
            }
        }

        if let Ok(proxy) = config.get_string("http.proxy") {
            if !proxy.is_empty() {
                proxy_opts.url(&proxy);
                return;
            }
        }
    }

    proxy_opts.auto();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn accepts_exact_clone_url_and_directory() {
        let parsed = parse_clone_only_args(&strings(&[
            "clone",
            "https://github.com/example/repo.git",
            "repo",
        ]))
        .expect("clone-only args should parse");

        assert_eq!(
            parsed,
            CloneOnlyArgs {
                url: "https://github.com/example/repo.git".to_string(),
                directory: "repo".to_string(),
            }
        );
    }

    #[test]
    fn rejects_any_non_clone_command() {
        let error = parse_clone_only_args(&strings(&[
            "fetch",
            "https://github.com/example/repo.git",
            "repo",
        ]))
        .expect_err("non-clone command should be rejected");

        assert_eq!(error, "Usage: git-clone clone <url> <dir>");
    }

    #[test]
    fn rejects_clone_without_directory() {
        let error = parse_clone_only_args(&strings(&[
            "clone",
            "https://github.com/example/repo.git",
        ]))
        .expect_err("clone without directory should be rejected");

        assert_eq!(error, "Usage: git-clone clone <url> <dir>");
    }
}
