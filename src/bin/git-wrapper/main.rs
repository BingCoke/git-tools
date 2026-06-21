mod args;
mod submodule;

use args::{parse_checkout_args, parse_clone_args, parse_fetch_args, parse_push_args};
use submodule::{checkout_submodules, clone_submodules, fetch_submodules};
use git2::{
    build::RepoBuilder, AutotagOption, Cred, FetchOptions, ProxyOptions, PushOptions,
    RemoteCallbacks, Repository,
};
use std::env;
use std::path::Path;
use std::process::exit;
use std::io::{self, IsTerminal, Write};

fn main() {
    let args: Vec<String> = env::args().collect();
    
    if args.len() < 2 {
        eprintln!("Usage: git-wrapper <command> [args...]");
        exit(1);
    }
    
    let command = &args[1];
    
    let result = match command.as_str() {
        "clone" => handle_clone(&args[2..]),
        "fetch" => handle_fetch(&args[2..]),
        "checkout" => handle_checkout(&args[2..]),
        "pull" => handle_pull(&args[2..]),
        "push" => handle_push(&args[2..]),
        _ => {
            eprintln!("Unsupported command: {}", command);
            exit(1);
        }
    };
    
    if let Err(e) = result {
        eprintln!("Error: {}", e);
        exit(1);
    }
}

fn warn_ignored_flags(flags: &[String]) {
    for flag in flags {
        if flag.starts_with("--filter") || flag == "blob:none" {
            eprintln!("Warning: `{}` is not supported by libgit2", flag);
            eprintln!("Full clone will be performed instead");
        } else {
            eprintln!("Warning: `{}` flag is ignored", flag);
        }
    }
}

fn handle_clone(args: &[String]) -> Result<(), git2::Error> {
    let parsed = parse_clone_args(args).map_err(|error| git2::Error::from_str(&error))?;
    warn_ignored_flags(&parsed.unsupported);

    let directory = parsed
        .directory
        .unwrap_or_else(|| extract_repo_name(&parsed.url));

    println!("Cloning into '{}'...", directory);

    // 配置回调
    let mut callbacks = RemoteCallbacks::new();
    setup_callbacks(&mut callbacks);

    // 配置 fetch 选项
    let mut fetch_opts = FetchOptions::new();
    fetch_opts.remote_callbacks(callbacks);

    // 配置代理
    let mut proxy_opts = ProxyOptions::new();
    setup_proxy_options(&mut proxy_opts);
    fetch_opts.proxy_options(proxy_opts);

    // 克隆仓库
    let mut builder = RepoBuilder::new();
    builder.fetch_options(fetch_opts);
    if let Some(branch) = parsed.branch.as_deref() {
        builder.branch(branch);
    }
    let repo = builder.clone(&parsed.url, Path::new(&directory))?;

    let mut config = repo.config()?;
    for (key, value) in parsed.config_options {
        config.set_str(&key, &value)?;
    }

    if parsed.recurse_submodules {
        clone_submodules(&repo, 0)?;
    }

    println!("done.");
    Ok(())
}

fn extract_repo_name(url: &str) -> String {
    let repo_name = url
        .trim_end_matches('/')
        .split('/')
        .last()
        .unwrap_or("repo")
        .strip_suffix(".git")
        .unwrap_or_else(|| url.trim_end_matches('/').split('/').last().unwrap_or("repo"));

    if repo_name.is_empty() {
        "repo".to_string()
    } else {
        repo_name.to_string()
    }
}

fn handle_fetch(args: &[String]) -> Result<(), git2::Error> {
    let parsed = parse_fetch_args(args).map_err(|error| git2::Error::from_str(&error))?;
    warn_ignored_flags(&parsed.unsupported);

    let repo = Repository::open(".")?;

    let remote_name = parsed.remote.as_deref().unwrap_or("origin");
    let mut remote = repo.find_remote(remote_name)?;

    println!("Fetching {}...", remote_name);

    let mut callbacks = RemoteCallbacks::new();
    setup_callbacks(&mut callbacks);

    let mut fetch_opts = FetchOptions::new();
    fetch_opts.remote_callbacks(callbacks);
    if parsed.tags {
        fetch_opts.download_tags(AutotagOption::All);
    }

    // 配置代理
    let mut proxy_opts = ProxyOptions::new();
    setup_proxy_options(&mut proxy_opts);
    fetch_opts.proxy_options(proxy_opts);

    // Fetch all refs
    remote.fetch(&[] as &[&str], Some(&mut fetch_opts), None)?;

    if parsed.recurse_submodules {
        fetch_submodules(&repo)?;
    }

    println!("done.");
    Ok(())
}

fn handle_checkout(args: &[String]) -> Result<(), git2::Error> {
    let parsed = parse_checkout_args(args).map_err(|error| git2::Error::from_str(&error))?;
    warn_ignored_flags(&parsed.unsupported);

    let repo = Repository::open(".")?;
    let refname = local_branch_refname(&parsed.target);
    let mut checkout_options = git2::build::CheckoutBuilder::default();

    if repo.find_reference(&refname).is_ok() {
        repo.set_head(&refname)?;
        repo.checkout_head(Some(&mut checkout_options))?;
    } else {
        let object = repo.revparse_single(&parsed.target)?;
        repo.checkout_tree(&object, Some(&mut checkout_options))?;
        repo.set_head_detached(object.id())?;
    }
    if parsed.recurse_submodules {
        checkout_submodules(&repo)?;
    }

    Ok(())
}

fn local_branch_refname(target: &str) -> String {
    if target.starts_with("refs/heads/") {
        target.to_string()
    } else {
        format!("refs/heads/{}", target)
    }
}

fn handle_pull(args: &[String]) -> Result<(), git2::Error> {
    let repo = Repository::open(".")?;
    
    let remote_name = if args.is_empty() { "origin" } else { &args[0] };
    let mut remote = repo.find_remote(remote_name)?;
    
    println!("Pulling from {}...", remote_name);
    
    // Fetch
    let mut callbacks = RemoteCallbacks::new();
    setup_callbacks(&mut callbacks);
    
    let mut fetch_opts = FetchOptions::new();
    fetch_opts.remote_callbacks(callbacks);
    fetch_opts.download_tags(AutotagOption::All);
    
    // 配置代理
    let mut proxy_opts = ProxyOptions::new();
    setup_proxy_options(&mut proxy_opts);
    fetch_opts.proxy_options(proxy_opts);
    
    remote.fetch(&[] as &[&str], Some(&mut fetch_opts), None)?;
    
    // Get FETCH_HEAD
    let fetch_head = repo.find_reference("FETCH_HEAD")?;
    let fetch_commit = repo.reference_to_annotated_commit(&fetch_head)?;
    
    // Merge analysis
    let analysis = repo.merge_analysis(&[&fetch_commit])?;
    
    if analysis.0.is_up_to_date() {
        println!("Already up to date.");
    } else if analysis.0.is_fast_forward() {
        // Fast-forward merge
        let refname = format!("refs/heads/{}", 
            repo.head()?.shorthand().unwrap_or("main"));
        let mut reference = repo.find_reference(&refname)?;
        reference.set_target(fetch_commit.id(), "Fast-forward")?;
        repo.set_head(&refname)?;
        repo.checkout_head(Some(git2::build::CheckoutBuilder::default().force()))?;
        println!("Fast-forward merge completed.");
    } else {
        eprintln!("Warning: Non-fast-forward merge not implemented");
        eprintln!("Please use original git for complex merges");
    }
    
    Ok(())
}

fn handle_push(args: &[String]) -> Result<(), git2::Error> {
    let parsed = parse_push_args(args).map_err(|error| git2::Error::from_str(&error))?;
    warn_ignored_flags(&parsed.unsupported);

    let repo = Repository::open(".")?;

    let remote_name = parsed.remote.as_deref().unwrap_or("origin");
    let mut remote = repo.find_remote(remote_name)?;

    println!("Pushing to {}...", remote_name);

    let mut callbacks = RemoteCallbacks::new();
    setup_callbacks(&mut callbacks);

    let mut push_opts = PushOptions::new();
    push_opts.remote_callbacks(callbacks);

    // 配置代理
    let mut proxy_opts = ProxyOptions::new();
    setup_proxy_options(&mut proxy_opts);
    push_opts.proxy_options(proxy_opts);

    let refspec = if let Some(refspec) = parsed.refspec {
        refspec
    } else {
        // 获取当前分支
        let head = repo.head()?;
        let branch = head.shorthand().unwrap_or("main");
        format!("refs/heads/{}:refs/heads/{}", branch, branch)
    };

    let refspec = force_refspec_if_needed(refspec, parsed.force);
    remote.push(&[refspec.as_str()], Some(&mut push_opts))?;

    println!("done.");
    Ok(())
}

fn force_refspec_if_needed(refspec: String, force: bool) -> String {
    if force && !refspec.starts_with('+') {
        format!("+{}", refspec)
    } else {
        refspec
    }
}

fn should_show_transfer_progress(stdout_is_terminal: bool) -> bool {
    stdout_is_terminal
}

fn setup_callbacks(callbacks: &mut RemoteCallbacks) {
    if should_show_transfer_progress(io::stdout().is_terminal()) {
        // 进度回调只在交互式终端中刷新当前行。lazy.nvim 等捕获 stdout 的环境会把 '\r' 显示成大量 ^M。
        callbacks.transfer_progress(|stats| {
            if stats.received_objects() == stats.total_objects() {
                print!(
                    "\rResolving deltas {}/{}\r",
                    stats.indexed_deltas(),
                    stats.total_deltas()
                );
            } else if stats.total_objects() > 0 {
                print!(
                    "\rReceived {}/{} objects ({}) in {} bytes\r",
                    stats.received_objects(),
                    stats.total_objects(),
                    stats.indexed_objects(),
                    stats.received_bytes()
                );
            }
            io::stdout().flush().unwrap();
            true
        });
    }
    
    // 认证回调
    callbacks.credentials(|_url, username_from_url, _allowed_types| {
        // 优先使用 SSH key
        if let Some(username) = username_from_url {
            let home = env::var("HOME")
                .or_else(|_| env::var("USERPROFILE"))
                .unwrap_or_else(|_| ".".to_string());
            
            let ssh_key = Path::new(&home).join(".ssh").join("id_rsa");
            
            if ssh_key.exists() {
                return Cred::ssh_key(username, None, &ssh_key, None);
            }
        }
        
        // 回退到 username/password (GitHub token)
        if let Ok(token) = env::var("GITHUB_TOKEN") {
            return Cred::userpass_plaintext("git", &token);
        }
        
        // 尝试使用 git credential helper
        Cred::default()
    });
}

fn setup_proxy_options(proxy_opts: &mut ProxyOptions) {
    // 优先级：环境变量 > git config
    
    // 1. 检查环境变量
    if let Ok(proxy) = env::var("HTTPS_PROXY").or_else(|_| env::var("https_proxy")) {
        proxy_opts.url(&proxy);
        return;
    }
    
    if let Ok(proxy) = env::var("HTTP_PROXY").or_else(|_| env::var("http_proxy")) {
        proxy_opts.url(&proxy);
        return;
    }
    
    // 2. 尝试读取 git config
    if let Ok(config) = git2::Config::open_default() {
        // 尝试读取 https.proxy
        if let Ok(proxy) = config.get_string("https.proxy") {
            if !proxy.is_empty() {
                proxy_opts.url(&proxy);
                return;
            }
        }
        
        // 回退到 http.proxy
        if let Ok(proxy) = config.get_string("http.proxy") {
            if !proxy.is_empty() {
                proxy_opts.url(&proxy);
                return;
            }
        }
    }
    
    // 3. 默认：自动检测（libgit2 默认行为）
    proxy_opts.auto();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_repo_name_from_https_url() {
        assert_eq!(extract_repo_name("https://github.com/folke/lazy.nvim.git"), "lazy.nvim");
    }

    #[test]
    fn extracts_repo_name_from_url_without_git_suffix() {
        assert_eq!(extract_repo_name("https://github.com/neovim/neovim"), "neovim");
    }

    #[test]
    fn uses_repo_fallback_for_empty_url_tail() {
        assert_eq!(extract_repo_name("https://github.com/"), "github.com");
        assert_eq!(extract_repo_name(""), "repo");
    }

    #[test]
    fn prefixes_force_refspec_when_requested() {
        assert_eq!(
            force_refspec_if_needed("refs/heads/main:refs/heads/main".to_string(), true),
            "+refs/heads/main:refs/heads/main"
        );
    }

    #[test]
    fn leaves_existing_force_refspec_unchanged() {
        assert_eq!(
            force_refspec_if_needed("+main".to_string(), true),
            "+main"
        );
    }

    #[test]
    fn leaves_non_force_refspec_unchanged() {
        assert_eq!(
            force_refspec_if_needed("main".to_string(), false),
            "main"
        );
    }

    #[test]
    fn builds_local_branch_refname_from_branch_name() {
        assert_eq!(local_branch_refname("main"), "refs/heads/main");
    }

    #[test]
    fn leaves_full_local_branch_refname_unchanged() {
        assert_eq!(
            local_branch_refname("refs/heads/feature/task"),
            "refs/heads/feature/task"
        );
    }

    #[test]
    fn enables_transfer_progress_for_terminal_stdout() {
        assert!(should_show_transfer_progress(true));
    }

    #[test]
    fn disables_transfer_progress_for_captured_stdout() {
        assert!(!should_show_transfer_progress(false));
    }

    #[test]
    fn exposes_checkout_handler_with_command_handler_signature() {
        let _handler: fn(&[String]) -> Result<(), git2::Error> = handle_checkout;
    }

    #[test]
    fn submodule_handlers_return_ok_when_repository_has_no_submodules() {
        let repo_path = env::temp_dir().join(format!(
            "git-wrapper-empty-submodules-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system time should be after UNIX_EPOCH")
                .as_nanos()
        ));
        let repo = Repository::init(&repo_path).expect("repository should initialize");

        assert!(crate::submodule::clone_submodules(&repo, 0).is_ok());
        assert!(crate::submodule::fetch_submodules(&repo).is_ok());
        assert!(crate::submodule::checkout_submodules(&repo).is_ok());

        drop(repo);
        std::fs::remove_dir_all(repo_path).expect("temporary repository should be removed");
    }
}
