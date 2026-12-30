use clap::Parser;
use dialoguer::FuzzySelect;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::{env, io};

#[derive(Parser)]
#[command(author, version, about = "Directory bookmarking and navigation CLI")]
struct Cli {
    #[arg(short, long)]
    save: bool,
    #[arg(short, long)]
    auto_remove: bool,
    #[arg(short, long)]
    list: bool,
    #[arg(short, long)]
    remove: bool,

    query: Option<String>,
}

fn main() -> io::Result<()> {
    let cli = Cli::parse();
    let mut paths = load_paths()?;

    if cli.save {
        save_current_path(&mut paths)?;
    } else if cli.auto_remove {
        auto_remove_missing_paths(&mut paths)?;
    } else if cli.list {
        list_paths(&paths);
    } else if cli.remove {
        remove_path_interactively(&mut paths)?;
    } else {
        jump_to_path_interactively(&mut paths, cli.query)?;
    }
    Ok(())
}

fn get_data_path() -> PathBuf {
    dirs::home_dir()
        .expect("Failed to get home directory")
        .join(".highjump_paths.json")
}

#[derive(Debug, Deserialize, Serialize)]
struct Bookmark {
    path: String,
    count: u64,
}

fn parse_paths(data: &str) -> serde_json::Result<Vec<Bookmark>> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum SavedPaths {
        Current(Vec<Bookmark>),
        Legacy(Vec<String>),
    }

    let mut paths = match serde_json::from_str(data)? {
        SavedPaths::Current(paths) => paths,
        SavedPaths::Legacy(paths) => paths
            .into_iter()
            .map(|path| Bookmark { path, count: 0 })
            .collect(),
    };
    paths.sort_by_key(|item| std::cmp::Reverse(item.count));
    Ok(paths)
}

fn load_paths() -> io::Result<Vec<Bookmark>> {
    match std::fs::read_to_string(get_data_path()) {
        Ok(data) => Ok(parse_paths(&data)?),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(err) => Err(err),
    }
}

fn save_paths(paths: &[Bookmark]) -> io::Result<()> {
    let path = get_data_path();
    let file = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
    serde_json::to_writer_pretty(&file, paths)?;
    file.persist(path)?;
    Ok(())
}

fn save_current_path(paths: &mut Vec<Bookmark>) -> io::Result<()> {
    let current_dir = env::current_dir()
        .expect("Failed to get current directory")
        .to_string_lossy()
        .to_string();

    if !paths.iter().any(|item| item.path == current_dir) {
        paths.push(Bookmark {
            path: current_dir.clone(),
            count: 0,
        });
        save_paths(paths)?;
        eprintln!("Saved: {current_dir}");
    } else {
        eprintln!("Already saved: {current_dir}");
    }
    Ok(())
}

fn auto_remove_missing_paths(paths: &mut Vec<Bookmark>) -> io::Result<()> {
    paths.retain(|item| {
        let path = &item.path;
        let exists = Path::new(path).exists();

        if !exists {
            println!("Removing non-existent path: {path}");
        }

        exists
    });

    save_paths(paths)
}

fn list_paths(paths: &[Bookmark]) {
    if paths.is_empty() {
        eprintln!("No saved paths found.");
        return;
    }

    for (index, item) in paths.iter().enumerate() {
        println!("[{}] {}", index + 1, item.path);
    }
}

fn build_display_items(paths: &[Bookmark]) -> Vec<String> {
    let mut display_items: Vec<String> = paths
        .iter()
        .enumerate()
        .map(|(index, item)| format!("{}: {}", index + 1, item.path))
        .collect();

    display_items.push("0: Exit".to_string());
    display_items
}

fn select_path_index(
    paths: &[Bookmark],
    prompt: &str,
    initial_text: Option<&str>,
) -> Option<usize> {
    let display_items = build_display_items(paths);

    let theme = dialoguer::theme::ColorfulTheme::default();
    let mut fuzzy = FuzzySelect::with_theme(&theme)
        .with_prompt(prompt)
        .default(0)
        .items(&display_items);

    if let Some(text) = initial_text {
        fuzzy = fuzzy.with_initial_text(text);
    }

    let selection = fuzzy.interact_opt().unwrap();

    match selection {
        Some(index) if index < paths.len() => Some(index),
        Some(_) => {
            eprintln!("Exiting.");
            None
        }
        None => None,
    }
}

fn remove_path_interactively(paths: &mut Vec<Bookmark>) -> io::Result<()> {
    if paths.is_empty() {
        eprintln!("No saved paths found.");
        return Ok(());
    }

    if let Some(index) = select_path_index(paths, "Select a path to remove:", None) {
        println!("Removing path: {}", index + 1);
        paths.remove(index);
        save_paths(paths)?;
        eprintln!("Path removed successfully.");
    }
    Ok(())
}

fn jump_to_path_interactively(paths: &mut [Bookmark], query: Option<String>) -> io::Result<()> {
    if paths.is_empty() {
        eprintln!("No saved paths found. Add a path first using the 'hj --save' command.");
        return Ok(());
    }

    let prompt = "Select a path to jump to:";
    let selection = if let Some(q) = &query {
        let lower_query = q.to_lowercase();
        let mut matches = paths
            .iter()
            .enumerate()
            .filter(|(_, item)| item.path.to_lowercase().contains(&lower_query));

        match (matches.next(), matches.next()) {
            (None, _) => {
                eprintln!("No paths matching '{q}' found");
                None
            }
            (Some((index, _)), None) => Some(index),
            _ => select_path_index(paths, prompt, Some(q)),
        }
    } else {
        select_path_index(paths, prompt, None)
    };

    if let Some(index) = selection {
        if Path::new(&paths[index].path).is_dir() {
            paths[index].count = paths[index].count.saturating_add(1);
            if let Err(err) = save_paths(paths) {
                eprintln!("Could not save jump count: {err}");
            }
        }
        println!("{}", paths[index].path);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_paths_start_at_zero_and_keep_their_order() {
        let paths = parse_paths(r#"["second dir","first"]"#).unwrap();
        assert_eq!(paths[0].path, "second dir");
        assert!(paths.iter().all(|item| item.count == 0));
        let data = serde_json::to_string(&paths).unwrap();
        assert_eq!(parse_paths(&data).unwrap()[1].path, "first");
    }

    #[test]
    fn most_used_comes_first_and_ties_are_stable() {
        let paths = parse_paths(
            r#"[{"path":"z","count":1},{"path":"a","count":1},{"path":"b","count":2}]"#,
        )
        .unwrap();
        assert_eq!(
            build_display_items(&paths),
            ["1: b", "2: z", "3: a", "0: Exit"]
        );
        assert_eq!(paths[0].count, 2);
    }

    #[test]
    fn invalid_counts_do_not_turn_into_empty_lists() {
        assert!(parse_paths(r#"[{"path":"x","count":-1}]"#).is_err());
    }
}
