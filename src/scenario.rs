use std::collections::{BTreeMap, BTreeSet};

pub const RESTAURANT: &str = "Ordering dinner at a {RESTAURANT_TYPE} restaurant. I have an allergy to {ALLERGY}. I must explain my allergy, ask which dishes are suitable, and order a safe dish.";
pub const HOTEL: &str = "At a {HOTEL_TYPE} hotel, my booking has this problem: {BOOKING_PROBLEM}. I need {ROOM_REQUIREMENT}. Ask what is available, check the price, and confirm a suitable booking.";
pub const SHOP: &str = "Returning {ITEM} to a shop because {PROBLEM}. My receipt situation is {RECEIPT_SITUATION}. Explain the problem, ask about the return policy, and request {RESOLUTION}.";
pub const TRAVEL: &str = "At a station, I need to travel to {DESTINATION} by {ARRIVAL_TIME}, but {TRAVEL_PROBLEM}. Explain my situation, ask about suitable alternatives and the price, then choose a ticket.";

/// Uppercase names distinguish deliberate placeholders from ordinary prose.
/// Reject malformed templates before asking the model to fill anything in.
pub fn variables(template: &str) -> Result<BTreeSet<String>, String> {
    let mut names = BTreeSet::new();
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        if rest[..open].contains('}') {
            return Err("Unmatched } in scenario template.".into());
        }
        let after = &rest[open + 1..];
        let close = after
            .find('}')
            .ok_or("Unclosed scenario placeholder. Use {ALLERGY}, for example.")?;
        let name = &after[..close];
        if !name.as_bytes().first().is_some_and(u8::is_ascii_uppercase)
            || !name
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        {
            return Err("Scenario placeholders need uppercase names, such as {ALLERGY} or {BOOKING_PROBLEM}.".into());
        }
        names.insert(name.to_owned());
        rest = &after[close + 1..];
    }
    if rest.contains('}') {
        return Err("Unmatched } in scenario template.".into());
    }
    Ok(names)
}

/// Substitute one complete binding set atomically. Repeated placeholders use the
/// same value; model-generated values cannot introduce further placeholders.
pub fn resolve(template: &str, bindings: &BTreeMap<String, String>) -> Result<String, String> {
    let expected = variables(template)?;
    if bindings.keys().cloned().collect::<BTreeSet<_>>() != expected {
        return Err(
            "The scenario generator did not fill exactly the requested variables. Please retry."
                .into(),
        );
    }
    let mut resolved = template.to_owned();
    for (name, value) in bindings {
        if value.trim().is_empty() || value.contains(['{', '}']) {
            return Err(format!(
                "The scenario generator returned an unresolved value for {name}. Please retry."
            ));
        }
        resolved = resolved.replace(&format!("{{{name}}}"), value);
    }
    Ok(resolved)
}

pub const DIRECTIONS: &str = "I am trying to find {PLACE} in an unfamiliar town and have {TRAVEL_CONSTRAINT}. Ask a local for directions, clarify a landmark or route, and confirm how long it will take.";
pub const CAFE: &str = "Ordering at a café. I would like {DRINK} with {PREFERENCE} and have {TIME_CONSTRAINT}. Ask about the options and price, explain my preference, and place an order.";
pub const APPOINTMENT: &str = "Booking {SERVICE} at a local business. I am only available {AVAILABILITY} and need {SPECIAL_REQUEST}. Ask about a suitable slot and price, then confirm the appointment.";
pub const NEIGHBOUR: &str = "Speaking to a neighbour about {SITUATION}. I need {FAVOUR} but must respect {CONSTRAINT}. Explain my situation, make a polite request, and agree on a practical arrangement.";
pub const MEETING: &str = "Arranging a work meeting about {TOPIC}. I have {SCHEDULING_CONSTRAINT} and need {OUTCOME}. Explain my constraints, suggest a time or alternative, and confirm the next step.";
pub const LOST_PROPERTY: &str = "Reporting a lost {ITEM} at {LOCATION}. Its distinguishing feature is {DESCRIPTION}, and I last had it {LAST_SEEN}. Explain what happened, answer questions, and ask how to recover it or follow up.";

pub struct Roleplay {
    pub id: &'static str,
    pub title: &'static str,
    pub tags: &'static [&'static str],
    pub template: &'static str,
}
impl Roleplay {
    /// Selected tags narrow the catalogue by intersection; none selects all.
    pub fn matches_tags(&self, selected: &BTreeSet<String>) -> bool {
        selected.iter().all(|tag| self.tags.contains(&tag.as_str()))
    }
}

pub const TAGS: &[&str] = &[
    "Food",
    "Travel",
    "Shopping",
    "Everyday",
    "Services",
    "Social",
    "Work",
    "Problem solving",
    "Planning",
];
pub const ROLEPLAYS: &[Roleplay] = &[
    Roleplay {
        id: "restaurant",
        title: "Restaurant · a dietary need",
        tags: &["Food", "Everyday", "Problem solving"],
        template: RESTAURANT,
    },
    Roleplay {
        id: "hotel",
        title: "Hotel · a booking problem",
        tags: &["Travel", "Services", "Problem solving"],
        template: HOTEL,
    },
    Roleplay {
        id: "returns",
        title: "Shop · returning an item",
        tags: &["Shopping", "Problem solving"],
        template: SHOP,
    },
    Roleplay {
        id: "tickets",
        title: "Station · finding another route",
        tags: &["Travel", "Planning", "Problem solving"],
        template: TRAVEL,
    },
    Roleplay {
        id: "directions",
        title: "Town · asking for directions",
        tags: &["Travel", "Everyday"],
        template: DIRECTIONS,
    },
    Roleplay {
        id: "cafe",
        title: "Café · ordering your way",
        tags: &["Food", "Everyday"],
        template: CAFE,
    },
    Roleplay {
        id: "appointment",
        title: "Appointment · finding a time",
        tags: &["Services", "Planning"],
        template: APPOINTMENT,
    },
    Roleplay {
        id: "neighbour",
        title: "Neighbour · asking a favour",
        tags: &["Social", "Everyday"],
        template: NEIGHBOUR,
    },
    Roleplay {
        id: "meeting",
        title: "Work · arranging a meeting",
        tags: &["Work", "Planning", "Social"],
        template: MEETING,
    },
    Roleplay {
        id: "lost_property",
        title: "Lost property · making enquiries",
        tags: &["Travel", "Problem solving"],
        template: LOST_PROPERTY,
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    /// A chosen value is shared across repeated slots. Other words and Unicode
    /// remain unchanged; a different allergen is a valid new variation.
    #[test]
    fn repeated_variables_are_consistent_without_changing_fixed_facts() {
        let template = "東京: I have an allergy to {ALLERGY}. Explain {ALLERGY}, ask about {DISH}, and stay within €25.";
        for allergen in ["sesame", "milk", "shellfish"] {
            let bindings = BTreeMap::from([
                ("ALLERGY".into(), allergen.into()),
                ("DISH".into(), "the soup".into()),
            ]);
            assert_eq!(
                resolve(template, &bindings).expect("complete template"),
                format!(
                    "東京: I have an allergy to {allergen}. Explain {allergen}, ask about the soup, and stay within €25."
                )
            );
        }
        let template = "Ask for {ROOM}, then explain {ROOM_REQUIREMENT}.";
        let bindings = BTreeMap::from([
            ("ROOM".into(), "a twin room".into()),
            ("ROOM_REQUIREMENT".into(), "a quiet location".into()),
        ]);
        assert_eq!(
            resolve(template, &bindings).expect("names sharing a prefix"),
            "Ask for a twin room, then explain a quiet location."
        );
    }

    /// An incomplete or recursively templated model result must not start a
    /// partially resolved exercise. Fixed custom scenarios need no variables.
    #[test]
    fn resolution_rejects_missing_extra_or_unresolved_values() {
        assert_eq!(
            resolve("I have a wheat allergy.", &BTreeMap::new()).expect("fixed scenario"),
            "I have a wheat allergy."
        );
        assert!(resolve(RESTAURANT, &BTreeMap::new()).is_err());
        for value in ["", "{OTHER}"] {
            assert!(
                resolve(
                    "Explain {ALLERGY}.",
                    &BTreeMap::from([("ALLERGY".into(), value.into())])
                )
                .is_err()
            );
        }
        assert!(
            resolve(
                "Explain {ALLERGY}.",
                &BTreeMap::from([
                    ("ALLERGY".into(), "eggs".into()),
                    ("UNREQUESTED".into(), "milk".into())
                ])
            )
            .is_err()
        );
        for template in ["{ALLERGY", "ALLERGY}", "{allergy}", "{}", "{{ALLERGY}}"] {
            assert!(
                variables(template).is_err(),
                "reject malformed placeholder: {template}"
            );
        }
    }

    /// Every catalogue entry must remain usable and reachable through its tags.
    /// Additional roleplays and new placeholders are valid catalogue growth.
    #[test]
    fn catalogue_templates_and_tags_are_complete() {
        assert!(ROLEPLAYS.len() >= 10);
        let mut ids = BTreeSet::new();
        for roleplay in ROLEPLAYS {
            assert!(ids.insert(roleplay.id), "unique catalogue identity");
            assert!(!roleplay.title.trim().is_empty());
            assert!(!roleplay.tags.is_empty());
            assert!(roleplay.tags.iter().all(|tag| TAGS.contains(tag)));
            variables(roleplay.template).expect("well-formed catalogue template");
        }
    }

    /// Combining filters means all selected tags, not a broad union. Clearing
    /// them restores the catalogue without changing any template content.
    #[test]
    fn tags_narrow_the_catalogue_by_intersection() {
        let catalogue = [
            Roleplay {
                id: "journey",
                title: "Journey",
                tags: &["Travel", "Planning"],
                template: TRAVEL,
            },
            Roleplay {
                id: "hotel_problem",
                title: "Hotel problem",
                tags: &["Travel", "Problem solving"],
                template: HOTEL,
            },
            Roleplay {
                id: "meal",
                title: "Meal",
                tags: &["Food", "Problem solving"],
                template: RESTAURANT,
            },
        ];
        let mut selected = BTreeSet::new();
        assert_eq!(
            catalogue
                .iter()
                .filter(|r| r.matches_tags(&selected))
                .count(),
            catalogue.len()
        );
        selected.insert("Travel".into());
        assert_eq!(
            catalogue
                .iter()
                .filter(|r| r.matches_tags(&selected))
                .count(),
            2
        );
        selected.insert("Problem solving".into());
        let matching: Vec<_> = catalogue
            .iter()
            .filter(|r| r.matches_tags(&selected))
            .map(|r| r.id)
            .collect();
        assert_eq!(matching, vec!["hotel_problem"]);
        selected.insert("Food".into());
        assert!(!catalogue.iter().any(|r| r.matches_tags(&selected)));
        selected.clear();
        assert!(catalogue.iter().all(|r| r.matches_tags(&selected)));
    }
}
