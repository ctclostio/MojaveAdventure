use crate::ai::extractor::ExtractionAI;
use crate::ai::AIDungeonMaster;
use crate::config::Config;
use crate::game::rolls::{
    parse_natural_roll_request, perform_roll, truncate_response_at_skill_check,
};
use crate::game::GameState;
use crate::tui::{self, App, Event, EventHandler};
use crossterm::event::{KeyCode, KeyEvent, MouseEvent, MouseEventKind};
use std::io;

/// Run the game loop with the TUI interface
pub async fn run_game_with_tui(
    game_state: GameState,
    ai_dm: &AIDungeonMaster,
    _extractor: &ExtractionAI,
    config: Config,
) -> io::Result<()> {
    // Initialize terminal
    let mut terminal = tui::init_terminal()?;

    // Create app state
    let mut app = App::new(game_state);

    // Create event handler with 50ms tick rate for smooth animations (20 FPS)
    let event_handler = EventHandler::new(50);

    // Main loop
    let result = run_app(
        &mut terminal,
        &mut app,
        &event_handler,
        ai_dm,
        _extractor,
        &config,
    )
    .await;

    // Restore terminal
    tui::restore_terminal(terminal)?;

    result
}

async fn run_app<B: ratatui::backend::Backend>(
    terminal: &mut ratatui::Terminal<B>,
    app: &mut App,
    event_handler: &EventHandler,
    ai_dm: &AIDungeonMaster,
    extractor: &ExtractionAI,
    config: &Config,
) -> io::Result<()> {
    loop {
        // Update view mode based on combat status
        app.update_view_mode_for_combat();

        // Render UI
        terminal.draw(|f| tui::ui::render(f, app))?;

        // Handle events
        match event_handler.next()? {
            Event::Key(key) => {
                if let Err(e) = handle_key_event(app, key, ai_dm).await {
                    app.add_error_message(format!("Error: {}", e));
                }

                if app.should_quit {
                    // Render one final time to show exit message
                    terminal.draw(|f| tui::ui::render(f, app))?;
                    // Small delay to let user see the exit message
                    std::thread::sleep(std::time::Duration::from_millis(800));
                    break;
                }
            }
            Event::Mouse(mouse) => {
                handle_mouse_event(app, mouse);
            }
            Event::Resize => {
                // Terminal was resized, will automatically re-render
            }
            Event::Tick => {
                // Update animations on each tick
                app.animation_manager.update();

                // Update flicker state for retro CRT effect
                app.update_flicker();

                // Update loading spinner if waiting for AI
                if app.waiting_for_ai {
                    app.loading_spinner.next_frame();
                }

                // Check and perform autosave if needed
                app.check_and_perform_autosave(config.game.autosave_interval);

                // Process any pending worldbook updates from background extraction
                app.process_worldbook_updates();

                // Process streaming tokens if available
                if app.is_streaming {
                    if let Some(dm_response) = poll_ai_stream(app) {
                        // Check if DM requested a skill check
                        if let Err(e) = handle_skill_check_if_needed(app, &dm_response, ai_dm).await
                        {
                            app.add_error_message(format!("Skill check error: {}", e));
                        }

                        // Extract worldbook entities in background (non-blocking)
                        // Clone necessary data for the background task
                        let extractor_clone = extractor.clone();
                        let response_clone = dm_response.clone();
                        let worldbook_update_tx = app.worldbook_update_sender.clone();

                        tokio::spawn(async move {
                            // Run extraction with short timeout - don't block gameplay
                            match tokio::time::timeout(
                                std::time::Duration::from_secs(10),
                                extract_entities_background(&extractor_clone, &response_clone),
                            )
                            .await
                            {
                                Ok(Ok(Some((entities, summary)))) => {
                                    // Send update to main thread via channel
                                    let _ = worldbook_update_tx.send((entities, summary)).await;
                                }
                                Ok(Ok(None)) => {
                                    // No entities found - normal
                                    tracing::debug!("No entities extracted from narrative");
                                }
                                Ok(Err(e)) => {
                                    // Extraction failed - log but don't disrupt gameplay
                                    tracing::debug!("Worldbook extraction skipped: {}", e);
                                }
                                Err(_) => {
                                    tracing::debug!("Worldbook extraction timed out");
                                }
                            }
                        });
                    }
                }
            }
        }
    }

    Ok(())
}

/// Move the tokens that have arrived into the current reply.
/// Returns the reply once it is complete and has something to show.
fn poll_ai_stream(app: &mut App) -> Option<String> {
    while let Some(result) = app.try_recv_token() {
        match result {
            Ok(token) => {
                // Add player input to both conversation systems
                if let Some(input) = app.pending_player_turn.take() {
                    app.game_state.story.add(format!("Player: {}", input)); // Legacy support
                    app.game_state.conversation.add_player_turn(input);
                }
                app.append_streaming_token(token);
            }
            Err(e) => {
                app.cancel_streaming();
                app.add_error_message(format!("AI Error: {}", e));
                app.add_system_message(
                    "The AI is unavailable. Try a different action or check your connection."
                        .to_string(),
                );
                app.waiting_for_ai = false;
                return None;
            }
        }
    }

    // Check if stream has finished
    let dm_response = app.check_stream_finished();
    if !app.is_streaming && app.waiting_for_ai {
        // Accept input again even if nothing of the reply was left to show
        app.waiting_for_ai = false;
        if dm_response.is_none() {
            app.add_system_message(
                "The DM gave no usable reply. Try again or rephrase your action.".to_string(),
            );
        }
    }
    dm_response
}

async fn handle_key_event(
    app: &mut App,
    key: KeyEvent,
    ai_dm: &AIDungeonMaster,
) -> anyhow::Result<()> {
    // Ctrl+C quits from every view, and also while waiting for the AI: in raw
    // mode it is an ordinary key press, so nothing else would stop the game
    if key.code == KeyCode::Char('c')
        && key
            .modifiers
            .contains(crossterm::event::KeyModifiers::CONTROL)
    {
        app.should_quit = true;
        return Ok(());
    }

    // Don't process input while waiting for AI
    if app.waiting_for_ai {
        return Ok(());
    }

    // Special handling for Worldbook view mode
    if app.view_mode == crate::tui::app::ViewMode::Worldbook {
        return handle_worldbook_keys(app, key);
    }

    // Special handling for Equipment view mode
    if app.view_mode == crate::tui::app::ViewMode::Equipment {
        return handle_equipment_keys(app, key);
    }

    // The game over screen offers only restart and quit
    if app.view_mode == crate::tui::app::ViewMode::GameOver {
        handle_game_over_keys(app, key);
        return Ok(());
    }

    match key.code {
        // Navigation in view modes
        KeyCode::Esc => {
            if app.view_mode != crate::tui::app::ViewMode::Normal {
                app.set_view_mode(crate::tui::app::ViewMode::Normal);
            }
        }

        // Scroll message log
        KeyCode::PageUp => {
            app.scroll_up();
        }
        KeyCode::PageDown => {
            app.scroll_down();
        }

        // Enter key - submit input
        KeyCode::Enter => {
            if !app.input.is_empty() {
                let input = app.take_input();
                handle_player_input(app, &input, ai_dm).await?;
            }
        }

        // Backspace
        KeyCode::Backspace => {
            app.delete_char();
        }

        // Cursor movement
        KeyCode::Left => {
            app.move_cursor_left();
        }
        KeyCode::Right => {
            app.move_cursor_right();
        }
        KeyCode::Home => {
            app.move_cursor_start();
        }
        KeyCode::End => {
            app.move_cursor_end();
        }

        // Character input
        KeyCode::Char(c) => {
            app.enter_char(c);
        }

        // Command history navigation
        KeyCode::Up => {
            app.history_up();
        }
        KeyCode::Down => {
            app.history_down();
        }

        KeyCode::Tab => {
            app.tab_complete();
        }

        _ => {}
    }

    Ok(())
}

/// Handle keyboard events on the game over screen
fn handle_game_over_keys(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Char('r') | KeyCode::Char('R') => app.restart_game(),
        KeyCode::Char('q') | KeyCode::Char('Q') => app.should_quit = true,
        _ => {}
    }
}

/// Handle keyboard events when in worldbook view
fn handle_worldbook_keys(app: &mut App, key: KeyEvent) -> anyhow::Result<()> {
    use crate::tui::worldbook_browser::WorldbookTab;

    match key.code {
        // Quit worldbook view
        KeyCode::Char('q') | KeyCode::Char('Q') | KeyCode::Esc => {
            app.set_view_mode(crate::tui::app::ViewMode::Normal);
        }

        // Tab navigation (legacy - still works)
        KeyCode::Tab => {
            app.worldbook_browser.next_tab();
        }
        KeyCode::BackTab => {
            app.worldbook_browser.prev_tab();
        }

        // Arrow key navigation - behavior depends on focus
        KeyCode::Left => {
            if app.worldbook_browser.is_tab_bar_focused() {
                // Navigate to previous tab when focused on tab bar
                app.worldbook_browser.prev_tab();
            }
        }
        KeyCode::Right => {
            if app.worldbook_browser.is_tab_bar_focused() {
                // Navigate to next tab when focused on tab bar
                app.worldbook_browser.next_tab();
            }
        }

        KeyCode::Up => {
            if app.worldbook_browser.is_list_focused() {
                // Navigate up in list
                let max_items = match app.worldbook_browser.active_tab {
                    WorldbookTab::Locations => app.game_state.worldbook.locations.len(),
                    WorldbookTab::NPCs => app.game_state.worldbook.npcs.len(),
                    WorldbookTab::Events => app.game_state.worldbook.events.len(),
                    WorldbookTab::Search => 0,
                };

                // If at the top of the list, move focus to tab bar
                if app.worldbook_browser.selected_index == 0 {
                    app.worldbook_browser.focus_tab_bar();
                } else {
                    app.worldbook_browser.select_prev(max_items);
                }
            }
        }

        KeyCode::Down => {
            if app.worldbook_browser.is_tab_bar_focused() {
                // Move focus from tab bar to list
                app.worldbook_browser.focus_list();
            } else if app.worldbook_browser.is_list_focused() {
                // Navigate down in list
                let max_items = match app.worldbook_browser.active_tab {
                    WorldbookTab::Locations => app.game_state.worldbook.locations.len(),
                    WorldbookTab::NPCs => app.game_state.worldbook.npcs.len(),
                    WorldbookTab::Events => app.game_state.worldbook.events.len(),
                    WorldbookTab::Search => 0,
                };
                app.worldbook_browser.select_next(max_items);
            }
        }

        // Expand/collapse (for locations)
        KeyCode::Enter | KeyCode::Char(' ') => {
            if app.worldbook_browser.active_tab == WorldbookTab::Locations {
                let locations = app
                    .worldbook_browser
                    .get_sorted_locations(&app.game_state.worldbook);
                if app.worldbook_browser.selected_index < locations.len() {
                    let (location_id, _) = &locations[app.worldbook_browser.selected_index];
                    app.worldbook_browser.toggle_expansion(location_id);
                }
            }
        }

        // Detail scrolling
        KeyCode::PageDown => {
            app.worldbook_browser.scroll_detail_down(100); // Max scroll arbitrary for now
        }
        KeyCode::PageUp => {
            app.worldbook_browser.scroll_detail_up();
        }

        _ => {}
    }

    Ok(())
}

/// Handle keyboard events when in equipment menu
fn handle_equipment_keys(app: &mut App, key: KeyEvent) -> anyhow::Result<()> {
    use crate::game::items::ItemType;

    match key.code {
        // Quit equipment menu
        KeyCode::Esc => {
            app.set_view_mode(crate::tui::app::ViewMode::Normal);
            app.equipment_selected_index = 0; // Reset selection
        }

        // Navigation
        KeyCode::Up => {
            if app.equipment_selected_index > 0 {
                app.equipment_selected_index -= 1;
            }
        }
        KeyCode::Down => {
            // Get count of equippable items
            let equippable_count = app
                .game_state
                .character
                .inventory
                .iter()
                .filter(|item| matches!(item.item_type, ItemType::Weapon(_) | ItemType::Armor(_)))
                .count();

            if equippable_count > 0 && app.equipment_selected_index < equippable_count - 1 {
                app.equipment_selected_index += 1;
            }
        }

        // Equip item
        KeyCode::Char('e') | KeyCode::Char('E') => {
            // Get the selected item
            let equippable_items: Vec<_> = app
                .game_state
                .character
                .inventory
                .iter()
                .filter(|item| matches!(item.item_type, ItemType::Weapon(_) | ItemType::Armor(_)))
                .collect();

            if let Some(selected_item) = equippable_items.get(app.equipment_selected_index) {
                let item_id = selected_item.id.clone();
                let item_name = selected_item.name.clone();

                // Check if already equipped
                let already_equipped = app.game_state.character.equipped_weapon.as_ref()
                    == Some(&item_id)
                    || app.game_state.character.equipped_armor.as_ref() == Some(&item_id);

                if !already_equipped {
                    // Equip the item
                    match &selected_item.item_type {
                        ItemType::Weapon(_) => {
                            app.game_state.character.equipped_weapon = Some(item_id);
                            app.add_system_message(format!("Equipped: {}", item_name));
                        }
                        ItemType::Armor(_) => {
                            app.game_state.character.equipped_armor = Some(item_id);
                            app.add_system_message(format!("Equipped: {}", item_name));
                        }
                        _ => {}
                    }
                } else {
                    app.add_info_message("Item is already equipped.".to_string());
                }
            }
        }

        // Unequip item
        KeyCode::Char('u') | KeyCode::Char('U') => {
            // Get the selected item
            let equippable_items: Vec<_> = app
                .game_state
                .character
                .inventory
                .iter()
                .filter(|item| matches!(item.item_type, ItemType::Weapon(_) | ItemType::Armor(_)))
                .collect();

            if let Some(selected_item) = equippable_items.get(app.equipment_selected_index) {
                let item_id = selected_item.id.clone();
                let item_name = selected_item.name.clone();

                // Check if equipped
                let is_equipped = app.game_state.character.equipped_weapon.as_ref()
                    == Some(&item_id)
                    || app.game_state.character.equipped_armor.as_ref() == Some(&item_id);

                if is_equipped {
                    // Unequip the item
                    match &selected_item.item_type {
                        ItemType::Weapon(_) => {
                            app.game_state.character.equipped_weapon = None;
                            app.add_system_message(format!("Unequipped: {}", item_name));
                        }
                        ItemType::Armor(_) => {
                            app.game_state.character.equipped_armor = None;
                            app.add_system_message(format!("Unequipped: {}", item_name));
                        }
                        _ => {}
                    }
                } else {
                    app.add_info_message("Item is not equipped.".to_string());
                }
            }
        }

        _ => {}
    }

    Ok(())
}

async fn handle_player_input(
    app: &mut App,
    input: &str,
    ai_dm: &AIDungeonMaster,
) -> anyhow::Result<()> {
    let input = input.trim();
    if input.is_empty() {
        return Ok(());
    }

    // Echo player input
    app.add_player_action(input);
    app.add_to_history(input);

    // Handle special commands
    match input.to_lowercase().as_str() {
        "quit" | "exit" => {
            app.add_system_message("═══════════════════════════════════════".to_string());
            app.add_system_message("  Exiting game... Returning to main menu.".to_string());
            app.add_system_message("═══════════════════════════════════════".to_string());
            app.should_quit = true;
            return Ok(());
        }
        "inventory" | "inv" | "i" => {
            app.set_view_mode(crate::tui::app::ViewMode::Inventory);
            return Ok(());
        }
        "stats" | "sheet" => {
            app.set_view_mode(crate::tui::app::ViewMode::Stats);
            return Ok(());
        }
        "worldbook" | "wb" => {
            app.set_view_mode(crate::tui::app::ViewMode::Worldbook);
            return Ok(());
        }
        "equip" | "equipment" => {
            app.set_view_mode(crate::tui::app::ViewMode::Equipment);
            return Ok(());
        }
        _ if input.to_lowercase().starts_with("use ") => {
            let item_id = input[4..].trim();
            if item_id.is_empty() {
                app.add_error_message("Usage: use <item_id> (e.g., 'use stimpak')".to_string());
                return Ok(());
            }
            use_item(app, item_id);
            return Ok(());
        }
        "help" => {
            show_help(app);
            return Ok(());
        }
        "fight" | "combat" => {
            if app.game_state.combat.active {
                app.add_error_message("Already in combat!".to_string());
            } else {
                spawn_random_encounter(app);
            }
            return Ok(());
        }
        "debug" | "context" => {
            show_debug_context(app);
            return Ok(());
        }
        _ => {
            // Handle save command with optional save name
            let (command, save_name) = input.split_once(char::is_whitespace).unwrap_or((input, ""));
            let save_name = save_name.trim();
            if command.eq_ignore_ascii_case("save") {
                app.perform_save(if save_name.is_empty() {
                    None
                } else {
                    Some(save_name)
                });
                return Ok(());
            }
        }
    }

    // Handle combat commands if in combat
    if app.is_in_combat() {
        if let Some(result) = handle_combat_command(app, input) {
            return result;
        }
    }

    // Otherwise, send to AI DM with streaming
    request_ai_reply(app, ai_dm, input.to_string());
    // Goes into the history when the first token arrives. The prompt being built
    // already ends with it, and it is dropped if the AI can't be reached.
    app.pending_player_turn = Some(input.to_string());

    Ok(())
}

/// Ask the AI for a reply in the background; poll_ai_stream picks it up.
///
/// The server may not respond at all until it has read the whole prompt, so
/// waiting for it here would freeze the screen and the keyboard.
fn request_ai_reply(app: &mut App, ai_dm: &AIDungeonMaster, prompt: String) {
    let (tx, rx) = tokio::sync::mpsc::channel(100);
    let ai_dm = ai_dm.clone();
    let game_state = app.game_state.clone();

    tokio::spawn(async move {
        match ai_dm.generate_response_stream(&game_state, &prompt).await {
            Ok(mut tokens) => {
                while let Some(token) = tokens.recv().await {
                    if tx.send(token).await.is_err() {
                        break; // Nobody is waiting for this reply any more
                    }
                }
            }
            Err(e) => {
                let _ = tx.send(Err(e.to_string())).await;
            }
        }
    });

    app.waiting_for_ai = true;
    app.start_streaming(rx);
}

/// Use a consumable and animate the HP bar from the old value to the new one
fn use_item(app: &mut App, item_id: &str) {
    let old_hp = app.game_state.character.current_hp;
    match app.game_state.character.use_consumable(item_id) {
        Ok(message) => {
            app.add_system_message(format!("✓ {}", message));
            // Starts nothing when the item left HP unchanged (RadAway)
            app.animation_manager
                .start_health_drain(old_hp, app.game_state.character.current_hp);
        }
        Err(e) => app.add_error_message(e),
    }
}

fn handle_combat_command(app: &mut App, input: &str) -> Option<anyhow::Result<()>> {
    use crate::game::combat::{attack_roll, calculate_damage, resolve_stat_modifiers};

    let lower = input.to_lowercase();

    // Attack command
    if lower.starts_with("attack") || lower.starts_with("a ") {
        // Parse target number
        let parts: Vec<&str> = input.split_whitespace().collect();
        if parts.len() >= 2 {
            // Convert to 0-based index
            let target_idx = parts[1]
                .parse::<usize>()
                .ok()
                .and_then(|n| n.checked_sub(1));
            if let Some(target_idx) = target_idx {
                if target_idx < app.game_state.combat.enemies.len() {
                    let enemy = &app.game_state.combat.enemies[target_idx];

                    if !enemy.is_alive() {
                        app.add_error_message("That enemy is already defeated!".to_string());
                        return Some(Ok(()));
                    }

                    let enemy_ac = enemy.armor_class;
                    let enemy_name = enemy.name.clone();
                    let weapon_damage = app.game_state.character.get_equipped_damage();
                    let resolved_damage = resolve_stat_modifiers(
                        &weapon_damage,
                        app.game_state.character.special.strength,
                    );
                    let skill = app.game_state.character.get_weapon_skill();

                    if !app.game_state.character.use_ap(4) {
                        app.add_error_message("Not enough AP!".to_string());
                        return Some(Ok(()));
                    }

                    let (hit, critical) = attack_roll(skill, enemy_ac);

                    // Trigger dice roll animation (d20 roll)
                    let modifier = (skill as i32 - 10) / 2;
                    app.animation_manager.start_dice_roll(
                        if critical {
                            20
                        } else if !hit {
                            1
                        } else {
                            10
                        }, // Approximate result
                        modifier,
                    );

                    if hit {
                        let damage = calculate_damage(&resolved_damage, 0, critical);
                        app.game_state.combat.enemies[target_idx].take_damage(damage);

                        // Check if enemy died and trigger fadeout animation
                        if !app.game_state.combat.enemies[target_idx].is_alive() {
                            app.animation_manager.start_enemy_fadeout(target_idx);

                            // Award XP
                            let old_xp = app.game_state.character.experience;
                            let xp_reward = app.game_state.combat.enemies[target_idx].xp_reward;
                            app.game_state.character.add_experience(xp_reward);

                            // Trigger XP fill animation
                            app.animation_manager
                                .start_xp_fill(old_xp, app.game_state.character.experience);

                            if critical {
                                app.add_combat_message(format!(
                                    "⚡ CRITICAL HIT! {} damage to {}! Enemy defeated! +{} XP",
                                    damage, enemy_name, xp_reward
                                ));
                            } else {
                                app.add_combat_message(format!(
                                    "→ Hit! {} damage to {}! Enemy defeated! +{} XP",
                                    damage, enemy_name, xp_reward
                                ));
                            }

                            if app.game_state.character.can_level_up() {
                                app.game_state.character.level_up();
                                app.add_combat_message(format!(
                                    "⭐ LEVEL UP! You are now level {}! Max HP: {}",
                                    app.game_state.character.level, app.game_state.character.max_hp
                                ));
                            }
                        } else if critical {
                            app.add_combat_message(format!(
                                "⚡ CRITICAL HIT! {} damage to {}!",
                                damage, enemy_name
                            ));
                        } else {
                            app.add_combat_message(format!(
                                "→ Hit! {} damage to {}!",
                                damage, enemy_name
                            ));
                        }
                    } else {
                        app.add_combat_message("✗ Missed!".to_string());
                    }

                    // Enemy turn
                    handle_enemy_turn(app);

                    // Dying clears the enemy list, which would read as a victory below
                    if !app.game_state.character.is_alive() {
                        return Some(Ok(()));
                    }

                    // Check if combat ended
                    if app.game_state.combat.all_enemies_dead() {
                        let total_xp = app.game_state.combat.total_xp_reward();
                        app.add_combat_message(format!(
                            "🎉 Victory! All enemies defeated! Total XP: +{}",
                            total_xp
                        ));
                        app.game_state.combat.end_combat();
                        app.set_view_mode(crate::tui::app::ViewMode::Normal);
                    }

                    return Some(Ok(()));
                }
            }
        }
        app.add_error_message("Invalid target. Use: attack <number>".to_string());
        return Some(Ok(()));
    }

    // Run command
    if lower == "run" || lower == "flee" {
        use rand::Rng;
        let mut rng = rand::rng();
        if rng.random_bool(0.6) {
            // 60% chance to escape
            app.add_combat_message("You successfully fled from combat!".to_string());
            app.game_state.combat.active = false;
            app.set_view_mode(crate::tui::app::ViewMode::Normal);
        } else {
            app.add_combat_message("Failed to escape!".to_string());
            handle_enemy_turn(app);
        }
        return Some(Ok(()));
    }

    None
}

/// Handle enemy turn attacks
fn handle_enemy_turn(app: &mut App) {
    use crate::game::combat::{attack_roll, calculate_damage};

    // Collect enemy data first to avoid borrow checker issues
    let player_ac = 10 + app.game_state.character.special.agility as i32;
    let enemy_attacks: Vec<_> = app
        .game_state
        .combat
        .enemies
        .iter()
        .filter(|e| e.is_alive())
        .map(|enemy| {
            let (hit, critical) = attack_roll(enemy.skill, player_ac);
            (
                enemy.name.clone(),
                enemy.damage.clone(),
                enemy.strength,
                hit,
                critical,
            )
        })
        .collect();

    // Process attacks
    for (enemy_name, enemy_damage, enemy_strength, hit, critical) in enemy_attacks {
        if hit {
            // Store old HP for animation
            let old_hp = app.game_state.character.current_hp;

            let str_bonus = (enemy_strength / 2) as i32;
            let damage = calculate_damage(&enemy_damage, str_bonus, critical);
            app.game_state.character.take_damage(damage);

            // Trigger HP drain animation
            app.animation_manager
                .start_health_drain(old_hp, app.game_state.character.current_hp);

            if critical {
                app.add_combat_message(format!(
                    "⚠ {} lands a CRITICAL hit! {} damage!",
                    enemy_name, damage
                ));
            } else {
                app.add_combat_message(format!("← {} hits for {} damage!", enemy_name, damage));
            }

            // Check if player died
            if !app.game_state.character.is_alive() {
                app.add_combat_message("☠ You have been defeated!".to_string());
                app.death_info = Some(crate::tui::app::DeathInfo {
                    location: app.game_state.location.clone(),
                    day: app.game_state.day,
                    level: app.game_state.character.level,
                    cause: format!("Killed by {}", enemy_name),
                });
                app.game_state.combat.end_combat();
                app.set_view_mode(crate::tui::app::ViewMode::GameOver);
                return;
            }
        } else {
            app.add_combat_message(format!("○ {} misses!", enemy_name));
        }
    }

    app.game_state.character.restore_ap();
    app.game_state.combat.next_round();
}

/// Spawn a random combat encounter based on player level
fn spawn_random_encounter(app: &mut App) {
    use crate::game::combat::Enemy;
    use rand::Rng;

    let mut rng = rand::rng();
    let level = app.game_state.character.level;
    let encounter_type = rng.random_range(0..3);

    let enemies = match encounter_type {
        0 => {
            app.add_combat_message("🐛 Mutated insects emerge from the shadows!".to_string());
            vec![
                Enemy::radroach(level),
                Enemy::radroach(level),
                Enemy::radroach(level),
            ]
        }
        1 => {
            app.add_combat_message("⚔ Raiders spot you and attack!".to_string());
            vec![Enemy::raider(level), Enemy::raider(level)]
        }
        _ => {
            app.add_combat_message("👹 A Super Mutant emerges from the ruins!".to_string());
            vec![Enemy::super_mutant(level)]
        }
    };

    app.game_state.combat.start_combat(enemies);
    app.set_view_mode(crate::tui::app::ViewMode::Combat);
    app.add_system_message("Combat started! Use 'attack <number>' to fight.".to_string());
}

fn show_help(app: &mut App) {
    app.add_system_message("═══ COMMANDS ═══".to_string());
    app.add_info_message("inventory, inv, i  - View your inventory".to_string());
    app.add_info_message("stats, sheet       - View character stats".to_string());
    app.add_info_message("worldbook, wb      - View worldbook".to_string());
    app.add_info_message("equip, equipment   - Equip/unequip items".to_string());
    app.add_info_message("use <item>         - Use consumable (stimpak, radaway)".to_string());
    app.add_info_message("fight, combat      - Start random combat encounter".to_string());
    app.add_info_message("save [name]        - Save game (default: 'quicksave')".to_string());
    app.add_info_message("help               - Show this help".to_string());
    app.add_info_message("debug, context     - Show AI conversation context".to_string());
    app.add_info_message("quit, exit         - Exit game".to_string());
    app.add_system_message("".to_string());
    app.add_system_message("In combat:".to_string());
    app.add_info_message("attack <number>    - Attack enemy".to_string());
    app.add_info_message("use <item>         - Use consumable item".to_string());
    app.add_info_message("run, flee          - Attempt to flee".to_string());
    app.add_system_message("".to_string());
    app.add_system_message("Press ESC to return to main view".to_string());
    app.add_system_message("Use PageUp/PageDown to scroll messages".to_string());
}

fn show_debug_context(app: &mut App) {
    app.add_system_message("═══ CONVERSATION CONTEXT DEBUG ═══".to_string());
    app.add_info_message(format!(
        "Total turns: {}",
        app.game_state.conversation.len()
    ));
    app.add_info_message(format!(
        "Max turns: {}",
        app.game_state.conversation.max_turns()
    ));
    app.add_system_message("".to_string());
    app.add_system_message("Recent conversation history (last 10 turns):".to_string());

    // Collect turns into owned strings to avoid borrow checker issues
    let recent_turns: Vec<String> = app
        .game_state
        .conversation
        .get_recent_turns(10)
        .iter()
        .map(|turn| turn.format())
        .collect();

    if recent_turns.is_empty() {
        app.add_info_message("(No conversation history yet)".to_string());
    } else {
        for turn_text in recent_turns {
            app.add_info_message(turn_text);
        }
    }

    app.add_system_message("".to_string());
    app.add_system_message("Legacy story context:".to_string());
    app.add_info_message(format!("Total events: {}", app.game_state.story.len()));
}

/// Handle mouse events for scrolling and interaction
fn handle_mouse_event(app: &mut App, mouse: MouseEvent) {
    match mouse.kind {
        MouseEventKind::ScrollUp => {
            // Scroll up through message history (3 lines at a time for smooth scrolling)
            for _ in 0..3 {
                app.scroll_up();
            }
        }
        MouseEventKind::ScrollDown => {
            // Scroll down through message history (3 lines at a time for smooth scrolling)
            for _ in 0..3 {
                app.scroll_down();
            }
        }
        _ => {
            // Ignore other mouse events (clicks, drags, etc.)
        }
    }
}

/// Check if DM response contains a skill check request and handle it automatically
async fn handle_skill_check_if_needed(
    app: &mut App,
    dm_response: &str,
    ai_dm: &AIDungeonMaster,
) -> anyhow::Result<()> {
    // Check if the DM response contains a skill check request
    if let Some((skill_or_stat, dc)) = parse_natural_roll_request(dm_response) {
        // Truncate the response to remove any AI commentary after the skill check
        if let Some(truncated_response) = truncate_response_at_skill_check(dm_response) {
            // Replace the last DM turn in conversation with the truncated version
            // This prevents bad patterns from entering conversation history
            app.game_state
                .conversation
                .replace_last_dm_turn(truncated_response);
        }

        // Perform the roll automatically
        let result = perform_roll(&app.game_state.character, &skill_or_stat, dc);

        // Format roll result using the RollResult methods
        let roll_msg = format!("{} {}", result.emoji(), result.format());

        // Display the roll result
        app.add_system_message(roll_msg);

        // Add roll to conversation history
        app.game_state.conversation.add_player_turn(format!(
            "rolled {} - {}",
            result.skill_name,
            if result.success { "Success" } else { "Failure" }
        ));

        let outcome_prompt = format!(
            "GAME SYSTEM UPDATE:\n\
            You requested a {} check (DC {}).\n\
            The dice have been rolled automatically by the game system.\n\
            Result: {} - d20 rolled {}, modifier +{}, total {} vs DC {}\n\n\
            NOW NARRATE: Describe what happens as a result of this {}. \
            DO NOT mention the dice roll or ask the player to roll - that already happened. \
            Just describe the outcome narratively. Be vivid and engaging.\n\n\
            Start your response immediately with the narrative outcome:",
            result.skill_name,
            result.dc,
            if result.success { "SUCCESS" } else { "FAILURE" },
            result.roll,
            result.modifier,
            result.total,
            result.dc,
            if result.critical {
                "CRITICAL SUCCESS"
            } else if result.fumble && !result.success {
                "CRITICAL FAILURE"
            } else {
                "result"
            }
        );

        // Request AI to narrate the outcome
        request_ai_reply(app, ai_dm, outcome_prompt);
    }

    Ok(())
}

/// Background extraction function that runs without blocking gameplay
/// Returns extracted entities and summary, or None if no entities found
async fn extract_entities_background(
    extractor: &ExtractionAI,
    narrative: &str,
) -> anyhow::Result<Option<(crate::ai::extractor::ExtractedEntities, String)>> {
    // Extract entities from the narrative
    let entities = extractor.extract_entities(narrative).await?;

    if entities.is_empty() {
        return Ok(None);
    }

    let summary = entities.summary();
    Ok(Some((entities, summary)))
}

#[cfg(test)]
mod loop_tests {
    use super::*;
    use crate::game::character::{Character, Special};
    use crate::game::combat::Enemy;
    use crate::tui::app::ViewMode;

    fn test_app() -> App {
        App::new(GameState::new(Character::new("Test", Special::new())))
    }

    fn log_contains(app: &App, text: &str) -> bool {
        app.message_log.iter().any(|m| m.content.contains(text))
    }

    /// An app whose player has just been killed while attacking
    fn app_after_deadly_attack() -> App {
        let mut app = test_app();
        app.game_state.character.current_hp = 1;
        // Too tough to die before it lands a hit
        let mut enemy = Enemy::super_mutant(1);
        enemy.current_hp = 100_000;
        enemy.skill = 100;
        app.game_state.combat.start_combat(vec![enemy]);
        for _ in 0..1000 {
            if app.death_info.is_some() {
                break;
            }
            let _ = handle_combat_command(&mut app, "attack 1");
        }
        app
    }

    #[test]
    fn test_dying_during_an_attack_is_not_a_victory() {
        let app = app_after_deadly_attack();

        assert!(!app.game_state.character.is_alive());
        assert!(!log_contains(&app, "Victory"));
        assert!(app.death_info.is_some());
        assert_eq!(app.view_mode, ViewMode::GameOver);
    }

    fn test_ai() -> AIDungeonMaster {
        let mut config = Config::default().llama;
        config.server_url = "http://127.0.0.1:1".to_string(); // nothing listens here
        AIDungeonMaster::new(config)
    }

    async fn press(app: &mut App, code: KeyCode) {
        handle_key_event(app, KeyEvent::from(code), &test_ai())
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn test_game_over_r_restarts() {
        let mut app = app_after_deadly_attack();

        // Esc must not lead back into the game with a dead character
        press(&mut app, KeyCode::Esc).await;
        assert_eq!(app.view_mode, ViewMode::GameOver);

        press(&mut app, KeyCode::Char('r')).await;
        assert_eq!(app.view_mode, ViewMode::Normal);
        assert!(app.game_state.character.is_alive());
        assert!(app.death_info.is_none());
        assert_eq!(app.input, "");
    }

    #[tokio::test]
    async fn test_game_over_q_quits() {
        let mut app = app_after_deadly_attack();

        press(&mut app, KeyCode::Char('Q')).await;
        assert!(app.should_quit);
    }

    #[tokio::test]
    async fn test_ctrl_c_quits_everywhere() {
        let ctrl_c = KeyEvent::new(KeyCode::Char('c'), crossterm::event::KeyModifiers::CONTROL);

        for view_mode in [
            ViewMode::Normal,
            ViewMode::Worldbook,
            ViewMode::Equipment,
            ViewMode::GameOver,
        ] {
            let mut app = test_app();
            app.set_view_mode(view_mode.clone());
            handle_key_event(&mut app, ctrl_c, &test_ai())
                .await
                .unwrap();
            assert!(app.should_quit, "ignored in {:?} view", view_mode);
        }

        let mut app = test_app();
        app.waiting_for_ai = true;
        handle_key_event(&mut app, ctrl_c, &test_ai())
            .await
            .unwrap();
        assert!(app.should_quit, "ignored while waiting for the AI");
    }

    /// Let the AI answer with these tokens and process the whole reply
    fn receive_reply(app: &mut App, tokens: &[&str]) -> Option<String> {
        let (tx, rx) = tokio::sync::mpsc::channel(100);
        for token in tokens {
            tx.try_send(Ok(token.to_string())).unwrap();
        }
        drop(tx);
        app.waiting_for_ai = true;
        app.start_streaming(rx);
        poll_ai_stream(app)
    }

    #[test]
    fn test_reply_with_nothing_to_show_does_not_lock_the_input() {
        // An empty reply, and one that is filtered out as model planning
        for tokens in [&[][..], &["The player ", "looks around."][..]] {
            let mut app = test_app();
            assert_eq!(receive_reply(&mut app, tokens), None);
            assert!(!app.waiting_for_ai, "locked after {:?}", tokens);
            assert!(log_contains(&app, "no usable reply"));
        }
    }

    #[test]
    fn test_reply_is_returned_when_complete() {
        let mut app = test_app();
        let reply = receive_reply(&mut app, &["Rust and dust ", "everywhere."]);
        assert_eq!(reply.as_deref(), Some("Rust and dust everywhere."));
        assert!(!app.waiting_for_ai);
        assert!(log_contains(&app, "Rust and dust everywhere."));
    }

    #[test]
    fn test_attack_zero_is_an_invalid_target() {
        let mut app = test_app();
        app.game_state
            .combat
            .start_combat(vec![Enemy::super_mutant(1)]);

        let _ = handle_combat_command(&mut app, "attack 0");

        assert!(log_contains(&app, "Invalid target"));
        assert_eq!(app.game_state.combat.round, 1); // no turn was taken
    }

    async fn enter(input: &str) -> App {
        let mut app = test_app();
        handle_player_input(&mut app, input, &test_ai())
            .await
            .unwrap();
        app
    }

    #[tokio::test]
    async fn test_save_command_is_recognized_by_its_whole_word() {
        // The invalid name keeps this from writing a file
        for input in ["save bad!name", "Save bad!name", "SAVE bad!name"] {
            assert!(
                log_contains(&enter(input).await, "Save failed"),
                "{}",
                input
            );
        }
        // An action for the DM, not a save called "d"
        assert!(!log_contains(&enter("saved! phew").await, "Save failed"));
    }

    #[tokio::test]
    async fn test_ai_request_does_not_block_the_loop() {
        // Returns while the request is still under way
        let mut app = enter("look around").await;
        assert!(app.waiting_for_ai);
        assert!(app.is_streaming);

        // The failure arrives through the stream and unlocks the input
        for _ in 0..500 {
            if !app.waiting_for_ai {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            assert_eq!(poll_ai_stream(&mut app), None);
        }
        assert!(!app.waiting_for_ai);
        assert!(log_contains(&app, "AI Error"));
        assert!(app.game_state.conversation.is_empty());
    }

    #[test]
    fn test_answered_input_goes_into_the_history_before_the_reply() {
        let mut app = test_app();
        app.pending_player_turn = Some("look around".to_string());
        receive_reply(&mut app, &["Rust and dust."]);

        let turns: Vec<String> = app
            .game_state
            .conversation
            .get_recent_turns(10)
            .iter()
            .map(|turn| turn.format())
            .collect();
        assert_eq!(turns, ["Player: look around", "DM: Rust and dust."]);
    }

    #[test]
    fn test_use_stimpak_animates_from_previous_hp() {
        // 18 max HP: less than the 25 HP the animation used to subtract
        let mut app = test_app();
        app.game_state.character.current_hp = 10;

        use_item(&mut app, "stimpak");

        assert_eq!(app.game_state.character.current_hp, 18);
        let shown = app.animation_manager.get_animated_hp(18).unwrap();
        // A value outside 0..=max HP makes the HP gauge panic
        assert!((10..=18).contains(&shown), "HP bar showed {}", shown);
    }

    #[test]
    fn test_use_radaway_does_not_animate_hp() {
        let mut app = test_app();

        use_item(&mut app, "radaway");

        assert_eq!(app.game_state.character.current_hp, 18);
        assert!(app.animation_manager.get_animated_hp(18).is_none());
    }

    #[test]
    fn test_kill_that_reaches_next_level_levels_up() {
        let mut character = Character::new("Test", Special::new());
        character.add_experience(999);
        // Enough HP to survive however many rounds the hit takes
        character.max_hp = 100_000;
        character.current_hp = 100_000;
        let mut app = App::new(GameState::new(character));

        let mut enemy = Enemy::radroach(1);
        enemy.current_hp = 1;
        app.game_state.combat.start_combat(vec![enemy]);

        for _ in 0..10_000 {
            if !app.game_state.combat.active {
                break;
            }
            let _ = handle_combat_command(&mut app, "attack 1");
        }

        assert!(app.game_state.character.experience >= 1000);
        assert_eq!(app.game_state.character.level, 2);
        // +5 +Endurance (1) for the level gained
        assert_eq!(app.game_state.character.max_hp, 100_006);
    }
}
