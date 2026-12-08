//! One Session's launch, built once so the harness wiring and the toolbox cannot disagree.

use harness::HarnessWiring;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use store::{DataRoot, Project, SessionMeta};
use tools::ToolConfig;

pub struct LaunchParams<'a> {
    pub data_root: &'a DataRoot,
    pub project: &'a Project,
    pub meta: &'a SessionMeta,
    pub image_input: bool,
    pub ctx_spill_enabled: bool,
    pub config_root: Option<&'a Path>,
    pub global_skills: Option<&'a Path>,
    /// The daemon's base URL, e.g. `http://127.0.0.1:3000`; a trailing `/` is tolerated.
    pub base_url: &'a str,
    pub proxy_token: &'a str,
}

pub struct SessionLaunch {
    project_root: PathBuf,
    spill: PathBuf,
    workdir: PathBuf,
    tools: Vec<String>,
    config_root: Option<PathBuf>,
    global_skills: Option<PathBuf>,
    proxy_url: String,
    session_url: String,
    image_input: bool,
    ctx_spill: bool,
    reviewer: bool,
    role: Option<String>,
    model: String,
    thought_level: Option<String>,
    resume_token: Option<String>,
    env: BTreeMap<String, String>,
}

impl SessionLaunch {
    pub fn build(params: LaunchParams<'_>) -> Self {
        let id = &params.meta.id;
        let base_url = params.base_url.trim_end_matches('/').to_string();
        let reviewer = params.meta.reviewer.as_ref();
        Self {
            project_root: params.project.root.clone(),
            spill: params.data_root.session_spill_dir(id),
            workdir: params.data_root.session_dir(id).join("agent-work"),
            tools: params.project.enabled_tools().map(str::to_string).collect(),
            config_root: params.config_root.map(Path::to_path_buf),
            global_skills: params.global_skills.map(Path::to_path_buf),
            session_url: format!("{base_url}/api/sessions/{id}"),
            proxy_url: format!("{base_url}/proxy/{}", params.proxy_token),
            image_input: params.image_input,
            ctx_spill: params.ctx_spill_enabled,
            reviewer: reviewer.is_some_and(|r| r.is_reviewer()),
            role: reviewer.map(|r| r.role.clone()),
            model: params.meta.model.clone(),
            thought_level: params.meta.thought_level.clone(),
            resume_token: params.meta.resume_token.clone(),
            env: params.project.env.clone(),
        }
    }

    pub fn wiring(&self) -> HarnessWiring {
        let mut env = vec![
            ("EMBERLOOP_SESSION_URL".into(), self.session_url.clone()),
            (
                "EMBERLOOP_IMAGE_INPUT".into(),
                flag(self.image_input).into(),
            ),
            ("EMBERLOOP_CTX_SPILL".into(), flag(self.ctx_spill).into()),
        ];
        self.push_subagent_env(&mut env);
        if !self.env.is_empty() {
            env.push((
                "EMBERLOOP_PROJECT_ENV".into(),
                serde_json::to_string(&self.env).unwrap_or_default(),
            ));
        }
        HarnessWiring {
            proxy_url: self.proxy_url.clone(),
            mcp_url: None,
            mcp_command: crate::daemon_exe().map(|exe| self.mcp_argv(&exe)),
            env,
            resume_token: self.resume_token.clone(),
            workdir: Some(self.workdir.clone()),
            model: Some(self.model.clone()),
            thought_level: self.thought_level.clone(),
        }
    }

    pub fn tool_config(&self) -> ToolConfig {
        let config = |name: &str| self.config_root.as_ref().map(|root| root.join(name));
        ToolConfig {
            env_file: config("env"),
            tool_keys_file: config("tool-keys.json"),
            mcp_file: config("mcp.json"),
            prompts_dir: config("prompts"),
            project_tools: Some(self.tools.clone()),
            global_skills: self.global_skills.clone(),
            session_url: Some(self.session_url.clone()),
            reviewer: self.reviewer,
            subagent_role: self.role.clone(),
            image_input: self.image_input,
            ctx_spill_enabled: self.ctx_spill,
            project_env: self.env.clone(),
            ..ToolConfig::new(self.project_root.clone(), self.spill.clone())
        }
    }

    /// The argv that runs this Session's `emberloop-daemon mcp` tool process.
    pub fn mcp_argv(&self, exe: &Path) -> Vec<String> {
        let mut argv = vec![exe.display().to_string()];
        if let Some(config_root) = &self.config_root {
            argv.push("--config-root".to_string());
            argv.push(config_root.display().to_string());
        }
        argv.extend([
            "mcp".to_string(),
            "--root".to_string(),
            self.project_root.display().to_string(),
            "--spill".to_string(),
            self.spill.display().to_string(),
        ]);
        if let Some(global_skills) = &self.global_skills {
            argv.push("--global-skills".to_string());
            argv.push(global_skills.display().to_string());
        }
        argv.extend(["--project-tools".to_string(), self.tools.join(",")]);
        argv
    }

    fn push_subagent_env(&self, env: &mut Vec<(String, String)>) {
        env.push(("EMBERLOOP_REVIEWER".into(), flag(self.reviewer).into()));
        env.push((
            "EMBERLOOP_SUBAGENT_ROLE".into(),
            self.role.clone().unwrap_or_default(),
        ));
    }
}

fn flag(on: bool) -> &'static str {
    if on {
        "1"
    } else {
        "0"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mcp_argv_names_the_projects_enabled_tools() {
        let data_root = DataRoot::new(PathBuf::from("/data"));
        let project = Project {
            id: "p".into(),
            name: "P".into(),
            root: PathBuf::from("/work/p"),
            tools: vec![
                store::ProjectTool {
                    name: "photocraft".into(),
                    url: String::new(),
                    enabled: true,
                },
                store::ProjectTool {
                    name: "docs".into(),
                    url: String::new(),
                    enabled: false,
                },
            ],
            env: Default::default(),
        };
        let meta = SessionMeta {
            id: "ses_1".into(),
            ..SessionMeta::default()
        };
        let launch = SessionLaunch::build(LaunchParams {
            data_root: &data_root,
            project: &project,
            meta: &meta,
            image_input: false,
            ctx_spill_enabled: false,
            config_root: None,
            global_skills: None,
            base_url: "http://127.0.0.1:3000",
            proxy_token: "tok",
        });
        assert_eq!(
            launch.mcp_argv(Path::new("/bin/emberloop-daemon")),
            [
                "/bin/emberloop-daemon",
                "mcp",
                "--root",
                "/work/p",
                "--spill",
                data_root.session_spill_dir("ses_1").to_str().unwrap(),
                "--project-tools",
                "photocraft",
            ]
        );
    }

    #[test]
    fn the_wiring_carries_the_project_env_to_the_mcp_tool() {
        let data_root = DataRoot::new(PathBuf::from("/data"));
        let project = Project {
            id: "p".into(),
            name: "P".into(),
            root: PathBuf::from("/work/p"),
            tools: Vec::new(),
            env: BTreeMap::from([("TOKEN".to_string(), "abc".to_string())]),
        };
        let meta = SessionMeta {
            id: "ses_1".into(),
            ..SessionMeta::default()
        };
        let launch = SessionLaunch::build(LaunchParams {
            data_root: &data_root,
            project: &project,
            meta: &meta,
            image_input: false,
            ctx_spill_enabled: false,
            config_root: None,
            global_skills: None,
            base_url: "http://127.0.0.1:3000",
            proxy_token: "tok",
        });

        let wiring = launch.wiring();
        let carried = wiring
            .env
            .iter()
            .find(|(name, _)| name == "EMBERLOOP_PROJECT_ENV")
            .map(|(_, value)| value.as_str());
        assert_eq!(carried, Some(r#"{"TOKEN":"abc"}"#));
        assert_eq!(
            launch
                .tool_config()
                .project_env
                .get("TOKEN")
                .map(String::as_str),
            Some("abc")
        );
    }
}
