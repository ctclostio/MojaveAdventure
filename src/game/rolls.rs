use super::character::Character;
use rand::Rng;

/// Represents a skill check result
#[derive(Debug, Clone)]
pub struct RollResult {
    pub skill_name: String,
    pub roll: i32,
    pub modifier: i32,
    pub total: i32,
    pub dc: i32,
    pub success: bool,
    pub critical: bool,
    pub fumble: bool,
}

impl RollResult {
    /// Format the roll result for display
    pub fn format(&self) -> String {
        let outcome = if self.critical {
            "CRITICAL SUCCESS!"
        } else if self.fumble && !self.success {
            "CRITICAL FAILURE!"
        } else if self.success {
            "Success"
        } else {
            "Failure"
        };

        format!(
            "{} Check: Rolled {}+{} = {} vs DC {} - {}",
            self.skill_name, self.roll, self.modifier, self.total, self.dc, outcome
        )
    }

    /// Get a color-coded emoji for the result
    pub fn emoji(&self) -> &str {
        if self.critical {
            "⭐"
        } else if self.fumble && !self.success {
            "💀"
        } else if self.success {
            "✓"
        } else {
            "✗"
        }
    }
}

/// Parse skill/stat from AI response
/// Expected format: "SKILL: lockpick DC 15" or "STAT: perception DC 10"
/// This parser is designed to be forgiving of minor format variations
#[allow(dead_code)] // Public API for integration tests
pub fn parse_roll_request(text: &str) -> Option<(String, i32)> {
    // ASCII-only lowercasing keeps byte offsets the same as in `text`
    let lower = text.to_ascii_lowercase();

    // Primary pattern: Look for "SKILL: name DC number" or "STAT: name DC number"
    let name_start = ["skill:", "stat:"]
        .iter()
        .find_map(|label| lower.find(label).map(|pos| pos + label.len()));
    if let Some(name_start) = name_start {
        let after_skill = &text[name_start..];

        // Extract skill name (everything before "DC")
        if let Some(dc_pos) = lower[name_start..].find("dc") {
            let skill_name = after_skill[..dc_pos].trim().to_string();

            // Skip empty skill names
            if skill_name.is_empty() {
                return None;
            }

            // Extract DC number - look for the first number after "DC"
            let after_dc = &after_skill[dc_pos + 2..];
            let dc_part = after_dc.trim();

            // Try multiple DC extraction strategies
            // Strategy 1: First whitespace-separated token
            if let Some(dc_str) = dc_part.split_whitespace().next() {
                if let Ok(dc) = dc_str.parse::<i32>() {
                    return Some((skill_name, dc));
                }
            }

            // Strategy 2: Extract first sequence of digits
            let digits: String = dc_part
                .chars()
                .take_while(|c| c.is_ascii_digit() || c.is_whitespace())
                .filter(|c| c.is_ascii_digit())
                .collect();

            if !digits.is_empty() {
                if let Ok(dc) = digits.parse::<i32>() {
                    return Some((skill_name, dc));
                }
            }
        }
    }

    None
}

/// Skills and stats that natural language check requests can name
const CHECK_NAMES: [&str; 25] = [
    "small guns",
    "big guns",
    "energy weapons",
    "melee weapons",
    "unarmed",
    "speech",
    "sneak",
    "lockpick",
    "science",
    "repair",
    "barter",
    "explosives",
    "medicine",
    "survival",
    "throwing",
    "first aid",
    "doctor",
    "outdoorsman",
    "strength",
    "perception",
    "endurance",
    "charisma",
    "intelligence",
    "agility",
    "luck",
];

/// True if a word starts at `pos`, so that "dc" in "broadcast" doesn't count
fn starts_word(text: &str, pos: usize) -> bool {
    !text[..pos].ends_with(char::is_alphanumeric)
}

/// Find the first "DC <number>" (or, failing that, "difficulty <number>").
/// `lower` must be ASCII-lowercased. Returns the number and its byte range,
/// from the keyword to the last digit or the bracket that closes it.
fn find_dc(lower: &str) -> Option<(i32, std::ops::Range<usize>)> {
    for keyword in ["dc", "difficulty"] {
        for (start, _) in lower.match_indices(keyword) {
            if !starts_word(lower, start) {
                continue;
            }

            // Skip any whitespace, colons, equal signs or "of" before the number
            let is_separator = |c: char| c.is_whitespace() || c == ':' || c == '=';
            let after = lower[start + keyword.len()..].trim_start_matches(is_separator);
            let after = after.strip_prefix("of ").unwrap_or(after).trim_start();

            let digits = after.len() - after.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            if let Ok(dc) = after[..digits].parse::<i32>() {
                let mut end = lower.len() - after.len() + digits;
                if lower[end..].starts_with([')', ']']) {
                    end += 1;
                }
                return Some((dc, start..end));
            }
        }
    }

    None
}

/// Pick the skill or stat that the DC at `dc_range` belongs to.
/// The narrative can mention others ("You sneak up to the terminal. This requires
/// a Science check (DC 15)."), so prefer one in the same sentence as the DC, then
/// one that is followed by "check" or "roll", then one before the DC, then the closest.
fn find_check_name(lower: &str, dc_range: &std::ops::Range<usize>) -> Option<&'static str> {
    let sentence_ends = ['.', '!', '?', '\n'];
    let sentence_start = lower[..dc_range.start]
        .rfind(sentence_ends)
        .map_or(0, |pos| pos + 1);
    let sentence_end = lower[dc_range.end..]
        .find(sentence_ends)
        .map_or(lower.len(), |pos| dc_range.end + pos);

    CHECK_NAMES
        .iter()
        .flat_map(|name| lower.match_indices(name).map(move |(pos, _)| (pos, *name)))
        .filter(|(pos, _)| starts_word(lower, *pos))
        .min_by_key(|(pos, name)| {
            // Skip the rest of the word ("lockpicking") and any markdown around it
            let next_word = lower[pos + name.len()..]
                .trim_start_matches(|c: char| c.is_ascii_alphabetic())
                .trim_start_matches(|c: char| c.is_whitespace() || c == '*' || c == '_');
            let is_check = ["check", "roll", "skill"]
                .iter()
                .any(|word| next_word.starts_with(word));

            (
                !(sentence_start..sentence_end).contains(pos),
                !is_check,
                *pos > dc_range.start,
                pos.abs_diff(dc_range.start),
            )
        })
        .map(|(_, name)| name)
}

/// Parse natural language skill check requests from DM responses
/// Detects patterns like "make a Science check", "roll Lockpick", etc.
pub fn parse_natural_roll_request(text: &str) -> Option<(String, i32)> {
    // ASCII-only lowercasing keeps byte offsets the same as in `text`
    let lower = text.to_ascii_lowercase();

    // Common trigger phrases that indicate a skill check request
    let check_phrases = [
        "roll",
        "check",
        "make a",
        "requires a",
        "need a",
        "needs a",
        "attempt a",
        "try a",
        "successful",
        "roll under your",
        "requires an",
        "needs an",
        "make an",
        "attempt an",
    ];

    // Check if the text contains any check trigger phrases
    let has_check_phrase = check_phrases.iter().any(|phrase| lower.contains(phrase));

    if !has_check_phrase {
        return None;
    }

    let (dc, dc_range) = find_dc(&lower)?;
    let name = find_check_name(&lower, &dc_range)?;

    Some((name.to_string(), dc))
}

/// Truncate a DM response at the skill check statement
/// Returns the response trimmed to end right after the DC statement
/// This prevents AI commentary after skill checks from entering conversation history
pub fn truncate_response_at_skill_check(text: &str) -> Option<String> {
    // First, check if there's a skill check in this text
    parse_natural_roll_request(text)?;
    let (_dc, dc_range) = find_dc(&text.to_ascii_lowercase())?;
    let end_of_dc = dc_range.end;

    // Look for sentence ending within next 15 characters
    let search_range = text[end_of_dc..].chars().take(15).collect::<String>();

    if let Some(offset) = search_range.find(['.', '!', '?']) {
        // Found sentence ending nearby, include it
        let final_pos = end_of_dc + offset + 1;
        Some(text[..final_pos].trim().to_string())
    } else {
        // No sentence ending found nearby, add a period
        Some(format!("{}.", text[..end_of_dc].trim()))
    }
}

/// Perform a skill or stat check
pub fn perform_roll(character: &Character, skill_or_stat: &str, dc: i32) -> RollResult {
    let mut rng = rand::rng();
    let roll = rng.random_range(1..=20);

    // Determine modifier based on skill or stat name
    let (skill_name, modifier) = get_modifier(character, skill_or_stat);

    let total = roll + modifier;
    let success = total >= dc || roll == 20;
    let critical = roll == 20;
    let fumble = roll == 1;

    RollResult {
        skill_name,
        roll,
        modifier,
        total,
        dc,
        success,
        critical,
        fumble,
    }
}

/// Get the appropriate modifier for a skill or stat
fn get_modifier(character: &Character, name: &str) -> (String, i32) {
    let lower = name.to_lowercase();

    // Check skills first
    // Big Guns goes first: "big guns" also contains "gun"
    if lower.contains("big") || lower.contains("heavy") {
        return ("Big Guns".to_string(), character.skills.big_guns as i32);
    }
    if lower.contains("small") || lower.contains("gun") || lower.contains("firearms") {
        return ("Small Guns".to_string(), character.skills.small_guns as i32);
    }
    if lower.contains("energy") {
        return (
            "Energy Weapons".to_string(),
            character.skills.energy_weapons as i32,
        );
    }
    if lower.contains("melee") {
        return (
            "Melee Weapons".to_string(),
            character.skills.melee_weapons as i32,
        );
    }
    if lower.contains("unarmed") || lower.contains("fist") {
        return ("Unarmed".to_string(), character.skills.unarmed as i32);
    }
    if lower.contains("speech") || lower.contains("persuade") || lower.contains("charisma check") {
        return ("Speech".to_string(), character.skills.speech as i32);
    }
    if lower.contains("sneak") || lower.contains("stealth") {
        return ("Sneak".to_string(), character.skills.sneak as i32);
    }
    if lower.contains("lockpick") || lower.contains("lock") {
        return ("Lockpick".to_string(), character.skills.lockpick as i32);
    }
    if lower.contains("science") || lower.contains("hack") || lower.contains("computer") {
        return ("Science".to_string(), character.skills.science as i32);
    }
    if lower.contains("repair") || lower.contains("fix") {
        return ("Repair".to_string(), character.skills.repair as i32);
    }
    if lower.contains("barter") {
        return ("Barter".to_string(), character.skills.barter as i32);
    }
    if lower.contains("throwing") {
        return ("Throwing".to_string(), character.skills.throwing as i32);
    }
    if lower.contains("doctor") {
        return ("Doctor".to_string(), character.skills.doctor as i32);
    }
    // The DM prompt offers Medicine, Survival and Explosives, which the character
    // sheet holds under their classic names: First Aid, Outdoorsman and Traps
    if lower.contains("first aid") || lower.contains("medicine") {
        return ("First Aid".to_string(), character.skills.first_aid as i32);
    }
    if lower.contains("outdoorsman") || lower.contains("survival") {
        return (
            "Outdoorsman".to_string(),
            character.skills.outdoorsman as i32,
        );
    }
    if lower.contains("traps") || lower.contains("explosives") {
        return ("Traps".to_string(), character.skills.traps as i32);
    }

    // Check SPECIAL stats
    if lower.contains("strength") || lower.contains("str") {
        return ("Strength".to_string(), character.special.strength as i32);
    }
    if lower.contains("perception") || lower.contains("per") {
        return (
            "Perception".to_string(),
            character.special.perception as i32,
        );
    }
    if lower.contains("endurance") || lower.contains("end") {
        return ("Endurance".to_string(), character.special.endurance as i32);
    }
    if lower.contains("charisma") || lower.contains("cha") {
        return ("Charisma".to_string(), character.special.charisma as i32);
    }
    if lower.contains("intelligence") || lower.contains("int") {
        return (
            "Intelligence".to_string(),
            character.special.intelligence as i32,
        );
    }
    if lower.contains("agility") || lower.contains("agi") {
        return ("Agility".to_string(), character.special.agility as i32);
    }
    if lower.contains("luck") || lower.contains("lck") {
        return ("Luck".to_string(), character.special.luck as i32);
    }

    // Default to Luck if we can't determine
    ("Luck".to_string(), character.special.luck as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::character::Special;

    #[test]
    fn test_parse_roll_request() {
        let result = parse_roll_request("You need to make a SKILL: lockpick DC 15 check.");
        assert_eq!(result, Some(("lockpick".to_string(), 15)));

        let result = parse_roll_request("This requires a STAT: perception DC 10 roll.");
        assert_eq!(result, Some(("perception".to_string(), 10)));

        let result = parse_roll_request("SKILL: Speech DC 12");
        assert_eq!(result, Some(("Speech".to_string(), 12)));
    }

    #[test]
    fn test_get_modifier() {
        let character = Character::new(
            "Test".to_string(),
            Special {
                strength: 6,
                perception: 8,
                endurance: 5,
                charisma: 7,
                intelligence: 9,
                agility: 5,
                luck: 5,
            },
        );

        let (name, modifier) = get_modifier(&character, "lockpick");
        assert_eq!(name, "Lockpick");
        assert!(modifier >= 0);

        let (name, modifier) = get_modifier(&character, "strength");
        assert_eq!(name, "Strength");
        assert_eq!(modifier, 6);
    }

    #[test]
    fn test_perform_roll() {
        let character = Character::new(
            "Test".to_string(),
            Special {
                strength: 5,
                perception: 5,
                endurance: 5,
                charisma: 5,
                intelligence: 5,
                agility: 5,
                luck: 5,
            },
        );

        let result = perform_roll(&character, "lockpick", 15);
        assert!(result.roll >= 1 && result.roll <= 20);
        assert_eq!(result.dc, 15);
    }

    #[test]
    fn test_parse_natural_roll_request() {
        // Test natural language patterns
        let result = parse_natural_roll_request(
            "You'll need a successful Science skill check for this, Gaunt. This requires a Science check (DC 15)."
        );
        assert_eq!(result, Some(("science".to_string(), 15)));

        let result = parse_natural_roll_request(
            "This requires a Lockpick roll against DC 18 to open the safe.",
        );
        assert_eq!(result, Some(("lockpick".to_string(), 18)));

        let result =
            parse_natural_roll_request("Make a Perception check DC 12 to notice the trap.");
        assert_eq!(result, Some(("perception".to_string(), 12)));

        let result = parse_natural_roll_request(
            "You need to roll Intelligence [DC 20] to hack this terminal.",
        );
        assert_eq!(result, Some(("intelligence".to_string(), 20)));

        // Test the exact pattern from the screenshot
        let result = parse_natural_roll_request(
            "This requires a Speech check against DC 15. Roll the dice and I'll tell you the result."
        );
        assert_eq!(result, Some(("speech".to_string(), 15)));

        // Test difficulty pattern
        let result =
            parse_natural_roll_request("This needs a Science roll with difficulty 14 to succeed.");
        assert_eq!(result, Some(("science".to_string(), 14)));

        // Test DC: pattern with colon
        let result = parse_natural_roll_request("Make a Lockpick check DC: 16");
        assert_eq!(result, Some(("lockpick".to_string(), 16)));

        // Test that non-skill check text doesn't trigger
        let result = parse_natural_roll_request("You walk into the room and see a desk.");
        assert_eq!(result, None);
    }

    #[test]
    fn test_parse_natural_roll_picks_the_requested_check() {
        let tests = [
            // Another skill or stat is mentioned earlier in the narrative
            (
                "You sneak past the guards to the terminal. This requires a Science check (DC 15).",
                "science",
                15,
            ),
            (
                "The strength of the door is impressive. This requires a Perception check (DC 12).",
                "perception",
                12,
            ),
            // ... or in the same sentence
            (
                "This requires a Perception check to spot the sneaking raider (DC 14).",
                "perception",
                14,
            ),
            (
                "You could sneak past, or make a DC 15 Science check.",
                "science",
                15,
            ),
            // A stat whose name is only part of another word
            (
                "Unluckily for you, you need to roll Agility, DC 11.",
                "agility",
                11,
            ),
            (
                "The gate is in disrepair. DC 13 Strength check.",
                "strength",
                13,
            ),
            // The name can be inflected or wrapped in markdown
            ("Make a **Lockpicking** check (DC 16).", "lockpick", 16),
        ];

        for (input, skill, dc) in tests {
            assert_eq!(
                parse_natural_roll_request(input),
                Some((skill.to_string(), dc)),
                "Failed to parse: {}",
                input
            );
        }
    }

    #[test]
    fn test_parse_natural_roll_finds_the_dc() {
        let tests = [
            // "dc" inside a word, or without a number, before the real DC
            (
                "The broadcast crackles. This requires a Science check (DC 15).",
                15,
            ),
            (
                "Your handcuffs rattle. You'll need a Science check with DC 18.",
                18,
            ),
            (
                "The DC ruins loom ahead. This requires a Science check (DC 12).",
                12,
            ),
            ("Make a Science check against a DC of 17.", 17),
            ("Make a Science check, difficulty of 14.", 14),
            // Characters whose lowercase form has a different length in bytes
            ("İİ nods. This requires a Science check (DC 15).", 15),
            ("İİİİİİİİ: roll Science, DC 15", 15),
        ];

        for (input, dc) in tests {
            assert_eq!(
                parse_natural_roll_request(input),
                Some(("science".to_string(), dc)),
                "Failed to parse: {}",
                input
            );
        }

        let result = parse_natural_roll_request("You check the broadcast for science news.");
        assert_eq!(result, None);
    }

    #[test]
    fn test_truncate_response_dc_formats() {
        let tests = [
            (
                "Make a Lockpick check DC: 16. Let me know what you roll!",
                "Make a Lockpick check DC: 16.",
            ),
            (
                "Make a Science check with difficulty 14 and then we will see what happens.",
                "Make a Science check with difficulty 14.",
            ),
            (
                "İİ nods. This requires a Science check (Dc 15) - that is quite a high roll.",
                "İİ nods. This requires a Science check (Dc 15).",
            ),
        ];

        for (input, expected) in tests {
            assert_eq!(
                truncate_response_at_skill_check(input).as_deref(),
                Some(expected)
            );
        }
    }

    // ============ EDGE CASE TESTS ============

    #[test]
    fn test_critical_success_nat_20() {
        // Critical success should always be true when rolling nat 20
        let character = Character::new(
            "Test".to_string(),
            Special {
                strength: 2,
                perception: 2,
                endurance: 2,
                charisma: 2,
                intelligence: 2,
                agility: 2,
                luck: 2,
            },
        );

        // Even with nat 20 and low modifier, total might still be low,
        // but critical flag should be true
        for _ in 0..5 {
            // Run multiple times to catch a nat 20
            let result = perform_roll(&character, "luck", 100);
            if result.roll == 20 {
                assert!(result.critical, "Nat 20 should always be critical");
                assert!(result.success, "Nat 20 should always succeed");
            }
        }
    }

    #[test]
    fn test_critical_failure_nat_1() {
        // Critical failure should always be true when rolling nat 1
        let character = Character::new(
            "Test".to_string(),
            Special {
                strength: 10,
                perception: 10,
                endurance: 10,
                charisma: 10,
                intelligence: 10,
                agility: 10,
                luck: 10,
            },
        );

        // Even with nat 1 and high modifier, fumble flag should be true
        for _ in 0..5 {
            let result = perform_roll(&character, "strength", 5);
            if result.roll == 1 {
                assert!(result.fumble, "Nat 1 should always be fumble");
            }
        }
    }

    #[test]
    fn test_extreme_positive_modifier() {
        // Test with very high skill modifier
        let mut character = Character::new(
            "TestHighSkill".to_string(),
            Special {
                strength: 10,
                perception: 10,
                endurance: 10,
                charisma: 10,
                intelligence: 10,
                agility: 10,
                luck: 10,
            },
        );
        // Max out a skill to 100+
        character.skills.small_guns = 100;

        let result = perform_roll(&character, "small guns", 50);
        // With 100 skill modifier, even a nat 1 (1 + 100 = 101) should succeed against DC 50
        assert!(result.total >= 101);
        if result.roll != 1 {
            assert!(result.success, "High skill should ensure success");
        }
    }

    #[test]
    fn test_extreme_negative_modifier() {
        // Test with very low stats (modifier = 0 for untrained)
        let character = Character::new(
            "TestLowStats".to_string(),
            Special {
                strength: 1,
                perception: 1,
                endurance: 1,
                charisma: 1,
                intelligence: 1,
                agility: 1,
                luck: 1,
            },
        );

        let result = perform_roll(&character, "luck", 1);
        // With luck 1 modifier and DC 1, only nat 1 fails (1 + 1 = 2 >= 1)
        assert!(result.total >= 2, "Minimum roll should be 1 + 1 = 2");
    }

    #[test]
    fn test_parse_invalid_dice_string_empty() {
        // Empty string should return None
        let result = parse_roll_request("");
        assert_eq!(result, None);
    }

    #[test]
    fn test_parse_invalid_dice_string_no_dc() {
        // String with skill keyword but no DC should return None
        let result = parse_roll_request("You need to SKILL: lockpick");
        assert_eq!(result, None);
    }

    #[test]
    fn test_parse_invalid_dice_string_malformed_dc() {
        // Malformed DC (non-numeric) should return None
        let result = parse_roll_request("SKILL: lockpick DC abc");
        assert_eq!(result, None);
    }

    #[test]
    fn test_parse_empty_skill_name() {
        // Empty skill name before DC should return None
        let result = parse_roll_request("SKILL:  DC 15");
        assert_eq!(result, None);
    }

    #[test]
    fn test_skill_check_very_high_dc() {
        // Test with extremely high DC (like 100)
        let character = Character::new(
            "TestHighDC".to_string(),
            Special {
                strength: 5,
                perception: 5,
                endurance: 5,
                charisma: 5,
                intelligence: 5,
                agility: 5,
                luck: 5,
            },
        );

        let result = perform_roll(&character, "luck", 100);
        // Only nat 20 should succeed against DC 100 with low modifier
        if result.roll != 20 {
            assert!(!result.success, "Low roll should fail against DC 100");
        }
    }

    #[test]
    fn test_skill_check_zero_dc() {
        // Test with DC 0 (auto-succeed)
        let character = Character::new(
            "TestZeroDC".to_string(),
            Special {
                strength: 5,
                perception: 5,
                endurance: 5,
                charisma: 5,
                intelligence: 5,
                agility: 5,
                luck: 5,
            },
        );

        let result = perform_roll(&character, "luck", 0);
        // Any roll with any positive modifier should succeed against DC 0
        assert!(result.total >= 0);
    }

    #[test]
    fn test_skill_check_negative_dc() {
        // Test with negative DC (always succeed)
        let character = Character::new(
            "TestNegDC".to_string(),
            Special {
                strength: 5,
                perception: 5,
                endurance: 5,
                charisma: 5,
                intelligence: 5,
                agility: 5,
                luck: 5,
            },
        );

        let result = perform_roll(&character, "luck", -50);
        // Even nat 1 should succeed against negative DC
        assert!(
            result.success,
            "Any roll should succeed against negative DC"
        );
    }

    #[test]
    fn test_roll_result_format_critical() {
        // Test formatting of critical success
        let result = RollResult {
            skill_name: "Lockpick".to_string(),
            roll: 20,
            modifier: 5,
            total: 25,
            dc: 15,
            success: true,
            critical: true,
            fumble: false,
        };

        let formatted = result.format();
        assert!(formatted.contains("CRITICAL SUCCESS!"));
        assert!(formatted.contains("Lockpick"));
        assert!(formatted.contains("20"));
        assert!(formatted.contains("5"));
        assert!(formatted.contains("25"));
        assert!(formatted.contains("15"));
    }

    #[test]
    fn test_roll_result_format_fumble() {
        // Test formatting of critical failure
        let result = RollResult {
            skill_name: "Science".to_string(),
            roll: 1,
            modifier: 10,
            total: 11,
            dc: 15,
            success: false,
            critical: false,
            fumble: true,
        };

        let formatted = result.format();
        assert!(formatted.contains("CRITICAL FAILURE!"));
        assert!(formatted.contains("Science"));
        assert!(formatted.contains("1"));
        assert!(formatted.contains("10"));
        assert!(formatted.contains("11"));
    }

    #[test]
    fn test_roll_result_fumble_that_succeeds() {
        // A natural 1 still succeeds when the modifier alone reaches the DC,
        // so it must not be announced as a failure
        let result = RollResult {
            skill_name: "Small Guns".to_string(),
            roll: 1,
            modifier: 25,
            total: 26,
            dc: 15,
            success: true,
            critical: false,
            fumble: true,
        };

        assert!(result.format().ends_with("- Success"));
        assert_eq!(result.emoji(), "✓");
    }

    #[test]
    fn test_roll_result_format_success() {
        // Test formatting of normal success
        let result = RollResult {
            skill_name: "Speech".to_string(),
            roll: 12,
            modifier: 3,
            total: 15,
            dc: 12,
            success: true,
            critical: false,
            fumble: false,
        };

        let formatted = result.format();
        assert!(formatted.contains("Success"));
        assert!(!formatted.contains("CRITICAL"));
        assert!(formatted.contains("Speech"));
    }

    #[test]
    fn test_roll_result_format_failure() {
        // Test formatting of normal failure
        let result = RollResult {
            skill_name: "Repair".to_string(),
            roll: 3,
            modifier: 2,
            total: 5,
            dc: 12,
            success: false,
            critical: false,
            fumble: false,
        };

        let formatted = result.format();
        assert!(formatted.contains("Failure"));
        assert!(!formatted.contains("CRITICAL"));
        assert!(formatted.contains("Repair"));
    }

    #[test]
    fn test_roll_result_emoji() {
        // Test emoji selection
        let critical_result = RollResult {
            skill_name: "Test".to_string(),
            roll: 20,
            modifier: 0,
            total: 20,
            dc: 15,
            success: true,
            critical: true,
            fumble: false,
        };
        assert_eq!(critical_result.emoji(), "⭐");

        let fumble_result = RollResult {
            skill_name: "Test".to_string(),
            roll: 1,
            modifier: 0,
            total: 1,
            dc: 15,
            success: false,
            critical: false,
            fumble: true,
        };
        assert_eq!(fumble_result.emoji(), "💀");

        let success_result = RollResult {
            skill_name: "Test".to_string(),
            roll: 10,
            modifier: 5,
            total: 15,
            dc: 12,
            success: true,
            critical: false,
            fumble: false,
        };
        assert_eq!(success_result.emoji(), "✓");

        let failure_result = RollResult {
            skill_name: "Test".to_string(),
            roll: 3,
            modifier: 2,
            total: 5,
            dc: 12,
            success: false,
            critical: false,
            fumble: false,
        };
        assert_eq!(failure_result.emoji(), "✗");
    }

    #[test]
    fn test_truncate_response_at_skill_check_basic() {
        // Test basic truncation
        let text =
            "You try to pick the lock. This requires a Lockpick check (DC 15). Roll the dice!";
        let result = truncate_response_at_skill_check(text);
        assert!(result.is_some());
        let truncated = result.unwrap();
        assert!(truncated.contains("(DC 15)"));
        // Should end after the DC statement
        assert!(!truncated.contains("Roll the dice"));
    }

    #[test]
    fn test_truncate_response_no_skill_check() {
        // Text without skill check should return None
        let text = "You walk into the room and see a table.";
        let result = truncate_response_at_skill_check(text);
        assert_eq!(result, None);
    }

    #[test]
    fn test_truncate_response_with_sentence_ending() {
        // Test truncation when sentence ends right after DC
        let text = "You need a Science check (DC 18). The device hums mysteriously.";
        let result = truncate_response_at_skill_check(text);
        assert!(result.is_some());
        let truncated = result.unwrap();
        assert!(truncated.contains("DC 18"));
    }

    #[test]
    fn test_get_modifier_all_skills() {
        // Test that all skill names are recognized
        let character = Character::new(
            "TestAllSkills".to_string(),
            Special {
                strength: 5,
                perception: 5,
                endurance: 5,
                charisma: 5,
                intelligence: 5,
                agility: 5,
                luck: 5,
            },
        );

        let skills = &character.skills;
        let skills_to_test = vec![
            ("small guns", "Small Guns", skills.small_guns),
            ("big guns", "Big Guns", skills.big_guns),
            ("energy weapons", "Energy Weapons", skills.energy_weapons),
            ("melee weapons", "Melee Weapons", skills.melee_weapons),
            ("unarmed", "Unarmed", skills.unarmed),
            ("speech", "Speech", skills.speech),
            ("sneak", "Sneak", skills.sneak),
            ("lockpick", "Lockpick", skills.lockpick),
            ("science", "Science", skills.science),
            ("repair", "Repair", skills.repair),
            ("barter", "Barter", skills.barter),
            ("explosives", "Traps", skills.traps),
            ("medicine", "First Aid", skills.first_aid),
            ("survival", "Outdoorsman", skills.outdoorsman),
            ("throwing", "Throwing", skills.throwing),
            ("first aid", "First Aid", skills.first_aid),
            ("doctor", "Doctor", skills.doctor),
            ("outdoorsman", "Outdoorsman", skills.outdoorsman),
        ];

        for (skill, expected_name, expected_value) in skills_to_test {
            let (name, modifier) = get_modifier(&character, skill);
            assert_eq!(name, expected_name, "Wrong skill for: {}", skill);
            assert_eq!(
                modifier, expected_value as i32,
                "Wrong modifier for {}",
                skill
            );
        }
    }

    #[test]
    fn test_get_modifier_all_stats() {
        // Test that all SPECIAL stats are recognized
        let character = Character::new(
            "TestAllStats".to_string(),
            Special {
                strength: 6,
                perception: 7,
                endurance: 5,
                charisma: 8,
                intelligence: 9,
                agility: 4,
                luck: 3,
            },
        );

        let stats = vec![
            ("strength", 6),
            ("perception", 7),
            ("endurance", 5),
            ("charisma", 8),
            ("intelligence", 9),
            ("agility", 4),
            ("luck", 3),
        ];

        for (stat_name, expected_value) in stats {
            let (_name, modifier) = get_modifier(&character, stat_name);
            assert_eq!(
                modifier as u8, expected_value,
                "Wrong modifier for {}",
                stat_name
            );
        }
    }

    #[test]
    fn test_get_modifier_abbreviations() {
        // Test abbreviated stat names
        let character = Character::new(
            "TestAbbrev".to_string(),
            Special {
                strength: 6,
                perception: 7,
                endurance: 5,
                charisma: 8,
                intelligence: 9,
                agility: 4,
                luck: 3,
            },
        );

        let abbrevs = vec![
            ("str", 6),
            ("per", 7),
            ("end", 5),
            ("cha", 8),
            ("int", 9),
            ("agi", 4),
            ("lck", 3),
        ];

        for (abbrev, expected_value) in abbrevs {
            let (_, modifier) = get_modifier(&character, abbrev);
            assert_eq!(
                modifier as u8, expected_value,
                "Wrong modifier for {}",
                abbrev
            );
        }
    }

    #[test]
    fn test_parse_roll_request_case_insensitive() {
        // Test that parsing is case insensitive
        let tests = vec![
            ("skill: lockpick dc 15", Some(("lockpick".to_string(), 15))),
            ("SKILL: LOCKPICK DC 15", Some(("LOCKPICK".to_string(), 15))),
            ("Skill: Lockpick DC 15", Some(("Lockpick".to_string(), 15))),
            (
                "stat: perception dc 10",
                Some(("perception".to_string(), 10)),
            ),
        ];

        for (input, expected) in tests {
            let result = parse_roll_request(input);
            assert_eq!(result, expected, "Failed to parse: {}", input);
        }
    }

    #[test]
    fn test_parse_roll_request_label_and_offsets() {
        // "STAT:" is one byte shorter than "SKILL:"
        let result = parse_roll_request("STAT:perception DC 10");
        assert_eq!(result, Some(("perception".to_string(), 10)));
        assert_eq!(parse_roll_request("Check your STAT:"), None);

        // "İ" takes more bytes in lowercase
        let result = parse_roll_request("İİ nods. SKILL: lockpick DC 15");
        assert_eq!(result, Some(("lockpick".to_string(), 15)));
    }

    #[test]
    fn test_parse_natural_roll_no_dc_found() {
        // Test natural language roll request when check phrase exists but no DC
        let result =
            parse_natural_roll_request("You need to make a Lockpick check but we'll skip the DC.");
        // Should return None since there's no DC value
        assert_eq!(result, None);
    }

    #[test]
    fn test_roll_bounds_validation() {
        // Ensure rolls are always within 1-20 range
        let character = Character::new(
            "TestBounds".to_string(),
            Special {
                strength: 5,
                perception: 5,
                endurance: 5,
                charisma: 5,
                intelligence: 5,
                agility: 5,
                luck: 5,
            },
        );

        for _ in 0..20 {
            let result = perform_roll(&character, "luck", 10);
            assert!(
                result.roll >= 1 && result.roll <= 20,
                "Roll {} out of bounds [1, 20]",
                result.roll
            );
            assert_eq!(result.total, result.roll + result.modifier);
        }
    }
}
