#[derive(Debug, Default, PartialEq, Eq)]
pub struct CloneArgs {
    pub url: String,
    pub directory: Option<String>,
    pub branch: Option<String>,
    pub recurse_submodules: bool,
    pub config_options: Vec<(String, String)>,
    pub unsupported: Vec<String>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct FetchArgs {
    pub remote: Option<String>,
    pub recurse_submodules: bool,
    pub tags: bool,
    pub force: bool,
    pub unsupported: Vec<String>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct PullArgs {
    pub remote: Option<String>,
    pub refspec: Option<String>,
    pub ff_only: bool,
    pub unsupported: Vec<String>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct CheckoutArgs {
    pub target: String,
    pub recurse_submodules: bool,
    pub unsupported: Vec<String>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct PushArgs {
    pub remote: Option<String>,
    pub refspec: Option<String>,
    pub force: bool,
    pub unsupported: Vec<String>,
}

fn is_scp_url(value: &str) -> bool {
    if value.contains("://") {
        return false;
    }

    let Some((host_part, path)) = value.split_once(':') else {
        return false;
    };
    if path.is_empty()
        || host_part.is_empty()
        || host_part.contains('/')
        || host_part.contains('\\')
        || (host_part.len() == 1 && host_part.as_bytes()[0].is_ascii_alphabetic())
    {
        return false;
    }

    let host = host_part
        .rsplit_once('@')
        .map_or(host_part, |(_, host)| host);
    !host.is_empty()
}

fn is_clone_url(value: &str) -> bool {
    value.starts_with("https://")
        || value.starts_with("http://")
        || value.starts_with("ssh://")
        || value.starts_with("git://")
        || value.starts_with("file://")
        || is_scp_url(value)
}

fn set_clone_positional(
    clone_args: &mut CloneArgs,
    fallback_positionals: &mut Vec<String>,
    value: &str,
) {
    if is_clone_url(value) {
        if clone_args.url.is_empty() {
            clone_args.url = value.to_string();
        } else if clone_args.directory.is_none() {
            clone_args.directory = Some(value.to_string());
        } else {
            clone_args.unsupported.push(value.to_string());
        }
    } else if clone_args.url.is_empty() {
        fallback_positionals.push(value.to_string());
    } else if clone_args.directory.is_none() {
        clone_args.directory = Some(value.to_string());
    } else {
        clone_args.unsupported.push(value.to_string());
    }
}

fn is_unsupported_clone_option_with_value(option: &str) -> bool {
    matches!(
        option,
        "--depth"
            | "--filter"
            | "--reference"
            | "--reference-if-able"
            | "--template"
            | "--separate-git-dir"
            | "--jobs"
            | "-j"
    )
}

fn is_unsupported_clone_option_with_equals(option: &str) -> bool {
    [
        "--depth=",
        "--filter=",
        "--reference=",
        "--reference-if-able=",
        "--template=",
        "--separate-git-dir=",
        "--jobs=",
    ]
    .iter()
    .any(|prefix| option.starts_with(prefix))
}

fn is_unsupported_clone_option_without_value(option: &str) -> bool {
    matches!(
        option,
        "--quiet" | "-q" | "--single-branch"
            | "--no-single-branch"
            | "--no-tags"
            | "--bare"
            | "--mirror"
            | "--dissociate"
    )
}

pub fn parse_clone_args(args: &[String]) -> Result<CloneArgs, String> {
    let mut clone_args = CloneArgs::default();
    let mut fallback_positionals = Vec::new();
    let mut index = 0;

    while index < args.len() {
        let arg = &args[index];

        match arg.as_str() {
            "-b" | "--branch" => {
                index += 1;
                let branch = args
                    .get(index)
                    .ok_or_else(|| format!("Missing value for {}", arg))?;
                clone_args.branch = Some(branch.clone());
            }
            "-c" => {
                index += 1;
                let value = args
                    .get(index)
                    .ok_or_else(|| "Missing value for -c".to_string())?;
                let (key, config_value) = value
                    .split_once('=')
                    .ok_or_else(|| format!("Invalid config option: {}", value))?;
                clone_args
                    .config_options
                    .push((key.to_string(), config_value.to_string()));
            }
            "--recurse-submodules" => {
                clone_args.recurse_submodules = true;
            }
            "--progress" | "--verbose" | "-v" => {}
            "--origin" | "-o" => {
                index += 1;
                args.get(index)
                    .ok_or_else(|| format!("Missing value for {}", arg))?;
            }
            _ if is_unsupported_clone_option_with_value(arg) => {
                index += 1;
                let value = args
                    .get(index)
                    .ok_or_else(|| format!("Missing value for {}", arg))?;
                clone_args.unsupported.push(arg.clone());
                clone_args.unsupported.push(value.clone());
            }
            _ if arg.starts_with("--branch=") => {
                clone_args.branch = Some(arg["--branch=".len()..].to_string());
            }
            _ if arg.starts_with("--origin=") => {}
            _ if is_unsupported_clone_option_with_equals(arg)
                || is_unsupported_clone_option_without_value(arg) =>
            {
                clone_args.unsupported.push(arg.clone());
            }
            _ if arg.starts_with('-') => {
                clone_args.unsupported.push(arg.clone());
            }
            _ => {
                set_clone_positional(&mut clone_args, &mut fallback_positionals, arg);
            }
        }

        index += 1;
    }

    if clone_args.url.is_empty() {
        if let Some(url) = fallback_positionals.first() {
            clone_args.url = url.clone();
        }
        if clone_args.directory.is_none() {
            clone_args.directory = fallback_positionals.get(1).cloned();
        }
        clone_args
            .unsupported
            .extend(fallback_positionals.into_iter().skip(2));
    }

    if clone_args.url.is_empty() {
        return Err("Missing URL".to_string());
    }

    Ok(clone_args)
}

pub fn parse_fetch_args(args: &[String]) -> Result<FetchArgs, String> {
    let mut fetch_args = FetchArgs::default();

    for arg in args {
        match arg.as_str() {
            "--recurse-submodules" => {
                fetch_args.recurse_submodules = true;
            }
            "--tags" => {
                fetch_args.tags = true;
            }
            "--force" | "-f" => {
                fetch_args.force = true;
            }
            "--progress" => {}
            _ if arg.starts_with('-') => {
                fetch_args.unsupported.push(arg.clone());
            }
            _ if fetch_args.remote.is_none() => {
                fetch_args.remote = Some(arg.clone());
            }
            _ => {
                fetch_args.unsupported.push(arg.clone());
            }
        }
    }

    Ok(fetch_args)
}

fn is_unsupported_pull_option_with_value(option: &str) -> bool {
    matches!(
        option,
        "-c"
            | "-o"
            | "--config-env"
            | "--depth"
            | "--deepen"
            | "--shallow-since"
            | "--shallow-exclude"
            | "--upload-pack"
            | "--server-option"
            | "--negotiation-tip"
            | "--filter"
            | "--refmap"
            | "--cleanup"
            | "--strategy"
            | "-s"
            | "--strategy-option"
            | "-X"
            | "--jobs"
            | "-j"
    )
}

fn is_unsupported_pull_option_with_equals(option: &str) -> bool {
    [
        "--config-env=",
        "--depth=",
        "--deepen=",
        "--shallow-since=",
        "--shallow-exclude=",
        "--upload-pack=",
        "--server-option=",
        "--negotiation-tip=",
        "--filter=",
        "--refmap=",
        "--strategy=",
        "--strategy-option=",
        "--cleanup=",
        "--gpg-sign=",
        "--jobs=",
    ]
    .iter()
    .any(|prefix| option.starts_with(prefix))
}

pub fn parse_pull_args(args: &[String]) -> Result<PullArgs, String> {
    let mut pull_args = PullArgs::default();
    let mut index = 0;

    while index < args.len() {
        let arg = &args[index];

        match arg.as_str() {
            "--no-edit" | "--progress" => {}
            "--ff-only" => pull_args.ff_only = true,
            _ if is_unsupported_pull_option_with_value(arg) => {
                pull_args.unsupported.push(arg.clone());
                if let Some(value) = args.get(index + 1) {
                    index += 1;
                    pull_args.unsupported.push(value.clone());
                }
            }
            _ if is_unsupported_pull_option_with_equals(arg) || arg.starts_with('-') => {
                pull_args.unsupported.push(arg.clone());
            }
            _ if pull_args.remote.is_none() => pull_args.remote = Some(arg.clone()),
            _ if pull_args.refspec.is_none() => pull_args.refspec = Some(arg.clone()),
            _ => pull_args.unsupported.push(arg.clone()),
        }

        index += 1;
    }

    Ok(pull_args)
}

pub fn parse_checkout_args(args: &[String]) -> Result<CheckoutArgs, String> {
    let mut checkout_args = CheckoutArgs::default();

    for arg in args {
        match arg.as_str() {
            "--recurse-submodules" => {
                checkout_args.recurse_submodules = true;
            }
            "--progress" => {}
            _ if arg.starts_with('-') => {
                checkout_args.unsupported.push(arg.clone());
            }
            _ if checkout_args.target.is_empty() => {
                checkout_args.target = arg.clone();
            }
            _ => {
                checkout_args.unsupported.push(arg.clone());
            }
        }
    }

    if checkout_args.target.is_empty() {
        return Err("Missing checkout target".to_string());
    }

    Ok(checkout_args)
}

pub fn parse_push_args(args: &[String]) -> Result<PushArgs, String> {
    let mut push_args = PushArgs::default();

    for arg in args {
        match arg.as_str() {
            "--force" | "-f" => {
                push_args.force = true;
            }
            _ if arg.starts_with('-') => {
                push_args.unsupported.push(arg.clone());
            }
            _ if push_args.remote.is_none() => {
                push_args.remote = Some(arg.clone());
            }
            _ if push_args.refspec.is_none() => {
                push_args.refspec = Some(arg.clone());
            }
            _ => {
                push_args.unsupported.push(arg.clone());
            }
        }
    }

    Ok(push_args)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn parses_lazy_clone_with_url_first_and_directory_last() {
        let args = strings(&[
            "https://github.com/folke/lazy.nvim.git",
            "--filter=blob:none",
            "--branch",
            "stable",
            "--recurse-submodules",
            "-c",
            "core.autocrlf=false",
            "~/.local/share/nvim/lazy/lazy.nvim",
        ]);

        let parsed = parse_clone_args(&args).expect("clone args should parse");

        assert_eq!(parsed.url, "https://github.com/folke/lazy.nvim.git");
        assert_eq!(
            parsed.directory,
            Some("~/.local/share/nvim/lazy/lazy.nvim".to_string())
        );
        assert_eq!(parsed.branch, Some("stable".to_string()));
        assert!(parsed.recurse_submodules);
        assert_eq!(
            parsed.config_options,
            vec![("core.autocrlf".to_string(), "false".to_string())]
        );
        assert_eq!(parsed.unsupported, vec!["--filter=blob:none".to_string()]);
    }

    #[test]
    fn parses_lazy_bootstrap_clone_with_branch_equals_form() {
        let args = strings(&[
            "--filter=blob:none",
            "--branch=stable",
            "https://github.com/folke/lazy.nvim.git",
            "~/.local/share/nvim/lazy/lazy.nvim",
        ]);

        let parsed = parse_clone_args(&args).expect("clone args should parse");

        assert_eq!(parsed.url, "https://github.com/folke/lazy.nvim.git");
        assert_eq!(
            parsed.directory,
            Some("~/.local/share/nvim/lazy/lazy.nvim".to_string())
        );
        assert_eq!(parsed.branch, Some("stable".to_string()));
        assert!(!parsed.recurse_submodules);
        assert!(parsed.config_options.is_empty());
        assert_eq!(parsed.unsupported, vec!["--filter=blob:none".to_string()]);
    }

    #[test]
    fn parses_depth_value_without_treating_it_as_url() {
        let args = strings(&[
            "--depth",
            "1",
            "https://github.com/folke/lazy.nvim.git",
        ]);

        let parsed = parse_clone_args(&args).expect("clone args should parse");

        assert_eq!(parsed.url, "https://github.com/folke/lazy.nvim.git");
        assert_eq!(parsed.directory, None);
        assert_eq!(parsed.unsupported, vec!["--depth".to_string(), "1".to_string()]);
    }

    #[test]
    fn parses_global_lfs_config_before_depth_clone() {
        let args = strings(&[
            "-c",
            "filter.lfs.required=false",
            "-c",
            "filter.lfs.smudge=",
            "-c",
            "filter.lfs.clean=",
            "-c",
            "filter.lfs.process=",
            "--depth",
            "1",
            "https://github.com/mattpocock/skills.git",
            "skills",
        ]);

        let parsed = parse_clone_args(&args).expect("clone args should parse");

        assert_eq!(parsed.url, "https://github.com/mattpocock/skills.git");
        assert_eq!(parsed.directory, Some("skills".to_string()));
        assert_eq!(
            parsed.config_options,
            vec![
                ("filter.lfs.required".to_string(), "false".to_string()),
                ("filter.lfs.smudge".to_string(), "".to_string()),
                ("filter.lfs.clean".to_string(), "".to_string()),
                ("filter.lfs.process".to_string(), "".to_string()),
            ]
        );
        assert_eq!(parsed.unsupported, vec!["--depth".to_string(), "1".to_string()]);
    }

    #[test]
    fn finds_url_after_unknown_flags_without_stealing_url() {
        let args = strings(&[
            "--unknown",
            "--another=ignored",
            "https://github.com/example/repo.git",
            "repo-dir",
        ]);

        let parsed = parse_clone_args(&args).expect("clone args should parse");

        assert_eq!(parsed.url, "https://github.com/example/repo.git");
        assert_eq!(parsed.directory, Some("repo-dir".to_string()));
        assert_eq!(
            parsed.unsupported,
            vec!["--unknown".to_string(), "--another=ignored".to_string()]
        );
    }

    #[test]
    fn consumes_known_clone_options_without_treating_values_as_url() {
        let args = strings(&[
            "--reference",
            "../mirror",
            "--jobs",
            "4",
            "--template=../template",
            "https://github.com/example/repo.git",
            "repo-dir",
        ]);

        let parsed = parse_clone_args(&args).expect("clone args should parse");

        assert_eq!(parsed.url, "https://github.com/example/repo.git");
        assert_eq!(parsed.directory, Some("repo-dir".to_string()));
        assert_eq!(
            parsed.unsupported,
            vec![
                "--reference".to_string(),
                "../mirror".to_string(),
                "--jobs".to_string(),
                "4".to_string(),
                "--template=../template".to_string(),
            ]
        );
    }

    #[test]
    fn parses_scp_clone_url_with_or_without_username() {
        for url in ["root@203.0.113.42:~/notes", "git.example.com:team/notes"] {
            let parsed = parse_clone_args(&strings(&[url])).expect("SCP clone URL should parse");

            assert_eq!(parsed.url, url);
            assert_eq!(parsed.directory, None);
            assert!(parsed.unsupported.is_empty());
        }
    }

    #[test]
    fn does_not_treat_windows_drive_path_as_scp_url() {
        assert!(!is_scp_url(r"C:\repo"));
    }

    #[test]
    fn rejects_clone_without_url() {
        let args = strings(&["--progress"]);

        let error = parse_clone_args(&args).expect_err("clone args should reject missing URL");

        assert_eq!(error, "Missing URL");
    }

    #[test]
    fn parses_lazy_fetch_without_treating_flags_as_remote() {
        let args = strings(&["--recurse-submodules", "--tags", "--force", "--progress"]);

        let parsed = parse_fetch_args(&args).expect("fetch args should parse");

        assert_eq!(parsed.remote, None);
        assert!(parsed.recurse_submodules);
        assert!(parsed.tags);
        assert!(parsed.force);
        assert!(parsed.unsupported.is_empty());
    }

    #[test]
    fn parses_fetch_with_explicit_remote_after_flags() {
        let args = strings(&["--tags", "upstream"]);

        let parsed = parse_fetch_args(&args).expect("fetch args should parse");

        assert_eq!(parsed.remote, Some("upstream".to_string()));
        assert!(!parsed.recurse_submodules);
        assert!(parsed.tags);
        assert!(!parsed.force);
        assert!(parsed.unsupported.is_empty());
    }

    #[test]
    fn parses_lazygit_pull_without_treating_no_edit_as_remote() {
        let parsed = parse_pull_args(&strings(&["--no-edit"]))
            .expect("lazygit pull args should parse");

        assert_eq!(parsed.remote, None);
        assert_eq!(parsed.refspec, None);
        assert!(!parsed.ff_only);
        assert!(parsed.unsupported.is_empty());
    }

    #[test]
    fn parses_lazygit_pull_remote_and_refspec_after_flags() {
        let parsed = parse_pull_args(&strings(&[
            "--no-edit",
            "--ff-only",
            "origin",
            "refs/heads/main",
        ]))
        .expect("lazygit pull args should parse");

        assert_eq!(parsed.remote, Some("origin".to_string()));
        assert_eq!(parsed.refspec, Some("refs/heads/main".to_string()));
        assert!(parsed.ff_only);
        assert!(parsed.unsupported.is_empty());
    }

    #[test]
    fn consumes_unsupported_pull_option_values_before_remote() {
        let parsed = parse_pull_args(&strings(&[
            "--strategy",
            "recursive",
            "--cleanup",
            "strip",
            "-o",
            "trace2",
            "--depth=1",
            "--unknown",
            "origin",
            "refs/heads/main",
        ]))
        .expect("pull args should parse");

        assert_eq!(parsed.remote, Some("origin".to_string()));
        assert_eq!(parsed.refspec, Some("refs/heads/main".to_string()));
        assert_eq!(
            parsed.unsupported,
            strings(&[
                "--strategy",
                "recursive",
                "--cleanup",
                "strip",
                "-o",
                "trace2",
                "--depth=1",
                "--unknown",
            ])
        );
    }

    #[test]
    fn consumes_equals_pull_options_before_remote() {
        let parsed = parse_pull_args(&strings(&[
            "--cleanup=strip",
            "--server-option=trace2",
            "origin",
        ]))
        .expect("pull args should parse");

        assert_eq!(parsed.remote, Some("origin".to_string()));
        assert_eq!(
            parsed.unsupported,
            strings(&["--cleanup=strip", "--server-option=trace2"])
        );
    }

    #[test]
    fn parses_lazy_checkout_target_after_flags() {
        let args = strings(&["--progress", "--recurse-submodules", "abc1234"]);

        let parsed = parse_checkout_args(&args).expect("checkout args should parse");

        assert_eq!(parsed.target, "abc1234");
        assert!(parsed.recurse_submodules);
        assert!(parsed.unsupported.is_empty());
    }

    #[test]
    fn rejects_checkout_without_target() {
        let args = strings(&["--progress"]);

        let error = parse_checkout_args(&args).expect_err("checkout args should reject missing target");

        assert_eq!(error, "Missing checkout target");
    }

    #[test]
    fn parses_push_remote_refspec_and_force() {
        let args = strings(&["--force", "origin", "main"]);

        let parsed = parse_push_args(&args).expect("push args should parse");

        assert_eq!(parsed.remote, Some("origin".to_string()));
        assert_eq!(parsed.refspec, Some("main".to_string()));
        assert!(parsed.force);
        assert!(parsed.unsupported.is_empty());
    }
}
