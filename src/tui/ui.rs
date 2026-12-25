use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Gauge, List, ListItem, ListState, Paragraph, Wrap},
    Frame,
};

use super::app::{App, MessageType, ViewMode};
use super::narrative;
use crate::game::character::Character;

/// Main render function
pub fn render(f: &mut Frame, app: &App) {
    let size = f.area();

    // Create root layout: [Main area | Status bar]
    let root_chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(0),    // Main area (sidebar + content + input)
            Constraint::Length(3), // Status bar at bottom
        ])
        .split(size);

    // Create main layout: [Character Status | Main Content]
    let main_chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length(35), // Character status sidebar
            Constraint::Min(0),     // Main content area
        ])
        .split(root_chunks[0]);

    // Render character status sidebar
    render_character_status(f, app, main_chunks[0]);

    // Split main content into message area and input
    let content_chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(0),    // Message log
            Constraint::Length(3), // Input bar
        ])
        .split(main_chunks[1]);

    // Render main content based on view mode
    match app.view_mode {
        ViewMode::Normal => {
            render_message_log(f, app, content_chunks[0]);
        }
        ViewMode::Combat => {
            // Show tactical combat display if in active combat
            if app.game_state.combat.active {
                crate::tui::combat_display::render_combat_display(
                    f,
                    content_chunks[0],
                    &app.game_state.character,
                    &app.game_state.combat,
                    &app.animation_manager,
                    app.should_flicker,
                );
            } else {
                render_message_log(f, app, content_chunks[0]);
            }
        }
        ViewMode::Inventory => {
            render_inventory(f, app, content_chunks[0]);
        }
        ViewMode::Stats => {
            render_detailed_stats(f, app, content_chunks[0]);
        }
        ViewMode::Worldbook => {
            crate::tui::worldbook_ui::render_worldbook(f, app, content_chunks[0]);
        }
        ViewMode::Equipment => {
            render_equipment_menu(f, app, content_chunks[0]);
        }
        ViewMode::GameOver => {
            render_game_over(f, app, content_chunks[0]);
        }
    }

    // Render input bar
    render_input_bar(f, app, content_chunks[1]);

    // Render status bar at the bottom
    render_status_bar(f, app, root_chunks[1]);
}

/// Render character status sidebar
fn render_character_status(f: &mut Frame, app: &App, area: Rect) {
    let character = &app.game_state.character;

    // Split sidebar into sections
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(7),  // Name, level, location
            Constraint::Length(6),  // HP, AP, XP
            Constraint::Length(10), // SPECIAL stats
            Constraint::Min(0),     // Quick items / status
        ])
        .split(area);

    // Character name and location
    render_character_header(f, app, chunks[0]);

    // HP, AP, XP bars
    render_vitals(f, character, &app.animation_manager, chunks[1]);

    // SPECIAL stats
    render_special_stats(f, character, chunks[2]);

    // Quick status
    render_quick_status(f, app, chunks[3]);
}

/// Render character header (name, level, location)
fn render_character_header(f: &mut Frame, app: &App, area: Rect) {
    use crate::tui::theme::{PipBoyTheme, RetroEffects};
    let character = &app.game_state.character;

    // Apply subtle flicker to decorative borders
    let border_style = if app.should_flicker {
        RetroEffects::flicker_style()
    } else {
        PipBoyTheme::border()
    };

    let text = vec![
        Line::from(vec![
            Span::styled("┌─ ", border_style),
            Span::styled(
                character.name.as_str(),
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(" ─┐", border_style),
        ]),
        Line::from(vec![
            Span::styled("│ ", border_style),
            Span::styled(
                format!("Level {} Vault Dweller", character.level),
                Style::default().fg(Color::Cyan),
            ),
        ]),
        Line::from(Span::styled(
            "├─────────────────────────────────┤",
            border_style,
        )),
        Line::from(vec![
            Span::styled("│ ", Style::default().fg(Color::Green)),
            Span::styled("📍 ", Style::default().fg(Color::Yellow)),
            Span::styled(
                truncate_string(&app.game_state.location, 25),
                Style::default().fg(Color::White),
            ),
        ]),
        Line::from(vec![
            Span::styled("│ ", Style::default().fg(Color::Green)),
            Span::styled("💰 ", Style::default().fg(Color::Yellow)),
            Span::styled(
                format!("{} Caps", character.caps),
                Style::default().fg(Color::Green),
            ),
        ]),
    ];

    let paragraph = Paragraph::new(text).style(Style::default());
    f.render_widget(paragraph, area);
}

/// Render HP, AP, XP vitals
fn render_vitals(
    f: &mut Frame,
    character: &Character,
    animation_manager: &crate::tui::animations::AnimationManager,
    area: Rect,
) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2), // HP
            Constraint::Length(2), // AP
            Constraint::Length(2), // XP
        ])
        .split(area);

    // HP bar - use animated value if animation is active
    let display_hp = animation_manager
        .get_animated_hp(character.current_hp)
        .unwrap_or(character.current_hp);

    let hp_ratio = bar_ratio(display_hp as f64, character.max_hp as f64);
    let hp_color = if hp_ratio > 0.6 {
        Color::Green
    } else if hp_ratio > 0.3 {
        Color::Yellow
    } else {
        Color::Red
    };

    let hp_gauge = Gauge::default()
        .block(Block::default().borders(Borders::NONE))
        .gauge_style(Style::default().fg(hp_color))
        .label(format!("❤ HP {}/{}", display_hp, character.max_hp))
        .ratio(hp_ratio);
    f.render_widget(hp_gauge, chunks[0]);

    // AP bar
    let ap_ratio = bar_ratio(character.current_ap as f64, character.max_ap as f64);
    let ap_gauge = Gauge::default()
        .block(Block::default().borders(Borders::NONE))
        .gauge_style(Style::default().fg(Color::Yellow))
        .label(format!(
            "⚡ AP {}/{}",
            character.current_ap, character.max_ap
        ))
        .ratio(ap_ratio);
    f.render_widget(ap_gauge, chunks[1]);

    // XP bar - use animated value if animation is active
    let display_xp = animation_manager
        .get_animated_xp(character.experience)
        .unwrap_or(character.experience);

    let xp_for_next_level = (character.level * 1000) as i32;
    let xp_in_current_level = display_xp % 1000;
    let xp_ratio = xp_in_current_level as f64 / 1000.0;
    let xp_gauge = Gauge::default()
        .block(Block::default().borders(Borders::NONE))
        .gauge_style(Style::default().fg(Color::Cyan))
        .label(format!(
            "⭐ XP {}/{}",
            xp_in_current_level, xp_for_next_level
        ))
        .ratio(xp_ratio);
    f.render_widget(xp_gauge, chunks[2]);
}

/// Render SPECIAL stats
fn render_special_stats(f: &mut Frame, character: &Character, area: Rect) {
    let special = &character.special;

    let text = vec![
        Line::from(Span::styled(
            "├─ S.P.E.C.I.A.L. ────────────────┤",
            Style::default().fg(Color::Green),
        )),
        Line::from(vec![
            Span::styled("│ S ", Style::default().fg(Color::Green)),
            Span::styled(
                create_stat_bar(special.strength),
                Style::default().fg(Color::Yellow),
            ),
            Span::styled(
                format!(" {:2}", special.strength),
                Style::default().fg(Color::White),
            ),
        ]),
        Line::from(vec![
            Span::styled("│ P ", Style::default().fg(Color::Green)),
            Span::styled(
                create_stat_bar(special.perception),
                Style::default().fg(Color::Yellow),
            ),
            Span::styled(
                format!(" {:2}", special.perception),
                Style::default().fg(Color::White),
            ),
        ]),
        Line::from(vec![
            Span::styled("│ E ", Style::default().fg(Color::Green)),
            Span::styled(
                create_stat_bar(special.endurance),
                Style::default().fg(Color::Yellow),
            ),
            Span::styled(
                format!(" {:2}", special.endurance),
                Style::default().fg(Color::White),
            ),
        ]),
        Line::from(vec![
            Span::styled("│ C ", Style::default().fg(Color::Green)),
            Span::styled(
                create_stat_bar(special.charisma),
                Style::default().fg(Color::Yellow),
            ),
            Span::styled(
                format!(" {:2}", special.charisma),
                Style::default().fg(Color::White),
            ),
        ]),
        Line::from(vec![
            Span::styled("│ I ", Style::default().fg(Color::Green)),
            Span::styled(
                create_stat_bar(special.intelligence),
                Style::default().fg(Color::Yellow),
            ),
            Span::styled(
                format!(" {:2}", special.intelligence),
                Style::default().fg(Color::White),
            ),
        ]),
        Line::from(vec![
            Span::styled("│ A ", Style::default().fg(Color::Green)),
            Span::styled(
                create_stat_bar(special.agility),
                Style::default().fg(Color::Yellow),
            ),
            Span::styled(
                format!(" {:2}", special.agility),
                Style::default().fg(Color::White),
            ),
        ]),
        Line::from(vec![
            Span::styled("│ L ", Style::default().fg(Color::Green)),
            Span::styled(
                create_stat_bar(special.luck),
                Style::default().fg(Color::Yellow),
            ),
            Span::styled(
                format!(" {:2}", special.luck),
                Style::default().fg(Color::White),
            ),
        ]),
        Line::from(Span::styled(
            "└───────────────────────────────────┘",
            Style::default().fg(Color::Green),
        )),
    ];

    let paragraph = Paragraph::new(text);
    f.render_widget(paragraph, area);
}

/// Render quick status (weapon, combat status, etc.)
fn render_quick_status(f: &mut Frame, app: &App, area: Rect) {
    let character = &app.game_state.character;
    let mut lines = Vec::with_capacity(10); // Pre-allocate for typical status display

    // Combat status
    if app.game_state.combat.active {
        lines.push(Line::from(vec![
            Span::styled("⚔ ", Style::default().fg(Color::Red)),
            Span::styled(
                format!("COMBAT - Round {}", app.game_state.combat.round),
                Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
            ),
        ]));
        lines.push(Line::from(""));

        // Show enemies
        for (i, enemy) in app.game_state.combat.enemies.iter().enumerate() {
            if enemy.is_alive() {
                let hp_percent = (enemy.current_hp as f64 / enemy.max_hp as f64 * 100.0) as u32;
                lines.push(Line::from(vec![
                    Span::styled(format!("[{}] ", i + 1), Style::default().fg(Color::Yellow)),
                    Span::styled(enemy.name.as_str(), Style::default().fg(Color::Red)),
                    Span::styled(
                        format!(" {}%", hp_percent),
                        Style::default().fg(Color::DarkGray),
                    ),
                ]));
            }
        }
    } else {
        // Show equipped weapon
        if let Some(weapon_id) = &character.equipped_weapon {
            if let Some(weapon) = character
                .inventory
                .iter()
                .find(|item| &item.id == weapon_id)
            {
                lines.push(Line::from(vec![
                    Span::styled("🔫 ", Style::default().fg(Color::Yellow)),
                    Span::styled(weapon.name.as_str(), Style::default().fg(Color::White)),
                ]));

                // Show damage if it's a weapon
                if let crate::game::items::ItemType::Weapon(ref stats) = weapon.item_type {
                    lines.push(Line::from(vec![
                        Span::styled("   ", Style::default()),
                        Span::styled(
                            format!("DMG: {}", stats.damage),
                            Style::default().fg(Color::DarkGray),
                        ),
                    ]));
                }
            }
        } else {
            lines.push(Line::from(vec![
                Span::styled("👊 ", Style::default().fg(Color::Yellow)),
                Span::styled("Unarmed", Style::default().fg(Color::White)),
            ]));
        }
    }

    let block = Block::default()
        .borders(Borders::TOP)
        .border_style(Style::default().fg(Color::Green))
        .border_type(BorderType::Plain);

    let paragraph = Paragraph::new(lines).block(block);
    f.render_widget(paragraph, area);
}

/// Render message log
fn render_message_log(f: &mut Frame, app: &App, area: Rect) {
    let title = if app.waiting_for_ai {
        "⏳ Dungeon Master (thinking...)"
    } else if app.is_in_combat() {
        "⚔ Combat Log"
    } else {
        "📜 Adventure Log"
    };

    let block = Block::default()
        .title(title)
        .title_alignment(Alignment::Left)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Green))
        .border_type(BorderType::Rounded);

    let inner_area = block.inner(area);
    f.render_widget(block, area);

    // Calculate available height for messages
    let available_height = inner_area.height as usize;

    // Lay out the whole log: a message takes several lines, so which ones are
    // visible is only known once they have been wrapped
    let messages = app.get_visible_messages(app.message_log.len());

    // Create lines with proper formatting - pre-allocate for better performance
    let mut lines: Vec<Line> = Vec::with_capacity(available_height);

    for msg in messages {
        // Use enhanced formatting for DM messages
        if msg.message_type == MessageType::DM {
            let narrative_lines =
                narrative::format_dm_narrative(&msg.content, inner_area.width as usize);
            lines.extend(narrative_lines);
            // Add spacing after DM message
            lines.push(Line::from(""));
        } else {
            // Use simple formatting for other message types
            let style = match msg.message_type {
                MessageType::DM => Style::default().fg(Color::Green),
                MessageType::Player => Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::ITALIC),
                MessageType::Combat => Style::default().fg(Color::Red),
                MessageType::System => Style::default().fg(Color::DarkGray),
                MessageType::Info => Style::default().fg(Color::Blue),
                MessageType::Success => Style::default().fg(Color::Green),
                MessageType::Error => Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
            };

            // Wrap text to fit width
            let wrapped_lines =
                wrap_text(&msg.content, inner_area.width.saturating_sub(2) as usize);
            for line_text in wrapped_lines {
                lines.push(Line::from(Span::styled(line_text, style)));
            }

            // Add spacing between messages
            lines.push(Line::from(""));
        }
    }

    // Add streaming message if present (use filtered version to hide thinking tokens)
    if let Some(ref streaming_msg) = app.filtered_streaming_message {
        if !streaming_msg.is_empty() {
            let narrative_lines =
                narrative::format_dm_narrative(streaming_msg, inner_area.width as usize);
            lines.extend(narrative_lines);

            // Add typing indicator
            lines.push(Line::from(vec![Span::styled(
                "▊",
                Style::default()
                    .fg(Color::Green)
                    .add_modifier(Modifier::BOLD),
            )]));
        } else if app.is_streaming {
            // Show "DM is typing..." when streaming but filtered content is empty (still thinking)
            lines.push(Line::from(vec![
                Span::styled(
                    "DM is thinking",
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::ITALIC),
                ),
                Span::styled("...", Style::default().fg(Color::Yellow)),
            ]));
        }
    } else if app.is_streaming {
        // Show "DM is typing..." before any tokens arrive
        lines.push(Line::from(vec![
            Span::styled(
                "DM is typing",
                Style::default()
                    .fg(Color::Green)
                    .add_modifier(Modifier::ITALIC),
            ),
            Span::styled("...", Style::default().fg(Color::Green)),
        ]));
    }

    // Keep the newest lines in view, or move up from there if scrolled
    let lines_below = log_lines_below(
        lines.len(),
        available_height,
        app.message_log.len(),
        app.scroll_offset,
    );
    let start = lines.len().saturating_sub(available_height + lines_below);
    let visible_lines: Vec<Line> = lines
        .into_iter()
        .skip(start)
        .take(available_height)
        .collect();

    let paragraph = Paragraph::new(visible_lines);
    f.render_widget(paragraph, inner_area);

    // Show scroll indicator if scrolled
    if lines_below > 0 {
        let scroll_text = format!("↑ Scrolled up {} lines", lines_below);
        let scroll_width = (scroll_text.chars().count() as u16 + 2).min(inner_area.width);
        let scroll_area = Rect {
            x: inner_area.x + inner_area.width - scroll_width,
            y: inner_area.y,
            width: scroll_width,
            height: inner_area.height.min(1),
        };
        let scroll_widget = Paragraph::new(scroll_text)
            .style(Style::default().fg(Color::Yellow).bg(Color::DarkGray));
        f.render_widget(scroll_widget, scroll_area);
    }
}

/// How many log lines to leave hidden below the view.
///
/// `scroll_offset` counts steps from 0 to `message_count - 1`. Each step moves by
/// the same number of lines, so that the last step reaches the top of the log and
/// a message taller than the view can still be read from its first line.
fn log_lines_below(
    total_lines: usize,
    height: usize,
    message_count: usize,
    scroll_offset: usize,
) -> usize {
    let max_scroll = total_lines.saturating_sub(height);
    let steps = message_count.saturating_sub(1).max(1);
    (scroll_offset * max_scroll.div_ceil(steps)).min(max_scroll)
}

/// Render inventory view
fn render_inventory(f: &mut Frame, app: &App, area: Rect) {
    let character = &app.game_state.character;

    let block = Block::default()
        .title("🎒 Inventory")
        .title_alignment(Alignment::Left)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Cyan))
        .border_type(BorderType::Rounded);

    let inner_area = block.inner(area);
    f.render_widget(block, area);

    if character.inventory.is_empty() {
        let text = Paragraph::new("Your inventory is empty.")
            .style(Style::default().fg(Color::DarkGray))
            .alignment(Alignment::Center);
        f.render_widget(text, inner_area);
        return;
    }

    let items: Vec<ListItem> = character
        .inventory
        .iter()
        .map(|item| {
            let is_equipped = character.equipped_weapon.as_ref() == Some(&item.id)
                || character.equipped_armor.as_ref() == Some(&item.id);
            let equipped = if is_equipped { " [E]" } else { "" };
            let style = if is_equipped {
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::White)
            };

            // Show item details based on type
            let details = match &item.item_type {
                crate::game::items::ItemType::Weapon(stats) => format!(" - DMG: {}", stats.damage),
                crate::game::items::ItemType::Armor(stats) => {
                    format!(" - AC: +{}", stats.armor_class)
                }
                crate::game::items::ItemType::Consumable(_) => format!(" x{}", item.quantity),
                crate::game::items::ItemType::Misc => String::new(),
            };

            ListItem::new(format!("• {}{}{}", item.name, equipped, details)).style(style)
        })
        .collect();

    let list = List::new(items);
    f.render_widget(list, inner_area);
}

/// Render equipment menu for equipping/unequipping items
fn render_equipment_menu(f: &mut Frame, app: &App, area: Rect) {
    let character = &app.game_state.character;

    // Main border
    let block = Block::default()
        .title("⚔ Equipment Manager")
        .title_alignment(Alignment::Left)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Yellow))
        .border_type(BorderType::Double);

    let inner_area = block.inner(area);
    f.render_widget(block, area);

    // Split into left (item list) and right (details/comparison)
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(50), // Item list
            Constraint::Percentage(50), // Details panel
        ])
        .split(inner_area);

    // Filter equippable items (weapons and armor)
    let equippable_items: Vec<_> = character
        .inventory
        .iter()
        .filter(|item| {
            matches!(
                item.item_type,
                crate::game::items::ItemType::Weapon(_) | crate::game::items::ItemType::Armor(_)
            )
        })
        .collect();

    // Left panel: Item list
    let list_block = Block::default()
        .title(" Equippable Items ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Green))
        .border_type(BorderType::Plain);

    let list_inner = list_block.inner(chunks[0]);
    f.render_widget(list_block, chunks[0]);

    if equippable_items.is_empty() {
        let text = Paragraph::new("No equippable items in inventory.\n\nPress ESC to go back.")
            .style(Style::default().fg(Color::DarkGray))
            .alignment(Alignment::Center);
        f.render_widget(text, list_inner);
    } else {
        // Ensure selected index is in bounds
        let selected_index = app.equipment_selected_index.min(equippable_items.len() - 1);

        let items: Vec<ListItem> = equippable_items
            .iter()
            .enumerate()
            .map(|(idx, item)| {
                let is_equipped = character.equipped_weapon.as_ref() == Some(&item.id)
                    || character.equipped_armor.as_ref() == Some(&item.id);
                let is_selected = idx == selected_index;

                // Determine marker and style
                let (marker, style) = if is_selected && is_equipped {
                    (
                        "► ",
                        Style::default()
                            .fg(Color::Yellow)
                            .add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
                    )
                } else if is_selected {
                    (
                        "► ",
                        Style::default()
                            .fg(Color::Cyan)
                            .add_modifier(Modifier::BOLD),
                    )
                } else if is_equipped {
                    (
                        "  ",
                        Style::default()
                            .fg(Color::Yellow)
                            .add_modifier(Modifier::BOLD),
                    )
                } else {
                    ("  ", Style::default().fg(Color::White))
                };

                let equipped_marker = if is_equipped { " [EQUIPPED]" } else { "" };

                // Show item details based on type
                let details = match &item.item_type {
                    crate::game::items::ItemType::Weapon(stats) => {
                        format!(" - DMG: {}", stats.damage)
                    }
                    crate::game::items::ItemType::Armor(stats) => {
                        format!(
                            " - DR: {}, AC: {}",
                            stats.damage_resistance, stats.armor_class
                        )
                    }
                    _ => String::new(),
                };

                ListItem::new(format!(
                    "{}{}{}{}",
                    marker, item.name, details, equipped_marker
                ))
                .style(style)
            })
            .collect();

        // Scroll far enough to keep the selection in view
        let mut state = ListState::default().with_selected(Some(selected_index));
        f.render_stateful_widget(List::new(items), list_inner, &mut state);

        // Right panel: Details and comparison
        let details_block = Block::default()
            .title(" Details & Comparison ")
            .borders(Borders::ALL)
            .border_style(Style::default().fg(Color::Green))
            .border_type(BorderType::Plain);

        let details_inner = details_block.inner(chunks[1]);
        f.render_widget(details_block, chunks[1]);

        // Show detailed comparison for selected item
        let selected_item = equippable_items[selected_index];
        let mut lines = vec![
            Line::from(""),
            Line::from(vec![Span::styled(
                selected_item.name.as_str(),
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            )]),
            Line::from(""),
            Line::from(vec![Span::styled(
                selected_item.description.as_str(),
                Style::default().fg(Color::DarkGray),
            )]),
            Line::from(""),
            Line::from(Span::styled(
                "─".repeat(details_inner.width as usize),
                Style::default().fg(Color::DarkGray),
            )),
            Line::from(""),
        ];

        match &selected_item.item_type {
            crate::game::items::ItemType::Weapon(stats) => {
                lines.push(Line::from(vec![
                    Span::styled("Type: ", Style::default().fg(Color::Yellow)),
                    Span::styled("Weapon", Style::default().fg(Color::White)),
                ]));
                lines.push(Line::from(vec![
                    Span::styled("Damage: ", Style::default().fg(Color::Yellow)),
                    Span::styled(
                        stats.damage.as_str(),
                        Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
                    ),
                ]));
                lines.push(Line::from(vec![
                    Span::styled("AP Cost: ", Style::default().fg(Color::Yellow)),
                    Span::styled(
                        format!("{}", stats.ap_cost),
                        Style::default().fg(Color::White),
                    ),
                ]));
                lines.push(Line::from(vec![
                    Span::styled("Range: ", Style::default().fg(Color::Yellow)),
                    Span::styled(
                        format!("{}m", stats.range),
                        Style::default().fg(Color::White),
                    ),
                ]));

                // Show comparison if different weapon equipped
                if let Some(equipped_id) = &character.equipped_weapon {
                    if equipped_id != &selected_item.id {
                        if let Some(equipped_weapon) =
                            character.inventory.iter().find(|i| &i.id == equipped_id)
                        {
                            if let crate::game::items::ItemType::Weapon(equipped_stats) =
                                &equipped_weapon.item_type
                            {
                                lines.push(Line::from(""));
                                lines.push(Line::from(Span::styled(
                                    "─".repeat(details_inner.width as usize),
                                    Style::default().fg(Color::DarkGray),
                                )));
                                lines.push(Line::from(""));
                                lines.push(Line::from(vec![Span::styled(
                                    "Currently Equipped:",
                                    Style::default()
                                        .fg(Color::Cyan)
                                        .add_modifier(Modifier::BOLD),
                                )]));
                                lines.push(Line::from(vec![
                                    Span::styled("  ", Style::default()),
                                    Span::styled(
                                        equipped_weapon.name.as_str(),
                                        Style::default().fg(Color::White),
                                    ),
                                ]));
                                lines.push(Line::from(vec![
                                    Span::styled("  Damage: ", Style::default().fg(Color::Yellow)),
                                    Span::styled(
                                        equipped_stats.damage.as_str(),
                                        Style::default().fg(Color::White),
                                    ),
                                ]));
                                lines.push(Line::from(vec![
                                    Span::styled("  AP Cost: ", Style::default().fg(Color::Yellow)),
                                    Span::styled(
                                        format!("{}", equipped_stats.ap_cost),
                                        Style::default().fg(Color::White),
                                    ),
                                ]));
                            }
                        }
                    }
                }
            }
            crate::game::items::ItemType::Armor(stats) => {
                lines.push(Line::from(vec![
                    Span::styled("Type: ", Style::default().fg(Color::Yellow)),
                    Span::styled("Armor", Style::default().fg(Color::White)),
                ]));
                lines.push(Line::from(vec![
                    Span::styled("Damage Resistance: ", Style::default().fg(Color::Yellow)),
                    Span::styled(
                        format!("{}", stats.damage_resistance),
                        Style::default()
                            .fg(Color::Green)
                            .add_modifier(Modifier::BOLD),
                    ),
                ]));
                lines.push(Line::from(vec![
                    Span::styled("Armor Class: ", Style::default().fg(Color::Yellow)),
                    Span::styled(
                        format!("+{}", stats.armor_class),
                        Style::default()
                            .fg(Color::Green)
                            .add_modifier(Modifier::BOLD),
                    ),
                ]));
                lines.push(Line::from(vec![
                    Span::styled("Rad Resistance: ", Style::default().fg(Color::Yellow)),
                    Span::styled(
                        format!("+{}", stats.radiation_resistance),
                        Style::default().fg(Color::White),
                    ),
                ]));

                // Show comparison if different armor equipped
                if let Some(equipped_id) = &character.equipped_armor {
                    if equipped_id != &selected_item.id {
                        if let Some(equipped_armor) =
                            character.inventory.iter().find(|i| &i.id == equipped_id)
                        {
                            if let crate::game::items::ItemType::Armor(equipped_stats) =
                                &equipped_armor.item_type
                            {
                                lines.push(Line::from(""));
                                lines.push(Line::from(Span::styled(
                                    "─".repeat(details_inner.width as usize),
                                    Style::default().fg(Color::DarkGray),
                                )));
                                lines.push(Line::from(""));
                                lines.push(Line::from(vec![Span::styled(
                                    "Currently Equipped:",
                                    Style::default()
                                        .fg(Color::Cyan)
                                        .add_modifier(Modifier::BOLD),
                                )]));
                                lines.push(Line::from(vec![
                                    Span::styled("  ", Style::default()),
                                    Span::styled(
                                        equipped_armor.name.as_str(),
                                        Style::default().fg(Color::White),
                                    ),
                                ]));
                                lines.push(Line::from(vec![
                                    Span::styled("  DR: ", Style::default().fg(Color::Yellow)),
                                    Span::styled(
                                        format!("{}", equipped_stats.damage_resistance),
                                        Style::default().fg(Color::White),
                                    ),
                                ]));
                                lines.push(Line::from(vec![
                                    Span::styled("  AC: ", Style::default().fg(Color::Yellow)),
                                    Span::styled(
                                        format!("+{}", equipped_stats.armor_class),
                                        Style::default().fg(Color::White),
                                    ),
                                ]));
                            }
                        }
                    }
                }
            }
            _ => {}
        }

        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "─".repeat(details_inner.width as usize),
            Style::default().fg(Color::DarkGray),
        )));
        lines.push(Line::from(""));

        // Show controls
        let is_equipped = character.equipped_weapon.as_ref() == Some(&selected_item.id)
            || character.equipped_armor.as_ref() == Some(&selected_item.id);

        if is_equipped {
            lines.push(Line::from(vec![
                Span::styled(
                    "U",
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(" - Unequip   ", Style::default().fg(Color::White)),
                Span::styled(
                    "ESC",
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(" - Back", Style::default().fg(Color::White)),
            ]));
        } else {
            lines.push(Line::from(vec![
                Span::styled(
                    "E",
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(" - Equip   ", Style::default().fg(Color::White)),
                Span::styled(
                    "ESC",
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(" - Back", Style::default().fg(Color::White)),
            ]));
        }
        lines.push(Line::from(vec![
            Span::styled(
                "↑↓",
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(" - Navigate", Style::default().fg(Color::White)),
        ]));

        let paragraph = Paragraph::new(lines).wrap(Wrap { trim: false });
        f.render_widget(paragraph, details_inner);
    }
}

/// Render detailed stats view with beautiful visual hierarchy
fn render_detailed_stats(f: &mut Frame, app: &App, area: Rect) {
    let character = &app.game_state.character;

    // Main character sheet border
    let block = Block::default()
        .title(vec![
            Span::raw("╔"),
            Span::styled(
                " CHARACTER ",
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw("╗"),
        ])
        .title_alignment(Alignment::Center)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Green))
        .border_type(BorderType::Double);

    let inner = block.inner(area);
    f.render_widget(block, area);

    // Split into sections: Header | Vitals | SPECIAL | Skills
    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),  // Character name and level
            Constraint::Length(6),  // Vitals (HP, AP, XP, Caps)
            Constraint::Length(11), // SPECIAL stats
            Constraint::Min(0),     // Skills
        ])
        .split(inner);

    // Section 1: Character Name and Level
    render_sheet_header(f, character, sections[0]);

    // Section 2: Vitals with progress bars
    render_sheet_vitals(f, character, sections[1]);

    // Section 3: SPECIAL with bars and benefits
    render_sheet_special(f, character, sections[2]);

    // Section 4: Top Skills
    render_sheet_skills(f, character, sections[3]);
}

/// Render character sheet header (name, level)
fn render_sheet_header(f: &mut Frame, character: &Character, area: Rect) {
    let text = vec![
        Line::from(""),
        Line::from(vec![
            Span::raw("  "),
            Span::styled(
                character.name.to_uppercase(),
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(format!(
                "{}Level {}",
                " ".repeat(area.width.saturating_sub(character.name.len() as u16 + 12) as usize),
                character.level
            )),
        ]),
        Line::from(Span::styled(
            "  ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━",
            Style::default().fg(Color::DarkGray),
        )),
    ];

    let paragraph = Paragraph::new(text);
    f.render_widget(paragraph, area);
}

/// Render vitals section with progress bars
fn render_sheet_vitals(f: &mut Frame, character: &Character, area: Rect) {
    let hp_ratio = bar_ratio(character.current_hp as f64, character.max_hp as f64);
    let ap_ratio = bar_ratio(character.current_ap as f64, character.max_ap as f64);
    let xp_next_level = (character.level + 1) * 1000;
    let xp_ratio = bar_ratio(character.experience as f64, xp_next_level as f64);

    let lines = vec![
        Line::from(""),
        Line::from(vec![
            Span::styled("  ❤ Health  ", Style::default().fg(Color::Red)),
            Span::raw(format!("{}/{}", character.current_hp, character.max_hp)),
            Span::raw("  "),
            Span::raw(make_progress_bar(hp_ratio, 20, Color::Red, Color::DarkGray)),
        ]),
        Line::from(vec![
            Span::styled("  ⚡ Action  ", Style::default().fg(Color::Yellow)),
            Span::raw(format!("{}/{}", character.current_ap, character.max_ap)),
            Span::raw("    "),
            Span::raw(make_progress_bar(
                ap_ratio,
                20,
                Color::Yellow,
                Color::DarkGray,
            )),
        ]),
        Line::from(vec![
            Span::styled("  ⭐ XP     ", Style::default().fg(Color::Magenta)),
            Span::raw(format!("{}/{}", character.experience, xp_next_level)),
            Span::raw("  "),
            Span::raw(make_progress_bar(
                xp_ratio,
                20,
                Color::Magenta,
                Color::DarkGray,
            )),
        ]),
        Line::from(vec![
            Span::styled("  💰 Caps   ", Style::default().fg(Color::Green)),
            Span::raw(format!("{}", character.caps)),
        ]),
    ];

    let paragraph = Paragraph::new(lines);
    f.render_widget(paragraph, area);
}

/// Render SPECIAL stats with bars and benefits
fn render_sheet_special(f: &mut Frame, character: &Character, area: Rect) {
    let special = &character.special;

    let lines = vec![
        Line::from(""),
        Line::from(vec![
            Span::raw("  ┌─ "),
            Span::styled(
                "S.P.E.C.I.A.L.",
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(" ───────────────────────────────────┐"),
        ]),
        make_special_line(
            "Strength",
            special.strength,
            "Melee DMG +",
            special.strength as i32,
        ),
        make_special_line(
            "Perception",
            special.perception,
            "Accuracy +",
            special.perception as i32,
        ),
        make_special_line(
            "Endurance",
            special.endurance,
            "HP +",
            (special.endurance * 2) as i32,
        ),
        make_special_line(
            "Charisma",
            special.charisma,
            if special.charisma >= 5 {
                "Barter +"
            } else {
                "Barter "
            },
            if special.charisma >= 5 {
                (special.charisma - 5) as i32 * 5
            } else {
                -((5 - special.charisma) as i32 * 10)
            },
        ),
        make_special_line(
            "Intelligence",
            special.intelligence,
            "Skill Pts +",
            (special.intelligence * 2) as i32,
        ),
        make_special_line(
            "Agility",
            special.agility,
            "AC ",
            10 + special.agility as i32,
        ),
        make_special_line("Luck", special.luck, "Critical +", special.luck as i32),
        Line::from("  └────────────────────────────────────────────────────┘"),
    ];

    let paragraph = Paragraph::new(lines);
    f.render_widget(paragraph, area);
}

/// Render top skills section
fn render_sheet_skills(f: &mut Frame, character: &Character, area: Rect) {
    let skills = &character.skills;

    // Get top 4 skills
    let mut skill_list = vec![
        ("Small Guns", skills.small_guns),
        ("Big Guns", skills.big_guns),
        ("Energy Weapons", skills.energy_weapons),
        ("Melee Weapons", skills.melee_weapons),
        ("Unarmed", skills.unarmed),
        ("Speech", skills.speech),
        ("Science", skills.science),
        ("Lockpick", skills.lockpick),
        ("Repair", skills.repair),
        ("Barter", skills.barter),
        ("Sneak", skills.sneak),
        ("Doctor", skills.doctor),
    ];
    skill_list.sort_by(|a, b| b.1.cmp(&a.1));
    let top_skills: Vec<_> = skill_list.into_iter().take(4).collect();

    let mut lines = vec![
        Line::from(""),
        Line::from(vec![
            Span::raw("  ┌─ "),
            Span::styled(
                "TOP SKILLS",
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(" ──────────────────────────────────┐"),
        ]),
    ];

    for (name, value) in top_skills {
        lines.push(make_skill_line(name, value));
    }

    lines.push(Line::from(
        "  └────────────────────────────────────────────────────┘",
    ));

    let paragraph = Paragraph::new(lines);
    f.render_widget(paragraph, area);
}

/// Helper: Create a SPECIAL stat line with bar and benefit
fn make_special_line(
    name: &str,
    value: u8,
    benefit_label: &str,
    benefit_value: i32,
) -> Line<'static> {
    let bar = make_stat_bar(value, 10);
    let benefit = if benefit_value >= 0 {
        format!("{}  {}", benefit_label, benefit_value)
    } else {
        format!("{}{}", benefit_label, benefit_value)
    };

    Line::from(vec![
        Span::raw(format!("  │ {:<13} ", name)),
        Span::styled(bar, Style::default().fg(Color::Green)),
        Span::raw(format!(" {:2}   ", value)),
        Span::styled(
            format!("{:<15}", benefit),
            Style::default().fg(Color::DarkGray),
        ),
        Span::raw("│"),
    ])
}

/// Helper: Create a skill line with bar and rating
fn make_skill_line(name: &str, value: u8) -> Line<'static> {
    let ratio = value as f64 / 100.0;
    let bar = make_progress_bar(ratio, 20, Color::Cyan, Color::DarkGray);

    let rating = match value {
        0..=20 => ("Novice", Color::Red),
        21..=40 => ("Poor", Color::LightRed),
        41..=60 => ("Fair", Color::Yellow),
        61..=80 => ("Good", Color::LightGreen),
        81..=95 => ("Excellent", Color::Green),
        _ => ("Master", Color::Magenta),
    };

    Line::from(vec![
        Span::raw(format!("  │ {:<15} ", name)),
        Span::raw(bar),
        Span::raw(format!("  {:3}  ", value)),
        Span::styled(format!("{:<10}", rating.0), Style::default().fg(rating.1)),
        Span::raw("│"),
    ])
}

/// Helper: Make a stat bar (for values 1-10)
fn make_stat_bar(value: u8, max: u8) -> String {
    let filled = value.min(max);
    let empty = max - filled;
    format!(
        "[{}{}]",
        "█".repeat(filled as usize),
        "░".repeat(empty as usize)
    )
}

/// Fraction of a bar to fill, always within 0.0..=1.0.
/// `Gauge::ratio` panics on anything outside that range.
fn bar_ratio(current: f64, max: f64) -> f64 {
    if max > 0.0 {
        (current / max).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Helper: Make a progress bar
fn make_progress_bar(
    ratio: f64,
    width: usize,
    _filled_color: Color,
    _empty_color: Color,
) -> String {
    let filled_count = (ratio * width as f64).round() as usize;
    let empty_count = width.saturating_sub(filled_count);
    format!("{}{}", "█".repeat(filled_count), "░".repeat(empty_count))
}

/// Render input bar - Pip-Boy themed with loading spinner
fn render_input_bar(f: &mut Frame, app: &App, area: Rect) {
    use crate::tui::theme::PipBoyTheme;

    // Columns from the start of the line to the cursor, "> " included.
    // cursor_position counts characters, and some take two columns
    let before_cursor: String = app.input.chars().take(app.cursor_position).collect();
    let cursor_column = 2 + Span::raw(before_cursor).width();
    let visible_columns = area.width.saturating_sub(2) as usize;
    let mut hidden_columns = 0;

    let (input_text, style) = if app.waiting_for_ai {
        // Show animated loading spinner
        let spinner_frame = app.loading_spinner.current();
        let text = format!("{} Waiting for Dungeon Master...", spinner_frame);
        (text, PipBoyTheme::loading())
    } else {
        // Input longer than the bar: move it left to keep the cursor in view
        hidden_columns = (cursor_column + 1).saturating_sub(visible_columns);
        (format!("> {}", app.input), PipBoyTheme::text())
    };

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(PipBoyTheme::border())
        .border_type(BorderType::Double);

    let paragraph = Paragraph::new(input_text)
        .style(style)
        .block(block)
        .scroll((0, hidden_columns as u16));

    f.render_widget(paragraph, area);

    // Set cursor position
    if !app.waiting_for_ai {
        let column = cursor_column.saturating_sub(hidden_columns) as u16;
        f.set_cursor_position((area.x + 1 + column, area.y + 1));
    }
}

/// Create a visual stat bar (e.g., "████████░░" for 8/10)
fn create_stat_bar(value: u8) -> String {
    let filled = value.min(10);
    let empty = 10 - filled;
    format!(
        "{}{}",
        "█".repeat(filled as usize),
        "░".repeat(empty as usize)
    )
}

/// Wrap text to fit within a given width
fn wrap_text(text: &str, width: usize) -> Vec<String> {
    if width == 0 {
        return vec![text.to_string()];
    }

    let mut lines = Vec::new();
    let mut current_line = String::new();
    let mut current_width = 0;

    for word in text.split_whitespace() {
        let word_len = word.chars().count();

        if current_width + word_len + 1 > width && !current_line.is_empty() {
            lines.push(current_line);
            current_line = String::new();
            current_width = 0;
        }

        if !current_line.is_empty() {
            current_line.push(' ');
            current_width += 1;
        }

        current_line.push_str(word);
        current_width += word_len;
    }

    if !current_line.is_empty() {
        lines.push(current_line);
    }

    if lines.is_empty() {
        lines.push(String::new());
    }

    lines
}

/// Truncate string to fit within a given number of characters
fn truncate_string(s: &str, max_len: usize) -> String {
    if s.chars().count() <= max_len {
        s.to_string()
    } else {
        let kept: String = s.chars().take(max_len.saturating_sub(3)).collect();
        format!("{}...", kept)
    }
}

/// Render game over screen
fn render_game_over(f: &mut Frame, app: &App, area: Rect) {
    if let Some(ref death_info) = app.death_info {
        let block = Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(Color::Red))
            .border_type(BorderType::Double);

        let inner = block.inner(area);
        f.render_widget(block, area);

        let lines = vec![
            Line::from(""),
            Line::from(""),
            Line::from(""),
            Line::from(vec![Span::styled(
                "═══════════════════════════════════════════════════",
                Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
            )]),
            Line::from(vec![Span::styled(
                "                    GAME OVER",
                Style::default()
                    .fg(Color::LightRed)
                    .add_modifier(Modifier::BOLD),
            )]),
            Line::from(vec![Span::styled(
                "═══════════════════════════════════════════════════",
                Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
            )]),
            Line::from(""),
            Line::from(""),
            Line::from(vec![Span::styled(
                format!("☠ {} ☠", death_info.cause),
                Style::default().fg(Color::Red),
            )]),
            Line::from(""),
            Line::from(vec![Span::styled(
                "─────────────────────────────────────────────────",
                Style::default().fg(Color::DarkGray),
            )]),
            Line::from(""),
            Line::from(vec![
                Span::styled("Location: ", Style::default().fg(Color::Yellow)),
                Span::styled(&death_info.location, Style::default().fg(Color::White)),
            ]),
            Line::from(vec![
                Span::styled("Day:      ", Style::default().fg(Color::Yellow)),
                Span::styled(
                    format!("{}", death_info.day),
                    Style::default().fg(Color::White),
                ),
            ]),
            Line::from(vec![
                Span::styled("Level:    ", Style::default().fg(Color::Yellow)),
                Span::styled(
                    format!("{}", death_info.level),
                    Style::default().fg(Color::White),
                ),
            ]),
            Line::from(""),
            Line::from(vec![Span::styled(
                "─────────────────────────────────────────────────",
                Style::default().fg(Color::DarkGray),
            )]),
            Line::from(""),
            Line::from(""),
            Line::from(vec![Span::styled(
                "Press 'R' to restart or 'Q' to quit",
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            )]),
        ];

        let paragraph = Paragraph::new(lines)
            .alignment(Alignment::Center)
            .block(Block::default());
        f.render_widget(paragraph, inner);
    }
}

/// Render status bar (always visible at bottom of screen)
fn render_status_bar(f: &mut Frame, app: &App, area: Rect) {
    let character = &app.game_state.character;
    let location = &app.game_state.location;
    let day = app.game_state.day;

    // Calculate HP color based on health percentage
    let hp_ratio = character.current_hp as f64 / character.max_hp as f64;
    let hp_color = if hp_ratio > 0.6 {
        Color::Green
    } else if hp_ratio > 0.3 {
        Color::Yellow
    } else {
        Color::Red
    };

    // Build status bar content
    let status_content = vec![
        Span::raw(" "),
        Span::styled(
            truncate_string(location, 25),
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("  │  "),
        Span::styled("❤", Style::default().fg(hp_color)),
        Span::raw(" "),
        Span::styled(
            format!("{}/{}", character.current_hp, character.max_hp),
            Style::default().fg(Color::White),
        ),
        Span::raw("  "),
        Span::styled("⚡", Style::default().fg(Color::Yellow)),
        Span::raw(" "),
        Span::styled(
            format!("{}/{}", character.current_ap, character.max_ap),
            Style::default().fg(Color::White),
        ),
        Span::raw("  │  "),
        Span::styled(format!("Day {}", day), Style::default().fg(Color::Cyan)),
        Span::raw("  │  "),
        Span::styled("💰", Style::default().fg(Color::Yellow)),
        Span::raw(" "),
        Span::styled(
            format!("{}", character.caps),
            Style::default().fg(Color::Green),
        ),
        Span::raw(" "),
    ];

    // Create border characters
    let border_width = area.width as usize;
    let top_border = "═".repeat(border_width);
    let bottom_border = "═".repeat(border_width);

    let text = vec![
        Line::from(Span::styled(top_border, Style::default().fg(Color::Green))),
        Line::from(status_content),
        Line::from(Span::styled(
            bottom_border,
            Style::default().fg(Color::Green),
        )),
    ];

    let paragraph = Paragraph::new(text)
        .style(Style::default().bg(Color::Black))
        .alignment(Alignment::Left);

    f.render_widget(paragraph, area);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::character::Special;
    use crate::game::GameState;
    use ratatui::{backend::TestBackend, Terminal};

    fn test_app() -> App {
        App::new(GameState::new(Character::new(
            "Test".to_string(),
            Special::new(),
        )))
    }

    /// Render a whole frame and return it as text, one line per row
    fn draw(app: &App, width: u16, height: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|f| render(f, app)).unwrap();
        terminal
            .backend()
            .buffer()
            .content()
            .chunks(width as usize)
            .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn test_render_tiny_terminals() {
        let mut app = test_app();
        app.add_message("A few words to wrap".to_string(), MessageType::System);
        app.add_message("And a few more".to_string(), MessageType::System);

        for mode in [ViewMode::Normal, ViewMode::Worldbook] {
            app.view_mode = mode;
            for offset in [0, 1] {
                app.scroll_offset = offset;
                for width in 1..45 {
                    for height in 1..12 {
                        draw(&app, width, height);
                    }
                }
            }
        }
    }

    #[test]
    fn test_bar_ratio_stays_in_range() {
        assert_eq!(bar_ratio(5.0, 10.0), 0.5);
        // XP can pass the threshold, and saves can hold odd values
        assert_eq!(bar_ratio(-15.0, 30.0), 0.0);
        assert_eq!(bar_ratio(9000.0, 2000.0), 1.0);
        assert_eq!(bar_ratio(0.0, 0.0), 0.0);
    }

    #[test]
    fn test_truncate_string_multibyte() {
        assert_eq!(truncate_string("Vault 13", 25), "Vault 13");
        // Byte 7 falls inside the curly apostrophe
        assert_eq!(truncate_string("Trader’s caravan", 10), "Trader’...");
        assert_eq!(truncate_string("éééé", 4), "éééé");
    }

    #[test]
    fn test_message_log_shows_newest_message() {
        let mut app = test_app();
        for i in 0..20 {
            app.add_message(format!("message number {}", i), MessageType::System);
        }

        let screen = draw(&app, 100, 30);
        assert!(screen.contains("message number 19"));
        assert!(!screen.contains("message number 0 "));

        // The reply being streamed is the newest thing in the log
        app.is_streaming = true;
        app.filtered_streaming_message = Some("The door opens".to_string());
        assert!(draw(&app, 100, 30).contains("The door opens"));

        // Scrolling all the way up reaches the oldest message
        app.filtered_streaming_message = None;
        app.is_streaming = false;
        for _ in 0..100 {
            app.scroll_up();
        }
        assert!(draw(&app, 100, 30).contains("Scrolled up"));
        assert!(draw(&app, 100, 30).contains("DUNGEON MASTER"));
    }

    #[test]
    fn test_log_lines_below() {
        // Everything fits: nothing to scroll
        assert_eq!(log_lines_below(10, 20, 5, 3), 0);
        // Not scrolled: anchored to the newest line
        assert_eq!(log_lines_below(50, 20, 4, 0), 0);
        // 30 hidden lines over 3 steps, ending exactly at the top
        assert_eq!(log_lines_below(50, 20, 4, 1), 10);
        assert_eq!(log_lines_below(50, 20, 4, 3), 30);
        assert_eq!(log_lines_below(51, 20, 4, 3), 31);
        assert_eq!(log_lines_below(50, 20, 0, 0), 0);
    }

    #[test]
    fn test_lists_keep_the_selection_in_view() {
        use crate::tui::worldbook_browser::WorldbookTab;

        let mut app = test_app();
        let weapon = app.game_state.character.inventory[0].clone();
        for i in 0..40 {
            let mut item = weapon.clone();
            item.id = format!("copy_{}", i).into();
            app.game_state.character.inventory.push(item);
        }
        app.view_mode = ViewMode::Equipment;
        app.equipment_selected_index = 35;
        assert!(draw(&app, 120, 30).contains("► "));

        app.view_mode = ViewMode::Worldbook;
        app.worldbook_browser.focus_list();
        app.worldbook_browser.active_tab = WorldbookTab::Events;
        app.worldbook_browser.selected_index = 35;
        for i in 0..40 {
            app.game_state
                .worldbook
                .events
                .push(crate::game::worldbook::WorldEvent {
                    timestamp: "".into(),
                    location: None,
                    event_type: "discovery".into(),
                    description: format!("Event {}", i).into(),
                    entities: vec![],
                });
        }
        assert!(draw(&app, 120, 30).contains("► "));
    }

    #[test]
    fn test_worldbook_details_wrap_and_scroll() {
        let mut app = test_app();
        app.view_mode = ViewMode::Worldbook;
        app.game_state.worldbook = crate::game::worldbook::Worldbook::new();
        app.game_state
            .worldbook
            .add_location(crate::game::worldbook::Location {
                id: "vault".into(),
                name: "Vault".into(),
                name_lowercase: "vault".into(),
                description: "A vault".into(),
                location_type: "vault".into(),
                npcs_present: vec![],
                atmosphere: Some(format!("{}claustrophobic", "very ".repeat(12)).into()),
                first_visited: None,
                last_visited: None,
                visit_count: 0,
                notes: (0..40).map(|i| format!("note_{}", i).into()).collect(),
                state: Default::default(),
            });

        let screen = draw(&app, 100, 30);
        assert!(screen.contains("claustrophobic"));
        assert!(!screen.contains("note_39"));

        for _ in 0..100 {
            app.worldbook_browser.scroll_detail_down(100);
        }
        assert!(draw(&app, 100, 30).contains("note_39"));
    }

    #[test]
    fn test_input_bar_follows_the_cursor() {
        let mut app = test_app();
        app.input = format!("I walk to {} gate", "the old rusty ".repeat(5));
        app.move_cursor_end();
        let screen = draw(&app, 80, 30);
        assert!(screen.contains("rusty  gate"));
        assert!(!screen.contains("> I walk"));

        app.move_cursor_start();
        assert!(draw(&app, 80, 30).contains("> I walk"));
    }

    #[test]
    fn test_input_bar_cursor_column() {
        // Accented letters take several bytes but one column, CJK characters two columns
        for (input, columns) in [("cafe", 4), ("café", 4), ("你好", 4)] {
            let mut app = test_app();
            app.input = input.to_string();
            app.move_cursor_end();

            let mut terminal = Terminal::new(TestBackend::new(80, 30)).unwrap();
            terminal.draw(|f| render(f, &app)).unwrap();
            // Sidebar (35), border (1) and "> " (2) come first
            let cursor = terminal.get_cursor_position().unwrap();
            assert_eq!(cursor.x, 38 + columns, "{}", input);
        }
    }
}
