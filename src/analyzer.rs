use crate::fetcher::{PrFile, PullRequest};
use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Category {
    Logic,
    Test,
    Docs,
    Config,
    Style,
    Build,
    Asset,
    Other,
}

impl Category {
    pub fn label(&self) -> &'static str {
        match self {
            Category::Logic => "ロジック",
            Category::Test => "テスト",
            Category::Docs => "ドキュメント",
            Category::Config => "設定",
            Category::Style => "スタイル",
            Category::Build => "ビルド/CI",
            Category::Asset => "アセット",
            Category::Other => "その他",
        }
    }

    pub fn icon(&self) -> &'static str {
        match self {
            Category::Logic => "●",
            Category::Test => "◆",
            Category::Docs => "■",
            Category::Config => "▲",
            Category::Style => "✦",
            Category::Build => "▼",
            Category::Asset => "○",
            Category::Other => "◇",
        }
    }
}

impl fmt::Display for Category {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.label())
    }
}

pub fn classify(path: &str) -> Category {
    let lower = path.to_lowercase();
    let p = Path::new(&lower);
    let file_name = p
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("");

    // Test系
    if lower.contains("/test/")
        || lower.contains("/tests/")
        || lower.contains("__tests__")
        || lower.contains("/spec/")
        || lower.ends_with("_test.go")
        || lower.ends_with(".test.ts")
        || lower.ends_with(".test.tsx")
        || lower.ends_with(".test.js")
        || lower.ends_with(".test.jsx")
        || lower.ends_with(".spec.ts")
        || lower.ends_with(".spec.tsx")
        || lower.ends_with(".spec.js")
        || lower.ends_with("_test.rs")
        || lower.ends_with("_spec.rb")
        || lower.starts_with("test_")
    {
        return Category::Test;
    }

    // ドキュメント
    if lower.ends_with(".md")
        || lower.ends_with(".mdx")
        || lower.ends_with(".rst")
        || lower.ends_with(".txt")
        || lower.starts_with("docs/")
        || lower.contains("/docs/")
        || file_name == "license"
        || file_name == "readme"
        || file_name == "changelog"
    {
        return Category::Docs;
    }

    // ビルド/CI
    if lower.starts_with(".github/")
        || lower.starts_with(".gitlab-ci")
        || lower.contains("/.github/")
        || file_name == "dockerfile"
        || lower.ends_with(".dockerfile")
        || file_name == "makefile"
        || file_name == "cargo.toml"
        || file_name == "cargo.lock"
        || file_name == "package.json"
        || file_name == "package-lock.json"
        || file_name == "yarn.lock"
        || file_name == "pnpm-lock.yaml"
        || file_name == "go.mod"
        || file_name == "go.sum"
        || file_name == "gemfile"
        || file_name == "gemfile.lock"
        || file_name == "pyproject.toml"
        || file_name == "poetry.lock"
        || file_name == "requirements.txt"
    {
        return Category::Build;
    }

    // 設定
    if lower.ends_with(".yaml")
        || lower.ends_with(".yml")
        || lower.ends_with(".toml")
        || lower.ends_with(".ini")
        || lower.ends_with(".env")
        || lower.ends_with(".env.example")
        || lower.ends_with(".json")
        || lower.ends_with(".xml")
        || file_name.starts_with(".eslintrc")
        || file_name.starts_with(".prettierrc")
        || file_name == "tsconfig.json"
        || file_name == ".editorconfig"
        || file_name == ".gitignore"
    {
        return Category::Config;
    }

    // スタイル
    if lower.ends_with(".css")
        || lower.ends_with(".scss")
        || lower.ends_with(".sass")
        || lower.ends_with(".less")
        || lower.ends_with(".styl")
    {
        return Category::Style;
    }

    // アセット
    if lower.ends_with(".png")
        || lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".gif")
        || lower.ends_with(".svg")
        || lower.ends_with(".ico")
        || lower.ends_with(".webp")
        || lower.ends_with(".woff")
        || lower.ends_with(".woff2")
        || lower.ends_with(".ttf")
    {
        return Category::Asset;
    }

    // ロジック
    if lower.ends_with(".rs")
        || lower.ends_with(".ts")
        || lower.ends_with(".tsx")
        || lower.ends_with(".js")
        || lower.ends_with(".jsx")
        || lower.ends_with(".go")
        || lower.ends_with(".py")
        || lower.ends_with(".rb")
        || lower.ends_with(".java")
        || lower.ends_with(".kt")
        || lower.ends_with(".swift")
        || lower.ends_with(".c")
        || lower.ends_with(".cc")
        || lower.ends_with(".cpp")
        || lower.ends_with(".h")
        || lower.ends_with(".hpp")
        || lower.ends_with(".php")
        || lower.ends_with(".cs")
        || lower.ends_with(".scala")
        || lower.ends_with(".ex")
        || lower.ends_with(".exs")
        || lower.ends_with(".vue")
        || lower.ends_with(".svelte")
    {
        return Category::Logic;
    }

    Category::Other
}

#[derive(Debug)]
pub struct ClassifiedFile<'a> {
    pub file: &'a PrFile,
    pub category: Category,
    pub churn: u64,
}

impl<'a> ClassifiedFile<'a> {
    pub fn is_hotspot(&self) -> bool {
        // ロジックかつ変更量が大きいもの、または非常に大きな変更
        match self.category {
            Category::Logic => self.churn >= 100,
            _ => self.churn >= 300,
        }
    }
}

#[derive(Debug, Default)]
pub struct CategoryStat {
    pub files: u64,
    pub additions: u64,
    pub deletions: u64,
}

impl CategoryStat {
    pub fn churn(&self) -> u64 {
        self.additions + self.deletions
    }
}

#[derive(Debug)]
pub struct Analysis<'a> {
    pub files: Vec<ClassifiedFile<'a>>,
    pub by_category: BTreeMap<Category, CategoryStat>,
    pub total_churn: u64,
}

pub fn analyze(pr: &PullRequest) -> Analysis<'_> {
    let mut files: Vec<ClassifiedFile> = pr
        .files
        .iter()
        .map(|f| {
            let category = classify(&f.path);
            let churn = f.additions + f.deletions;
            ClassifiedFile { file: f, category, churn }
        })
        .collect();

    files.sort_by(|a, b| b.churn.cmp(&a.churn));

    let mut by_category: BTreeMap<Category, CategoryStat> = BTreeMap::new();
    for cf in &files {
        let entry = by_category.entry(cf.category).or_default();
        entry.files += 1;
        entry.additions += cf.file.additions;
        entry.deletions += cf.file.deletions;
    }

    let total_churn = pr.additions + pr.deletions;

    Analysis { files, by_category, total_churn }
}

/// PRのリスクレベル評価
#[derive(Debug, Clone, Copy)]
pub enum RiskLevel {
    Low,
    Medium,
    High,
}

impl RiskLevel {
    pub fn label(&self) -> &'static str {
        match self {
            RiskLevel::Low => "Low",
            RiskLevel::Medium => "Medium",
            RiskLevel::High => "High",
        }
    }
}

pub fn assess_risk(pr: &PullRequest, analysis: &Analysis) -> RiskLevel {
    let churn = analysis.total_churn;
    let logic_churn = analysis
        .by_category
        .get(&Category::Logic)
        .map(|s| s.churn())
        .unwrap_or(0);
    let test_churn = analysis
        .by_category
        .get(&Category::Test)
        .map(|s| s.churn())
        .unwrap_or(0);

    let big_change = churn > 1000 || pr.changed_files > 30;
    let logic_heavy = logic_churn > 500;
    let lacks_tests = logic_churn > 100 && test_churn == 0;

    if big_change && lacks_tests {
        RiskLevel::High
    } else if logic_heavy || lacks_tests || big_change {
        RiskLevel::Medium
    } else {
        RiskLevel::Low
    }
}
