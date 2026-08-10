mod args;
#[path = "../../credentials.rs"]
mod credentials;
mod submodule;
#[path = "../../user_home.rs"]
mod user_home;

use args::{
    parse_checkout_args, parse_clone_args, parse_fetch_args, parse_pull_args, parse_push_args,
};
use submodule::{checkout_submodules, clone_submodules, fetch_submodules};
use git2::{
    build::{CheckoutBuilder, RepoBuilder}, AutotagOption, BranchType, ErrorCode, FetchOptions,
    ObjectType, ProxyOptions, PushOptions, RemoteCallbacks, Repository,
};
use std::env;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::exit;
use std::io::{self, IsTerminal, Write};

fn main() {
    let raw_args: Vec<OsString> = env::args_os().skip(1).collect();
    let invocation = parse_wrapper_invocation(&raw_args).unwrap_or_else(|error| {
        eprintln!("Error: {}", error);
        exit(1);
    });

    apply_working_directories(&invocation.working_directories).unwrap_or_else(|error| {
        eprintln!("Error: {}", error);
        exit(1);
    });

    let command_args = &invocation.command_args;
    let verbose = verbose_requested(command_args);
    credentials::set_verbose(verbose);
    if verbose {
        credentials::verbose_log(format!("command={}", invocation.command));
    }

    let result = match invocation.command.as_str() {
        "clone" => handle_clone(command_args, &invocation.global_config),
        "fetch" => handle_fetch(command_args),
        "checkout" => handle_checkout(command_args),
        "pull" => handle_pull(command_args),
        "push" => handle_push(command_args),
        _ => {
            eprintln!("Unsupported command: {}", invocation.command);
            exit(1);
        }
    };

    if let Err(e) = result {
        eprintln!("Error: {}", e);
        exit(1);
    }
}

#[derive(Debug, PartialEq, Eq)]
struct WrapperInvocation {
    command: String,
    command_args: Vec<String>,
    working_directories: Vec<PathBuf>,
    global_config: Vec<(String, String)>,
}

fn parse_wrapper_invocation(args: &[OsString]) -> Result<WrapperInvocation, String> {
    if args.is_empty() {
        return Err("Usage: git-wrapper <command> [args...]".to_string());
    }

    let mut index = 0;
    let mut working_directories = Vec::new();
    let mut global_config = Vec::new();

    while index < args.len() {
        let argument = args[index]
            .to_str()
            .ok_or_else(|| "global invocation option is not valid UTF-8".to_string())?;

        match argument {
            "-C" => {
                let value = args
                    .get(index + 1)
                    .ok_or_else(|| "Missing value for -C".to_string())?;
                working_directories.push(PathBuf::from(value));
                index += 2;
            }
            "-c" => {
                let value = args
                    .get(index + 1)
                    .ok_or_else(|| "Missing value for -c".to_string())?;
                global_config.push(parse_config_assignment(value)?);
                index += 2;
            }
            option if option.starts_with('-') => {
                return Err(format!("unsupported global option: {}", option));
            }
            command => {
                let command_args = args[index + 1..]
                    .iter()
                    .map(|value| {
                        value
                            .to_str()
                            .map(str::to_string)
                            .ok_or_else(|| "command argument is not valid UTF-8".to_string())
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                return Ok(WrapperInvocation {
                    command: command.to_string(),
                    command_args,
                    working_directories,
                    global_config,
                });
            }
        }
    }

    Err("Usage: git-wrapper <command> [args...]".to_string())
}

fn parse_config_assignment(value: &OsStr) -> Result<(String, String), String> {
    let value = value
        .to_str()
        .ok_or_else(|| "global -c value is not valid UTF-8".to_string())?;
    let (key, setting) = value.split_once('=').unwrap_or((value, "true"));
    if key.is_empty() {
        return Err(format!("Invalid config option: {}", value));
    }
    Ok((key.to_string(), setting.to_string()))
}

fn verbose_requested(args: &[String]) -> bool {
    args.iter()
        .take_while(|argument| argument.as_str() != "--")
        .any(|argument| matches!(argument.as_str(), "-v" | "--verbose"))
}

fn apply_working_directories(changes: &[PathBuf]) -> Result<(), String> {
    let mut current = env::current_dir()
        .map_err(|error| format!("failed to read current directory: {}", error))?;

    for change in changes {
        if change.as_os_str().is_empty() {
            continue;
        }

        let next = if change.is_absolute() {
            change.clone()
        } else {
            current.join(change)
        };
        env::set_current_dir(&next)
            .map_err(|error| format!("failed to apply -C {}: {}", next.display(), error))?;
        current = env::current_dir()
            .map_err(|error| format!("failed to read -C context {}: {}", next.display(), error))?;
    }

    Ok(())
}

#[cfg(test)]
fn effective_working_directory(base: &Path, changes: &[PathBuf]) -> PathBuf {
    changes.iter().fold(base.to_path_buf(), |current, change| {
        if change.as_os_str().is_empty() {
            current
        } else if change.is_absolute() {
            change.clone()
        } else {
            current.join(change)
        }
    })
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

fn handle_clone(
    args: &[String],
    global_config: &[(String, String)],
) -> Result<(), git2::Error> {
    let parsed = parse_clone_args(args).map_err(|error| git2::Error::from_str(&error))?;
    warn_ignored_flags(&parsed.unsupported);

    let directory = parsed
        .directory
        .unwrap_or_else(|| extract_repo_name(&parsed.url));

    credentials::verbose_log(format!("clone directory={}", directory));
    credentials::log_remote_request("git-upload-pack", &parsed.url);
    println!("Cloning into '{}'...", directory);

    // 配置回调
    let mut callbacks = RemoteCallbacks::new();
    setup_callbacks(&mut callbacks);

    // 配置 fetch 选项
    let mut fetch_opts = FetchOptions::new();
    fetch_opts.remote_callbacks(callbacks);
    fetch_opts.download_tags(AutotagOption::All);

    // 配置代理
    let mut proxy_opts = ProxyOptions::new();
    setup_proxy_options(&mut proxy_opts);
    fetch_opts.proxy_options(proxy_opts);

    let requested_target = parsed.branch.clone();

    // 克隆仓库。不要在 RepoBuilder 上直接设置 branch：libgit2 会把 tag 当作远程分支解析。
    let mut builder = RepoBuilder::new();
    builder.fetch_options(fetch_opts);
    let repo = builder.clone(&parsed.url, Path::new(&directory))?;

    let mut config = repo.config()?;
    for (key, value) in global_config.iter().chain(parsed.config_options.iter()) {
        config.set_str(key, value)?;
    }

    if let Some(target) = requested_target.as_deref() {
        checkout_clone_target(&repo, target)?;
    }

    if parsed.recurse_submodules {
        clone_submodules(&repo, 0)?;
    }

    println!("done.");
    Ok(())
}

fn checkout_clone_target(repo: &Repository, target: &str) -> Result<(), git2::Error> {
    if checkout_remote_branch(repo, target)? {
        return Ok(());
    }

    if checkout_tag(repo, target)? {
        return Ok(());
    }

    let object = repo.revparse_single(target)?;
    checkout_object_detached(repo, &object)
}

fn checkout_remote_branch(repo: &Repository, target: &str) -> Result<bool, git2::Error> {
    let refname = remote_branch_refname(target);

    match repo.find_reference(&refname) {
        Ok(reference) => {
            let commit = reference.peel_to_commit()?;
            let branch_name = local_branch_name(target, &refname);
            repo.branch(&branch_name, &commit, true)?;
            let local_refname = format!("refs/heads/{}", branch_name);
            repo.set_head(&local_refname)?;
            repo.checkout_head(Some(CheckoutBuilder::new().force()))?;
            set_upstream_if_possible(repo, &branch_name, &refname);
            Ok(true)
        }
        Err(error) if error.code() == ErrorCode::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn remote_branch_refname(target: &str) -> String {
    if target.starts_with("refs/remotes/") {
        target.to_string()
    } else if let Some(branch) = target.strip_prefix("refs/heads/") {
        format!("refs/remotes/origin/{}", branch)
    } else if target.starts_with("origin/") {
        format!("refs/remotes/{}", target)
    } else {
        format!("refs/remotes/origin/{}", target)
    }
}

fn local_branch_name(target: &str, refname: &str) -> String {
    if let Some(branch) = target.strip_prefix("refs/heads/") {
        branch.to_string()
    } else if let Some(branch) = target.strip_prefix("origin/") {
        branch.to_string()
    } else if let Some(branch) = refname.strip_prefix("refs/remotes/origin/") {
        branch.to_string()
    } else {
        target.to_string()
    }
}

fn set_upstream_if_possible(repo: &Repository, branch_name: &str, remote_refname: &str) {
    let Some(upstream_name) = remote_refname.strip_prefix("refs/remotes/") else {
        return;
    };

    if let Ok(mut branch) = repo.find_branch(branch_name, BranchType::Local) {
        let _ = branch.set_upstream(Some(upstream_name));
    }
}

fn checkout_tag(repo: &Repository, target: &str) -> Result<bool, git2::Error> {
    let refname = tag_refname(target);

    match repo.find_reference(&refname) {
        Ok(reference) => {
            let object = reference.peel(ObjectType::Commit)?;
            checkout_object_detached(repo, &object)?;
            Ok(true)
        }
        Err(error) if error.code() == ErrorCode::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn tag_refname(target: &str) -> String {
    if target.starts_with("refs/tags/") {
        target.to_string()
    } else {
        format!("refs/tags/{}", target)
    }
}

fn checkout_object_detached(repo: &Repository, object: &git2::Object) -> Result<(), git2::Error> {
    let commit = object.peel_to_commit()?;
    repo.checkout_tree(commit.as_object(), Some(CheckoutBuilder::new().force()))?;
    repo.set_head_detached(commit.id())
}

fn extract_repo_name(url: &str) -> String {
    let repo_name = url
        .trim_end_matches('/')
        .rsplit(['/', ':'])
        .next()
        .unwrap_or("repo")
        .strip_suffix(".git")
        .unwrap_or_else(|| {
            url.trim_end_matches('/')
                .rsplit(['/', ':'])
                .next()
                .unwrap_or("repo")
        });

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

    if let Ok(url) = remote.url() {
        credentials::log_remote_request("git-upload-pack", url);
    }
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

#[derive(Debug, PartialEq, Eq)]
struct PullSource {
    remote: String,
    refspec: Option<String>,
}

fn resolve_pull_source(
    repo: &Repository,
    explicit_remote: Option<&str>,
    explicit_refspec: Option<&str>,
) -> PullSource {
    let head_refname = repo
        .head()
        .ok()
        .and_then(|head| head.name().ok().map(str::to_string))
        .filter(|name| name.starts_with("refs/heads/"));
    let tracking_remote = head_refname.as_deref().and_then(|refname| {
        repo.branch_upstream_remote(refname)
            .ok()
            .and_then(|name| name.as_str().ok().map(str::to_string))
    });
    let tracking_merge = head_refname.as_deref().and_then(|refname| {
        repo.branch_upstream_merge(refname)
            .ok()
            .and_then(|name| name.as_str().ok().map(str::to_string))
    });

    PullSource {
        remote: explicit_remote
            .map(str::to_string)
            .or(tracking_remote)
            .unwrap_or_else(|| "origin".to_string()),
        refspec: explicit_refspec.map(str::to_string).or(tracking_merge),
    }
}

fn finish_non_fast_forward_pull(ff_only: bool) -> Result<(), git2::Error> {
    if ff_only {
        return Err(git2::Error::from_str(
            "Not possible to fast-forward, aborting",
        ));
    }

    eprintln!("Warning: Non-fast-forward merge not implemented");
    eprintln!("Please use original git for complex merges");
    Ok(())
}

fn handle_pull(args: &[String]) -> Result<(), git2::Error> {
    let parsed = parse_pull_args(args).map_err(|error| git2::Error::from_str(&error))?;
    warn_ignored_flags(&parsed.unsupported);

    let repo = Repository::open(".")?;
    let source = resolve_pull_source(
        &repo,
        parsed.remote.as_deref(),
        parsed.refspec.as_deref(),
    );
    let mut remote = repo.find_remote(&source.remote)?;

    if let Ok(url) = remote.url() {
        credentials::log_remote_request("git-upload-pack", url);
    }
    println!("Pulling from {}...", source.remote);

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

    let refspecs = source
        .refspec
        .as_deref()
        .map_or(Vec::new(), |refspec| vec![refspec]);
    remote.fetch(&refspecs, Some(&mut fetch_opts), None)?;

    // Get FETCH_HEAD
    let fetch_head = repo.find_reference("FETCH_HEAD")?;
    let fetch_commit = repo.reference_to_annotated_commit(&fetch_head)?;

    // Merge analysis
    let analysis = repo.merge_analysis(&[&fetch_commit])?;

    if analysis.0.is_up_to_date() {
        println!("Already up to date.");
    } else if analysis.0.is_fast_forward() {
        // Fast-forward merge
        let refname = format!(
            "refs/heads/{}",
            repo.head()?.shorthand().unwrap_or("main")
        );
        let mut reference = repo.find_reference(&refname)?;
        reference.set_target(fetch_commit.id(), "Fast-forward")?;
        repo.set_head(&refname)?;
        repo.checkout_head(Some(git2::build::CheckoutBuilder::default().force()))?;
        println!("Fast-forward merge completed.");
    } else {
        return finish_non_fast_forward_pull(parsed.ff_only);
    }

    Ok(())
}

fn handle_push(args: &[String]) -> Result<(), git2::Error> {
    let parsed = parse_push_args(args).map_err(|error| git2::Error::from_str(&error))?;
    warn_ignored_flags(&parsed.unsupported);

    let repo = Repository::open(".")?;

    let remote_name = parsed.remote.as_deref().unwrap_or("origin");
    let mut remote = repo.find_remote(remote_name)?;

    if let Some(url) = remote.pushurl().ok().flatten().or_else(|| remote.url().ok()) {
        credentials::log_remote_request("git-receive-pack", url);
    }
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

    credentials::setup_authentication(callbacks);
}

fn setup_proxy_options(proxy_opts: &mut ProxyOptions) {
    // 优先级：环境变量 > git config
    
    // 1. 检查环境变量
    if let Ok(proxy) = env::var("HTTPS_PROXY").or_else(|_| env::var("https_proxy")) {
        if !proxy.is_empty() {
            credentials::verbose_log("proxy source=HTTPS_PROXY configured");
            proxy_opts.url(&proxy);
            return;
        }
    }
    
    if let Ok(proxy) = env::var("HTTP_PROXY").or_else(|_| env::var("http_proxy")) {
        if !proxy.is_empty() {
            credentials::verbose_log("proxy source=HTTP_PROXY configured");
            proxy_opts.url(&proxy);
            return;
        }
    }
    
    // 2. 尝试读取 git config
    if let Ok(config) = git2::Config::open_default() {
        // 尝试读取 https.proxy
        if let Ok(proxy) = config.get_string("https.proxy") {
            if !proxy.is_empty() {
                credentials::verbose_log("proxy source=git-config https.proxy configured");
                proxy_opts.url(&proxy);
                return;
            }
        }
        
        // 回退到 http.proxy
        if let Ok(proxy) = config.get_string("http.proxy") {
            if !proxy.is_empty() {
                credentials::verbose_log("proxy source=git-config http.proxy configured");
                proxy_opts.url(&proxy);
                return;
            }
        }
    }
    
    // 3. 默认：自动检测（libgit2 默认行为）
    credentials::verbose_log("proxy source=libgit2 auto");
    proxy_opts.auto();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os_args(values: &[&str]) -> Vec<OsString> {
        values.iter().map(OsString::from).collect()
    }

    #[test]
    fn parses_global_prefix_before_command_and_keeps_command_specific_config() {
        let invocation = parse_wrapper_invocation(&os_args(&[
            "-C",
            "parent",
            "-C",
            "child",
            "-c",
            "core.autocrlf=false",
            "clone",
            "-c",
            "core.bare=false",
            "https://example.com/repo.git",
            "repo",
        ]))
        .expect("wrapper invocation should parse");

        assert_eq!(invocation.command, "clone");
        assert_eq!(
            invocation.working_directories,
            vec![PathBuf::from("parent"), PathBuf::from("child")]
        );
        assert_eq!(
            invocation.global_config,
            vec![("core.autocrlf".to_string(), "false".to_string())]
        );
        assert_eq!(
            invocation.command_args,
            vec![
                "-c".to_string(),
                "core.bare=false".to_string(),
                "https://example.com/repo.git".to_string(),
                "repo".to_string(),
            ]
        );
    }

    #[test]
    fn applies_chained_c_paths_relative_to_the_previous_context() {
        assert_eq!(
            effective_working_directory(
                Path::new("root"),
                &[PathBuf::from("parent"), PathBuf::from("child")],
            ),
            PathBuf::from("root").join("parent").join("child")
        );

        let absolute = env::temp_dir().join("git-wrapper-absolute-context");
        assert_eq!(
            effective_working_directory(
                Path::new("root"),
                &[PathBuf::from("parent"), absolute.clone(), PathBuf::from("child")],
            ),
            absolute.join("child")
        );
    }

    #[test]
    fn accepts_boolean_global_config_and_rejects_attached_prefixes() {
        let invocation = parse_wrapper_invocation(&os_args(&[
            "-c",
            "review.flag",
            "clone",
            "https://example.com/repo.git",
        ]))
        .expect("boolean global config should parse");
        assert_eq!(
            invocation.global_config,
            vec![("review.flag".to_string(), "true".to_string())]
        );
        assert!(parse_wrapper_invocation(&os_args(&["-Cchild", "clone"])).is_err());
        assert!(parse_wrapper_invocation(&os_args(&["-cflag=true", "clone"])).is_err());
    }

    #[test]
    fn rejects_missing_global_prefix_values() {
        assert!(parse_wrapper_invocation(&os_args(&["-C", "clone"])).is_err());
        assert!(parse_wrapper_invocation(&os_args(&["-c", "clone"])).is_err());
        assert!(parse_wrapper_invocation(&os_args(&["clone", "https://example.com/repo.git"]))
            .is_ok());
    }

    #[test]
    fn extracts_repo_name_from_https_url() {
        assert_eq!(extract_repo_name("https://github.com/folke/lazy.nvim.git"), "lazy.nvim");
    }

    #[test]
    fn extracts_repo_name_from_url_without_git_suffix() {
        assert_eq!(extract_repo_name("https://github.com/neovim/neovim"), "neovim");
    }

    #[test]
    fn extracts_repo_name_from_scp_url() {
        assert_eq!(extract_repo_name("root@203.0.113.42:~/notes"), "notes");
        assert_eq!(extract_repo_name("root@203.0.113.42:notes.git"), "notes");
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
    fn resolves_pull_source_from_current_branch_tracking_config() {
        let repo_path = temporary_repository_path("pull-source");
        let repo = Repository::init(&repo_path).expect("repository should initialize");
        commit_test_file(&repo, "initial.txt", "initial");
        let branch = repo
            .head()
            .expect("head should exist")
            .shorthand()
            .expect("branch name should be valid")
            .to_string();
        let mut config = repo.config().expect("repository config should open");
        config
            .set_str(&format!("branch.{}.remote", branch), "upstream")
            .expect("tracking remote should be configured");
        config
            .set_str(&format!("branch.{}.merge", branch), "refs/heads/trunk")
            .expect("tracking merge ref should be configured");
        drop(config);

        assert_eq!(
            resolve_pull_source(&repo, None, None),
            PullSource {
                remote: "upstream".to_string(),
                refspec: Some("refs/heads/trunk".to_string()),
            }
        );
        assert_eq!(
            resolve_pull_source(&repo, Some("mirror"), None),
            PullSource {
                remote: "mirror".to_string(),
                refspec: Some("refs/heads/trunk".to_string()),
            }
        );

        drop(repo);
        std::fs::remove_dir_all(repo_path).expect("temporary repository should be removed");
    }

    #[test]
    fn resolves_pull_source_to_origin_without_tracking_config() {
        let repo_path = temporary_repository_path("pull-origin");
        let repo = Repository::init(&repo_path).expect("repository should initialize");

        assert_eq!(
            resolve_pull_source(&repo, None, None),
            PullSource {
                remote: "origin".to_string(),
                refspec: None,
            }
        );

        drop(repo);
        std::fs::remove_dir_all(repo_path).expect("temporary repository should be removed");
    }

    #[test]
    fn ff_only_rejects_non_fast_forward_pull() {
        let error = finish_non_fast_forward_pull(true)
            .expect_err("ff-only should fail when fast-forward is impossible");
        assert!(error.message().contains("fast-forward"));
        assert!(finish_non_fast_forward_pull(false).is_ok());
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

    #[test]
    fn checkout_clone_target_accepts_lightweight_tag() {
        let repo_path = env::temp_dir().join(format!(
            "git-wrapper-tag-checkout-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system time should be after UNIX_EPOCH")
                .as_nanos()
        ));
        let repo = Repository::init(&repo_path).expect("repository should initialize");
        let commit_id = commit_test_file(&repo, "initial.txt", "initial");
        let commit = repo
            .find_object(commit_id, Some(git2::ObjectType::Commit))
            .expect("commit object should exist");
        repo.tag_lightweight("2.0.4", &commit, false)
            .expect("tag should be created");
        drop(commit);

        checkout_clone_target(&repo, "2.0.4").expect("tag checkout should succeed");

        assert!(repo.head_detached().expect("head detached state should be known"));
        assert_eq!(repo.head().expect("head should exist").target(), Some(commit_id));

        drop(repo);
        std::fs::remove_dir_all(repo_path).expect("temporary repository should be removed");
    }

    #[test]
    fn checkout_clone_target_accepts_remote_branch() {
        let repo_path = env::temp_dir().join(format!(
            "git-wrapper-branch-checkout-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system time should be after UNIX_EPOCH")
                .as_nanos()
        ));
        let repo = Repository::init(&repo_path).expect("repository should initialize");
        let commit_id = commit_test_file(&repo, "feature.txt", "feature");
        repo.reference(
            "refs/remotes/origin/feature/test",
            commit_id,
            true,
            "create remote-tracking branch",
        )
        .expect("remote-tracking branch should be created");

        checkout_clone_target(&repo, "feature/test").expect("branch checkout should succeed");

        let head = repo.head().expect("head should exist");
        assert!(!repo.head_detached().expect("head detached state should be known"));
        assert_eq!(head.shorthand().expect("head shorthand should be valid"), "feature/test");
        assert_eq!(head.target(), Some(commit_id));

        drop(head);
        drop(repo);
        std::fs::remove_dir_all(repo_path).expect("temporary repository should be removed");
    }

    fn temporary_repository_path(label: &str) -> std::path::PathBuf {
        env::temp_dir().join(format!(
            "git-wrapper-{}-{}-{}",
            label,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system time should be after UNIX_EPOCH")
                .as_nanos()
        ))
    }

    fn commit_test_file(repo: &Repository, name: &str, content: &str) -> git2::Oid {
        let workdir = repo.workdir().expect("test repo should have a workdir");
        std::fs::write(workdir.join(name), content).expect("test file should be written");

        let mut index = repo.index().expect("index should open");
        index
            .add_path(Path::new(name))
            .expect("test file should be added");
        let tree_id = index.write_tree().expect("tree should be written");
        let tree = repo.find_tree(tree_id).expect("tree should exist");
        let signature = git2::Signature::now("Test User", "test@example.com")
            .expect("signature should be created");

        repo.commit(
            Some("HEAD"),
            &signature,
            &signature,
            "initial commit",
            &tree,
            &[],
        )
        .expect("commit should be created")
    }
}
