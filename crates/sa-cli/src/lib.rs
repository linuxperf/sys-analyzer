mod config;
mod output;

use clap::Parser;
use config::{AgentCommand, Config, Target};
use output::{Output, write_json};
use reqwest::{Client, Url, redirect::Policy};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    ffi::OsString,
    io::{self, Write},
    process::ExitCode,
    time::Duration,
};

pub async fn run(
    args: impl IntoIterator<Item = impl Into<OsString> + Clone>,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> io::Result<ExitCode> {
    run_config(Config::try_parse_from(args), stdout, stderr).await
}

async fn run_config(
    config: Result<Config, clap::Error>,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> io::Result<ExitCode> {
    let config = match config {
        Ok(config) => config,
        Err(error) if error.use_stderr() => {
            write!(stderr, "{error}")?;
            return Ok(ExitCode::from(2));
        }
        Err(error) => {
            write!(stdout, "{error}")?;
            return Ok(ExitCode::SUCCESS);
        }
    };
    match execute(&config).await {
        Ok(output) => {
            output.write(stdout)?;
            Ok(ExitCode::SUCCESS)
        }
        Err(error) => {
            if config.json {
                write_json(stdout, &error)?;
            } else {
                writeln!(stderr, "{}: {}", error.error.code, error.error.message)?;
            }
            Ok(ExitCode::FAILURE)
        }
    }
}

async fn execute(config: &Config) -> Result<Output, ErrorEnvelope> {
    let Target::Agent(command) = &config.target;
    let mut url = agent_list_url(&config.controller)?;
    if let AgentCommand::Get { id } = command {
        if id.is_empty() || matches!(id.as_str(), "." | "..") {
            return Err(ErrorEnvelope::new(
                "agent_not_found",
                format!("Agent {id:?} was not found"),
            ));
        }
        url.path_segments_mut()
            .expect("HTTP URLs have path segments")
            .push(id);
    }

    let client = Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(ErrorEnvelope::transport)?;
    tracing::debug!(%url, "Requesting Agent information");
    let response = client
        .get(url)
        .send()
        .await
        .map_err(ErrorEnvelope::transport)?;
    let status = response.status();
    if !status.is_success() {
        return Err(response
            .json()
            .await
            .unwrap_or_else(|error| ErrorEnvelope::transport(format!("{status}: {error}"))));
    }

    let body = response.bytes().await.map_err(ErrorEnvelope::transport)?;
    let value = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&body).map_err(ErrorEnvelope::transport)?
    };
    if config.json {
        return Ok(Output::Json(value));
    }
    match command {
        AgentCommand::List => serde_json::from_value(value).map(Output::AgentList),
        AgentCommand::Get { .. } => serde_json::from_value(value).map(Output::AgentDetail),
    }
    .map_err(ErrorEnvelope::transport)
}

fn agent_list_url(controller: &str) -> Result<Url, ErrorEnvelope> {
    let mut url = Url::parse(controller).map_err(ErrorEnvelope::transport)?;
    if url.scheme() != "http" {
        return Err(ErrorEnvelope::transport("Controller URL must use http"));
    }
    url.set_path("/api/v1/agents");
    url.set_query(None);
    url.set_fragment(None);
    Ok(url)
}

#[derive(Deserialize, Serialize)]
struct ErrorEnvelope {
    error: ErrorDetail,
}

#[derive(Deserialize, Serialize)]
struct ErrorDetail {
    code: String,
    message: String,
}

impl ErrorEnvelope {
    fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            error: ErrorDetail {
                code: code.to_owned(),
                message: message.into(),
            },
        }
    }

    fn transport(error: impl std::fmt::Display) -> Self {
        Self::new("transport_error", error.to_string())
    }
}
