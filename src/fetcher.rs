use anyhow::{Context, Result, bail};
use serde::Deserialize;
use std::process::Command;

#[derive(Debug, Deserialize)]
pub struct PullRequest {
    pub number: u64,
    pub title: String,
    pub author: Author,
    #[serde(rename = "baseRefName")]
    pub base_ref: String,
    #[serde(rename = "headRefName")]
    pub head_ref: String,
    pub state: String,
    pub body: String,
    pub url: String,
    pub additions: u64,
    pub deletions: u64,
    #[serde(rename = "changedFiles")]
    pub changed_files: u64,
    pub files: Vec<PrFile>,
    #[serde(default)]
    pub milestone: Option<Milestone>,
}

#[derive(Debug, Deserialize)]
pub struct Milestone {
    pub title: String,
    #[serde(default, rename = "dueOn")]
    pub due_on: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct Author {
    pub login: String,
}

#[derive(Debug, Deserialize)]
pub struct PrFile {
    pub path: String,
    pub additions: u64,
    pub deletions: u64,
}

#[derive(Debug, Deserialize)]
pub struct PrSummary {
    pub number: u64,
    pub title: String,
    pub author: Author,
    pub state: String,
    #[serde(default)]
    pub milestone: Option<Milestone>,
}

const PR_JSON_FIELDS: &str = "number,title,author,baseRefName,headRefName,state,body,url,additions,deletions,changedFiles,files,milestone";
const PR_LIST_JSON_FIELDS: &str = "number,title,author,state,milestone";

pub fn fetch_pr(target: &str) -> Result<PullRequest> {
    let output = Command::new("gh")
        .args(["pr", "view", target, "--json", PR_JSON_FIELDS])
        .output()
        .context("ghコマンドの実行に失敗しました。ghがインストールされていますか？")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("gh pr view が失敗しました: {}", stderr.trim());
    }

    let pr: PullRequest = serde_json::from_slice(&output.stdout)
        .context("PRデータのパースに失敗しました")?;
    Ok(pr)
}

pub fn fetch_pr_list(
    state: &str,
    limit: u32,
    author: Option<&str>,
) -> Result<Vec<PrSummary>> {
    let limit_str = limit.to_string();
    let mut args: Vec<&str> = vec![
        "pr",
        "list",
        "--json",
        PR_LIST_JSON_FIELDS,
        "--state",
        state,
        "--limit",
        &limit_str,
    ];
    if let Some(a) = author {
        args.push("--author");
        args.push(a);
    }
    let output = Command::new("gh")
        .args(&args)
        .output()
        .context("ghコマンドの実行に失敗しました。ghがインストールされていますか？")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("gh pr list が失敗しました: {}", stderr.trim());
    }

    let list: Vec<PrSummary> = serde_json::from_slice(&output.stdout)
        .context("PR一覧のパースに失敗しました")?;
    Ok(list)
}

pub fn checkout_pr(target: &str) -> Result<()> {
    let status = Command::new("gh")
        .args(["pr", "checkout", target])
        .status()
        .context("gh pr checkout の実行に失敗しました")?;

    if !status.success() {
        bail!("gh pr checkout が失敗しました (PR #{})", target);
    }
    Ok(())
}

pub fn fetch_diff(target: &str) -> Result<String> {
    let output = Command::new("gh")
        .args(["pr", "diff", target])
        .output()
        .context("gh pr diff の実行に失敗しました")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("gh pr diff が失敗しました: {}", stderr.trim());
    }

    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}
