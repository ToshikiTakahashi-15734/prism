use crate::analyzer::{Analysis, Category, classify};
use crate::config::Config;
use crate::fetcher::{self, PullRequest};
use crate::llm::{ChatMessage, OllamaClient};
use crate::perspective::Perspective;
use anyhow::Result;
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct InspectionInput<'a> {
    pub pr: &'a PullRequest,
    pub analysis: &'a Analysis<'a>,
    pub perspective: &'a Perspective,
    pub config: &'a Config,
    /// 既に取得済みの diff があれば渡す。None の場合は `gh pr diff` を呼ぶ。
    pub diff: Option<&'a str>,
}

pub struct InspectionResult {
    pub model: String,
    pub answer: String,
    pub prompt_chars: usize,
    pub included_files: Vec<String>,
}

pub fn run(input: InspectionInput) -> Result<InspectionResult> {
    let prompt = build_user_prompt(&input)?;
    let prompt_chars = prompt.user.chars().count();

    let client = OllamaClient::new(&input.config.llm)?
        .with_model(input.perspective.frontmatter.model.as_deref());

    let messages = vec![
        ChatMessage::system(system_prompt(input.perspective)),
        ChatMessage::user(&prompt.user),
    ];

    let answer = client.chat(&messages)?;

    Ok(InspectionResult {
        model: client.model_name().to_string(),
        answer,
        prompt_chars,
        included_files: prompt.included_files,
    })
}

fn system_prompt(p: &Perspective) -> String {
    format!(
        "あなたはGitHub Pull Requestのコードレビュアーです。\n\
         以下の『観点』に厳密に従ってPRをレビューしてください。\n\
         憶測でファイルや関数の存在を断定せず、提示された情報の範囲で答えてください。\n\
         \n\
         # 出力ルール\n\
         - 日本語で簡潔に。重要度順の箇条書きで指摘する。\n\
         - 各指摘は1〜3行にまとめ、可能な限り「該当ファイル:該当範囲」を添える。\n\
         - diffやコード断片をそのまま貼り付けて返答しない。指摘内容を文章で記述する。\n\
         - 余計な前置きや結論サマリは書かず、本題のみ。\n\
         - 改善余地が無いと判断した場合は `指摘なし` の一行のみを出力して終了。\n\
         \n\
         === 観点: {} ===\n{}",
        p.effective_name(),
        p.body.trim(),
    )
}

struct PromptParts {
    user: String,
    included_files: Vec<String>,
}

fn build_user_prompt(input: &InspectionInput) -> Result<PromptParts> {
    let mut buf = String::new();
    let mut included_files = Vec::new();

    buf.push_str(&format!(
        "# サマリ\nPR #{} ({}): {} files changed (+{} / -{}).\n",
        input.pr.number,
        input.pr.title,
        input.pr.changed_files,
        input.pr.additions,
        input.pr.deletions,
    ));

    buf.push_str("\n# PR メタ情報\n");
    buf.push_str(&format!("- 番号: #{}\n", input.pr.number));
    buf.push_str(&format!("- タイトル: {}\n", input.pr.title));
    buf.push_str(&format!("- 作成者: @{}\n", input.pr.author.login));
    buf.push_str(&format!(
        "- ブランチ: {} <- {}\n",
        input.pr.base_ref, input.pr.head_ref
    ));
    buf.push_str(&format!("- 状態: {}\n", input.pr.state));
    if !input.pr.body.trim().is_empty() {
        buf.push_str("\n## PR本文\n");
        buf.push_str(&truncate(input.pr.body.trim(), 4_000));
        buf.push('\n');
    }

    buf.push_str("\n# 変更カテゴリ別内訳\n");
    for (cat, stat) in &input.analysis.by_category {
        buf.push_str(&format!(
            "- {}: files={}, +{} -{}\n",
            cat.label(),
            stat.files,
            stat.additions,
            stat.deletions
        ));
    }

    buf.push_str("\n# 変更ファイル一覧(churn順)\n");
    for cf in input.analysis.files.iter().take(30) {
        buf.push_str(&format!(
            "- [{}] {} (+{}, -{})\n",
            cf.category.label(),
            cf.file.path,
            cf.file.additions,
            cf.file.deletions
        ));
    }

    let diff_owned;
    let diff: &str = match input.diff {
        Some(d) => d,
        None => match fetcher::fetch_diff(&input.pr.number.to_string()) {
            Ok(d) => {
                diff_owned = d;
                diff_owned.as_str()
            }
            Err(e) => {
                eprintln!("warning: diff の取得に失敗しました: {}", e);
                ""
            }
        },
    };
    if !diff.is_empty() {
        let max = input.config.llm.max_diff_bytes;
        buf.push_str("\n# Diff\n```diff\n");
        if diff.len() > max {
            let cut = floor_char_boundary(&diff, max);
            buf.push_str(&diff[..cut]);
            buf.push_str("\n... (truncated)\n");
        } else {
            buf.push_str(&diff);
        }
        buf.push_str("\n```\n");
    }

    let repo_root = git_repo_root();

    if input.perspective.frontmatter.include_readme {
        if let Some(readme) = find_readme(repo_root.as_deref()) {
            if let Ok(content) = std::fs::read_to_string(&readme) {
                let snippet = truncate(&content, 4_000);
                buf.push_str("\n# README (抜粋)\n```markdown\n");
                buf.push_str(&snippet);
                buf.push_str("\n```\n");
            }
        }
    }

    if input.perspective.frontmatter.include_tree {
        if let Some(tree) = git_ls_files(repo_root.as_deref()) {
            let snippet = truncate(&tree, 4_000);
            buf.push_str("\n# リポジトリ構造 (git ls-files 抜粋)\n```\n");
            buf.push_str(&snippet);
            buf.push_str("\n```\n");
        }
    }

    if input.perspective.frontmatter.include_files {
        let target_cats = target_categories(&input.perspective.frontmatter.target_categories);
        let max_files = input.config.llm.max_files;
        let max_bytes = input.config.llm.max_file_bytes;

        let candidates: Vec<&str> = input
            .analysis
            .files
            .iter()
            .filter(|cf| target_cats.is_empty() || target_cats.contains(&cf.category))
            .map(|cf| cf.file.path.as_str())
            .take(max_files)
            .collect();

        if !candidates.is_empty() {
            buf.push_str("\n# 変更ファイル本体(抜粋)\n");
            for path in candidates {
                let content = fetch_file_content(path, repo_root.as_deref(), &input.pr.head_ref);
                let Some(content) = content else { continue };
                let snippet = truncate(&content, max_bytes);
                included_files.push(path.to_string());
                let lang = lang_hint(path);
                buf.push_str(&format!("\n## {}\n```{}\n", path, lang));
                buf.push_str(&snippet);
                buf.push_str("\n```\n");
            }
        }
    }

    buf.push_str(
        "\n# 指示\n\
         上記の情報を読み、冒頭の system プロンプトで指定された『観点』と『出力ルール』に\n\
         厳密に従ってレビューしてください。diff やコード断片をそのまま貼り付けて出力する\n\
         のではなく、指摘内容を日本語の箇条書きで簡潔にまとめてください。\n",
    );

    Ok(PromptParts {
        user: buf,
        included_files,
    })
}

fn target_categories(names: &[String]) -> Vec<Category> {
    names
        .iter()
        .filter_map(|n| match n.to_lowercase().as_str() {
            "logic" => Some(Category::Logic),
            "test" => Some(Category::Test),
            "docs" => Some(Category::Docs),
            "config" => Some(Category::Config),
            "style" => Some(Category::Style),
            "build" => Some(Category::Build),
            "asset" => Some(Category::Asset),
            "other" => Some(Category::Other),
            _ => None,
        })
        .collect()
}

fn git_repo_root() -> Option<PathBuf> {
    let out = Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(PathBuf::from(s))
    }
}

fn find_readme(root: Option<&Path>) -> Option<PathBuf> {
    let root = root?;
    for name in ["README.md", "README.mdx", "Readme.md", "readme.md", "README"] {
        let p = root.join(name);
        if p.exists() {
            return Some(p);
        }
    }
    None
}

fn git_ls_files(root: Option<&Path>) -> Option<String> {
    let root = root?;
    let out = Command::new("git")
        .args(["ls-files"])
        .current_dir(root)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn fetch_file_content(path: &str, root: Option<&Path>, head_ref: &str) -> Option<String> {
    let root = root?;
    // head_ref が現在のHEADと同じ場合に限りローカルファイルを使う。
    // それ以外は別PRを分析している可能性が高く、ローカル内容を渡すと
    // LLMに嘘の前提を与えるため、必ず head_ref のオブジェクトを引く。
    if current_head_matches(root, head_ref) {
        let local = root.join(path);
        if let Ok(s) = std::fs::read_to_string(&local) {
            return Some(s);
        }
    }
    git_show(root, head_ref, path)
}

fn current_head_matches(root: &Path, head_ref: &str) -> bool {
    let resolve = |spec: &str| -> Option<String> {
        let out = Command::new("git")
            .args(["rev-parse", "--verify", spec])
            .current_dir(root)
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
    };
    match (resolve("HEAD"), resolve(head_ref)) {
        (Some(a), Some(b)) => !a.is_empty() && a == b,
        _ => false,
    }
}

fn git_show(root: &Path, head_ref: &str, path: &str) -> Option<String> {
    let spec = format!("{}:{}", head_ref, path);
    let out = Command::new("git")
        .args(["show", &spec])
        .current_dir(root)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn truncate(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let end = floor_char_boundary(s, max_bytes);
    let mut out = String::with_capacity(end + 32);
    out.push_str(&s[..end]);
    out.push_str("\n... (truncated)");
    out
}

fn floor_char_boundary(s: &str, max_bytes: usize) -> usize {
    let mut end = max_bytes.min(s.len());
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    end
}

fn lang_hint(path: &str) -> &'static str {
    let cat = classify(path);
    match cat {
        Category::Logic => match Path::new(path)
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
        {
            "rs" => "rust",
            "ts" | "tsx" => "typescript",
            "js" | "jsx" => "javascript",
            "go" => "go",
            "py" => "python",
            "rb" => "ruby",
            "java" => "java",
            "kt" => "kotlin",
            "swift" => "swift",
            "c" | "h" => "c",
            "cc" | "cpp" | "hpp" => "cpp",
            "cs" => "csharp",
            "php" => "php",
            _ => "",
        },
        Category::Config => "yaml",
        Category::Style => "css",
        _ => "",
    }
}
