use std::{
    env, fs,
    io::{self, IsTerminal, Write},
    path::{Path, PathBuf},
};

use clap::Subcommand;
use reqwest::Url;
use serde_json::{Value, json};
use tempfile::NamedTempFile;

use crate::{CliResult, Command, request};

const URL: &str = "YANRR_MCP_URL";
const TOKEN: &str = "YANRR_MCP_TOKEN";

#[derive(Subcommand)]
pub enum Auth {
    /// Verify and save the server URL and MCP token.
    Login,
    /// Show the configured endpoint and credential source without connecting.
    Status,
    /// Forget saved credentials without revoking the token on the server.
    Logout,
}

impl Auth {
    pub fn run(self) -> CliResult<Value> {
        let output = match self {
            Self::Login => {
                let file = config_path()?;
                let credentials = Credentials::prompt()?;
                request(&credentials, Command::Tools)?;
                update(&file, Some(&credentials))?;
                if io::stdin().is_terminal() {
                    eprintln!("登录成功，凭据已保存。");
                }
                json!({"endpoint": credentials.endpoint.as_str(), "saved": file})
            }
            Self::Status => {
                return Ok(match Credentials::load()? {
                    Some((credentials, source)) => json!({
                        "configured": true, "endpoint": credentials.endpoint.as_str(), "source": source
                    }),
                    None => json!({"configured": false}),
                });
            }
            Self::Logout => {
                update(&config_path()?, None)?;
                json!({"loggedOut": true})
            }
        };
        if env::var_os(URL).is_some() || env::var_os(TOKEN).is_some() {
            eprintln!(
                "Environment variables {URL} and {TOKEN} still take precedence over local login."
            );
        }
        Ok(output)
    }
}

pub struct Credentials {
    pub endpoint: Url,
    pub token: String,
}

impl Credentials {
    fn new(url: &str, token: &str) -> CliResult<Self> {
        let endpoint = Url::parse(url.trim())?;
        if !matches!(endpoint.scheme(), "https" | "http")
            || !endpoint.username().is_empty()
            || endpoint.password().is_some()
            || endpoint.query().is_some()
            || endpoint.fragment().is_some()
        {
            return Err(
                "Enter an HTTP(S) site URL or MCP endpoint without credentials, query or fragment."
                    .into(),
            );
        }
        let token = token.trim();
        if token.is_empty() || !token.bytes().all(|b| b.is_ascii_graphic()) {
            return Err("Enter a valid MCP token.".into());
        }
        Ok(Self {
            endpoint,
            token: token.into(),
        })
    }

    fn prompt() -> CliResult<Self> {
        let stdin = io::stdin();
        let mut url = String::new();
        if stdin.is_terminal() {
            eprint!("服务器 URL > ");
        }
        stdin.read_line(&mut url)?;
        let token = if stdin.is_terminal() {
            eprint!("Token（输入不回显）> ");
            rpassword::read_password()?
        } else {
            let mut token = String::new();
            stdin.read_line(&mut token)?;
            token
        };
        // Only login accepts a site URL. Existing scripts may use a custom proxy endpoint.
        let mut credentials = Self::new(&url, &token)?;
        let mut path = credentials.endpoint.path().trim_end_matches('/').to_owned();
        if !path.ends_with("/api/mcp") {
            path.push_str("/api/mcp");
        }
        credentials.endpoint.set_path(&path);
        Ok(credentials)
    }

    pub fn load() -> CliResult<Option<(Self, String)>> {
        // Never send a saved token to an endpoint supplied by a different source.
        match (env::var(URL), env::var(TOKEN)) {
            (Ok(url), Ok(token)) => {
                return Ok(Some((Self::new(&url, &token)?, "environment".into())));
            }
            (Err(env::VarError::NotPresent), Err(env::VarError::NotPresent)) => {}
            _ => {
                return Err(format!(
                    "Set both {URL} and {TOKEN}, or unset both to use local login."
                )
                .into());
            }
        }
        let file = config_path()?;
        let contents = read(&file)?;
        let mut url = None;
        let mut token = None;
        for line in contents.lines() {
            match assignment(line) {
                Some((URL, value)) => url = Some(value),
                Some((TOKEN, value)) => token = Some(value),
                _ => {}
            }
        }
        match (url, token) {
            (Some(url), Some(token)) => {
                Ok(Some((Self::new(url, token)?, file.display().to_string())))
            }
            (None, None) => Ok(None),
            _ => Err("Incomplete credentials. Run 'yanrr auth login' again.".into()),
        }
    }
}

fn config_path() -> CliResult<PathBuf> {
    #[cfg(windows)]
    let base = env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let base = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| env::home_dir().map(|p| p.join(".config")));
    let base = base
        .filter(|p| p.is_absolute())
        .ok_or("Cannot locate the user config directory.")?;
    Ok(base.join("yanrr-cli").join(".env"))
}

fn read(file: &Path) -> io::Result<String> {
    match fs::read_to_string(file) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        result => result,
    }
}

fn assignment(line: &str) -> Option<(&str, &str)> {
    let (key, value) = line.split_once('=')?;
    Some((key.trim(), value.trim()))
}

fn update(file: &Path, credentials: Option<&Credentials>) -> CliResult<()> {
    let existing = read(file)?;
    let mut contents: String = existing
        .split_inclusive('\n')
        .filter(|line| !matches!(assignment(line), Some((URL | TOKEN, _))))
        .collect();
    if let Some(credentials) = credentials {
        if !contents.is_empty() && !contents.ends_with('\n') {
            contents.push('\n');
        }
        contents.push_str(&format!(
            "{URL}={}\n{TOKEN}={}\n",
            credentials.endpoint, credentials.token
        ));
    }
    if contents == existing {
        return Ok(());
    }
    if contents.is_empty() {
        fs::remove_file(file)?;
        return Ok(());
    }
    let dir = file.parent().unwrap();
    fs::create_dir_all(dir)?;
    let mut temp = NamedTempFile::new_in(dir)?;
    temp.write_all(contents.as_bytes())?;
    temp.persist(file)?;
    Ok(())
}
