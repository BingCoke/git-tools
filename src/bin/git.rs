use std::env;
use std::process::{Command, exit};
use std::path::Path;

fn main() {
    let args: Vec<String> = env::args().collect();
    
    // 获取原始 git 路径
    let original_git = env::var("ORIGINAL_GIT_EXE")
        .unwrap_or_else(|_| {
            eprintln!("Error: ORIGINAL_GIT_EXE environment variable not set");
            eprintln!("Please set it to the path of your original git.exe");
            exit(1);
        });
    
    let command_args = &args[1..];
    if command_args.is_empty() {
        run_command(&original_git, command_args);
        return;
    }

    let Some(invocation) = parse_git_invocation(command_args) else {
        run_command(&original_git, command_args);
        return;
    };

    let is_network_command = matches!(
        invocation.command.as_str(),
        "clone" | "fetch" | "pull" | "push"
    );

    if !is_network_command {
        run_command(&original_git, command_args);
        return;
    }

    let has_github_url = command_args.iter().any(|arg| {
        arg.starts_with("https://github.com")
            || arg.starts_with("http://github.com")
            || arg.starts_with("git@github.com:")
            || arg.starts_with("ssh://git@github.com")
    });

    if has_github_url || is_current_repo_github() {
        let wrapper_path = get_wrapper_path();
        let wrapper_args = build_wrapper_args(command_args, &invocation);
        run_command(&wrapper_path, &wrapper_args);
    } else {
        run_command(&original_git, command_args);
    }
}

fn get_wrapper_path() -> String {
    // 获取当前可执行文件的目录
    let current_exe = env::current_exe()
        .expect("Failed to get current executable path");
    let current_dir = current_exe.parent()
        .expect("Failed to get parent directory");
    
    // git-wrapper 名称根据平台决定
    #[cfg(windows)]
    let wrapper_name = "git-wrapper.exe";
    #[cfg(not(windows))]
    let wrapper_name = "git-wrapper";
    
    let wrapper_path = current_dir.join(wrapper_name);
    
    if !wrapper_path.exists() {
        eprintln!("Error: {} not found at {:?}", wrapper_name, wrapper_path);
        eprintln!("Please ensure {} is in the same directory as git", wrapper_name);
        exit(1);
    }
    
    wrapper_path.to_string_lossy().to_string()
}

#[derive(Debug, PartialEq, Eq)]
struct GitInvocation {
    command: String,
    command_index: usize,
    global_config_args: Vec<String>,
}

fn parse_git_invocation(args: &[String]) -> Option<GitInvocation> {
    let mut index = 0;
    let mut global_config_args = Vec::new();

    while index < args.len() {
        match args[index].as_str() {
            "-c" => {
                let value = args.get(index + 1)?;
                global_config_args.push(args[index].clone());
                global_config_args.push(value.clone());
                index += 2;
            }
            command => {
                return Some(GitInvocation {
                    command: command.to_string(),
                    command_index: index,
                    global_config_args,
                });
            }
        }
    }

    None
}

fn build_wrapper_args(args: &[String], invocation: &GitInvocation) -> Vec<String> {
    let mut wrapper_args = Vec::new();
    wrapper_args.push(invocation.command.clone());
    wrapper_args.extend(invocation.global_config_args.clone());
    wrapper_args.extend_from_slice(&args[invocation.command_index + 1..]);
    wrapper_args
}


fn run_command(program: &str, args: &[String]) {
    let status = Command::new(program)
        .args(args)
        .status()
        .unwrap_or_else(|e| {
            eprintln!("Failed to execute {}: {}", program, e);
            exit(1);
        });
    
    exit(status.code().unwrap_or(1));
}

fn is_current_repo_github() -> bool {
    // 检查当前目录是否是 git 仓库，且 remote 指向 GitHub
    
    // 尝试读取 .git/config
    let git_config = Path::new(".git/config");
    if !git_config.exists() {
        return false;
    }
    
    // 读取配置文件
    if let Ok(content) = std::fs::read_to_string(git_config) {
        // 查找 remote origin 的 URL
        for line in content.lines() {
            let line = line.trim();
            if line.starts_with("url = ") || line.starts_with("url=") {
                let url = line.split('=').nth(1).unwrap_or("").trim();
                // 检查是否包含 github.com
                if url.contains("github.com") {
                    return true;
                }
            }
        }
    }
    
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn parses_clone_after_global_config_options() {
        let args = strings(&[
            "-c",
            "filter.lfs.required=false",
            "-c",
            "filter.lfs.smudge=",
            "-c",
            "filter.lfs.clean=",
            "-c",
            "filter.lfs.process=",
            "clone",
            "--depth",
            "1",
            "https://github.com/mattpocock/skills.git",
            "skills",
        ]);

        let invocation = parse_git_invocation(&args).expect("git command should be found");

        assert_eq!(invocation.command, "clone");
        assert_eq!(invocation.command_index, 8);
        assert_eq!(
            invocation.global_config_args,
            strings(&[
                "-c",
                "filter.lfs.required=false",
                "-c",
                "filter.lfs.smudge=",
                "-c",
                "filter.lfs.clean=",
                "-c",
                "filter.lfs.process=",
            ])
        );
    }

    #[test]
    fn builds_wrapper_args_with_command_before_global_config() {
        let args = strings(&[
            "-c",
            "filter.lfs.required=false",
            "clone",
            "--depth",
            "1",
            "https://github.com/mattpocock/skills.git",
            "skills",
        ]);
        let invocation = parse_git_invocation(&args).expect("git command should be found");

        assert_eq!(
            build_wrapper_args(&args, &invocation),
            strings(&[
                "clone",
                "-c",
                "filter.lfs.required=false",
                "--depth",
                "1",
                "https://github.com/mattpocock/skills.git",
                "skills",
            ])
        );
    }
}
