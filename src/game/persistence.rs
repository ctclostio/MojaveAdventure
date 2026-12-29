//! # Persistence Module
//!
//! Handles saving and loading game state to/from disk.
//!
//! This module provides functions for:
//! - Saving game state to JSON files
//! - Loading game state from JSON files
//! - Listing available save files
//! - Interactive save/load with user prompts

use super::GameState;
use crate::error::GameError;
use crate::ui::UI;
use anyhow::Result;
use colored::*;
use std::fs;
use std::io::{self, Write};
use std::path::Path;

/// Directory that holds the player's save files
const SAVES_DIR: &str = "saves";

/// Save a game state to a file
///
/// Validates the filename, creates the saves directory if needed,
/// and writes the game state as JSON.
///
/// # Security
/// - Validates filename to prevent path traversal attacks
/// - Ensures saves are contained within the saves/ directory
/// - Limits filename length to prevent abuse
pub fn save_to_file(game_state: &GameState, filename: &str) -> Result<()> {
    save_in_dir(Path::new(SAVES_DIR), game_state, filename)
}

fn save_in_dir(saves_dir: &Path, game_state: &GameState, filename: &str) -> Result<()> {
    crate::validation::validate_save_name(filename)?;

    // Ensure saves directory exists (always call - it's idempotent)
    fs::create_dir_all(saves_dir)?;

    let json = serde_json::to_string_pretty(game_state)?;
    let save_path = saves_dir.join(format!("{}.json", filename));

    // Security note: filename is already validated by validate_save_name() to contain
    // only alphanumeric chars, hyphens, and underscores (no path separators).
    // This guarantees save_path is always within saves/ directory.

    // Write to a temporary file and rename it over the save, so that a crash or a
    // full disk part-way through leaves the previous save intact.
    let temp_path = saves_dir.join(format!("{}.json.tmp", filename));
    let written =
        write_synced(&temp_path, json.as_bytes()).and_then(|_| fs::rename(&temp_path, &save_path));
    if let Err(e) = written {
        let _ = fs::remove_file(&temp_path);
        return Err(GameError::SaveFileError(e).into());
    }
    Ok(())
}

fn write_synced(path: &Path, contents: &[u8]) -> io::Result<()> {
    let mut file = fs::File::create(path)?;
    file.write_all(contents)?;
    file.sync_all()
}

/// Load a game state from a file
///
/// Validates the filename and loads the game state from JSON.
///
/// # Security
/// - Validates filename to prevent path traversal attacks
/// - Ensures loads are contained within the saves/ directory
pub fn load_from_file(filename: &str) -> Result<GameState> {
    load_from_dir(Path::new(SAVES_DIR), filename)
}

fn load_from_dir(saves_dir: &Path, filename: &str) -> Result<GameState> {
    crate::validation::validate_save_name(filename)?;

    let save_path = saves_dir.join(format!("{}.json", filename));

    // Final safety check: ensure the canonical path is within saves/
    let canonical_save = save_path.canonicalize().map_err(GameError::from)?;
    let canonical_saves = saves_dir.canonicalize().map_err(GameError::from)?;

    if !canonical_save.starts_with(&canonical_saves) {
        return Err(
            GameError::PathTraversalError("Path escapes saves directory".to_string()).into(),
        );
    }

    let json = fs::read_to_string(canonical_save)?;
    let mut game_state: GameState = serde_json::from_str(&json)?;

    // Migrate legacy story context to new conversation system if needed
    game_state.migrate_story_to_conversation();

    Ok(game_state)
}

/// List all available save files
///
/// Returns a vector of save file names (without .json extension).
pub fn list_save_files() -> Vec<String> {
    list_saves_in_dir(Path::new(SAVES_DIR))
}

fn list_saves_in_dir(saves_dir: &Path) -> Vec<String> {
    let mut saves = Vec::new();
    if let Ok(entries) = fs::read_dir(saves_dir) {
        for entry in entries.flatten() {
            if let Some(filename) = entry.file_name().to_str() {
                if let Some(name) = filename.strip_suffix(".json") {
                    saves.push(name.to_string());
                }
            }
        }
    }
    saves
}

/// Interactive load game with save file selection
///
/// Shows available saves and prompts the user to select one.
/// Returns Some(GameState) if successful, None if cancelled or failed.
pub fn load_game() -> Option<GameState> {
    let saves = list_save_files();

    if saves.is_empty() {
        UI::print_error("No saved games found.");
        return None;
    }

    println!("{}", "SAVED GAMES:".bold());
    for (i, save) in saves.iter().enumerate() {
        println!("  {}. {}", i + 1, save);
    }
    println!();

    let choice = UI::prompt("Enter save number (or 'cancel'):");

    if choice == "cancel" {
        return None;
    }

    if let Ok(index) = choice.parse::<usize>() {
        if index > 0 && index <= saves.len() {
            match load_from_file(&saves[index - 1]) {
                Ok(game_state) => {
                    UI::print_success("Game loaded!");
                    return Some(game_state);
                }
                Err(e) => UI::print_error(&format!("Failed to load game: {}", e)),
            }
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::character::{Character, Special};
    use std::fs;
    use tempfile::tempdir;

    fn create_test_game_state() -> GameState {
        let special = Special {
            strength: 6,
            perception: 7,
            endurance: 5,
            charisma: 4,
            intelligence: 8,
            agility: 6,
            luck: 5,
        };
        let character = Character::new("TestHero".to_string(), special);
        GameState::new(character)
    }

    #[test]
    fn test_save_and_load_roundtrip() {
        let dir = tempdir().unwrap();
        let saves_dir = dir.path().join("saves");

        let game_state = create_test_game_state();

        // Save the game
        save_in_dir(&saves_dir, &game_state, "test_roundtrip").unwrap();

        // Load it back
        let loaded_state = load_from_dir(&saves_dir, "test_roundtrip").unwrap();

        // Verify key fields match
        assert_eq!(loaded_state.character.name, game_state.character.name);
        assert_eq!(
            loaded_state.character.special.strength,
            game_state.character.special.strength
        );
        assert_eq!(loaded_state.day, game_state.day);
    }

    #[test]
    fn test_save_creates_directory() {
        let dir = tempdir().unwrap();
        let saves_dir = dir.path().join("saves");

        let game_state = create_test_game_state();

        // Saves directory should not exist yet
        assert!(!saves_dir.exists());

        // Save should create it
        save_in_dir(&saves_dir, &game_state, "test_creates_dir").unwrap();

        assert!(saves_dir.exists());
        assert!(saves_dir.join("test_creates_dir.json").exists());
    }

    #[test]
    fn test_save_replaces_existing_save() {
        let dir = tempdir().unwrap();
        let saves_dir = dir.path().join("saves");

        let mut game_state = create_test_game_state();
        save_in_dir(&saves_dir, &game_state, "slot").unwrap();
        game_state.day = 7;
        save_in_dir(&saves_dir, &game_state, "slot").unwrap();

        assert_eq!(load_from_dir(&saves_dir, "slot").unwrap().day, 7);
        // No temporary file is left behind
        assert_eq!(fs::read_dir(&saves_dir).unwrap().count(), 1);
    }

    #[test]
    fn test_failed_save_keeps_previous_save() {
        let dir = tempdir().unwrap();
        let saves_dir = dir.path().join("saves");

        let mut game_state = create_test_game_state();
        save_in_dir(&saves_dir, &game_state, "slot").unwrap();

        // Make the write fail: a directory is in the way of the new contents
        fs::create_dir(saves_dir.join("slot.json.tmp")).unwrap();
        game_state.day = 7;
        assert!(save_in_dir(&saves_dir, &game_state, "slot").is_err());

        assert_eq!(load_from_dir(&saves_dir, "slot").unwrap().day, 1);
    }

    #[test]
    fn test_save_rejects_path_traversal() {
        let game_state = create_test_game_state();

        // Try various path traversal attacks
        assert!(save_to_file(&game_state, "../escape").is_err());
        assert!(save_to_file(&game_state, "..\\escape").is_err());
        assert!(save_to_file(&game_state, "../../etc/passwd").is_err());
        assert!(save_to_file(&game_state, "/etc/passwd").is_err());
    }

    #[test]
    fn test_load_rejects_path_traversal() {
        // Try various path traversal attacks
        assert!(load_from_file("../escape").is_err());
        assert!(load_from_file("..\\escape").is_err());
        assert!(load_from_file("../../etc/passwd").is_err());
    }

    #[test]
    fn test_load_nonexistent_file() {
        let dir = tempdir().unwrap();
        let saves_dir = dir.path().join("saves");

        // Missing, not a path traversal attempt - with and without the directory
        let error = load_from_dir(&saves_dir, "nonexistent_file_12345").unwrap_err();
        assert!(error.to_string().starts_with("Save file error"));

        fs::create_dir(&saves_dir).unwrap();
        let error = load_from_dir(&saves_dir, "nonexistent_file_12345").unwrap_err();
        assert!(error.to_string().starts_with("Save file error"));
    }

    #[test]
    fn test_list_save_files_empty() {
        let dir = tempdir().unwrap();
        let saves_dir = dir.path().join("saves");

        // No saves directory
        let saves = list_saves_in_dir(&saves_dir);
        assert_eq!(saves.len(), 0);
    }

    #[test]
    fn test_list_save_files_multiple() {
        let dir = tempdir().unwrap();
        let saves_dir = dir.path().join("saves");

        let game_state = create_test_game_state();

        // Create multiple saves
        save_in_dir(&saves_dir, &game_state, "test_save1").unwrap();
        save_in_dir(&saves_dir, &game_state, "test_save2").unwrap();
        save_in_dir(&saves_dir, &game_state, "test_save3").unwrap();

        let saves = list_saves_in_dir(&saves_dir);
        assert_eq!(saves.len(), 3);
        assert!(saves.contains(&"test_save1".to_string()));
        assert!(saves.contains(&"test_save2".to_string()));
        assert!(saves.contains(&"test_save3".to_string()));
    }

    #[test]
    fn test_list_save_files_strips_one_extension() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("backup.json.json"), "{}").unwrap();

        // "backup" would name a different file
        assert_eq!(list_saves_in_dir(dir.path()), vec!["backup.json"]);
    }

    #[test]
    fn test_save_file_is_valid_json() {
        let dir = tempdir().unwrap();
        let saves_dir = dir.path().join("saves");

        let game_state = create_test_game_state();
        save_in_dir(&saves_dir, &game_state, "test_json_check").unwrap();

        // Read the file and verify it's valid JSON
        let json_content = fs::read_to_string(saves_dir.join("test_json_check.json")).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&json_content).unwrap();

        // Verify some expected fields exist in JSON
        assert!(parsed.get("character").is_some());
        assert!(parsed.get("day").is_some());
        assert!(parsed.get("location").is_some());
    }

    #[test]
    fn test_save_preserves_game_progress() {
        let dir = tempdir().unwrap();
        let saves_dir = dir.path().join("saves");

        let mut game_state = create_test_game_state();

        // Modify game state
        game_state.character.add_experience(500);
        game_state.day = 42;
        game_state.location = "The Wasteland".to_string();

        // Save and reload
        save_in_dir(&saves_dir, &game_state, "test_progress").unwrap();
        let loaded = load_from_dir(&saves_dir, "test_progress").unwrap();

        // Verify progress was preserved
        assert_eq!(loaded.character.experience, 500);
        assert_eq!(loaded.day, 42);
        assert_eq!(loaded.location, "The Wasteland");
    }

    #[test]
    fn test_save_filename_validation() {
        let dir = tempdir().unwrap();
        let saves_dir = dir.path().join("saves");

        let game_state = create_test_game_state();

        // Invalid filenames should be rejected
        assert!(save_in_dir(&saves_dir, &game_state, "").is_err());
        assert!(save_in_dir(&saves_dir, &game_state, "   ").is_err());
        assert!(save_in_dir(&saves_dir, &game_state, "has/slash").is_err());
        assert!(save_in_dir(&saves_dir, &game_state, "has\\backslash").is_err());

        // Valid filename should work
        assert!(save_in_dir(&saves_dir, &game_state, "valid_name_test").is_ok());
        assert!(save_in_dir(&saves_dir, &game_state, "name-with-dash").is_ok());
        assert!(save_in_dir(&saves_dir, &game_state, "name_with_123").is_ok());
    }
}
