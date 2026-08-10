#[path = "../routing.rs"]
mod routing;

use routing::{decide_route, Destination, RoutingContext};
use std::env;
use std::ffi::{OsStr, OsString};
use std::path::PathBuf;
use std::process::{exit, Command};

fn main() {
    let command_args: Vec<OsString> = env::args_os().skip(1).collect();
    let original_git = env::var_os("ORIGINAL_GIT_EXE").unwrap_or_else(|| {
        eprintln!("Error: ORIGINAL_GIT_EXE environment variable not set");
        eprintln!("Please set it to the path of your original git.exe");
        exit(1);
    });
    let verbose = verbose_requested(&command_args);
    let routing_context = RoutingContext::from_process();

    let decision = decide_route(&command_args, &routing_context).unwrap_or_else(|error| {
        eprintln!("Error: {}", error);
        exit(1);
    });

    match decision {
        Some(decision) => {
            verbose_log(
                verbose,
                format!(
                    "route={} reason={}",
                    destination_name(decision.destination),
                    decision.explanation
                ),
            );
            match decision.destination {
                Destination::NativeGit => run_command(&original_git, &command_args),
                Destination::GitWrapper => {
                    let wrapper_path = get_wrapper_path();
                    run_command(wrapper_path.as_os_str(), &command_args);
                }
            }
        }
        None => run_command(&original_git, &command_args),
    }
}

fn destination_name(destination: Destination) -> &'static str {
    match destination {
        Destination::NativeGit => "native-git",
        Destination::GitWrapper => "git-wrapper",
    }
}

fn verbose_requested(args: &[OsString]) -> bool {
    args.iter()
        .filter_map(|argument| argument.as_os_str().to_str())
        .any(|arg| matches!(arg, "-v" | "--verbose"))
}

fn verbose_log(enabled: bool, message: impl std::fmt::Display) {
    if enabled {
        eprintln!("[git-tools verbose] {}", message);
    }
}

fn get_wrapper_path() -> PathBuf {
    let current_exe = env::current_exe().unwrap_or_else(|error| {
        eprintln!("Failed to get current executable path: {}", error);
        exit(1);
    });
    let current_dir = current_exe.parent().unwrap_or_else(|| {
        eprintln!("Failed to get parent directory of current executable");
        exit(1);
    });

    #[cfg(windows)]
    let wrapper_name = "git-wrapper.exe";
    #[cfg(not(windows))]
    let wrapper_name = "git-wrapper";

    let wrapper_path = current_dir.join(wrapper_name);
    if !wrapper_path.exists() {
        eprintln!("Error: {} not found at {:?}", wrapper_name, wrapper_path);
        eprintln!(
            "Please ensure {} is in the same directory as git",
            wrapper_name
        );
        exit(1);
    }

    wrapper_path
}

fn build_command(program: &OsStr, args: &[OsString]) -> Command {
    let mut command = Command::new(program);
    command.args(args);
    command
}

fn run_command(program: &OsStr, args: &[OsString]) {
    let status = build_command(program, args)
        .status()
        .unwrap_or_else(|error| {
            eprintln!("Failed to execute {:?}: {}", program, error);
            exit(1);
        });

    exit(status.code().unwrap_or(1));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<OsString> {
        values.iter().map(OsString::from).collect()
    }

    #[test]
    fn detects_verbose_flags_without_rewriting_arguments() {
        let original = args(&[
            "-C",
            "parent",
            "clone",
            "https://example.com/repo.git",
            "-v",
        ]);
        assert!(verbose_requested(&original));
        assert_eq!(
            original,
            args(&[
                "-C",
                "parent",
                "clone",
                "https://example.com/repo.git",
                "-v"
            ])
        );
    }

    #[test]
    fn keeps_opaque_arguments_lossless_for_process_launch() {
        let original = vec![OsString::from("clone"), opaque_argument()];
        let command = build_command(OsStr::new("git"), &original);
        let forwarded: Vec<OsString> = command.get_args().map(OsStr::to_os_string).collect();

        assert_eq!(forwarded, original);
    }

    #[cfg(unix)]
    fn opaque_argument() -> OsString {
        use std::os::unix::ffi::OsStringExt;
        OsString::from_vec(vec![b'o', 0xff])
    }

    #[cfg(windows)]
    fn opaque_argument() -> OsString {
        use std::os::windows::ffi::OsStringExt;
        OsString::from_wide(&[b'o' as u16, 0xd800])
    }

    #[cfg(not(any(unix, windows)))]
    fn opaque_argument() -> OsString {
        OsString::from("opaque")
    }
}
