mod analyzer;
mod fetcher;
mod renderer;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use dialoguer::{FuzzySelect, theme::ColorfulTheme};
use std::io::IsTerminal;

/// PRをスペクトル分析するように分解して見やすく表示する
#[derive(Parser, Debug)]
#[command(name = "prism", version, about, long_about = None, args_conflicts_with_subcommands = true)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,

    /// PR番号 / URL / ブランチ名（gh pr view に渡せる任意の指定）
    target: Option<String>,

    /// diffの本文も表示する
    #[arg(long)]
    with_diff: bool,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// PR一覧を表示し、対話的に選択して分析・ブランチ切り替えを行う
    List {
        /// 表示する状態 (open, closed, merged, all)
        #[arg(long, default_value = "open")]
        state: String,

        /// 最大表示件数
        #[arg(long, default_value_t = 20)]
        limit: u32,

        /// 作成者で絞り込む (例: @me, octocat)
        #[arg(long)]
        author: Option<String>,

        /// 対話選択をスキップして一覧のみ表示する
        #[arg(long)]
        no_pick: bool,

        /// 選択後にブランチ切り替え (gh pr checkout) を行う
        #[arg(long)]
        checkout: bool,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Some(Commands::List {
            state,
            limit,
            author,
            no_pick,
            checkout,
        }) => run_list(&state, limit, author.as_deref(), no_pick, checkout),
        None => {
            let Some(target) = cli.target.as_deref() else {
                bail!(
                    "PRを指定してください。\n例: prism 123 / prism <branch>\n一覧表示: prism list"
                );
            };
            run_analyze(target, cli.with_diff)?;
            Ok(())
        }
    }
}

fn run_list(
    state: &str,
    limit: u32,
    author: Option<&str>,
    no_pick: bool,
    checkout: bool,
) -> Result<()> {
    let prs = fetcher::fetch_pr_list(state, limit, author)?;

    if prs.is_empty() || no_pick || !std::io::stdout().is_terminal() {
        renderer::render_list(&prs, state);
        return Ok(());
    }

    let items: Vec<String> = prs
        .iter()
        .map(|pr| {
            let milestone = pr
                .milestone
                .as_ref()
                .map(|m| format!("  [{}]", m.title))
                .unwrap_or_default();
            format!(
                "#{:<5} {:<8} @{:<16} {}{}",
                pr.number, pr.state, pr.author.login, pr.title, milestone,
            )
        })
        .collect();

    let prompt = match author {
        Some(a) => format!("PRを選択 (state: {}, author: {})", state, a),
        None => format!("PRを選択 (state: {})", state),
    };

    let selection = FuzzySelect::with_theme(&ColorfulTheme::default())
        .with_prompt(prompt)
        .items(&items)
        .default(0)
        .interact_opt()
        .context("対話入力に失敗しました")?;

    let Some(idx) = selection else {
        println!("選択をキャンセルしました");
        return Ok(());
    };

    let target = prs[idx].number.to_string();
    run_analyze(&target, false)?;

    if checkout {
        fetcher::checkout_pr(&target)?;
    }

    Ok(())
}

fn run_analyze(target: &str, with_diff: bool) -> Result<()> {
    let pr = fetcher::fetch_pr(target)?;
    let analysis = analyzer::analyze(&pr);
    let risk = analyzer::assess_risk(&pr, &analysis);

    renderer::render(&pr, &analysis, risk);

    if with_diff {
        let diff = fetcher::fetch_diff(target)?;
        println!("── Diff ──────────────────────────────────────");
        println!("{}", diff);
    }

    Ok(())
}
