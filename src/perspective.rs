use crate::config;
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Frontmatter {
    pub name: Option<String>,
    pub description: Option<String>,
    pub model: Option<String>,
    #[serde(default = "default_include_files")]
    pub include_files: bool,
    #[serde(default = "default_include_readme")]
    pub include_readme: bool,
    #[serde(default = "default_include_tree")]
    pub include_tree: bool,
    #[serde(default)]
    pub target_categories: Vec<String>,
}

fn default_include_files() -> bool {
    true
}
fn default_include_readme() -> bool {
    true
}
fn default_include_tree() -> bool {
    false
}

#[derive(Debug, Clone)]
pub struct Perspective {
    pub name: String,
    pub path: PathBuf,
    pub frontmatter: Frontmatter,
    pub body: String,
}

impl Perspective {
    pub fn description(&self) -> &str {
        self.frontmatter
            .description
            .as_deref()
            .unwrap_or("(説明なし)")
    }

    pub fn effective_name(&self) -> &str {
        self.frontmatter
            .name
            .as_deref()
            .unwrap_or(self.name.as_str())
    }
}

pub fn load(name: &str) -> Result<Perspective> {
    let path = perspective_path(name)?;
    if !path.exists() {
        bail!(
            "観点 '{}' が見つかりません: {}\n`prism perspectives new {}` で作成できます",
            name,
            path.display(),
            name,
        );
    }
    read_perspective(&path)
}

pub fn list() -> Result<Vec<Perspective>> {
    let dir = config::perspectives_dir()?;
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for entry in fs::read_dir(&dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().and_then(OsStr::to_str) != Some("md") {
            continue;
        }
        match read_perspective(&path) {
            Ok(p) => out.push(p),
            Err(e) => {
                eprintln!("warning: 観点 {} を読めませんでした: {}", path.display(), e);
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

pub fn create(name: &str) -> Result<PathBuf> {
    validate_name(name)?;
    config::ensure_dirs()?;
    let path = perspective_path(name)?;
    if path.exists() {
        bail!("観点 '{}' は既に存在します: {}", name, path.display());
    }
    let template = template_for(name);
    fs::write(&path, template)
        .with_context(|| format!("観点ファイルの作成に失敗しました: {}", path.display()))?;
    Ok(path)
}

pub fn edit(name: &str) -> Result<()> {
    let path = perspective_path(name)?;
    if !path.exists() {
        bail!(
            "観点 '{}' が見つかりません。`prism perspectives new {}` で作成してください",
            name,
            name
        );
    }
    open_editor(&path)
}

pub fn open_editor(path: &Path) -> Result<()> {
    let editor = std::env::var("VISUAL")
        .or_else(|_| std::env::var("EDITOR"))
        .unwrap_or_else(|_| "vi".to_string());
    let status = Command::new(&editor)
        .arg(path)
        .status()
        .with_context(|| format!("エディタの起動に失敗しました: {}", editor))?;
    if !status.success() {
        bail!("エディタが異常終了しました: {}", editor);
    }
    Ok(())
}

fn perspective_path(name: &str) -> Result<PathBuf> {
    validate_name(name)?;
    Ok(config::perspectives_dir()?.join(format!("{}.md", name)))
}

fn validate_name(name: &str) -> Result<()> {
    if name.is_empty() {
        bail!("観点名が空です");
    }
    if name.contains('/') || name.contains('\\') || name.contains("..") {
        bail!("観点名に使用できない文字が含まれています: {}", name);
    }
    Ok(())
}

fn read_perspective(path: &Path) -> Result<Perspective> {
    let raw = fs::read_to_string(path)
        .with_context(|| format!("観点ファイルの読み込みに失敗: {}", path.display()))?;
    let (frontmatter, body) = parse_frontmatter(&raw)
        .with_context(|| format!("frontmatter のパースに失敗: {}", path.display()))?;
    let name = path
        .file_stem()
        .and_then(OsStr::to_str)
        .unwrap_or("unknown")
        .to_string();
    Ok(Perspective {
        name,
        path: path.to_path_buf(),
        frontmatter,
        body,
    })
}

fn parse_frontmatter(raw: &str) -> Result<(Frontmatter, String)> {
    let trimmed = raw.trim_start_matches('\u{feff}');
    if let Some(rest) = trimmed.strip_prefix("---\n").or_else(|| trimmed.strip_prefix("---\r\n")) {
        if let Some(end) = rest.find("\n---") {
            let yaml_part = &rest[..end];
            let after = &rest[end + 4..];
            let body = after.trim_start_matches('\r').trim_start_matches('\n');
            let fm: Frontmatter = serde_yaml::from_str(yaml_part).unwrap_or_default();
            return Ok((fm, body.to_string()));
        }
    }
    Ok((Frontmatter::default(), trimmed.to_string()))
}

fn template_for(name: &str) -> String {
    format!(
        "---\n\
name: {name}\n\
description: {name} 観点でPRをレビューする\n\
include_files: true\n\
include_readme: true\n\
include_tree: false\n\
# model: gemma3:4b  # 観点ごとにモデルを上書きしたい場合\n\
# target_categories: [Logic, Config]  # 解析対象のカテゴリ\n\
---\n\
\n\
# {name} 観点\n\
\n\
あなたはコードレビュアーです。以下の観点で渡されたPRをレビューしてください。\n\
\n\
## 観点\n\
- (ここに具体的な観点を書く)\n\
- (例: 認証/認可の漏れ、エラーハンドリングの不足など)\n\
\n\
## 出力形式\n\
- 重要度順に箇条書きで指摘\n\
- 問題があれば「該当ファイル:行付近」を必ず明示\n\
- 問題が無ければ「指摘なし」と一行で返す\n",
        name = name,
    )
}
