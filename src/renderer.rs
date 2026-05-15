use crate::analyzer::{Analysis, Category, RiskLevel};
use crate::fetcher::{PrSummary, PullRequest};
use crate::inspect::InspectionResult;
use crate::perspective::Perspective;
use colored::*;

const BAR_WIDTH: usize = 30;

pub fn render(pr: &PullRequest, analysis: &Analysis, risk: RiskLevel) {
    print_header(pr, risk);
    print_summary(pr, analysis);
    print_category_breakdown(analysis);
    print_hotspots(analysis);
    print_body_excerpt(pr);
    print_footer(pr);
}

fn print_header(pr: &PullRequest, risk: RiskLevel) {
    let bar = "═".repeat(70);
    println!();
    println!("{}", bar.bright_cyan());
    println!(
        "  {}  {}",
        "PRISM".bright_magenta().bold(),
        format!("#{}  {}", pr.number, pr.title).bright_white().bold()
    );
    println!("{}", bar.bright_cyan());

    let state_colored = match pr.state.as_str() {
        "OPEN" => pr.state.green().bold(),
        "MERGED" => pr.state.magenta().bold(),
        "CLOSED" => pr.state.red().bold(),
        _ => pr.state.normal(),
    };

    let risk_colored = match risk {
        RiskLevel::Low => risk.label().green().bold(),
        RiskLevel::Medium => risk.label().yellow().bold(),
        RiskLevel::High => risk.label().red().bold(),
    };

    println!(
        "  {} {}    {} {}    {} {}    {} {}",
        "状態:".dimmed(),
        state_colored,
        "作成者:".dimmed(),
        pr.author.login.cyan(),
        "ブランチ:".dimmed(),
        format!("{} ← {}", pr.base_ref, pr.head_ref).cyan(),
        "リスク:".dimmed(),
        risk_colored,
    );

    if let Some(ms) = &pr.milestone {
        let due = ms
            .due_on
            .as_deref()
            .map(|d| format!(" (due {})", d.split('T').next().unwrap_or(d)))
            .unwrap_or_default();
        println!(
            "  {} {}{}",
            "マイルストーン:".dimmed(),
            ms.title.bright_yellow(),
            due.dimmed(),
        );
    }
    println!();
}

fn print_summary(pr: &PullRequest, analysis: &Analysis) {
    println!("  {}", "── サマリー ────────────────────────────────".bright_blue());
    println!(
        "  変更ファイル数: {}    追加: {}    削除: {}    総変更量: {}",
        pr.changed_files.to_string().bright_white().bold(),
        format!("+{}", pr.additions).green().bold(),
        format!("-{}", pr.deletions).red().bold(),
        analysis.total_churn.to_string().bright_white().bold(),
    );
    println!();
}

fn print_category_breakdown(analysis: &Analysis) {
    println!("  {}", "── カテゴリ別内訳 ──────────────────────────".bright_blue());

    if analysis.by_category.is_empty() {
        println!("  {}", "変更がありません".dimmed());
        println!();
        return;
    }

    let total: u64 = analysis.total_churn.max(1);

    let mut entries: Vec<_> = analysis.by_category.iter().collect();
    entries.sort_by(|a, b| b.1.churn().cmp(&a.1.churn()));

    for (category, stat) in entries {
        let pct = (stat.churn() as f64 / total as f64) * 100.0;
        let bar_len = ((pct / 100.0) * BAR_WIDTH as f64).round() as usize;
        let bar = "█".repeat(bar_len.max(1)) + &"░".repeat(BAR_WIDTH - bar_len.max(1));
        let bar_colored = color_for(*category, &bar);

        println!(
            "  {} {:<14} {} {:>5.1}%   files:{:>3}  +{:<5} -{:<5}",
            color_for(*category, category.icon()),
            category.label(),
            bar_colored,
            pct,
            stat.files,
            stat.additions,
            stat.deletions,
        );
    }
    println!();
}

fn print_hotspots(analysis: &Analysis) {
    let hotspots: Vec<_> = analysis.files.iter().filter(|f| f.is_hotspot()).collect();

    println!("  {}", "── 重点レビュー対象 ────────────────────────".bright_blue());

    if hotspots.is_empty() {
        println!("  {}", "目立つホットスポットはありません ✓".green());
        println!();
    } else {
        println!(
            "  {} 件のファイルに大きな変更があります",
            hotspots.len().to_string().yellow().bold()
        );
        println!();
        for cf in hotspots.iter().take(10) {
            let icon = color_for(cf.category, cf.category.icon());
            println!(
                "  {} [{:<10}]  {}  {}{}",
                icon,
                cf.category.label(),
                cf.file.path.bright_white(),
                format!("+{}", cf.file.additions).green(),
                format!(" -{}", cf.file.deletions).red(),
            );
        }
        if hotspots.len() > 10 {
            println!(
                "  {}",
                format!("  …他 {} 件", hotspots.len() - 10).dimmed()
            );
        }
        println!();
    }

    // 通常ファイル一覧
    println!("  {}", "── 変更ファイル一覧（churn順 上位15件） ────".bright_blue());
    for cf in analysis.files.iter().take(15) {
        let icon = color_for(cf.category, cf.category.icon());
        println!(
            "  {} {:<14} {}  {}{}",
            icon,
            cf.category.label(),
            cf.file.path,
            format!("+{}", cf.file.additions).green(),
            format!(" -{}", cf.file.deletions).red(),
        );
    }
    if analysis.files.len() > 15 {
        println!(
            "  {}",
            format!("  …他 {} 件", analysis.files.len() - 15).dimmed()
        );
    }
    println!();
}

fn print_body_excerpt(pr: &PullRequest) {
    if pr.body.trim().is_empty() {
        return;
    }
    println!("  {}", "── 説明（先頭8行） ─────────────────────────".bright_blue());
    for line in pr.body.lines().take(8) {
        println!("  {} {}", "│".dimmed(), line);
    }
    if pr.body.lines().count() > 8 {
        println!("  {}", "│ …".dimmed());
    }
    println!();
}

fn print_footer(pr: &PullRequest) {
    println!("  {} {}", "→".dimmed(), pr.url.bright_blue().underline());
    println!();
}

pub fn render_list(prs: &[PrSummary], state: &str) {
    let bar = "═".repeat(70);
    println!();
    println!("{}", bar.bright_cyan());
    println!(
        "  {}  {}  {}",
        "PRISM".bright_magenta().bold(),
        "PR一覧".bright_white().bold(),
        format!("(state: {}, {} 件)", state, prs.len()).dimmed(),
    );
    println!("{}", bar.bright_cyan());
    println!();

    if prs.is_empty() {
        println!("  {}", "該当するPRがありません".dimmed());
        println!();
        return;
    }

    let num_width = prs
        .iter()
        .map(|p| p.number.to_string().len())
        .max()
        .unwrap_or(1);
    let author_width = prs
        .iter()
        .map(|p| p.author.login.chars().count())
        .max()
        .unwrap_or(1);

    for pr in prs {
        let state_colored = match pr.state.as_str() {
            "OPEN" => pr.state.green().bold(),
            "MERGED" => pr.state.magenta().bold(),
            "CLOSED" => pr.state.red().bold(),
            _ => pr.state.normal(),
        };
        let milestone = pr
            .milestone
            .as_ref()
            .map(|m| format!("  [{}]", m.title))
            .unwrap_or_default();
        println!(
            "  {}  {:<aw$}  {:<7}  {}{}",
            format!("#{:>w$}", pr.number, w = num_width).bright_yellow(),
            format!("@{}", pr.author.login).cyan(),
            state_colored,
            pr.title.bright_white(),
            milestone.bright_yellow(),
            aw = author_width + 1,
        );
    }
    println!();
}

pub fn render_inspection(perspective: &Perspective, result: &InspectionResult) {
    println!(
        "  {}",
        "── LLM 観点分析 ────────────────────────────".bright_blue()
    );
    println!(
        "  {} {}    {} {}    {} {}",
        "観点:".dimmed(),
        perspective.effective_name().bright_magenta().bold(),
        "モデル:".dimmed(),
        result.model.bright_cyan(),
        "prompt:".dimmed(),
        format!("{}文字", result.prompt_chars).dimmed(),
    );
    if !result.included_files.is_empty() {
        println!(
            "  {} {}",
            "添付:".dimmed(),
            format!(
                "{} ファイル ({})",
                result.included_files.len(),
                result.included_files.join(", ")
            )
            .dimmed(),
        );
    }
    println!();

    for line in result.answer.trim().lines() {
        println!("  {} {}", "│".bright_blue(), line);
    }
    println!();
}

pub fn render_perspective_list(perspectives: &[Perspective]) {
    let bar = "═".repeat(70);
    println!();
    println!("{}", bar.bright_cyan());
    println!(
        "  {}  {}  {}",
        "PRISM".bright_magenta().bold(),
        "観点一覧".bright_white().bold(),
        format!("({} 件)", perspectives.len()).dimmed(),
    );
    println!("{}", bar.bright_cyan());
    println!();

    if perspectives.is_empty() {
        println!(
            "  {}",
            "観点がまだありません。`prism perspectives new <名前>` で作成してください".dimmed()
        );
        println!();
        return;
    }

    let name_width = perspectives
        .iter()
        .map(|p| p.effective_name().chars().count())
        .max()
        .unwrap_or(8);

    for p in perspectives {
        println!(
            "  {:<nw$}  {}",
            p.effective_name().bright_yellow(),
            p.description().dimmed(),
            nw = name_width,
        );
    }
    println!();
}

pub fn render_perspective_show(perspective: &Perspective) {
    let bar = "═".repeat(70);
    println!();
    println!("{}", bar.bright_cyan());
    println!(
        "  {}  {}  {}",
        "PRISM".bright_magenta().bold(),
        format!("観点: {}", perspective.effective_name())
            .bright_white()
            .bold(),
        format!("({})", perspective.path.display()).dimmed(),
    );
    println!("{}", bar.bright_cyan());
    println!();
    println!("  {} {}", "説明:".dimmed(), perspective.description());
    if let Some(model) = &perspective.frontmatter.model {
        println!("  {} {}", "モデル:".dimmed(), model.bright_cyan());
    }
    println!(
        "  {} include_files={} include_readme={} include_tree={}",
        "オプション:".dimmed(),
        perspective.frontmatter.include_files,
        perspective.frontmatter.include_readme,
        perspective.frontmatter.include_tree,
    );
    if !perspective.frontmatter.target_categories.is_empty() {
        println!(
            "  {} {}",
            "対象カテゴリ:".dimmed(),
            perspective.frontmatter.target_categories.join(", ")
        );
    }
    println!();
    println!(
        "  {}",
        "── プロンプト本文 ─────────────────────────".bright_blue()
    );
    for line in perspective.body.trim().lines() {
        println!("  {} {}", "│".bright_blue(), line);
    }
    println!();
}

fn color_for(category: Category, s: &str) -> ColoredString {
    match category {
        Category::Logic => s.bright_yellow(),
        Category::Test => s.bright_green(),
        Category::Docs => s.bright_blue(),
        Category::Config => s.bright_magenta(),
        Category::Style => s.bright_cyan(),
        Category::Build => s.yellow(),
        Category::Asset => s.magenta(),
        Category::Other => s.dimmed(),
    }
}
