use super::character::{Character, Special};
use super::stat_allocator::allocate_stats_interactive;
use super::GameState;
use crate::config::{Config, GameConfig};
use crate::ui::UI;
use colored::*;

/// Create a new character through interactive character creation
pub fn create_new_character(config: &Config) -> GameState {
    UI::clear_screen();
    UI::print_header();

    println!("{}", "CHARACTER CREATION".bold().green());
    println!();

    let name;
    loop {
        let input = UI::prompt("Enter your character's name:");
        match crate::validation::validate_character_name(&input) {
            Ok(_) => {
                name = input;
                break;
            }
            Err(e) => UI::print_error(&format!("Invalid name: {}", e)),
        }
    }

    println!();
    println!("{}", "Prepare for SPECIAL allocation...".yellow());
    println!("Press any key to continue...");
    let _ = UI::prompt("");

    // Use the new interactive stat allocator
    let special = match allocate_stats_interactive() {
        Ok(stats) => stats,
        Err(e) => {
            UI::print_error(&format!("Error during stat allocation: {}", e));
            Special::new() // Fall back to default stats
        }
    };

    let character = build_character(name, special, &config.game);
    UI::clear_screen();
    UI::print_success("Character created!");
    UI::print_character_sheet(&character);
    UI::wait_for_enter();

    GameState::new(character)
}

/// Create a character with the starting level and caps set in the config
fn build_character(name: String, special: Special, game: &GameConfig) -> Character {
    let mut character = Character::new(name, special);
    character.caps = game.starting_caps;
    // Level is derived from XP, so grant the XP that the starting level stands for
    character.add_experience(game.starting_level.saturating_sub(1) * 1000);
    character.level_up();
    character
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_character_uses_starting_level_and_caps() {
        let mut game = Config::default().game;
        game.starting_level = 5;
        game.starting_caps = 5000;

        let character = build_character("Test".to_string(), Special::new(), &game);

        assert_eq!(character.level, 5);
        assert_eq!(character.caps, 5000);
        // 18 at level 1, +5 +Endurance (1) for each of the 4 levels gained
        assert_eq!(character.max_hp, 18 + 4 * 6);
        assert_eq!(character.current_hp, character.max_hp);
        assert!(!character.can_level_up());
    }

    #[test]
    fn test_build_character_default_config() {
        let game = Config::default().game;
        let character = build_character("Test".to_string(), Special::new(), &game);

        assert_eq!(character.level, 1);
        assert_eq!(character.experience, 0);
        assert_eq!(character.caps, 500);
        assert_eq!(character.max_hp, 18);
    }
}
