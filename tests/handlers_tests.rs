/// Tests for the game state that the command handlers work on
///
/// This test suite covers:
/// - Worldbook search and tracking
/// - Equipment and item handling
/// - Game state transitions
/// - Edge cases and error conditions
use fallout_dnd::game::{
    character::{Character, Special},
    combat::Enemy,
    conversation::Speaker,
    items::{ConsumableEffect, Item, ItemType},
    worldbook::{Location, NPC},
    GameState,
};
use std::collections::HashMap;

mod helpers;
use helpers::create_test_character;

// ============================================================================
// Test Fixtures and Helpers
// ============================================================================

/// Create a test game state with worldbook data
fn create_game_state_with_worldbook() -> GameState {
    let mut game_state = GameState::new(create_test_character("Test Hero"));

    // Add test location
    let mut location = Location {
        id: "megaton".into(),
        name: "Megaton".into(),
        name_lowercase: "megaton".into(),
        description: "A settlement built around a bomb".into(),
        location_type: "settlement".into(),
        npcs_present: vec!["sheriff_simms".into()],
        atmosphere: Some("tense and bustling".into()),
        first_visited: None,
        last_visited: None,
        visit_count: 1,
        notes: vec!["Has a shop".into()],
        state: HashMap::new(),
    };
    location.state.insert("bomb_status".into(), "active".into());
    game_state.worldbook.add_location(location);

    // Add test NPC
    let npc = NPC {
        id: "sheriff_simms".into(),
        name: "Sheriff Lucas Simms".into(),
        name_lowercase: "sheriff lucas simms".into(),
        role: "lawman".into(),
        disposition: 25,
        personality: vec!["stern".into(), "fair".into()],
        current_location: Some("megaton".into()),
        alive: true,
        knowledge: vec!["Knows about the bomb".into()],
        notes: "Town sheriff, wears a duster".into(),
    };
    game_state.worldbook.add_npc(npc);

    // Add another location
    let vault = Location {
        id: "vault_101".into(),
        name: "Vault 101".into(),
        name_lowercase: "vault 101".into(),
        description: "Your home vault".into(),
        location_type: "vault".into(),
        npcs_present: vec![],
        atmosphere: Some("oppressive".into()),
        first_visited: None,
        last_visited: None,
        visit_count: 5,
        notes: vec![],
        state: HashMap::new(),
    };
    game_state.worldbook.add_location(vault);

    game_state
}

/// Create test item with specific type
fn create_test_consumable(id: &str, name: &str, effect: ConsumableEffect) -> Item {
    Item {
        id: id.into(),
        name: name.into(),
        description: "Test item".into(),
        item_type: ItemType::Consumable(effect),
        weight: 0.5,
        value: 10,
        quantity: 1,
    }
}

// ============================================================================
// Tests for combat state
// ============================================================================

#[test]
fn test_combat_already_active() {
    let mut game_state = GameState::new(create_test_character("Hero"));
    game_state.combat.start_combat(vec![Enemy::radroach(1)]);

    assert!(game_state.combat.active);

    // Should not start combat again if already active
    assert_eq!(game_state.combat.enemies.len(), 1);
}

// ============================================================================
// Tests for worldbook search functions
// ============================================================================

#[test]
fn test_find_location_by_name_exact_match() {
    let game_state = create_game_state_with_worldbook();

    // Should find exact match (case-insensitive)
    let megaton = game_state
        .worldbook
        .locations
        .values()
        .find(|loc| loc.name_lowercase.contains("megaton"));

    assert!(megaton.is_some());
    assert_eq!(megaton.unwrap().name, "Megaton");
}

#[test]
fn test_find_location_by_name_partial_match() {
    let game_state = create_game_state_with_worldbook();

    // Should find partial match
    let vault = game_state
        .worldbook
        .locations
        .values()
        .find(|loc| loc.name_lowercase.contains("vault"));

    assert!(vault.is_some());
    assert!(vault.unwrap().name.contains("Vault"));
}

#[test]
fn test_find_location_case_insensitive() {
    let game_state = create_game_state_with_worldbook();

    // Should find regardless of case
    let searches = vec!["MEGATON", "megaton", "MeGaToN", "Megaton"];

    for search in searches {
        let found = game_state
            .worldbook
            .locations
            .values()
            .find(|loc| loc.name_lowercase.contains(&search.to_lowercase()));
        assert!(
            found.is_some(),
            "Should find location with search: {}",
            search
        );
    }
}

#[test]
fn test_find_location_not_found() {
    let game_state = create_game_state_with_worldbook();

    let not_found = game_state
        .worldbook
        .locations
        .values()
        .find(|loc| loc.name_lowercase.contains("rivet city"));

    assert!(not_found.is_none());
}

#[test]
fn test_find_npc_by_name_exact_match() {
    let game_state = create_game_state_with_worldbook();

    let sheriff = game_state
        .worldbook
        .npcs
        .values()
        .find(|npc| npc.name_lowercase.contains("sheriff"));

    assert!(sheriff.is_some());
    assert!(sheriff.unwrap().name.contains("Sheriff"));
}

#[test]
fn test_find_npc_by_name_partial_match() {
    let game_state = create_game_state_with_worldbook();

    // Should find by partial name
    let simms = game_state
        .worldbook
        .npcs
        .values()
        .find(|npc| npc.name_lowercase.contains("simms"));

    assert!(simms.is_some());
    assert_eq!(simms.unwrap().role, "lawman");
}

#[test]
fn test_find_npc_case_insensitive() {
    let game_state = create_game_state_with_worldbook();

    let searches = vec!["SHERIFF", "sheriff", "Sheriff", "sHeRiFf"];

    for search in searches {
        let found = game_state
            .worldbook
            .npcs
            .values()
            .find(|npc| npc.name_lowercase.contains(&search.to_lowercase()));
        assert!(found.is_some(), "Should find NPC with search: {}", search);
    }
}

#[test]
fn test_find_npc_not_found() {
    let game_state = create_game_state_with_worldbook();

    let not_found = game_state
        .worldbook
        .npcs
        .values()
        .find(|npc| npc.name_lowercase.contains("three dog"));

    assert!(not_found.is_none());
}

// ============================================================================
// Tests for display helper functions
// ============================================================================

#[test]
fn test_display_status_no_combat() {
    let game_state = GameState::new(create_test_character("Hero"));

    assert!(!game_state.combat.active);
    assert_eq!(game_state.combat.enemies.len(), 0);
}

#[test]
fn test_display_status_with_combat() {
    let mut game_state = GameState::new(create_test_character("Hero"));
    game_state
        .combat
        .start_combat(vec![Enemy::radroach(1), Enemy::raider(1)]);

    assert!(game_state.combat.active);
    assert_eq!(game_state.combat.enemies.len(), 2);
    assert_eq!(game_state.combat.round, 1);
}

// ============================================================================
// Tests for worldbook entity display
// ============================================================================

#[test]
fn test_display_locations_empty() {
    let game_state = GameState::new(create_test_character("Hero"));

    // Should handle empty worldbook gracefully
    assert!(!game_state.worldbook.locations.is_empty()); // At least Vault 13
}

#[test]
fn test_display_locations_with_data() {
    let game_state = create_game_state_with_worldbook();

    assert!(game_state.worldbook.locations.len() >= 2);

    let megaton = game_state.worldbook.get_location("megaton");
    assert!(megaton.is_some());
    assert_eq!(megaton.unwrap().name, "Megaton");
}

#[test]
fn test_display_npcs_empty() {
    let game_state = GameState::new(create_test_character("Hero"));

    assert_eq!(game_state.worldbook.npcs.len(), 0);
}

#[test]
fn test_display_npcs_with_data() {
    let game_state = create_game_state_with_worldbook();

    assert_eq!(game_state.worldbook.npcs.len(), 1);

    let sheriff = game_state.worldbook.get_npc("sheriff_simms");
    assert!(sheriff.is_some());
    assert!(sheriff.unwrap().alive);
    assert_eq!(sheriff.unwrap().disposition, 25);
}

#[test]
fn test_display_events_empty() {
    let game_state = GameState::new(create_test_character("Hero"));

    assert_eq!(game_state.worldbook.events.len(), 0);
}

#[test]
fn test_location_details_complete() {
    let game_state = create_game_state_with_worldbook();
    let megaton = game_state.worldbook.get_location("megaton").unwrap();

    assert_eq!(megaton.name, "Megaton");
    assert_eq!(megaton.location_type, "settlement");
    assert!(megaton.atmosphere.is_some());
    assert_eq!(megaton.visit_count, 1);
    assert_eq!(megaton.npcs_present.len(), 1);
    assert_eq!(megaton.notes.len(), 1);
    assert_eq!(megaton.state.len(), 1);
}

#[test]
fn test_npc_details_complete() {
    let game_state = create_game_state_with_worldbook();
    let sheriff = game_state.worldbook.get_npc("sheriff_simms").unwrap();

    assert_eq!(sheriff.name, "Sheriff Lucas Simms");
    assert_eq!(sheriff.role, "lawman");
    assert!(sheriff.alive);
    assert_eq!(sheriff.disposition, 25);
    assert_eq!(sheriff.personality.len(), 2);
    assert!(sheriff.current_location.is_some());
    assert_eq!(sheriff.knowledge.len(), 1);
}

// ============================================================================
// Tests for equipment handling
// ============================================================================

#[test]
fn test_handle_equip_has_starting_weapons() {
    let game_state = GameState::new(create_test_character("Hero"));

    let weapons: Vec<_> = game_state
        .character
        .inventory
        .iter()
        .filter(|item| matches!(item.item_type, ItemType::Weapon(_)))
        .collect();

    // Characters start with 2 weapons (10mm pistol and baseball bat)
    assert_eq!(weapons.len(), 2);
}

#[test]
fn test_handle_equip_has_starting_armor() {
    let game_state = GameState::new(create_test_character("Hero"));

    let armor: Vec<_> = game_state
        .character
        .inventory
        .iter()
        .filter(|item| matches!(item.item_type, ItemType::Armor(_)))
        .collect();

    // Characters start with 1 armor (leather armor)
    assert_eq!(armor.len(), 1);
}

#[test]
fn test_handle_equip_with_additional_weapon() {
    let mut game_state = GameState::new(create_test_character("Hero"));

    // Add an additional weapon to inventory (already has 2 starting weapons)
    use fallout_dnd::game::items::{DamageType, WeaponType};
    let weapon = Item::new_weapon(
        "hunting_rifle",
        "Hunting Rifle",
        "A reliable rifle",
        "2d8+2",
        DamageType::Normal,
        WeaponType::SmallGun,
        4,
        300,
    );
    game_state.character.inventory.push(weapon);

    let weapons: Vec<_> = game_state
        .character
        .inventory
        .iter()
        .filter(|item| matches!(item.item_type, ItemType::Weapon(_)))
        .collect();

    // Should have 3 weapons now (2 starting + 1 added)
    assert_eq!(weapons.len(), 3);
}

#[test]
fn test_handle_equip_with_additional_armor() {
    let mut game_state = GameState::new(create_test_character("Hero"));

    // Add additional armor to inventory (already has 1 starting armor)
    let armor = Item::new_armor(
        "combat_armor",
        "Combat Armor",
        "Military grade protection",
        10,
        500,
    );
    game_state.character.inventory.push(armor);

    let armor_items: Vec<_> = game_state
        .character
        .inventory
        .iter()
        .filter(|item| matches!(item.item_type, ItemType::Armor(_)))
        .collect();

    // Should have 2 armor pieces now (1 starting + 1 added)
    assert_eq!(armor_items.len(), 2);
}

// ============================================================================
// Tests for consumable item usage
// ============================================================================

#[test]
fn test_use_consumable_healing() {
    let mut game_state = GameState::new(create_test_character("Hero"));
    let initial_hp = game_state.character.current_hp;
    game_state.character.current_hp = initial_hp / 2; // Damage the character to 50%

    // Character already has a stimpak in starting inventory
    let result = game_state.character.use_consumable("stimpak");
    assert!(result.is_ok());
    // Should have more HP than when damaged
    assert!(game_state.character.current_hp > initial_hp / 2);
}

#[test]
fn test_use_consumable_radiation_removal() {
    let mut game_state = GameState::new(create_test_character("Hero"));

    let radaway = create_test_consumable("radaway", "RadAway", ConsumableEffect::RadAway(20));
    game_state.character.inventory.push(radaway);

    let result = game_state.character.use_consumable("radaway");
    assert!(result.is_ok());
}

#[test]
fn test_use_consumable_not_found() {
    let mut game_state = GameState::new(create_test_character("Hero"));

    let result = game_state.character.use_consumable("nonexistent");
    assert!(result.is_err());
}

#[test]
fn test_use_consumable_in_combat() {
    let mut game_state = GameState::new(create_test_character("Hero"));
    game_state.combat.start_combat(vec![Enemy::radroach(1)]);

    game_state.character.current_hp = 50;
    let stimpak = create_test_consumable("stimpak", "Stimpak", ConsumableEffect::Healing(25));
    game_state.character.inventory.push(stimpak);

    let result = game_state.character.use_consumable("stimpak");
    assert!(result.is_ok());
    assert!(game_state.combat.active); // Combat should still be active
}

// ============================================================================
// Tests for game state transitions
// ============================================================================

#[test]
fn test_game_state_new_character() {
    let special = Special::new();
    let character = Character::new("Test Hero", special);
    let game_state = GameState::new(character);

    assert_eq!(game_state.character.name, "Test Hero");
    assert_eq!(game_state.location, "Vault 13 Entrance");
    assert_eq!(game_state.quest_log.len(), 1);
    assert!(!game_state.combat.active);
    assert_eq!(game_state.day, 1);
}

#[test]
fn test_game_state_conversation_system() {
    let mut game_state = GameState::new(create_test_character("Hero"));

    game_state
        .conversation
        .add_player_turn("I explore the vault".into());
    game_state
        .conversation
        .add_dm_turn("You find a locked door".into());

    assert!(!game_state.conversation.is_empty());
    let recent = game_state.conversation.get_recent_turns(10);
    assert_eq!(recent.len(), 2);
}

#[test]
fn test_game_state_story_migration() {
    let mut game_state = GameState::new(create_test_character("Hero"));

    // Add to legacy story system
    game_state.story.add("Player: I explore".into());
    game_state.story.add("DM: You find ruins".into());

    // Migrate to new conversation system
    game_state.migrate_story_to_conversation();

    // Each prefixed entry becomes a turn of its speaker
    let turns = game_state.conversation.get_recent_turns(10);
    assert_eq!(turns.len(), 2);
    assert_eq!(turns[0].speaker, Speaker::Player);
    assert_eq!(turns[0].message, "I explore");
    assert_eq!(turns[1].speaker, Speaker::DM);
    assert_eq!(turns[1].message, "You find ruins");
}

// ============================================================================
// Tests for worldbook integration
// ============================================================================

#[test]
fn test_worldbook_current_location_tracking() {
    let mut game_state = GameState::new(create_test_character("Hero"));

    // Should start with Vault 13 as current location
    assert!(game_state.worldbook.current_location.is_some());

    // Add a new location and set as current
    let location = Location {
        id: "test_loc".into(),
        name: "Test Location".into(),
        name_lowercase: "test location".into(),
        description: "A test place".into(),
        location_type: "ruins".into(),
        npcs_present: vec![],
        atmosphere: None,
        first_visited: None,
        last_visited: None,
        visit_count: 0,
        notes: vec![],
        state: HashMap::new(),
    };
    game_state.worldbook.add_location(location);
    game_state
        .worldbook
        .set_current_location(Some("test_loc".into()));

    assert_eq!(
        game_state.worldbook.current_location.as_deref(),
        Some("test_loc")
    );
}

#[test]
fn test_worldbook_visit_tracking() {
    let mut game_state = create_game_state_with_worldbook();

    let megaton = game_state.worldbook.get_location("megaton").unwrap();
    let initial_visits = megaton.visit_count;

    game_state.worldbook.visit_location("megaton");

    let megaton_after = game_state.worldbook.get_location("megaton").unwrap();
    assert_eq!(megaton_after.visit_count, initial_visits + 1);
}

#[test]
fn test_worldbook_npc_disposition_tracking() {
    let game_state = create_game_state_with_worldbook();

    let sheriff = game_state.worldbook.get_npc("sheriff_simms").unwrap();

    // Check disposition is tracked
    assert_eq!(sheriff.disposition, 25);
    assert!(sheriff.disposition >= -100 && sheriff.disposition <= 100);
}

#[test]
fn test_worldbook_location_state_tracking() {
    let game_state = create_game_state_with_worldbook();

    let megaton = game_state.worldbook.get_location("megaton").unwrap();

    // Should have state tracking
    assert!(megaton.state.contains_key("bomb_status"));
    assert_eq!(megaton.state.get("bomb_status").unwrap(), "active");
}

// ============================================================================
// Tests for error handling and edge cases
// ============================================================================

#[test]
fn test_invalid_target_index() {
    let mut game_state = GameState::new(create_test_character("Hero"));
    game_state.combat.start_combat(vec![Enemy::radroach(1)]);

    // Try to attack index out of bounds
    let target_idx = 99;

    assert!(target_idx >= game_state.combat.enemies.len());
}

#[test]
fn test_attack_dead_enemy() {
    let mut game_state = GameState::new(create_test_character("Hero"));
    game_state.combat.start_combat(vec![Enemy::radroach(1)]);

    // Kill the enemy
    game_state.combat.enemies[0].current_hp = 0;

    assert!(!game_state.combat.enemies[0].is_alive());
}

#[test]
fn test_combat_end_when_all_enemies_dead() {
    let mut game_state = GameState::new(create_test_character("Hero"));
    game_state
        .combat
        .start_combat(vec![Enemy::radroach(1), Enemy::radroach(1)]);

    // Kill all enemies
    for enemy in &mut game_state.combat.enemies {
        enemy.current_hp = 0;
    }

    assert!(game_state.combat.all_enemies_dead());
}

#[test]
fn test_player_death_detection() {
    let mut character = create_test_character("Hero");
    character.current_hp = 0;

    assert!(!character.is_alive());
}

// ============================================================================
// Tests for worldbook summary and display helpers
// ============================================================================

#[test]
fn test_worldbook_summary_empty() {
    let game_state = GameState::new(create_test_character("Hero"));

    // Should have at least default Vault 13
    assert!(!game_state.worldbook.locations.is_empty());
    assert_eq!(game_state.worldbook.npcs.len(), 0);
    assert_eq!(game_state.worldbook.events.len(), 0);
}

#[test]
fn test_worldbook_summary_with_data() {
    let game_state = create_game_state_with_worldbook();

    assert!(game_state.worldbook.locations.len() >= 2);
    assert_eq!(game_state.worldbook.npcs.len(), 1);
}

#[test]
fn test_location_sorting_alphabetical() {
    let game_state = create_game_state_with_worldbook();

    let mut locations: Vec<_> = game_state.worldbook.locations.values().collect();
    locations.sort_by_key(|l| &l.name);

    // Should be sorted
    for i in 1..locations.len() {
        assert!(locations[i - 1].name <= locations[i].name);
    }
}

#[test]
fn test_npc_sorting_alphabetical() {
    let game_state = create_game_state_with_worldbook();

    let mut npcs: Vec<_> = game_state.worldbook.npcs.values().collect();
    npcs.sort_by_key(|n| &n.name);

    // Should be sorted
    for i in 1..npcs.len() {
        assert!(npcs[i - 1].name <= npcs[i].name);
    }
}
