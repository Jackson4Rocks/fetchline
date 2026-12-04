// Copyright 2026 Samaksh Kamboj - SPDX-License-Identifier: Apache-2.0
//! fetchline: CLI front-end. Talks to fetchlined over the Unix socket,
//! spawning the daemon on demand.
//!
//! Exit codes: `0` success, `1` runtime failure, `2` usage error.

mod banner;
mod client;
mod commands;
mod render;
mod theme;

/// Global flags every command honours.
struct Flags {
    no_color: bool,
    ascii: bool,
    launch_gui: bool,
}

fn main() {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let mut flags = Flags { no_color: false, ascii: false, launch_gui: false };
    let mut args: Vec<String> = Vec::new();

    // Global flags may appear anywhere in the command line.
    for arg in &raw {
        match arg.as_str() {
            "--no-color" => flags.no_color = true,
            "--ascii" => flags.ascii = true,
            "--cli" => flags.launch_gui = false,
            "--gui" => flags.launch_gui = true,
            "-h" | "--help" => {
                theme::init(flags.no_color, flags.ascii);
                commands::usage(false);
                return;
            }
            "-V" | "--version" if args.is_empty() => {
                theme::init(flags.no_color, flags.ascii);
                println!("fetchline {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            other if other == "--cli" || other == "--gui" => {
                // These flags are handled globally, don't push to args
            }
            _ => args.push(arg.clone()),
        }
    }

    theme::init(flags.no_color, flags.ascii);

    // Determine mode:
    // - If --cli was explicitly passed: run CLI mode
    // - If --gui was explicitly passed: launch GUI
    // - If no args at all: default to launching GUI
    // - If CLI commands are present: run CLI
    let has_explicit_cli_flag = flags.launch_gui == false && raw.iter().any(|s| s == "--cli");
    let has_explicit_gui_flag = flags.launch_gui == true;
    let no_args = args.is_empty();

    if has_explicit_cli_flag {
        run_cli(&args)
    } else if has_explicit_gui_flag {
        launch_gui_app()
    } else if no_args {
        launch_gui_app()
    } else {
        run_cli(&args)
    }
}

/// Launch the start screen / GUI entry point.
///
/// Shows the Material 3 Expressive start banner and either:
/// - Attempts to launch the Tauri GUI application if the binary exists
/// - Falls back to showing the CLI start banner
fn launch_gui_app() {
    // Show the start banner
    println!("Fetchline - Material 3 Expressive download manager");
    banner::print();
    // Note: Full GUI launch requires the Tauri binary (fetchline-app)
    // which is built separately. The CLI mode can be accessed with:
    //   fetchline --cli
    std::process::exit(0);
}

/// Run the text-based CLI interface.
fn run_cli(args: &[String]) {
    let result: Result<(), String> = match args.first().map(|s| s.as_str()) {
        None => {
            banner::print()
        }
        Some("help") => {
            commands::usage(false);
            Ok(())
        }
        Some("add") => commands::cmd_add(&args[1..]),
        Some("list") => commands::cmd_list(&args[1..]),
        Some("info") => commands::cmd_info(&args[1..]),
        Some("pause") => commands::cmd_one(&args[1..], "pause", "pause"),
        Some("resume") => commands::cmd_one(&args[1..], "resume", "resume"),
        Some("cancel") => commands::cmd_one(&args[1..], "cancel", "cancel"),
        Some("retry") => commands::cmd_one(&args[1..], "retry", "retry"),
        Some("rm") => commands::cmd_rm(&args[1..]),
        Some("clear") => commands::cmd_clear(),
        Some("status") => commands::cmd_status(),
        Some("shutdown") => commands::cmd_shutdown(),
        Some(other) => {
            eprintln!("fetchline: unknown command {other}");
            commands::usage(true);
            Ok(())
        }
    };

    if let Err(e) = result {
        eprintln!("fetchline: {e}");
        std::process::exit(1);
    } else {
        std::process::exit(0);
    }
}

fn run(args: &[String]) -> Result<i32, String> {
    let result: Result<(), String> = match args.first().map(|s| s.as_str()) {
        None => banner::print(),
        Some("help") => {
            commands::usage(false);
            Ok(())
        }
        Some("add") => commands::cmd_add(&args[1..]),
        Some("list") => commands::cmd_list(&args[1..]),
        Some("info") => commands::cmd_info(&args[1..]),
        Some("pause") => commands::cmd_one(&args[1..], "pause", "pause"),
        Some("resume") => commands::cmd_one(&args[1..], "resume", "resume"),
        Some("cancel") => commands::cmd_one(&args[1..], "cancel", "cancel"),
        Some("retry") => commands::cmd_one(&args[1..], "retry", "retry"),
        Some("rm") => commands::cmd_rm(&args[1..]),
        Some("clear") => commands::cmd_clear(),
        Some("status") => commands::cmd_status(),
        Some("shutdown") => commands::cmd_shutdown(),
        Some(other) => {
            eprintln!("fetchline: unknown command {other}");
            commands::usage(true);
            return Ok(2);
        }
    };
    result?;
    Ok(0)
}
