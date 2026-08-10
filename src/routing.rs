#[path = "user_home.rs"]
mod user_home;

use ipnet::IpNet;
use serde::Deserialize;
use std::error::Error;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs;
use std::net::IpAddr;
use std::path::Path;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Destination {
    NativeGit,
    GitWrapper,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteDecision {
    pub destination: Destination,
    pub explanation: String,
}

#[derive(Debug, Clone)]
pub struct RoutingContext {
    config_path: Option<PathBuf>,
}

impl RoutingContext {
    pub fn from_process() -> Self {
        let config_path = user_home::user_home_directory()
            .map(|home| home.join(".config").join("git-tools").join("config.toml"));
        Self { config_path }
    }

    #[cfg(test)]
    fn with_config_path(config_path: Option<PathBuf>) -> Self {
        Self { config_path }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutingError {
    message: String,
}

impl RoutingError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for RoutingError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.message.fmt(formatter)
    }
}

impl Error for RoutingError {}

pub fn decide_route(
    args: &[OsString],
    context: &RoutingContext,
) -> Result<Option<RouteDecision>, RoutingError> {
    let Some(invocation) = parse_invocation(args) else {
        return Ok(None);
    };
    let Some(resolver) = resolver_for(invocation.command) else {
        return Ok(None);
    };
    let Some(target) = resolver.resolve(args, invocation.command_index)? else {
        return Ok(None);
    };

    let direct_rules = load_direct_rules(context.config_path.as_deref())?;
    match classify_locator(&target.locator)? {
        LocatorKind::Local => Ok(Some(RouteDecision {
            destination: Destination::NativeGit,
            explanation: "clone target is local".to_string(),
        })),
        LocatorKind::Unknown => Ok(Some(RouteDecision {
            destination: Destination::NativeGit,
            explanation: "clone target uses unsupported locator syntax".to_string(),
        })),
        LocatorKind::External { host } => {
            if direct_rules.iter().any(|rule| rule.matches(&host)) {
                return Ok(Some(RouteDecision {
                    destination: Destination::NativeGit,
                    explanation: format!("clone target matches direct rule for {}", host),
                }));
            }

            Ok(Some(RouteDecision {
                destination: Destination::GitWrapper,
                explanation: format!("clone target is external network locator {}", host),
            }))
        }
    }
}

#[derive(Debug)]
struct Invocation<'a> {
    command: &'a str,
    command_index: usize,
}

fn parse_invocation(args: &[OsString]) -> Option<Invocation<'_>> {
    let mut index = 0;

    while index < args.len() {
        let argument = args[index].to_str()?;
        match argument {
            "-C" | "-c" => {
                let value = args.get(index + 1)?;
                value.to_str()?;
                index += 2;
            }
            _ if argument.starts_with('-') => return None,
            command => {
                return Some(Invocation {
                    command,
                    command_index: index,
                });
            }
        }
    }

    None
}

trait CommandResolver {
    fn resolve(
        &self,
        args: &[OsString],
        command_index: usize,
    ) -> Result<Option<RoutingTarget>, RoutingError>;
}

struct CloneResolver;

static CLONE_RESOLVER: CloneResolver = CloneResolver;

fn resolver_for(command: &str) -> Option<&'static dyn CommandResolver> {
    match command {
        "clone" => Some(&CLONE_RESOLVER),
        _ => None,
    }
}

impl CommandResolver for CloneResolver {
    fn resolve(
        &self,
        args: &[OsString],
        command_index: usize,
    ) -> Result<Option<RoutingTarget>, RoutingError> {
        let command_args = &args[command_index + 1..];
        if command_args
            .iter()
            .any(|argument| argument.to_str().is_none())
        {
            return Ok(None);
        }
        let Some(locator) = find_clone_locator(command_args) else {
            return Ok(None);
        };
        let Some(locator) = locator.to_str() else {
            return Ok(None);
        };

        Ok(Some(RoutingTarget {
            locator: locator.to_string(),
        }))
    }
}

#[derive(Debug)]
struct RoutingTarget {
    locator: String,
}

fn find_clone_locator(args: &[OsString]) -> Option<&OsStr> {
    let mut positionals = Vec::new();
    let mut index = 0;

    while index < args.len() {
        if let Some(argument) = args[index].to_str() {
            if argument == "--" {
                return None;
            }

            if argument.starts_with('-') {
                if clone_option_takes_value(argument) {
                    args.get(index + 1)?;
                    index += 2;
                    continue;
                }
                if clone_option_with_equals(argument) || clone_option_without_value(argument) {
                    index += 1;
                    continue;
                }
                return None;
            }
        }

        positionals.push(args[index].as_os_str());
        if positionals.len() > 2 {
            return None;
        }
        index += 1;
    }

    positionals.first().copied()
}

fn clone_option_takes_value(option: &str) -> bool {
    matches!(
        option,
        "-b" | "--branch"
            | "-c"
            | "--origin"
            | "-o"
            | "--depth"
            | "--filter"
            | "--reference"
            | "--reference-if-able"
            | "--template"
            | "--separate-git-dir"
            | "--jobs"
            | "-j"
    )
}

fn clone_option_with_equals(option: &str) -> bool {
    [
        "--branch=",
        "--origin=",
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

fn clone_option_without_value(option: &str) -> bool {
    matches!(
        option,
        "--recurse-submodules" | "--progress" | "--quiet" | "-q" | "--verbose" | "-v"
    )
}

#[derive(Debug, PartialEq, Eq)]
enum LocatorKind {
    Local,
    Unknown,
    External { host: String },
}

fn classify_locator(value: &str) -> Result<LocatorKind, RoutingError> {
    if value.is_empty() {
        return Err(RoutingError::new("clone locator cannot be empty"));
    }

    if let Some((scheme, remainder)) = value.split_once("://") {
        if scheme.eq_ignore_ascii_case("file") {
            return Ok(LocatorKind::Local);
        }
        if !matches!(
            scheme.to_ascii_lowercase().as_str(),
            "http" | "https" | "ssh" | "git"
        ) {
            return Ok(LocatorKind::Unknown);
        }

        return parse_network_authority(remainder).map(|host| LocatorKind::External { host });
    }

    if is_remote_helper(value) {
        return Ok(LocatorKind::Unknown);
    }

    if let Some(host) = scp_host(value)? {
        return Ok(LocatorKind::External { host });
    }

    Ok(LocatorKind::Local)
}

fn parse_network_authority(remainder: &str) -> Result<String, RoutingError> {
    let authority = remainder.split(['/', '?', '#']).next().unwrap_or_default();
    let host_port = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    if host_port.is_empty() {
        return Err(RoutingError::new("supported network locator has no host"));
    }

    let host = if let Some(bracketed) = host_port.strip_prefix('[') {
        let (host, suffix) = bracketed
            .split_once(']')
            .ok_or_else(|| RoutingError::new("invalid bracketed network host"))?;
        if host.is_empty() || host.parse::<IpAddr>().is_err() {
            return Err(RoutingError::new("invalid bracketed network host"));
        }
        if !suffix.is_empty() {
            validate_port(suffix.strip_prefix(':').unwrap_or_default())?;
        }
        host
    } else {
        let (host, port) = host_port
            .split_once(':')
            .map_or((host_port, None), |(host, port)| (host, Some(port)));
        if let Some(port) = port {
            validate_port(port)?;
        }
        host
    };

    if host.is_empty() || host.contains(['[', ']', '/', '\\']) {
        return Err(RoutingError::new(
            "supported network locator has an invalid host",
        ));
    }

    Ok(host.to_ascii_lowercase())
}

fn validate_port(port: &str) -> Result<(), RoutingError> {
    if port.is_empty() || !port.chars().all(|character| character.is_ascii_digit()) {
        return Err(RoutingError::new(
            "supported network locator has an invalid port",
        ));
    }
    if port.parse::<u16>().is_err() {
        return Err(RoutingError::new(
            "supported network locator has an invalid port",
        ));
    }
    Ok(())
}

fn is_remote_helper(value: &str) -> bool {
    let mut bracketed = false;
    let mut previous_colon = false;

    for character in value.chars() {
        match character {
            '[' => bracketed = true,
            ']' => bracketed = false,
            ':' if previous_colon && !bracketed => return true,
            _ => {}
        }
        previous_colon = character == ':';
    }

    false
}

fn scp_host(value: &str) -> Result<Option<String>, RoutingError> {
    if value.contains("://") || is_remote_helper(value) {
        return Ok(None);
    }

    let host_start = value.rfind('@').map_or(0, |index| index + 1);
    let Some(host_and_path) = value.get(host_start..) else {
        return Ok(None);
    };
    let separator_offset = if let Some(bracketed) = host_and_path.strip_prefix('[') {
        let Some(closing) = bracketed.find(']').map(|index| index + 1) else {
            return Err(RoutingError::new("invalid bracketed network host"));
        };
        if host_and_path.as_bytes().get(closing + 1) != Some(&b':') {
            return Ok(None);
        }
        closing + 1
    } else {
        let Some(separator) = host_and_path.find(':') else {
            return Ok(None);
        };
        separator
    };
    let separator = host_start + separator_offset;
    let Some(host_part) = value.get(host_start..separator) else {
        return Ok(None);
    };
    let Some(path) = value.get(separator + 1..) else {
        return Ok(None);
    };

    if value
        .get(..separator)
        .is_some_and(|prefix| prefix.contains(['/', '\\']))
    {
        return Ok(None);
    }

    if path.is_empty()
        || host_part.is_empty()
        || host_part.contains('/')
        || host_part.contains('\\')
        || (host_part.len() == 1 && host_part.as_bytes()[0].is_ascii_alphabetic())
    {
        return Ok(None);
    }

    let host = if let Some(host) = host_part
        .strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
    {
        if host.parse::<IpAddr>().is_err() {
            return Err(RoutingError::new("invalid bracketed network host"));
        }
        host
    } else {
        host_part
    };
    Ok((!host.is_empty()).then(|| host.to_ascii_lowercase()))
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigFile {
    #[serde(default)]
    route: RouteConfig,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RouteConfig {
    #[serde(default)]
    direct: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
enum DirectRule {
    Ip(std::net::IpAddr),
    Network(IpNet),
    Host(String),
    DomainSuffix(String),
}

impl DirectRule {
    fn matches(&self, host: &str) -> bool {
        let normalized = host.trim_matches(['[', ']']).to_ascii_lowercase();
        let ip = normalized.parse::<std::net::IpAddr>().ok();

        match self {
            DirectRule::Ip(expected) => ip.as_ref() == Some(expected),
            DirectRule::Network(network) => ip.is_some_and(|address| network.contains(&address)),
            DirectRule::Host(expected) => normalized == *expected,
            DirectRule::DomainSuffix(suffix) => {
                normalized.len() > suffix.len() && normalized.ends_with(suffix)
            }
        }
    }
}

fn load_direct_rules(path: Option<&Path>) -> Result<Vec<DirectRule>, RoutingError> {
    let Some(path) = path else {
        return Ok(Vec::new());
    };

    let content = match fs::read_to_string(path) {
        Ok(content) => content,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(RoutingError::new(format!(
                "failed to read {}: {}",
                path.display(),
                error
            )))
        }
    };

    parse_direct_rules(&content)
        .map_err(|error| RoutingError::new(format!("invalid {}: {}", path.display(), error)))
}

fn parse_direct_rules(content: &str) -> Result<Vec<DirectRule>, String> {
    let config: ConfigFile = toml::from_str(content).map_err(|error| error.to_string())?;
    config
        .route
        .direct
        .iter()
        .map(|entry| parse_direct_rule(entry))
        .collect()
}

fn parse_direct_rule(entry: &str) -> Result<DirectRule, String> {
    let value = entry.trim();
    if value.is_empty() {
        return Err("direct route entry cannot be empty".to_string());
    }

    if let Ok(address) = value.parse::<std::net::IpAddr>() {
        return Ok(DirectRule::Ip(address));
    }

    if value.contains('/') {
        return value
            .parse::<IpNet>()
            .map(DirectRule::Network)
            .map_err(|_| format!("invalid CIDR entry: {}", entry));
    }

    if let Some(domain) = value.strip_prefix("*.") {
        if !is_valid_hostname(domain) {
            return Err(format!("invalid wildcard domain entry: {}", entry));
        }
        return Ok(DirectRule::DomainSuffix(format!(
            ".{}",
            domain.to_ascii_lowercase()
        )));
    }

    if !is_valid_hostname(value) {
        return Err(format!("invalid host entry: {}", entry));
    }

    Ok(DirectRule::Host(value.to_ascii_lowercase()))
}

fn is_valid_hostname(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 253
        && value.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label.chars().all(|character| {
                    character.is_ascii_alphanumeric() || matches!(character, '-' | '_')
                })
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn args(values: &[&str]) -> Vec<OsString> {
        values.iter().map(OsString::from).collect()
    }

    #[cfg(unix)]
    fn opaque_path() -> OsString {
        use std::os::unix::ffi::OsStringExt;
        OsString::from_vec(vec![b'r', 0xff])
    }

    #[cfg(windows)]
    fn opaque_path() -> OsString {
        use std::os::windows::ffi::OsStringExt;
        OsString::from_wide(&[b'r' as u16, 0xd800])
    }

    #[cfg(not(any(unix, windows)))]
    fn opaque_path() -> OsString {
        OsString::from("opaque-path")
    }

    fn context_with_config(content: Option<&str>) -> (RoutingContext, Option<PathBuf>) {
        let path = std::env::temp_dir().join(format!(
            "git-tools-routing-{}-{}.toml",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("system clock should be valid")
                .as_nanos()
        ));
        if let Some(content) = content {
            fs::write(&path, content).expect("routing config should be written");
            (
                RoutingContext::with_config_path(Some(path.clone())),
                Some(path),
            )
        } else {
            (
                RoutingContext::with_config_path(Some(path.clone())),
                Some(path),
            )
        }
    }

    fn remove_config(path: Option<PathBuf>) {
        if let Some(path) = path {
            let _ = fs::remove_file(path);
        }
    }

    #[test]
    fn routes_external_clone_from_explicit_locator() {
        let (context, path) = context_with_config(None);
        let decision = decide_route(
            &args(&["clone", "https://github.com/example/repo.git"]),
            &context,
        )
        .expect("routing should succeed")
        .expect("clone should have routing capability");

        assert_eq!(decision.destination, Destination::GitWrapper);
        assert!(decision.explanation.contains("external network locator"));
        remove_config(path);
    }

    #[test]
    fn routes_local_and_file_clone_to_native_git() {
        let context = RoutingContext::with_config_path(None);

        for locator in ["../repo", "C:\\repo", "file:///tmp/repo"] {
            let decision = decide_route(&args(&["clone", locator]), &context)
                .expect("routing should succeed")
                .expect("clone should have routing capability");
            assert_eq!(decision.destination, Destination::NativeGit);
            assert!(decision.explanation.contains("local"));
        }
    }

    #[test]
    fn routes_supported_network_forms_to_wrapper() {
        let context = RoutingContext::with_config_path(None);
        for locator in [
            "http://example.com/repo.git",
            "HTTPS://example.com/repo.git",
            "ssh://git@example.com/repo.git",
            "ssh://git@[2001:db8::1]/repo.git",
            "git://example.com/repo.git",
            "git@example.com:team/repo.git",
            "git@[2001:db8::1]:team/repo.git",
        ] {
            let decision = decide_route(&args(&["clone", locator]), &context)
                .expect("routing should succeed")
                .expect("clone should have routing capability");
            assert_eq!(decision.destination, Destination::GitWrapper);
        }
    }

    #[test]
    fn routes_unknown_schemes_and_helpers_to_native() {
        let context = RoutingContext::with_config_path(None);
        for locator in ["custom://example.com/repo.git", "ext::ssh example.com repo"] {
            let decision = decide_route(&args(&["clone", locator]), &context)
                .expect("unsupported locator should use native Git")
                .expect("clone should have native capability");
            assert_eq!(decision.destination, Destination::NativeGit);
            assert!(decision.explanation.contains("unsupported locator"));
        }
    }

    #[test]
    fn direct_rules_apply_to_external_clone_targets() {
        let (context, path) = context_with_config(Some(
            r#"
                [route]
                direct = [
                    "192.168.1.20",
                    "10.0.0.0/8",
                    "::1",
                    "fd00::/8",
                    "gitlab.internal",
                    "*.corp.local",
                ]
            "#,
        ));
        for locator in [
            "ssh://git@192.168.1.20/repo.git",
            "ssh://git@10.20.30.40/repo.git",
            "ssh://git@[::1]/repo.git",
            "ssh://git@[fd12::34]/repo.git",
            "https://gitlab.internal/repo.git",
            "https://git.corp.local/repo.git",
        ] {
            let decision = decide_route(&args(&["clone", locator]), &context)
                .expect("routing should succeed")
                .expect("clone should have routing capability");
            assert_eq!(decision.destination, Destination::NativeGit);
            assert!(decision.explanation.contains("direct rule"));
        }

        let decision = decide_route(&args(&["clone", "https://corp.local/repo.git"]), &context)
            .expect("routing should succeed")
            .expect("clone should have routing capability");
        assert_eq!(decision.destination, Destination::GitWrapper);
        remove_config(path);
    }

    #[test]
    fn unsupported_commands_and_clone_forms_have_no_routing_capability() {
        let (context, path) = context_with_config(Some("[route\ndirect = [\"bad\"]"));
        assert!(decide_route(&args(&["status"]), &context)
            .expect("unsupported command should be ignored")
            .is_none());
        assert!(decide_route(
            &args(&["clone", "--unknown", "https://example.com/repo.git"]),
            &context
        )
        .expect("unsupported form should be ignored")
        .is_none());
        assert!(decide_route(&args(&["fetch", "--all"]), &context)
            .expect("unsupported command should be ignored")
            .is_none());
        assert!(decide_route(
            &args(&["clone", "--", "https://example.com/repo.git"]),
            &context
        )
        .expect("unsupported clone delimiter should be ignored")
        .is_none());
        remove_config(path);
    }

    #[test]
    fn malformed_routing_config_is_an_error_for_supported_clone() {
        for content in ["[route\ndirect = []", "[route]\ndirect = [\"10.0.0.0/99\"]"] {
            let (context, path) = context_with_config(Some(content));
            let error = decide_route(&args(&["clone", "https://example.com/repo.git"]), &context)
                .expect_err("malformed config should fail routing");
            assert!(error.to_string().contains("invalid"));
            remove_config(path);
        }

        let (context, path) = context_with_config(Some("[route\ndirect = []"));
        let error = decide_route(&args(&["clone", "../repo"]), &context)
            .expect_err("malformed config should fail a supported local clone");
        assert!(error.to_string().contains("invalid"));
        remove_config(path);
    }

    #[test]
    fn unreadable_routing_config_is_an_error_for_external_clone() {
        let directory = std::env::temp_dir().join(format!(
            "git-tools-routing-directory-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("system clock should be valid")
                .as_nanos()
        ));
        fs::create_dir(&directory).expect("routing config directory should be created");
        let context = RoutingContext::with_config_path(Some(directory.clone()));

        let error = decide_route(&args(&["clone", "https://example.com/repo.git"]), &context)
            .expect_err("unreadable config should fail routing");
        assert!(error.to_string().contains("failed to read"));
        fs::remove_dir(directory).expect("routing config directory should be removed");
    }

    #[test]
    fn missing_routing_config_is_an_empty_direct_rule_set() {
        let path = std::env::temp_dir().join(format!(
            "git-tools-routing-missing-{}-{}.toml",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("system clock should be valid")
                .as_nanos()
        ));
        let context = RoutingContext::with_config_path(Some(path.clone()));
        let decision = decide_route(&args(&["clone", "https://example.com/repo.git"]), &context)
            .expect("missing config should be empty rules")
            .expect("clone should have routing capability");
        assert_eq!(decision.destination, Destination::GitWrapper);
    }

    #[test]
    fn invalid_supported_network_locator_fails_closed() {
        let context = RoutingContext::with_config_path(None);
        for locator in [
            "https://",
            "https://example.com:not-a-port/repo.git",
            "ssh://[::1]:bad/repo.git",
            "ssh://[2001:db8::zz]/repo.git",
            "git@[2001:db8::zz]:repo.git",
            "https://2001:db8::1/repo.git",
        ] {
            let error = decide_route(&args(&["clone", locator]), &context)
                .expect_err("invalid supported locator should fail routing");
            assert!(error.to_string().contains("host") || error.to_string().contains("port"));
        }
    }

    #[test]
    fn path_like_values_are_not_scp_remotes() {
        let context = RoutingContext::with_config_path(None);
        for locator in ["/tmp/a@b:c", r"C:\\a@b:c", r"\\server\\share:a@b"] {
            let decision = decide_route(&args(&["clone", locator]), &context)
                .expect("local path routing should succeed")
                .expect("clone should have native capability");
            assert_eq!(decision.destination, Destination::NativeGit);
        }
    }

    #[test]
    fn opaque_clone_arguments_have_no_routing_capability() {
        let context = RoutingContext::with_config_path(None);
        let invocation = vec![
            OsString::from("clone"),
            OsString::from("https://example.com/repo.git"),
            opaque_path(),
        ];

        assert!(decide_route(&invocation, &context)
            .expect("opaque clone arguments should be ignored by routing")
            .is_none());
    }

    #[test]
    fn attached_global_prefixes_have_no_routing_capability() {
        let context = RoutingContext::with_config_path(None);
        assert!(decide_route(
            &args(&["-Cchild", "clone", "https://example.com/repo.git"]),
            &context
        )
        .expect("unsupported attached prefix should be ignored")
        .is_none());
        assert!(decide_route(
            &args(&["-cflag=true", "clone", "https://example.com/repo.git"]),
            &context
        )
        .expect("unsupported attached prefix should be ignored")
        .is_none());
    }

    #[test]
    fn global_prefixes_do_not_change_clone_target_inspection() {
        let context = RoutingContext::with_config_path(None);
        let decision = decide_route(
            &args(&[
                "-C",
                "parent",
                "-C",
                "child",
                "-c",
                "url.https://mirror/.insteadOf=https://example.com/",
                "clone",
                "https://example.com/repo.git",
                "repo",
            ]),
            &context,
        )
        .expect("routing should succeed")
        .expect("clone should have routing capability");
        assert_eq!(decision.destination, Destination::GitWrapper);
    }
}
