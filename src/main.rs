mod analyzer;
mod config;
mod fetcher;
mod inspect;
mod iterate;
mod llm;
mod perspective;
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

    /// 観点(perspective)名を指定してLLMで分析する
    #[arg(long, value_name = "NAME")]
    perspective: Option<String>,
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

        /// 選択後の分析にLLM観点分析を含める
        #[arg(long, value_name = "NAME")]
        perspective: Option<String>,

        /// 選択後の分析でdiff本文も表示する
        #[arg(long)]
        with_diff: bool,
    },

    /// 観点(perspective)を管理する
    #[command(alias = "perspective")]
    Perspectives {
        #[command(subcommand)]
        action: PerspectiveCmd,
    },

    /// 観点でレビュー → claude CLI で修正 → push → PR、を収束まで反復する
    Iterate {
        /// 観点名
        #[arg(long, value_name = "NAME")]
        perspective: String,

        /// 最大反復回数
        #[arg(long, default_value_t = 5)]
        max_iter: u32,

        /// push を行わない (ローカルコミットのみ)
        #[arg(long)]
        no_push: bool,

        /// PR 作成を行わない
        #[arg(long)]
        no_pr: bool,

        /// 修正フェーズをスキップし、レビュー結果のみを表示する
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Subcommand, Debug)]
enum PerspectiveCmd {
    /// 観点の一覧を表示する
    List,
    /// 観点の中身を表示する
    Show {
        /// 観点名
        name: String,
    },
    /// 観点を新規作成する (テンプレートを書き出し、エディタで開く)
    New {
        /// 観点名 (英数字とハイフン推奨)
        name: String,
        /// 作成後にエディタを起動しない
        #[arg(long)]
        no_edit: bool,
    },
    /// 既存の観点を $EDITOR で開く
    Edit {
        /// 観点名
        name: String,
    },
    /// 観点ファイルのパスを表示する
    Path {
        /// 観点名 (省略時は観点ディレクトリのパス)
        name: Option<String>,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    // stdout が tty でない場合は ANSI escape を抑止する (パイプ/リダイレクト対策)。
    // `NO_COLOR` 環境変数は colored crate 側がデフォルト尊重する。
    if !std::io::stdout().is_terminal() {
        colored::control::set_override(false);
    }

    match cli.command {
        Some(Commands::List {
            state,
            limit,
            author,
            no_pick,
            checkout,
            perspective,
            with_diff,
        }) => run_list(
            &state,
            limit,
            author.as_deref(),
            no_pick,
            checkout,
            perspective.as_deref(),
            with_diff,
        ),
        Some(Commands::Perspectives { action }) => run_perspective_cmd(action),
        Some(Commands::Iterate {
            perspective,
            max_iter,
            no_push,
            no_pr,
            dry_run,
        }) => iterate::run(iterate::IterateOptions {
            perspective_name: &perspective,
            max_iter,
            no_push,
            no_pr,
            dry_run,
        }),
        None => {
            let Some(target) = cli.target.as_deref() else {
                bail!(
                    "PRを指定してください。\n例: prism 123 / prism <branch>\n一覧表示: prism list"
                );
            };
            run_analyze(target, cli.with_diff, cli.perspective.as_deref())?;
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
    perspective_name: Option<&str>,
    with_diff: bool,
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
    run_analyze(&target, with_diff, perspective_name)?;

    if checkout {
        fetcher::checkout_pr(&target)?;
    }

    Ok(())
}

fn run_analyze(target: &str, with_diff: bool, perspective_name: Option<&str>) -> Result<()> {
    let pr = fetcher::fetch_pr(target)?;
    let analysis = analyzer::analyze(&pr);
    let risk = analyzer::assess_risk(&pr, &analysis);

    renderer::render(&pr, &analysis, risk);

    // diff が必要なら一度だけ取得して共有する
    let diff = if with_diff || perspective_name.is_some() {
        match fetcher::fetch_diff(target) {
            Ok(d) => Some(d),
            Err(e) => {
                eprintln!("warning: diff の取得に失敗しました: {}", e);
                None
            }
        }
    } else {
        None
    };

    if let Some(name) = perspective_name {
        let cfg = config::load()?;
        let p = perspective::load(name)?;
        eprintln!(
            "  LLM分析中... (model={}, endpoint={})",
            p.frontmatter.model.as_deref().unwrap_or(cfg.llm.model.as_str()),
            cfg.llm.endpoint,
        );
        let result = inspect::run(inspect::InspectionInput {
            pr: &pr,
            analysis: &analysis,
            perspective: &p,
            config: &cfg,
            diff: diff.as_deref(),
        })?;
        renderer::render_inspection(&p, &result);
    }

    if with_diff {
        if let Some(d) = diff.as_deref() {
            println!("── Diff ──────────────────────────────────────");
            println!("{}", d);
        }
    }

    Ok(())
}

fn run_perspective_cmd(action: PerspectiveCmd) -> Result<()> {
    match action {
        PerspectiveCmd::List => {
            let list = perspective::list()?;
            renderer::render_perspective_list(&list);
        }
        PerspectiveCmd::Show { name } => {
            let p = perspective::load(&name)?;
            renderer::render_perspective_show(&p);
        }
        PerspectiveCmd::New { name, no_edit } => {
            let path = perspective::create(&name)?;
            println!("作成しました: {}", path.display());
            if !no_edit {
                perspective::open_editor(&path)?;
            }
        }
        PerspectiveCmd::Edit { name } => {
            perspective::edit(&name)?;
        }
        PerspectiveCmd::Path { name } => match name {
            Some(n) => {
                let p = perspective::load(&n)?;
                println!("{}", p.path.display());
            }
            None => {
                let dir = config::perspectives_dir()?;
                println!("{}", dir.display());
            }
        },
    }
    Ok(())
}
