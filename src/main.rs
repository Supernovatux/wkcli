mod answer;
mod api;
mod audio;
mod config;
mod demo;
mod gfx;
mod kana;
mod model;
mod progress;
mod session;
mod timefmt;
mod ui;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use config::Config;
use rand::prelude::*;
use std::io::{IsTerminal, Write};
use std::sync::Arc;

#[derive(Parser)]
#[command(version, about = "Unofficial WaniKani reviews in the terminal")]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
    /// Review for real, but do not submit any results to WaniKani
    #[arg(long, global = true)]
    dry_run: bool,
    /// Practice with a few built-in items; no account or network needed
    #[arg(long, global = true)]
    demo: bool,
    /// Review at most this many items
    #[arg(long, global = true)]
    limit: Option<usize>,
}

#[derive(Subcommand)]
enum Command {
    /// Do the reviews that are available now (default)
    Review,
    /// Show how many reviews and lessons are waiting
    Status,
    /// Store a WaniKani API token
    Login,
}

fn main() {
    if let Err(e) = run() {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    let mut cfg = Config::load()?;
    match cli.command {
        Some(Command::Login) => login(&mut cfg).map(|_| ()),
        Some(Command::Status) => status(&mut cfg),
        Some(Command::Review) | None => review(&cli, &mut cfg),
    }
}

/// Ask for a token, verify it and save it.
fn login(cfg: &mut Config) -> Result<api::Client> {
    if !std::io::stdin().is_terminal() {
        bail!("no API token configured; set WANIKANI_API_TOKEN or run `wkcli login`");
    }
    println!("Create a personal access token at https://www.wanikani.com/settings/personal_access_tokens");
    println!("Tick the “reviews:create” permission, otherwise results cannot be submitted.");
    print!("API token: ");
    std::io::stdout().flush()?;
    let mut token = String::new();
    std::io::stdin().read_line(&mut token)?;
    let token = token.trim().to_string();
    if token.is_empty() {
        bail!("no token entered");
    }
    let client = api::Client::new(token.clone());
    let user = client.user()?;
    cfg.api_token = Some(token);
    cfg.save()?;
    println!("Logged in as {} (level {}). Token saved to {}", user.username, user.level, config::config_path()?.display());
    Ok(client)
}

fn client(cfg: &mut Config) -> Result<api::Client> {
    match cfg.token() {
        Some(token) => Ok(api::Client::new(token)),
        None => login(cfg),
    }
}

/// The next batch of reviews after the ones available now: (count, when).
fn next_reviews(summary: &api::Summary) -> Option<(usize, i64)> {
    match summary.reviews.iter().skip(1).find(|s| !s.subject_ids.is_empty()) {
        Some(slot) => Some((slot.subject_ids.len(), timefmt::parse(&slot.available_at)?)),
        None => Some((0, timefmt::parse(summary.next_reviews_at.as_deref()?)?)),
    }
}

fn status(cfg: &mut Config) -> Result<()> {
    let client = client(cfg)?;
    let user = client.user()?;
    let summary = client.summary()?;
    let now_count = |slots: &[api::SummarySlot]| slots.first().map(|s| s.subject_ids.len()).unwrap_or(0);
    println!("{} · level {}", user.username, user.level);
    println!();
    println!("Reviews available now: {}", now_count(&summary.reviews));
    match next_reviews(&summary) {
        Some((0, at)) => println!("Next reviews: {}", timefmt::from_now(at)),
        Some((n, at)) => {
            let day: usize = summary.reviews.iter().skip(1).map(|s| s.subject_ids.len()).sum();
            println!("Next reviews: {n} {} · {day} within 24 hours", timefmt::from_now(at));
        }
        None => {}
    }
    println!("Lessons available now: {}", now_count(&summary.lessons));
    println!();

    if user.current_vacation_started_at.is_some() {
        println!("Vacation mode is on: nothing comes due until it is turned off.");
        return Ok(());
    }
    let level = match client.level_status(user.level) {
        Ok(level) => level,
        Err(e) => {
            eprintln!("Could not estimate the level-up: {e:#}");
            return Ok(());
        }
    };
    let est = &level.estimate;
    println!(
        "Level {} progress: {}/{} kanji passed ({} needed) · {}/{} radicals passed",
        user.level, est.kanji_passed, est.kanji_total, est.kanji_needed, est.radicals_passed, est.radicals_total
    );
    if let Some(since) = level.unlocked_at {
        println!("Time on this level: {} (since {})", timefmt::duration(timefmt::now() - since), timefmt::clock(since));
    }
    if user.level >= 60 {
        println!("Level 60 is the last level.");
    } else if let Some(at) = est.level_up_at {
        println!("Fastest level-up: {}", timefmt::from_now(at));
        println!("  if every lesson is done as soon as it unlocks and every review is answered correctly as soon as it is due");
        if user.level >= user.subscription.max_level_granted {
            println!("  Level {} needs a WaniKani subscription.", user.level + 1);
        }
    }
    Ok(())
}

fn review(cli: &Cli, cfg: &mut Config) -> Result<()> {
    if !std::io::stdout().is_terminal() {
        bail!("reviews need an interactive terminal");
    }
    let (mut items, api_client) = if cli.demo {
        (demo::items(), None)
    } else {
        let client = client(cfg)?;
        let items = client.load_reviews(|msg| {
            eprint!("\r\x1b[K{msg}");
            let _ = std::io::stderr().flush();
        })?;
        eprint!("\r\x1b[K");
        (items, Some(Arc::new(client)))
    };
    if items.is_empty() {
        let next = api_client.as_ref().and_then(|c| c.summary().ok()).and_then(|s| next_reviews(&s));
        match next {
            Some((n, at)) if n > 0 => println!("No reviews available right now. Next: {n} {}.", timefmt::from_now(at)),
            Some((_, at)) => println!("No reviews available right now. Next ones {}.", timefmt::from_now(at)),
            None => println!("No reviews available right now. `wkcli status` shows when the next ones arrive."),
        }
        return Ok(());
    }
    if let Some(limit) = cli.limit {
        items.shuffle(&mut rand::rng());
        items.truncate(limit.max(1));
    }

    let submitter = match api_client {
        Some(client) if !cli.dry_run => Some(api::spawn_submitter(client)),
        _ => None,
    };
    let report = ui::run(items, cfg, submitter.as_ref())?;

    let s = &report.session;
    let done = s.completed.len();
    let clean = s.completed.iter().filter(|&&i| !s.items[i].had_mistakes()).count();
    println!("Reviewed {done} of {} items, {clean} without mistakes.", s.total());

    let mut failures = report.failures;
    match submitter {
        Some(sub) => {
            if report.pending > 0 {
                println!("Submitting {} remaining review(s)…", report.pending);
            }
            drop(sub.tx);
            for res in sub.results.iter() {
                if let Some(err) = res.error {
                    failures.push(format!("{}: {err}", res.label));
                }
            }
            sub.handle.join().ok().context("submission thread crashed")?;
            if failures.is_empty() {
                if done > 0 {
                    println!("All results submitted to WaniKani.");
                }
            } else {
                eprintln!("{} review(s) could not be submitted and are still pending on WaniKani:", failures.len());
                for f in &failures {
                    eprintln!("  {f}");
                }
                std::process::exit(1);
            }
        }
        None => println!("Nothing was submitted to WaniKani."),
    }
    Ok(())
}
